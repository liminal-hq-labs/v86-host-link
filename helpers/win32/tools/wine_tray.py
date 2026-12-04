# Drives HLTRAY.EXE under Wine: alone (it waits for the helper), against a fake broker (HLTRAYT.EXE) that plays the helper's window and its notices,
# and against the real helper (HOSTLINKW.EXE) with this script playing the page. The tray's texts are read back by HLTRAYT.EXE.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Run by `wine-tray.sh`, which has checked the images first. Needs Wine, Xvfb, ImageMagick's `import` and `helpers/win32/build.sh`'s `dist/`.

A scenario copies the files it wants into a folder of its own, starts the tray (and the broker or the helper) under Wine on a private display,
and reads logs. Every process this starts is stopped by its own PID; the one `wineserver -k` is aimed at this run's WINEPREFIX.
"""

import argparse
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import wine_hostlink_modules as base  # noqa: E402  (Wine, Helper and the helpers around them)

record = base.record
winpath = base.winpath


def read(path):
	try:
		with open(path, encoding="utf-8", errors="replace") as handle:
			return handle.read().splitlines()
	except OSError:
		return []


def shot(wine, path):
	"""The private display as a PNG (the windows are the evidence)."""
	subprocess.run(["import", "-display", wine.display, "-window", "root", path], env=wine.env, timeout=60, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def tool(wine, folder, name, commands, seconds=60, shot_at=None):
	"""HLTRAYT.EXE with a log; runs it to its end and returns the log's lines. `shot_at` is (seconds after the start, PNG path)."""
	log = os.path.join(folder, name + ".log")
	proc = wine.run(os.path.join(folder, "HLTRAYT.EXE"), [winpath(log)] + commands)
	wine.pids[name] = proc.pid
	if shot_at:
		time.sleep(shot_at[0])
		shot(wine, shot_at[1])
	try:
		proc.wait(seconds)
	except subprocess.TimeoutExpired:
		proc.kill()
		proc.wait()
	return read(log)


def tray(wine, folder, name, args):
	proc = wine.run(os.path.join(folder, "HLTRAY.EXE"), args)
	wine.pids[name] = proc.pid
	return proc


def stop(proc):
	if proc.poll() is None:
		proc.terminate()
		try:
			proc.wait(10)
		except subprocess.TimeoutExpired:
			proc.kill()
			proc.wait()


