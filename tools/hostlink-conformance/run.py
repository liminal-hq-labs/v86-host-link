#!/usr/bin/env python3
# Replays the host link's conformance sessions against a helper and prints a pass, fail or skip for each.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Usage (from the repository root):

  python3 -I tools/hostlink-conformance/run.py --wine helpers/win32/dist/HOSTLINK.EXE
  python3 -I tools/hostlink-conformance/run.py --command target/debug/examples/hostlink-sim --copy-command '\\x1b!copy-rtf\\n'
  python3 -I tools/hostlink-conformance/run.py --socket 127.0.0.1:4000

Targets: `--wine EXE` runs HOSTLINK.EXE under Wine with COM1 mapped to a pty (WINEPREFIX `--prefix`, default ~/.cache/v86-host-link-wine,
on a private Xvfb display `--display`, default :197; HLCLIP.EXE beside the EXE is the guest's copy); `--command` runs any program that speaks
the link on its standard input and output, on a pty; `--socket` connects to a helper that listens. A session whose `requires` the helper's
`hello` does not cover is skipped, never failed. `--only NAME` runs the named sessions, `--slow` includes the sessions tagged slow,
`--report FILE` also writes the table there. The exit status is 1 when any session failed.
"""

import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import engine  # noqa: E402
import targets  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def main():
	parser = argparse.ArgumentParser(description="Replay the host link's conformance sessions against a helper.")
	parser.add_argument("--sessions", default=os.path.join(ROOT, "sessions", "data"))
	parser.add_argument("--wine", metavar="EXE")
	parser.add_argument("--clip-exe", metavar="EXE", help="the guest's copy tool (default: HLCLIP.EXE beside the helper)")
	parser.add_argument("--prefix", default="~/.cache/v86-host-link-wine")
	parser.add_argument("--display", default=":197")
	parser.add_argument("--command", metavar="PROGRAM")
	parser.add_argument("--arg", action="append", default=[], help="an argument for --command (repeat it)")
	parser.add_argument("--copy-command", metavar="ESCAPED", help="bytes (Python escapes) that make the helper's test mode copy to its clipboard, e.g. '\\x1b!copy-rtf\\n'")
	parser.add_argument("--socket", metavar="HOST:PORT")
	parser.add_argument("--only", action="append", default=[])
	parser.add_argument("--slow", action="store_true")
	parser.add_argument("--report", metavar="FILE")
	args = parser.parse_args()

	if args.wine:
		clip = args.clip_exe or os.path.join(os.path.dirname(args.wine), "HLCLIP.EXE")
		target = targets.WineTarget(args.wine, args.prefix, args.display, clip if os.path.exists(clip) else None)
	elif args.command:
		copy = args.copy_command.encode("latin-1").decode("unicode_escape").encode("latin-1") if args.copy_command else None
		target = targets.CommandTarget([args.command] + args.arg, copy)
	elif args.socket:
		host, _, port = args.socket.rpartition(":")
		target = targets.SocketTarget(host, int(port))
	else:
		parser.error("name a target: --wine, --command or --socket")

	sessions = engine.load_sessions(args.sessions)
	if args.only:
		sessions = [s for s in sessions if s["name"] in args.only]
	rows = []
	try:
		for session in sessions:
			if "slow" in session.get("tags", []) and not args.slow and not args.only:
				rows.append((session["name"], engine.SKIP, "slow: run with --slow", 0.0))
				continue
			status, detail, seconds = engine.run_session(target, session)
			rows.append((session["name"], status, detail, seconds))
			print("%-5s %-44s %5.1fs  %s" % (status, session["name"], seconds, detail), flush=True)
	finally:
		pids = getattr(target, "pids", {})
		target.close()
	counts = {key: sum(1 for r in rows if r[1] == key) for key in (engine.PASS, engine.FAIL, engine.SKIP)}
	lines = ["Target: " + target.describe(), "", "%-44s  %-5s  %6s  %s" % ("session", "result", "time", "why"), "-" * 100]
	for name, status, detail, seconds in rows:
		lines.append("%-44s  %-5s  %5.1fs  %s" % (name, status, seconds, detail))
	lines += ["-" * 100, "%d passed, %d failed, %d skipped of %d sessions" % (counts[engine.PASS], counts[engine.FAIL], counts[engine.SKIP], len(rows))]
	if pids:
		lines.append("PIDs started (all stopped): " + ", ".join("%s %d" % item for item in pids.items()))
	print("\n" + "\n".join(lines))
	if args.report:
		with open(args.report, "w", encoding="utf-8") as handle:
			handle.write("\n".join(lines) + "\n")
	return 1 if counts[engine.FAIL] else 0


if __name__ == "__main__":
	sys.exit(main())
