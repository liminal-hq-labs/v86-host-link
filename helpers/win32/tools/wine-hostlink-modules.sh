#!/usr/bin/env bash
# Runs the channel-module loader and the broker under Wine: 200 load-and-free cycles, refused modules, the helper's hello with its module,
# the page's messages routed to a module, a subscriber's notices, a window that dies and the limit of four.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: helpers/win32/tools/wine-hostlink-modules.sh [--log FILE] [--only cycles|refusals|loads|audio|oldtable|subscribers|patience]     (build first with helpers/win32/build.sh)
#
# First checks each test image (check-dll.sh, check-imports.sh against the file's own list, scan-pentium.sh), then runs
# `wine_hostlink_modules.py`, which plays the page over a pty linked as COM1 and starts `HLBRK.EXE` clients. The helper is the build with
# `wine-poll` (HOSTLINKW.EXE): the product reads COM1 overlapped, which Wine cannot do on a pty (CI-6). Needs wine and Xvfb; exits 0 with a
# note when they are missing. Uses its own display (HOSTLINK_MODULES_DISPLAY, default :170) and the prefix WINEPREFIX (default
# ~/.cache/v86-host-link-wine). Local only.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
LOG=""
ONLY=()
while [ "$#" -gt 0 ]; do
	case "$1" in
	--log)
		LOG="$(mkdir -p "$(dirname "$2")" && cd "$(dirname "$2")" && pwd)/$(basename "$2")"
		shift 2
		;;
	--only)
		ONLY=(--only "$2")
		shift 2
		;;
	*)
		echo "wine-hostlink-modules: unknown argument $1" >&2
		exit 2
		;;
	esac
done
for t in wine Xvfb; do
	command -v "$t" > /dev/null || { echo "wine-hostlink-modules: $t not found; skipping"; exit 0; }
done
fail() { echo "wine-hostlink-modules: FAIL: $*" >&2; exit 1; }
[ -f "$HERE/dist/test/HLBRK.EXE" ] || fail "build helpers/win32/dist/test first (helpers/win32/build.sh)"

# The images.
for name in HLTEST HLTESTC HLTESTB HLTESTM HLTESTO; do bash "$HERE/tools/check-dll.sh" "$HERE/dist/test/$name.DLL" 0x62F00000; done
bash "$HERE/tools/check-dll.sh" "$HERE/dist/test/HLTESTR.DLL" 0x00400000
bash "$HERE/tools/check-dll.sh" "$HERE/dist/test/HLAUDIOC.DLL" 0x62000000
(
	cd "$HERE"
	for name in HLTEST HLTESTC HLTESTR HLTESTB HLTESTM HLTESTO; do
		bash tools/check-imports.sh "dist/test/$name.DLL" mods/hltest/imports.allow
		bash tools/scan-pentium.sh "dist/test/$name.DLL"
	done
	bash tools/check-imports.sh dist/test/HLAUDIOC.DLL mods/hlaudio/imports.allow
	bash tools/scan-pentium.sh dist/test/HLAUDIOC.DLL
	bash tools/check-imports.sh dist/test/HLBRK.EXE mods/hlbrk/imports.allow
	bash tools/scan-pentium.sh dist/test/HLBRK.EXE
	bash tools/check-imports.sh dist/test/HOSTLINKW.EXE tools/hostlink-imports.allow
	bash tools/scan-pentium.sh dist/test/HOSTLINKW.EXE
)

WORK="$(mktemp -d "${TMPDIR:-/tmp}/hostlink-modules.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
export WINEPREFIX="${WINEPREFIX:-${XDG_CACHE_HOME:-$HOME/.cache}/v86-host-link-wine}"
unset WAYLAND_DISPLAY WINEARCH
args=(--dist "$HERE/dist" --display "${HOSTLINK_MODULES_DISPLAY:-:170}" --prefix "$WINEPREFIX" --work "$WORK")
[ -z "$LOG" ] || args+=(--log "$LOG")
python3 -I "$HERE/tools/wine_hostlink_modules.py" "${args[@]}" "${ONLY[@]}"