def restart_wine(wine):
	subprocess.run(["wineserver", "-k"], env=wine.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
	# Wait for the server to be gone, or the next program meets one that is dying.
	subprocess.run(["wineserver", "-w"], env=wine.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
	time.sleep(1.0)


def scenario_alone(wine, evidence, shots):
	"""The tray with no helper: it stays up, says it is waiting, and opens the Sound card window with `/sound` anyway."""
	folder = wine.folder("alone", {"HLTRAY.EXE": "HLTRAY.EXE", "HLTRAYT.EXE": "test/HLTRAYT.EXE"})
	proc = tray(wine, folder, "tray-alone", ["/sound"])
	try:
		time.sleep(4.0)
		record("the tray stays up with no helper", proc.poll() is None)
		lines = tool(wine, folder, "alone", ["tip", "sound"])
		evidence.append("no helper:\n  " + "\n  ".join(lines))
		record("the tip says it is waiting for the helper", "tip Host link: waiting for the helper" in lines, repr(lines[:3]))
		record("/sound opens the status window on its Sound tab", "sound Host Link Status" in lines, repr(lines[:4]))
		rows = [line for line in lines if line.startswith("row ")]
		record("every row says the helper is not there (the card and the mixer come from the helper's audio module)", sum("Waiting for the helper" in row for row in rows) == 7, repr(rows))
		record("the window has the Play and Close buttons", any("&Play a test sound" in row for row in rows) and any("&Close" in row for row in rows), repr(rows[-3:]))
		if shots:
			shot(wine, os.path.join(shots, "wine-no-helper.png"))
		# A second copy hands over to the first and ends.
		second = tray(wine, folder, "tray-second", ["/sound"])
		try:
			second.wait(10)
		except subprocess.TimeoutExpired:
			pass
		record("a second copy ends, leaving the first", second.poll() is not None and proc.poll() is None)
	finally:
		stop(proc)
		restart_wine(wine)


def scenario_fake_broker(wine, evidence, shots):
	"""The tray started before the helper finds it, subscribes to `audio,ctl`, and follows a scripted link: its states, its tip, its rows."""
	folder = wine.folder("fake", {"HLTRAY.EXE": "HLTRAY.EXE", "HLTRAYT.EXE": "test/HLTRAYT.EXE"})
	proc = tray(wine, folder, "tray-fake", ["/sound"])
	try:
		time.sleep(3.0)
		commands = [
			"broker", "wait=3500",
			"tip", "link=up:clip,file,time,display,audio,audio.2,audio-set,audio-play,power,sys,log,future-thing", "wait=700", "tip",
			"msg=audio:out:op=devices&out=1&in=1&mixers=1&outname=TestCard&driver=5.1",
			"msg=audio:out:op=mixer&master=70&mastermute=0&wave=40&wavemute=1&lines=2&source=user",
			"msg=audio:in:op=host&output=on&mic=unavailable&volume=70",
			"msg=audio:in:op=stats&frames=1000&underruns=0&rate=22050", "wait=700", "sound",
			"msg=audio:in:op=stats&frames=23050&underruns=3&rate=22050", "wait=700", "sound",
			"wait=1800", "msg=audio:in:op=stats&frames=23050&underruns=3&rate=22050", "wait=300", "sound",
			"msg=audio:in:op=host&output=suspended&mic=on&volume=70", "wait=800", "tip",
			"msg=audio:in:op=host&output=muted&mic=off&volume=0", "wait=800", "tip",
			"msg=ctl:in:op=error&code=refused", "wait=800", "tip",
			"wait=700", "sound",
			"click=1", "wait=6000", "click=2", "wait=800", "sound", "link=down", "wait=800", "tip", "wait=300",
		]
		lines = tool(wine, folder, "fake", commands, 120, (13.5, os.path.join(shots, "wine-fake-broker.png")) if shots else None)
		evidence.append("fake broker:\n  " + "\n  ".join(lines))
		rx = [line for line in lines if line.startswith("rx ")]
		record("the tray subscribes to audio and ctl", any(line.startswith("rx op=subscribe|channels=audio,ctl|") for line in rx), repr(rx[:2]))
		tips = [line for line in lines if line.startswith("tip ")]
		record("before the link is up the tip says there is no page", bool(tips) and tips[0] == "tip Host link: no page connected", repr(tips[:1]))
		record("the tip names the page's channels", any(tip.startswith("tip Host link connected: clipboard, files, clock, screen, audio") for tip in tips), repr(tips[:3]))
		record("a tip never goes over 63 characters", all(len(tip) - 4 <= 63 for tip in tips), repr([len(t) - 4 for t in tips]))
		record("a microphone that is on is in the tip", any(tip.startswith("tip Host link connected, mic on: ") for tip in tips), repr(tips))
		record("a channel error from the page turns the tip amber", "tip Host link: channel error" in tips, repr(tips))
		record("the link going down says there is no page", tips[-1] == "tip Host link: no page connected", repr(tips[-1:]))
		first = [line for line in lines if line.startswith("row ")]
		text = "\n".join(first)
		record("the card row is the module's `audio devices` (name and driver)", "TestCard, driver 5.1" in text, "")
		record("the page's microphone is shown", "The page has no microphone" in text and "The page's microphone is" in text, "")
		record("the page's output is shown", "On" in text, "")
		record("frames and underruns are shown", "23050" in text and "Underruns:" in text and " 3" in text, "")
		record("playing, then quiet, and the rate", "Playing at 22050 Hz" in text and "Quiet at 22050 Hz" in text, "")
		record("the volume row is the module's `audio mixer` (master, wave and its mute)", "Master 70%, wave 40% (muted)" in text, "")
		opened = [line for line in rx if "op=watch" in line and "state=open" in line]
		record("the open window asks the page to watch (audio watch state=open)", len(opened) >= 2, "%d requests" % len(opened))
		record("the tray pings the page when the link comes up (audio watch)", any("op=watch" in line for line in rx), "")
		record("the test sound's button was pressed without a crash", "click ok" in lines and proc.poll() is None, "")
		closed = [line for line in rx if "op=watch" in line and "state=closed" in line]
		record("closing the window tells the page (audio watch state=closed)", len(closed) >= 1 and "sound none" in lines, "%d requests" % len(closed))
	finally:
		stop(proc)
		restart_wine(wine)


def scenario_real_helper(wine, evidence, shots):
	"""The real helper (HOSTLINKW.EXE and HLAUDIOC.DLL) with this script as the page: the tray subscribes to the real broker, the page is told the
	window is open (`audio watch`, the helper's `op=send`), and what the page says (`audio host`, `audio stats`) reaches the tray's tip and rows."""
	folder = wine.folder("real", {"HOSTLINK.EXE": "test/HOSTLINKW.EXE", "HLAUDIO.DLL": "test/HLAUDIOC.DLL", "HLTRAY.EXE": "HLTRAY.EXE", "HLTRAYT.EXE": "test/HLTRAYT.EXE"})
	helper = base.Helper(wine, folder)
	proc = None
	try:
		if helper.wait(base.is_hello, 60.0) is None:
			record("real helper: hello arrives", False)
			return
		helper.hello("clip,file,time,display,audio")
		helper.wait(base.is_hello)
		proc = tray(wine, folder, "tray-real", ["/sound"])
		opened = helper.wait(lambda m: m.channel == "audio" and m.op == "watch" and m.get("state") == "open", 25.0)
		record("the real helper sends the page `audio watch state=open` for the tray's window", opened is not None, repr(opened))
		helper.send("audio", "host", [("output", "on"), ("mic", "on"), ("volume", "70")])
		helper.send("audio", "stats", [("frames", "1234"), ("underruns", "2"), ("rate", "22050")])
		time.sleep(2.0)
		lines = tool(wine, folder, "real", ["tip", "sound"])
		evidence.append("real helper:\n  " + "\n  ".join(lines))
		tips = [line for line in lines if line.startswith("tip ")]
		record("the tip names the page's channels and the microphone", bool(tips) and tips[0].startswith("tip Host link connected, mic on: clipboard"), repr(tips))
		text = "\n".join(line for line in lines if line.startswith("row "))
		record("a tray that started after the helper is given the card and the mixer by the broker (no sound hardware under Wine: no card, no volume control)", "No sound card" in text and "No volume control" in text, text.replace("\n", " | "))
		record("the page's frames, underruns and rate reach the window", "1234" in text and " 2" in text and "22050 Hz" in text, text.replace("\n", " | "))
		record("the page's output and microphone reach the window", "The page's microphone is on" in text and "On" in text, "")
		# The page says `closed` back to nobody; the window closing tells the page.
		tool(wine, folder, "real-close", ["click=2"])
		closed = helper.wait(lambda m: m.channel == "audio" and m.op == "watch" and m.get("state") == "closed", 10.0)
		record("closing the window tells the page through the real helper", closed is not None, repr(closed))
		# A ctl error from the page turns the icon amber (the tip says so).
		helper.send("ctl", "error", [("code", "refused")])
		time.sleep(1.5)
		lines = tool(wine, folder, "real-error", ["tip"])
		record("a ctl error from the page is a channel error", "tip Host link: channel error" in lines, repr(lines))
		helper.send("ctl", "bye")
		time.sleep(1.5)
		lines = tool(wine, folder, "real-bye", ["tip"])
		record("the page's bye is no page connected", "tip Host link: no page connected" in lines, repr(lines))
	finally:
		if proc is not None:
			stop(proc)
		helper.stop()
		restart_wine(wine)


def main():
	parser = argparse.ArgumentParser()
	parser.add_argument("--dist", required=True)
	parser.add_argument("--display", default=":190")
	parser.add_argument("--prefix", default="~/.cache/v86-host-link-wine")
	parser.add_argument("--log")
	parser.add_argument("--work", required=True)
	parser.add_argument("--shots")
	parser.add_argument("--only")
	args = parser.parse_args()
	wine = base.Wine(os.path.abspath(args.dist), args.display, args.prefix, os.path.abspath(args.work))
	evidence = []
	if args.shots:
		os.makedirs(args.shots, exist_ok=True)
	print("wine: %s, display %s, prefix %s" % (subprocess.run(["wine", "--version"], capture_output=True, text=True, env=wine.env).stdout.strip(), args.display, wine.prefix))
	wine.up()
	try:
		for name, scenario in (("real", scenario_real_helper), ("alone", scenario_alone), ("fake", scenario_fake_broker)):
			if args.only and args.only != name:
				continue
			try:
				scenario(wine, evidence, args.shots)
			except Exception as error:
				record("scenario %s ran" % name, False, "%s: %s" % (type(error).__name__, error))
	finally:
		wine.down()
	failed = [r for r in base.RESULTS if not r[1]]
	print("\n%d passed, %d failed" % (len(base.RESULTS) - len(failed), len(failed)))
	print("PIDs started (all stopped): " + ", ".join("%s %d" % kv for kv in wine.pids.items()))
	if args.log:
		with open(args.log, "w", encoding="utf-8") as handle:
			for name, ok, detail in base.RESULTS:
				handle.write("%s %s %s\n" % ("PASS" if ok else "FAIL", name, detail))
			handle.write("\n" + "\n".join(evidence) + "\n")
	return 1 if failed else 0


if __name__ == "__main__":
	sys.exit(main())
