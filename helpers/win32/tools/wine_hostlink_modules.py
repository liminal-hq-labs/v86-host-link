# Drives HOSTLINKW.EXE, its test module and the broker's test client under Wine and checks what the page sees and what the tools see.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Run by `wine-hostlink-modules.sh`, which has checked the images first. Needs Wine, Xvfb and `helpers/win32/build.sh`'s `dist/test/`.

Each scenario copies the files it wants into a folder of its own (a module is found beside the program), links a pty as COM1 in the Wine
prefix, starts the helper, plays the page from this script and starts `HLBRK.EXE` clients, whose logs are read afterwards. Every process
this starts is stopped by its own PID; the one `wineserver -k` is aimed at this run's WINEPREFIX.
"""

import argparse
import os
import shutil
import signal
import subprocess
import sys
import time
import tty

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "tools", "hostlink-conformance"))
import wire  # noqa: E402  (the conformance tool's codec, written from SPEC.md)
from targets import Transport  # noqa: E402

RESULTS = []


def record(name, ok, detail=""):
	RESULTS.append((name, ok, detail))
	print("%s %-58s %s" % ("PASS" if ok else "FAIL", name, detail), flush=True)


class Wine:
	"""The private display, the prefix and the helper of one run."""

	def __init__(self, dist, display, prefix, work):
		self.dist = dist
		self.display = display
		self.prefix = os.path.abspath(os.path.expanduser(prefix))
		self.work = work
		self.env = dict(os.environ, DISPLAY=display, WINEPREFIX=self.prefix, WINEDEBUG="-all")
		for name in ("WAYLAND_DISPLAY", "WINEARCH"):
			self.env.pop(name, None)
		self.xvfb = None
		self.pids = {}

	def up(self):
		self.xvfb = subprocess.Popen(["Xvfb", self.display, "-screen", "0", "640x480x16"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		self.pids["Xvfb"] = self.xvfb.pid
		time.sleep(1.0)
		if self.xvfb.poll() is not None:
			raise RuntimeError("Xvfb did not start on %s (is the display taken?)" % self.display)
		os.makedirs(self.prefix, exist_ok=True)
		subprocess.run(["wineserver", "-p"], env=self.env, timeout=60, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		subprocess.run(["wineboot", "-i"], env=self.env, timeout=300, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
		# No audio driver in the prefix: the audio checks run against a winmm with no hardware, and nothing is ever played on the owner's speakers.
		subprocess.run(["wine", "reg", "add", "HKCU\\Software\\Wine\\Drivers", "/v", "Audio", "/t", "REG_SZ", "/d", "", "/f"], env=self.env, timeout=120, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

	def down(self):
		subprocess.run(["wineserver", "-k"], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
		if self.xvfb is not None:
			self.xvfb.terminate()
			try:
				self.xvfb.wait(10)
			except subprocess.TimeoutExpired:
				self.xvfb.kill()
			self.xvfb = None

	def folder(self, name, files):
		"""A fresh folder with `files` ({name in the folder: file in dist/ or bytes})."""
		path = os.path.join(self.work, name)
		os.makedirs(path)
		for target, source in files.items():
			if isinstance(source, bytes):
				with open(os.path.join(path, target), "wb") as handle:
					handle.write(source)
			else:
				shutil.copy(os.path.join(self.dist, source), os.path.join(path, target))
		return path

	def run(self, exe, args, **kwargs):
		return subprocess.Popen(["wine", exe] + args, env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **kwargs)


def winpath(path):
	return "Z:" + path.replace("/", "\\")


class Helper:
	"""HOSTLINKW.EXE with COM1 linked to a pty, and the page's end of the line."""

	def __init__(self, wine, folder):
		self.wine = wine
		self.folder = folder
		self.master, self.slave = os.openpty()
		tty.setraw(self.slave)
		link = os.path.join(wine.prefix, "dosdevices", "com1")
		if os.path.lexists(link):
			os.remove(link)
		os.symlink(os.ttyname(self.slave), link)
		self.exe = os.path.join(folder, "HOSTLINK.EXE")
		self.proc = wine.run(self.exe, [])
		wine.pids["helper"] = self.proc.pid
		self.transport = Transport(self.master)
		self.parser = wire.Parser()
		self.messages = []
		self.next_id = 0

	def pump(self, seconds):
		try:
			chunk = self.transport.read(seconds)
		except EOFError:
			return
		for item in self.parser.feed(chunk) if chunk else []:
			if not isinstance(item, tuple):
				self.messages.append(item)

	def wait(self, test, seconds=20.0):
		"""The first message `test` accepts, removed from the list, or None."""
		end = time.monotonic() + seconds
		while True:
			for message in self.messages:
				if test(message):
					self.messages.remove(message)
					return message
			if time.monotonic() >= end:
				return None
			self.pump(min(0.25, max(0.01, end - time.monotonic())))

	def send(self, channel, op, fields=(), data=b""):
		for raw in wire.packets_of(channel, self.next_id, wire.body(op, fields, data)):
			self.transport.write(raw)
		self.next_id += 1

	def hello(self, caps):
		self.send("ctl", "hello", [("proto", "1"), ("role", "page"), ("app", "host-link/0.1.0"), ("caps", caps), ("max", "8388608")])

	def stop(self):
		quit_proc = self.wine.run(self.exe, ["/quit"])
		try:
			self.proc.wait(10)
		except subprocess.TimeoutExpired:
			self.proc.terminate()
			try:
				self.proc.wait(5)
			except subprocess.TimeoutExpired:
				self.proc.kill()
				self.proc.wait()
		try:
			quit_proc.wait(10)
		except subprocess.TimeoutExpired:
			quit_proc.kill()
			quit_proc.wait()
		os.close(self.master)
		os.close(self.slave)


