# Drives HOSTLINKW.EXE with the kit's system, power and log modules under Wine and checks what the page sees.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Run by `wine-hostlink-sys.sh`, which has checked the images first. Reuses the Wine, Helper and HLBRK plumbing of `wine_hostlink_modules.py`.

The helper is the clean-id build (HOSTLINKW.EXE) with HLSYSC.DLL, HLPOWERC.DLL and HLLOGC.DLL under their product names, and HLTEST.DLL beside
them to show that the test module loses the `sys` channel to HLSYS. Every process is stopped by its own PID; the one `wineserver -k` is aimed
at this run's WINEPREFIX.
"""

import argparse
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import wine_hostlink_modules as base  # noqa: E402

record = base.record
is_hello = base.is_hello
FILES = {
	"HOSTLINK.EXE": "test/HOSTLINKW.EXE",
	"HLSYS.DLL": "test/HLSYSC.DLL",
	"HLPOWER.DLL": "test/HLPOWERC.DLL",
	"HLLOG.DLL": "test/HLLOGC.DLL",
	"HLTEST.DLL": "test/HLTESTC.DLL",
	"HLBRK.EXE": "test/HLBRK.EXE",
}
ALL = "clip,file,time,display,sys,sys-cpu,power,power-shutdown,log"


def wait_log(helper, test, seconds=5.0):
	line = helper.wait(lambda m: m.channel == "log" and m.op == "line" and test(m.data.decode("utf-8", "replace")), seconds)
	return None if line is None else line.data.decode("utf-8", "replace")


def scenario_sys_and_log(wine, evidence):
	folder = wine.folder("sys", FILES)
	helper = base.Helper(wine, folder)
	try:
		hello = helper.wait(is_hello)
		record("hello arrives", hello is not None)
		if hello is None:
			return
		caps, mods = hello.get("caps"), hello.get("mods")
		evidence.append("helper hello: caps=%s mods=%s" % (caps, mods))
		# Wine has GetSystemTimes, so the module lists `sys-cpu`; the test module's `sys` loses to HLSYS.DLL, which comes first on the list.
		record("hello lists sys, sys-cpu, power, power-shutdown and log", caps == "clip,sys,sys-cpu,power,power-shutdown,log", "caps=%s" % caps)
		record("hello names the three modules, not the test one", mods == "HLSYS/0.1.0,HLPOWER/0.1.0,HLLOG/0.1.0", "mods=%s" % mods)

		helper.hello(ALL)
		helper.wait(is_hello)
		# The helper's own log: the test module was refused because HLSYS serves `sys`.
		refused = wait_log(helper, lambda text: text == "channel already served", 5)
		record("the test module is refused: the channel is already served by HLSYS", refused is not None)
		greeting = wait_log(helper, lambda text: text.startswith("HLLOG:"), 5)
		record("HLLOG says its first line to a page that lists log", greeting == "HLLOG: the guest's log is on", repr(greeting))

		helper.send("sys", "get")
		first = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		fields = dict(first.fields[1:]) if first else {}
		evidence.append("first sys info: " + " ".join("%s=%s" % kv for kv in fields.items()))
		record("sys info has os, app, uptime, memory, clock and bias", first is not None and all(key in fields for key in ("os", "app", "uptime", "memtotal", "memfree", "clock", "bias")), repr(fields))
		record("os names a Windows version", re.match(r"^Windows \d+\.\d+\.\d+", fields.get("os", "")) is not None, fields.get("os"))
		record("app is the helper's", fields.get("app") == "HOSTLINK/0.1.0", fields.get("app"))
		record("memory is plausible: total above free above zero", 0 < int(fields.get("memfree", 0)) <= int(fields.get("memtotal", 0)), "total=%s free=%s KiB" % (fields.get("memtotal"), fields.get("memfree")))
		record("clock reads as a local time", re.match(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$", fields.get("clock", "")) is not None, fields.get("clock"))
		record("bias is a signed whole number", re.match(r"^-?\d+$", fields.get("bias", "")) is not None, fields.get("bias"))
		record("the first request has no idle (one sample is not an interval)", "idle" not in fields, repr(fields.get("idle")))
		time.sleep(1.2)
		helper.send("sys", "get")
		second = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		fields2 = dict(second.fields[1:]) if second else {}
		evidence.append("second sys info: " + " ".join("%s=%s" % kv for kv in fields2.items()))
		record("the second request has idle, 0 to 100", "idle" in fields2 and 0 <= int(fields2["idle"]) <= 100, "idle=%s" % fields2.get("idle"))
		record("uptime does not go back", int(fields2.get("uptime", 0)) >= int(fields.get("uptime", 0)))
		helper.send("sys", "wat")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("an op the module does not know is answered unknown", error is not None and error.get("code") == "unknown", repr(error))

		# The log level.
		helper.send("log", "level", [("level", "warn")])
		ack = wait_log(helper, lambda text: text.startswith("HLLOG:"), 5)
		record("log level warn is acknowledged with a warn line", ack == "HLLOG: lines of level warn and worse", repr(ack))
		helper.send("log", "level", [("level", "loud")])
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("log level with a level it does not know is malformed", error is not None and error.get("code") == "malformed", repr(error))
		helper.send("log", "level", [("level", "info")])
		ack = wait_log(helper, lambda text: text.startswith("HLLOG:"), 5)
		record("log level info is acknowledged", ack == "HLLOG: lines of level info and worse", repr(ack))

		# Switches: a channel the page turned off is refused (neither `sys` nor `power` is listed here, so no shutdown can reach the system).
		helper.hello("clip,file,time,display,log")
		helper.wait(is_hello)
		helper.send("sys", "get")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("sys turned off by the page is refused", error is not None and error.get("code") == "refused", repr(error))
		helper.send("power", "shutdown")
		error = helper.wait(lambda m: m.channel == "ctl" and m.op == "error")
		record("power turned off by the page is refused (and no shutdown reaches the system)", error is not None and error.get("code") == "refused", repr(error))
		helper.hello(ALL)
		helper.wait(is_hello)
		helper.send("sys", "get")
		again = helper.wait(lambda m: m.channel == "sys" and m.op == "info")
		record("sys turned back on answers", again is not None)

		# `power ending` from the system's own message: WM_QUERYENDSESSION posted to the helper's window, twice in a row.
		poster, poster_log = base.brk(wine, folder, "poster", ["post=11", "post=11", "post=16", "wait=300"])
		base.finish(poster, poster_log)
		ending = helper.wait(lambda m: m.channel == "power" and m.op == "ending", 10)
		record("WM_QUERYENDSESSION becomes power ending kind=shutdown", ending is not None and ending.get("kind") == "shutdown", repr(ending and ending.fields))
		second_ending = helper.wait(lambda m: m.channel == "power" and m.op == "ending", 2)
		record("a second notice within ten seconds is not sent", second_ending is None, repr(second_ending and second_ending.fields))
		lines = []
		while True:
			line = wait_log(helper, lambda text: True, 1.0)
			if line is None:
				break
			lines.append(line)
		evidence.append("the helper's log lines at the end:\n  " + "\n  ".join(lines))
		record("the helper's window procedure still works after the module sat in front of it", helper.proc.poll() is None)
	finally:
		helper.stop()


def scenario_shutdown(wine, evidence):
	"""`power shutdown` to see what Wine does with ExitWindowsEx. Only this run's private prefix and display can be touched."""
	folder = wine.folder("shutdown", FILES)
	helper = base.Helper(wine, folder)
	try:
		if helper.wait(is_hello) is None:
			record("shutdown: hello arrives", False)
			return
		helper.hello(ALL)
		helper.wait(is_hello)
		started = time.monotonic()
		helper.send("power", "shutdown")
		answer = helper.wait(lambda m: (m.channel == "power" and m.op == "ending") or (m.channel == "ctl" and m.op == "error"), 15)
		took = time.monotonic() - started
		exited = None
		for _ in range(40):
			exited = helper.proc.poll()
			if exited is not None:
				break
			time.sleep(0.25)
		what = "no answer" if answer is None else ("%s %s %s" % (answer.channel, answer.op, dict(answer.fields[1:])))
		evidence.append("power shutdown under Wine: %s after %.2f s; helper process exit status %s" % (what, took, exited))
		line = wait_log(helper, lambda text: True, 1.0)
		evidence.append("the helper's log after power shutdown: %r" % line)
		record("power shutdown is answered ending or refused (Wine's ExitWindowsEx)", answer is not None, "%s; helper exited: %s" % (what, exited))
	finally:
		helper.stop()


def main():
	parser = argparse.ArgumentParser()
	parser.add_argument("--dist", required=True)
	parser.add_argument("--display", default=":186")
	parser.add_argument("--prefix", default="~/.cache/v86-host-link-wine")
	parser.add_argument("--log")
	parser.add_argument("--work", required=True)
	args = parser.parse_args()
	wine = base.Wine(os.path.abspath(args.dist), args.display, args.prefix, os.path.abspath(args.work))
	evidence = []
	print("wine: %s, display %s, prefix %s" % (subprocess.run(["wine", "--version"], capture_output=True, text=True, env=wine.env).stdout.strip(), args.display, wine.prefix))
	wine.up()
	try:
		for name, scenario in (("sys-and-log", scenario_sys_and_log), ("shutdown", scenario_shutdown)):
			try:
				scenario(wine, evidence)
			except Exception as error:  # a scenario that breaks is one failure, and the run goes on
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
