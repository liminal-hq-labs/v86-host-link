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
import re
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
		# One (seconds after the start, PNG path), or a list of them in time order.
		taken = 0.0
		for at, path in (shot_at if isinstance(shot_at, list) else [shot_at]):
			time.sleep(max(0.0, at - taken))
			taken = max(at, taken)
			shot(wine, path)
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
	"""The tray started before the helper finds it, subscribes to `audio,ctl,time`, and follows a scripted link: its states, its tip, its rows."""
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
			"msg=audio:in:op=stats&frames=1000&underruns=0&rate=22050", "wait=700", "sound", "size=1", "size=2",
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
		record("the tray subscribes to audio and ctl", any(line.startswith("rx op=subscribe|channels=audio,ctl,time|") for line in rx), repr(rx[:2]))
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
		sizes = [line for line in lines if line.startswith("size ")]
		play = re.match(r"size 1 (\d+)x23 at 8,(\d+)", sizes[0]) if sizes else None
		close = re.match(r"size 2 75x23 at (\d+),(\d+)", sizes[1]) if len(sizes) > 1 else None
		record("the Play button is the standard 23 pixels high and sized to its label (75 to 130 wide)", bool(play) and 75 <= int(play.group(1)) <= 130, repr(sizes)[:200])
		record("the Close button is 75 by 23 and level with the Play button, 8 pixels from the window's right edge", bool(play and close) and play.group(2) == close.group(2) and int(close.group(1)) + 75 == 440 - 8, repr(sizes)[:200])
		record("the test sound's button was pressed without a crash", "click ok" in lines and proc.poll() is None, "")
		closed = [line for line in rx if "op=watch" in line and "state=closed" in line]
		record("closing the window tells the page (audio watch state=closed)", len(closed) >= 1 and "sound none" in lines, "%d requests" % len(closed))
	finally:
		stop(proc)
		restart_wine(wine)