def brk(wine, folder, name, commands):
	"""Starts HLBRK.EXE with a log of its own; returns (process, log path)."""
	log = os.path.join(folder, name + ".log")
	proc = wine.run(os.path.join(folder, "HLBRK.EXE"), [winpath(log)] + commands)
	wine.pids[name] = proc.pid
	return proc, log


def finish(proc, log, seconds=60):
	try:
		proc.wait(seconds)
	except subprocess.TimeoutExpired:
		proc.kill()
		proc.wait()
	try:
		with open(log, encoding="utf-8", errors="replace") as handle:
			return handle.read().splitlines()
	except OSError:
		return []


def is_hello(message):
	return message.channel == "ctl" and message.op == "hello"


def scenario_loads_and_routes(wine, evidence):
	"""HLTEST.DLL beside the helper: its channel and file in `hello`, the page's `sys get` answered, a broker subscriber, tools sending."""
	folder = wine.folder("loads", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLTEST.DLL": "test/HLTESTC.DLL", "HLBRK.EXE": "test/HLBRK.EXE"})
	helper = Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		ok = hello is not None
		record("hello arrives", ok)
		if not ok:
			return
		caps, mods = hello.get("caps"), hello.get("mods")
		evidence.append("helper hello: caps=%s mods=%s window=%s max=%s app=%s" % (caps, mods, hello.get("window"), hello.get("max"), hello.get("app")))
		record("hello lists the module's channel and feature", caps == "clip,sys,sys-cpu", "caps=%s" % caps)
		record("hello names the module and its version", mods == "HLTEST/0.1.0", "mods=%s" % mods)

		# A subscriber that is there before the page.
		watcher, watcher_log = brk(wine, folder, "watcher", ["sub=sys,ctl", "wait=9000"])
		time.sleep(4.0)
		helper.hello("clip,file,time,display,sys,sys-cpu,log")
		hello_again = helper.wait(is_hello)
		record("the helper answers the page's hello", hello_again is not None)
		helper.send("sys", "get")
		info = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		fixed = {"os": "HLTEST", "app": "HLTEST/0.1.0", "memtotal": "65536", "memfree": "32768", "clock": "2026-11-28T00:00:00", "bias": "0"}
		record("the module answers `sys get` with its fixed info", info is not None and all(info.get(k) == v for k, v in fixed.items()), repr(info))
		if info is not None:
			evidence.append("sys info: " + " ".join("%s=%s" % kv for kv in info.fields[1:]))
		# Window messages and ticks reach the module.
		poster, poster_log = brk(wine, folder, "poster", ["post=8001", "post=8001", "post=8001", "post=8002", "wait=300"])
		finish(poster, poster_log)
		time.sleep(2.5)
		helper.send("sys", "get")
		info = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		# The module heard the page's hello, with the caps the page wrote.
		record("the module heard the page's hello with its caps (link up)", info is not None and info.get("link") == "up" and info.get("linkcaps") == "clip,file,time,display,sys,sys-cpu,log" and info.get("links") == "1", "links=%s link=%s caps=%s" % (info and info.get("links"), info and info.get("link"), info and info.get("linkcaps")))
		record("the module counted three window messages", info is not None and info.get("idle") == "3", "idle=%s" % (info.get("idle") if info else None))
		record("the module has had ticks", info is not None and info.get("uptime") not in (None, "0"), "uptime=%s" % (info.get("uptime") if info else None))
		# An op the module does not know: the page hears `unknown`.
		helper.send("sys", "wat")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("an op the module does not know is answered unknown", error is not None and error.get("code") == "unknown", repr(error))
		# A channel nobody serves.
		helper.send("audio", "set", [("master", "10")])
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("a channel no module serves is answered unknown", error is not None and error.get("code") == "unknown", repr(error))
		# The page does not list `power`... and a module channel the page turned off is refused.
		helper.hello("clip,file,time,display")
		helper.wait(is_hello)
		helper.send("sys", "get")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("a channel the page turned off is refused", error is not None and error.get("code") == "refused", repr(error))
		helper.hello("clip,file,time,display,sys,sys-cpu,log")
		helper.wait(is_hello)
		# The module heard both of those hellos, the channel off and on again, with the caps as they were each time.
		helper.send("sys", "get")
		info = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		record("the module heard the channel turned off and on again (three hellos, the last one's caps)", info is not None and info.get("links") == "3" and info.get("link") == "up" and info.get("linkcaps") == "clip,file,time,display,sys,sys-cpu,log", "links=%s caps=%s" % (info and info.get("links"), info and info.get("linkcaps")))
		# A tool's message for the page.
		sender, sender_log = brk(wine, folder, "sender", ["sub=sys", "send=sys:op=get&from=tool", "send=clip:op=get", "send=audio:op=get", "wait=500"])
		tool_get = helper.wait(lambda m: m.channel == "sys" and m.op == "get", 15)
		sender_lines = finish(sender, sender_log)
		record("a tool's `send` reaches the page", tool_get is not None and tool_get.get("from") == "tool", repr(tool_get))
		refusals = [line for line in sender_lines if line.startswith("rx op=error")]
		record("a tool's send on clip, and on a channel it did not subscribe to, is refused", len(refusals) == 2 and all("code=refused" in line for line in refusals), repr(refusals))
		helper.send("ctl", "bye")
		time.sleep(1.0)
		lines = finish(watcher, watcher_log)
		evidence.append("watcher log:\n  " + "\n  ".join(lines))
		ups = [line for line in lines if line.startswith("rx op=link|state=up")]
		record("a subscriber is told `op=link state=up` with the page's caps", any("caps=clip,file,time,display,sys,sys-cpu,log" in line for line in ups), repr(ups[:2]))
		record("a subscriber is told `op=link state=down` when the page says bye", any(line.startswith("rx op=link|state=down") for line in lines))
		copies_in = [line for line in lines if line.startswith("rx op=msg|channel=sys|dir=in")]
		copies_out = [line for line in lines if line.startswith("rx op=msg|channel=sys|dir=out")]
		record("a subscriber gets the page's `sys` messages as copies (dir=in)", len(copies_in) >= 3, "%d copies" % len(copies_in))
		record("a subscriber gets the module's replies as copies (dir=out)", len(copies_out) >= 2, "%d copies" % len(copies_out))
		record("a subscriber gets ctl copies", any(line.startswith("rx op=msg|channel=ctl|dir=in") for line in lines))
	finally:
		helper.stop()


def scenario_subscribers(wine, evidence):
	"""A subscriber whose window dies, and the four-subscriber limit."""
	folder = wine.folder("subscribers", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLTEST.DLL": "test/HLTESTC.DLL", "HLBRK.EXE": "test/HLBRK.EXE"})
	helper = Helper(wine, folder)
	try:
		if helper.wait(is_hello) is None:
			record("subscribers: hello arrives", False)
			return
		helper.hello("clip,sys,log")
		helper.wait(is_hello)
		dying, dying_log = brk(wine, folder, "dying", ["sub=sys", "die"])
		finish(dying, dying_log)
		after, after_log = brk(wine, folder, "after", ["sub=sys", "wait=600"])
		lines = finish(after, after_log)
		evidence.append("after a dead subscriber:\n  " + "\n  ".join(lines))
		subscribed = [line for line in lines if line.startswith("rx op=subscribed")]
		record("a subscriber whose window died is dropped (n=1 for the next)", subscribed and "n=1" in subscribed[0], repr(subscribed))
		# Four stay, a fifth is told full.
		holders = [brk(wine, folder, "hold%d" % n, ["sub=sys", "wait=25000"]) for n in range(4)]
		time.sleep(10.0)
		fifth, fifth_log = brk(wine, folder, "fifth", ["sub=sys", "wait=500"])
		fifth_lines = finish(fifth, fifth_log)
		evidence.append("the fifth subscriber:\n  " + "\n  ".join(fifth_lines))
		record("a fifth subscriber is refused with code=full", any("rx op=error|code=full" in line for line in fifth_lines), repr(fifth_lines))
		counts = []
		for proc, log in holders:
			lines = finish(proc, log, 60)
			counts.append(next((line for line in lines if line.startswith("rx op=subscribed")), ""))
		record("four subscribers were taken (n=1 to 4 between them)", all(any(("n=%d" % n) in c for c in counts) for n in range(1, 5)), repr(counts))
	finally:
		helper.stop()


def scenario_refusals(wine, evidence):
	"""A missing module, one from another build, one that is not an image, another interface major and a second for one channel: each
	refused, freed, logged to a page that lists `log`, and no system box."""
	text = b"MZ this is not a module\n"
	folder = wine.folder(
		"refused",
		{
			"HOSTLINK.EXE": "test/HOSTLINKW.EXE",
			"HLBRK.EXE": "test/HLBRK.EXE",
			# HLAUDIO.DLL is missing; HLSYS.DLL is another build; HLTEST.DLL is not an image.
			"HLSYS.DLL": "test/HLTESTB.DLL",
			"HLTEST.DLL": text,
			"HLWRONG.DLL": "test/HLTESTM.DLL",
		},
	)
	helper = Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		if hello is None:
			record("refusals: hello arrives", False)
			return
		evidence.append("helper hello with every module refused: caps=%s mods=%s" % (hello.get("caps"), hello.get("mods")))
		record("a refused module's channel is not listed and `mods` is absent", hello.get("caps") == "clip" and hello.get("mods") is None, "caps=%s mods=%s" % (hello.get("caps"), hello.get("mods")))
		helper.hello("clip,log")
		helper.wait(is_hello)
		lines = []
		while True:
			line = helper.wait(lambda m: m.channel == "log" and m.op == "line", 3.0)
			if line is None:
				break
			lines.append(line.data.decode("utf-8", "replace"))
		evidence.append("the helper's log:\n  " + "\n  ".join(lines))
		want = ("HLAUDIO.DLL: MISSING", "HLSYS.DLL: VERSION", "HLTEST.DLL: VERSION")
		record("each refusal is logged to the page", all(any(line == w or line.startswith(w + " ") for line in lines) for w in want), repr(lines))
		# The same files by HLBRK's own loader: the status of each, and no system box after any.
		checks, checks_log = brk(wine, folder, "loads", ["load=HLAUDIO.DLL", "load=HLSYS.DLL", "load=HLTEST.DLL", "load=HLWRONG.DLL", "load=NOSUCH.DLL"])
		out = finish(checks, checks_log)
		evidence.append("loader results:\n  " + "\n  ".join(out))
		record("missing, another build and not-an-image are each refused", "load HLAUDIO.DLL MISSING" in out and "load HLSYS.DLL VERSION" in out and "load HLTEST.DLL VERSION" in out, repr(out))
		record("another interface major is refused", "load HLWRONG.DLL VERSION" in out, repr(out))
		record("no system box appeared", out.count("box none") == 5 and "box found" not in out, repr(out))
	finally:
		helper.stop()
	# A second module for one channel: the first is kept, the second refused.
	folder = wine.folder("duplicate", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLSYS.DLL": "test/HLTESTC.DLL", "HLTEST.DLL": "test/HLTESTC.DLL"})
	helper = Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		record("a second module for one channel is refused", hello is not None and hello.get("caps") == "clip,sys,sys-cpu" and hello.get("mods") == "HLSYS/0.1.0", "caps=%s mods=%s" % (hello and hello.get("caps"), hello and hello.get("mods")))
	finally:
		helper.stop()


def scenario_audio(wine, evidence):
	"""HLAUDIO.DLL beside the helper under Wine, which has no sound hardware of its own: the module loads, lists `audio` with its two features,
	says what the guest has (devices and mixer) once a page lists `audio`, answers `play` with `played`, answers `set` with a mixer or a refusal
	(by whether the guest has a mixer), and is quiet to a page that did not list `audio`."""
	folder = wine.folder("audio", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLAUDIO.DLL": "test/HLAUDIOC.DLL"})
	helper = Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		if hello is None:
			record("audio: hello arrives", False)
			return
		caps, mods = hello.get("caps"), hello.get("mods")
		evidence.append("audio helper hello: caps=%s mods=%s" % (caps, mods))
		record("hello lists audio with audio-set and audio-play", caps == "clip,audio,audio-set,audio-play", "caps=%s" % caps)
		record("hello names HLAUDIO/0.1.0", mods == "HLAUDIO/0.1.0", "mods=%s" % mods)
		# A page that did not list `audio` hears nothing of it, and its requests are refused.
		helper.hello("clip,file,time,display")
		helper.wait(is_hello)
		quiet = helper.wait(lambda m: m.channel == "audio", 3.0)
		record("a page that did not list audio is sent nothing on it", quiet is None, repr(quiet))
		helper.send("audio", "play", [("sound", "test")])
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("a request on audio from a page that did not list it is refused", error is not None and error.get("code") == "refused", repr(error))
		# A page that lists it: the module's facts arrive within a tick or two.
		helper.hello("clip,audio")
		helper.wait(is_hello)
		devices = helper.wait(lambda m: m.channel == "audio" and m.op == "devices", 10.0)
		mixer = helper.wait(lambda m: m.channel == "audio" and m.op == "mixer", 10.0)
		record("audio devices arrive with the three counts", devices is not None and all((devices.get(k) or "").isdigit() for k in ("out", "in", "mixers")), repr(devices))
		record("audio mixer arrives with lines and source=user", mixer is not None and (mixer.get("lines") or "").isdigit() and mixer.get("source") == "user", repr(mixer))
		evidence.append("audio devices: %s\naudio mixer: %s" % (devices and " ".join("%s=%s" % kv for kv in devices.fields[1:]), mixer and " ".join("%s=%s" % kv for kv in mixer.fields[1:])))
		lines = int(mixer.get("lines")) if mixer is not None and (mixer.get("lines") or "").isdigit() else 0
		# `play`: Wine's winmm may or may not take it; either way the page hears `played`.
		for sound in ("test", "asterisk"):
			helper.send("audio", "play", [("sound", sound)])
			played = helper.wait(lambda m: m.channel == "audio" and m.op == "played")
			record("audio play sound=%s is answered with played ok=0 or 1" % sound, played is not None and played.get("sound") == sound and played.get("ok") in ("0", "1"), repr(played))
			if played is not None:
				evidence.append("played %s ok=%s" % (sound, played.get("ok")))
		helper.send("audio", "play", [("sound", "bogus")])
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("audio play of a sound that is not on the list is malformed", error is not None and error.get("code") == "malformed", repr(error))
		# `set`: a mixer at the guest says so with `source=self`; none, a graceful refusal.
		helper.send("audio", "set", [("master", "50")])
		if lines > 0:
			self_mixer = helper.wait(lambda m: m.channel == "audio" and m.op == "mixer")
			record("audio set answers with mixer source=self", self_mixer is not None and self_mixer.get("source") == "self", repr(self_mixer))
		else:
			error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
			record("audio set with no mixer is refused, not ignored and not a crash", error is not None and error.get("code") == "refused", repr(error))
		helper.send("audio", "set", [("master", "x")])
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("audio set with nothing it can read is malformed", error is not None and error.get("code") == "malformed", repr(error))
		helper.send("audio", "host", [("output", "on"), ("mic", "unavailable"), ("volume", "70")])
		stray = helper.wait(lambda m: m.channel == "ctl" and m.op == "error", 2.0)
		record("audio host is taken without an error", stray is None, repr(stray))
		helper.send("audio", "wat")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("an audio op the module does not know is answered unknown", error is not None and error.get("code") == "unknown", repr(error))
		# Audio switched off and on again: the module hears each hello and says the devices and the mixer once more, as `self`.
		helper.hello("clip")
		helper.wait(is_hello)
		quiet = helper.wait(lambda m: m.channel == "audio", 2.5)
		record("with audio switched off the module says nothing to the page", quiet is None, repr(quiet))
		helper.hello("clip,audio")
		helper.wait(is_hello)
		again_devices = helper.wait(lambda m: m.channel == "audio" and m.op == "devices", 5.0)
		again_mixer = helper.wait(lambda m: m.channel == "audio" and m.op == "mixer", 5.0)
		record("audio switched on again re-sends the devices", again_devices is not None and again_devices.fields[1:] == devices.fields[1:], repr(again_devices))
		record("audio switched on again re-sends the mixer as source=self", again_mixer is not None and again_mixer.get("source") == "self" and again_mixer.get("lines") == mixer.get("lines"), repr(again_mixer))
		# A hello that keeps audio on says them again too (a reloaded page has not heard them), and a bye then a hello likewise.
		helper.send("ctl", "bye")
		time.sleep(0.5)
		helper.hello("clip,audio")
		helper.wait(is_hello)
		reloaded = helper.wait(lambda m: m.channel == "audio" and m.op == "devices", 5.0)
		record("a page that says hello again after a bye is told the devices", reloaded is not None, repr(reloaded))
		# The helper is still answering: a new hello, and a fresh mixer after nothing at all.
		helper.hello("clip,audio")
		record("the helper still answers after all of it", helper.wait(is_hello) is not None)
	finally:
		helper.stop()


def scenario_old_table(wine, evidence):
	"""A module built before `link` existed (its table is declared 24 bytes) loads, serves its channel and is never called on `link`."""
	folder = wine.folder("oldtable", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLTEST.DLL": "test/HLTESTO.DLL"})
	helper = Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		record("a module with a table from before `link` still loads", hello is not None and hello.get("caps") == "clip,sys,sys-cpu", "caps=%s" % (hello and hello.get("caps")))
		helper.hello("clip,sys")
		helper.wait(is_hello)
		helper.hello("clip")
		helper.wait(is_hello)
		helper.hello("clip,sys")
		helper.wait(is_hello)
		helper.send("sys", "get")
		info = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		record("the helper never calls the `link` past that table's size", info is not None and info.get("links") == "0", "links=%s" % (info and info.get("links")))
		record("and the module still answers", info is not None and info.get("os") == "HLTEST", repr(info))
	finally:
		helper.stop()


def scenario_patience(wine, evidence):
	"""A subscriber that does not take two notices in a row stays; one that misses three in a row is let go."""
	folder = wine.folder("patience", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLTEST.DLL": "test/HLTESTC.DLL", "HLBRK.EXE": "test/HLBRK.EXE"})
	helper = Helper(wine, folder)
	try:
		if helper.wait(is_hello) is None:
			record("patience: hello arrives", False)
			return
		helper.hello("clip,sys")
		helper.wait(is_hello)
		# Two misses (the page's message and the module's answer), then the window wakes: it is kept and hears the next.
		slow, slow_log = brk(wine, folder, "slow", ["sub=sys", "wait=300", "stall=1400", "wait=4000"])
		time.sleep(0.6)
		helper.send("sys", "get", [("tag", "early")])
		helper.wait(lambda m: m.channel == "sys" and m.op == "info", 10.0)
		time.sleep(1.6)
		helper.send("sys", "get", [("tag", "late")])
		helper.wait(lambda m: m.channel == "sys" and m.op == "info", 10.0)
		lines = finish(slow, slow_log)
		evidence.append("a subscriber that missed two notices:\n  " + "\n  ".join(lines))
		record("a subscriber that missed two notices in a row is kept and hears the next", any("tag=late" in line and "dir=in" in line for line in lines), repr(lines[-4:]))
		# Three misses: the page sends two messages while the window sleeps (four notices); the third miss ends the subscription.
		gone, gone_log = brk(wine, folder, "gone", ["sub=sys", "wait=300", "stall=3400", "wait=3000"])
		time.sleep(0.6)
		helper.send("sys", "get", [("tag", "a")])
		helper.send("sys", "get", [("tag", "b")])
		for _ in range(2):
			helper.wait(lambda m: m.channel == "sys" and m.op == "info", 10.0)
		time.sleep(3.0)
		helper.send("sys", "get", [("tag", "after")])
		helper.wait(lambda m: m.channel == "sys" and m.op == "info", 10.0)
		fresh, fresh_log = brk(wine, folder, "fresh", ["sub=sys", "wait=300"])
		fresh_lines = finish(fresh, fresh_log)
		lines = finish(gone, gone_log, 30)
		evidence.append("a subscriber that missed three notices:\n  " + "\n  ".join(lines) + "\nthe next subscriber:\n  " + "\n  ".join(fresh_lines))
		record("a subscriber that missed three notices in a row is let go (it never hears what comes after)", not any("tag=after" in line for line in lines), repr(lines[-4:]))
		record("and the broker counts only the new subscriber", any("rx op=subscribed|n=1" in line for line in fresh_lines), repr(fresh_lines))
	finally:
		helper.stop()


def scenario_cycles(wine, evidence):
	folder = wine.folder("cycles", {"HLBRK.EXE": "test/HLBRK.EXE", "HLTEST.DLL": "test/HLTESTC.DLL", "HLTESTR.DLL": "test/HLTESTR.DLL"})
	proc, log = brk(wine, folder, "cycles", ["cycles=200:HLTEST.DLL", "cycles=200:HLTESTR.DLL"])
	out = finish(proc, log, 300)
	evidence.append("cycles:\n  " + "\n  ".join(out))
	record("200 load, start, stop and free cycles", "cycles HLTEST.DLL ok" in out, repr(out))
	record("200 cycles of the copy linked at the program's own base (relocated)", "cycles HLTESTR.DLL ok" in out, repr(out))


def main():
	parser = argparse.ArgumentParser()
	parser.add_argument("--dist", required=True)
	parser.add_argument("--display", default=":170")
	parser.add_argument("--prefix", default="~/.cache/v86-host-link-wine")
	parser.add_argument("--log")
	parser.add_argument("--work", required=True)
	parser.add_argument("--only")
	args = parser.parse_args()
	wine = Wine(os.path.abspath(args.dist), args.display, args.prefix, os.path.abspath(args.work))
	evidence = []
	print("wine: %s, display %s, prefix %s" % (subprocess.run(["wine", "--version"], capture_output=True, text=True, env=wine.env).stdout.strip(), args.display, wine.prefix))
	wine.up()
	try:
		for name, scenario in (
			("cycles", scenario_cycles),
			("refusals", scenario_refusals),
			("loads", scenario_loads_and_routes),
			("audio", scenario_audio),
			("oldtable", scenario_old_table),
			("subscribers", scenario_subscribers),
			("patience", scenario_patience),
		):
			if args.only and args.only != name:
				continue
			try:
				scenario(wine, evidence)
			except Exception as error:  # a scenario that breaks is one failure, and the run goes on
				record("scenario %s ran" % name, False, "%s: %s" % (type(error).__name__, error))
	finally:
		wine.down()
	failed = [r for r in RESULTS if not r[1]]
	print("\n%d passed, %d failed" % (len(RESULTS) - len(failed), len(failed)))
	print("PIDs started (all stopped): " + ", ".join("%s %d" % kv for kv in wine.pids.items()))
	if args.log:
		with open(args.log, "w", encoding="utf-8") as handle:
			for name, ok, detail in RESULTS:
				handle.write("%s %s %s\n" % ("PASS" if ok else "FAIL", name, detail))
			handle.write("\n" + "\n".join(evidence) + "\n")
	return 1 if failed else 0


if __name__ == "__main__":
	sys.exit(main())