def scenario_clock(wine, evidence, shots):
	"""The Clock tab (`/time`) and the status window's buttons: the page's `time set` reaches the rows, the guest's own time and zone are read, and the
	buttons are the standard 75 by 23 pixels (the Play button grows to its label), 8 pixels from the window's edges."""
	folder = wine.folder("clock", {"HLTRAY.EXE": "HLTRAY.EXE", "HLTRAYT.EXE": "test/HLTRAYT.EXE"})
	proc = tray(wine, folder, "tray-clock", ["/time"])
	try:
		time.sleep(3.0)
		commands = [
			"broker", "wait=3500",
			"link=up:clip,file,time,display,audio",
			"wait=700", "sound", "size=1", "size=2",
			"msg=time:in:op=set&local=2026-12-04T12:14:00.000&utc=1796404440000&zone=America/Toronto", "wait=1500", "sound",
			"msg=time:in:op=set&local=2026-12-04T12:15:00.000&utc=1796404500000", "wait=1500", "sound",
			"link=down", "wait=800", "sound",
		]
		lines = tool(wine, folder, "clock", commands, 60, (9.0, os.path.join(shots, "wine-clock-tab.png")) if shots else None)
		evidence.append("clock tab:\n  " + "\n  ".join(lines))
		rx = [line for line in lines if line.startswith("rx ")]
		record("the tray subscribes to the time channel", any("channels=audio,ctl,time" in line for line in rx), repr(rx[:2])[:300])
		windows = []
		for index, line in enumerate(lines):
			if line.startswith("sound "):
				windows.append([row[len("row NN #N "):] for row in lines[index + 1 :] if row.startswith("row ")])
		record("the window has five tabs' rows, the Clock tab's among them", bool(windows) and "Last set:" in windows[0] and "Next repeat:" in windows[0] and "Log:" in windows[0], repr(windows[:1])[:300])
		record("before the page sends the time the Clock tab says so", bool(windows) and "Not set yet" in windows[0], repr(windows[:1])[:300])
		record("the guest's own time is shown as a date and a time", any(re.search(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$", row) for row in windows[0]) if windows else False, repr(windows[:1])[:300])
		record("the guest's zone is shown as an offset from UTC", any(re.match(r"^UTC[+-]\d\d:\d\d", row) for row in windows[0]) if windows else False, repr(windows[:1])[:300])
		record("the page's time, when it was set and its zone are shown", len(windows) > 1 and "2026-12-04 12:14:00" in windows[1] and any(row.startswith("Set from the page ") for row in windows[1]) and "America/Toronto" in windows[1], repr(windows[1:2])[:300])
		record("the next repeat is counted from the page's last time", len(windows) > 1 and "In about 15 min" in windows[1], repr(windows[1:2])[:300])
		record("a time sent with no zone says so", len(windows) > 2 and "2026-12-04 12:15:00" in windows[2] and "Not sent" in windows[2], repr(windows[2:3])[:300])
		record("a link that goes down keeps what the page last sent and waits for the page", len(windows) > 3 and "2026-12-04 12:15:00" in windows[3] and "Waiting for the page" in windows[3], repr(windows[3:4])[:300])
		sizes = [line for line in lines if line.startswith("size ")]
		record("the Play button starts at the standard 75 by 23 pixels", any(re.match(r"size 1 (\d+)x23 at 8,", line) and int(line.split()[2].split("x")[0]) >= 75 for line in sizes), repr(sizes)[:300])
		record("the Close button is 75 by 23 pixels, 8 pixels from the window's right edge", any(line.startswith("size 2 75x23 at 357,") for line in sizes), repr(sizes)[:300])
	finally:
		stop(proc)
		restart_wine(wine)


def scenario_ask(wine, evidence, shots):
	"""The Clock tab's *Set from the page now* button and the tray's own ask at start (`time ask`, WIN-42, WIN-43): the button is disabled with no page,
	the tray asks once when the link comes up without a `time set` seen, a click asks again and waits ("Asked the page..."), a `time set` answers it, a
	page that says nothing times out after five seconds, and a link that drops disables the button again. The fake broker plays helper and page."""
	folder = wine.folder("ask", {"HLTRAY.EXE": "HLTRAY.EXE", "HLTRAYT.EXE": "test/HLTRAYT.EXE"})
	proc = tray(wine, folder, "tray-ask", ["/time"])
	try:
		time.sleep(3.0)
		commands = [
			"broker", "wait=3500",
			"sound", "size=1", "click=1", "wait=300",
			"link=up:clip,file,time,display,audio",
			"wait=1500", "sound", "size=1",
			"click=1", "wait=1200", "sound",
			"msg=time:in:op=set&local=2026-12-04T12:14:00.000&utc=1796404440000&zone=America/Toronto", "wait=1200", "sound",
			"click=1", "wait=6500", "sound",
			"link=down", "wait=1200", "sound", "size=1",
		]
		lines = tool(wine, folder, "ask", commands, 90, [(4.4, os.path.join(shots, "wine-clock-ask-1-offline.png")), (8.0, os.path.join(shots, "wine-clock-ask-2-answered.png")), (13.0, os.path.join(shots, "wine-clock-ask-3-no-answer.png"))] if shots else None)
		evidence.append("time ask:\n  " + "\n  ".join(lines))
		windows = []
		for index, line in enumerate(lines):
			if line.startswith("sound "):
				windows.append([row[len("row NN #N "):] for row in lines[index + 1 :] if row.startswith("row ")])
		asks = [line for line in lines if line.startswith("rx op=send|channel=time|") and line.endswith("op=ask||")]
		sizes = [line for line in lines if line.startswith("size ")]
		record("with no page the button is disabled and the status line says so", len(sizes) > 0 and sizes[0].endswith(" disabled") and len(windows) > 0 and "The page is not connected" in windows[0], repr((sizes[:1], windows[:1]))[:300])
		order = ["click" if line == "click ok" else "ask" for line in lines if line == "click ok" or line in asks]
		record("a click on the disabled button asks nothing; the tray asks once as the link comes up, and each later click asks once", order == ["click", "ask", "ask", "click", "ask", "click"], repr(order))
		record("the button is 'Set from the page now', at least the standard 75 by 23 pixels and sized to its label", any("Set from the &page now" in row for row in windows[1]) if len(windows) > 1 else False, repr(windows[1:2])[:300])
		record("a link that comes up with no time seen makes the tray ask by itself, once", len(asks) >= 1 and "Not set yet" in "|".join(windows[1]) if len(windows) > 1 else False, repr((asks, windows[1:2]))[:400])
		record("then the button is enabled", len(sizes) > 1 and sizes[1].endswith(" enabled") and re.match(r"size 1 (\d+)x23 at 8,", sizes[1]) is not None and int(sizes[1].split()[2].split("x")[0]) > 75, repr(sizes)[:300])
		record("a click sends `time ask` and the row says the page was asked", len(asks) >= 2 and len(windows) > 2 and "Asked the page." in windows[2], repr((asks, windows[2:3]))[:400])
		record("the page's `time set` answers it and the Clock rows fill in", len(windows) > 3 and "The page answered" in windows[3] and "2026-12-04 12:14:00" in windows[3] and any(row.startswith("Set from the page ") for row in windows[3]), repr(windows[3:4])[:400])
		record("a page that says nothing is given up on after five seconds", len(asks) >= 3 and len(windows) > 4 and "The page did not answer" in windows[4], repr((asks, windows[4:5]))[:400])
		record("a link that goes down disables the button and says the page is not connected", len(sizes) > 2 and sizes[-1].endswith(" disabled") and len(windows) > 5 and "The page is not connected" in windows[5], repr((sizes[-1:], windows[5:6]))[:300])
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
		for name, scenario in (("real", scenario_real_helper), ("alone", scenario_alone), ("fake", scenario_fake_broker), ("clock", scenario_clock), ("ask", scenario_ask)):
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
