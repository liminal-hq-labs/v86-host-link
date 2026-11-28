#!/usr/bin/env bash
# Runs the kit's system, power and log modules (HLSYS.DLL, HLPOWER.DLL, HLLOG.DLL) under Wine, with the helper that Wine can read COM1 for.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: helpers/win32/tools/wine-hostlink-sys.sh [--log FILE]      (build first with helpers/win32/build.sh)
#
# Checks each image first (check-dll.sh, check-imports.sh against its own list, scan-pentium.sh), then runs `wine_hostlink_sys.py`: the page's
# end is played over a pty linked as COM1, `sys get` is read, `log level` is set, `WM_QUERYENDSESSION` is posted to the helper's window, and
# `power shutdown` is sent last to see what Wine does with ExitWindowsEx. Needs wine and Xvfb; exits 0 with a note when they are missing. Its own
# display (HOSTLINK_SYS_DISPLAY, default :186) and the prefix WINEPREFIX (default ~/.cache/v86-host-link-wine). Local only.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
LOG=""
while [ "$#" -gt 0 ]; do
	case "$1" in
	--log)
		LOG="$(mkdir -p "$(dirname "$2")" && cd "$(dirname "$2")" && pwd)/$(basename "$2")"
		shift 2
		;;
	*)
		echo "wine-hostlink-sys: unknown argument $1" >&2
		exit 2
		;;
	esac
done
for t in wine Xvfb; do
	command -v "$t" > /dev/null || { echo "wine-hostlink-sys: $t not found; skipping"; exit 0; }
done
fail() { echo "wine-hostlink-sys: FAIL: $*" >&2; exit 1; }
[ -f "$HERE/dist/test/HLSYSC.DLL" ] || fail "build helpers/win32/dist/test first (helpers/win32/build.sh)"
(
	cd "$HERE"
	for pair in HLSYS:0x62100000:sys HLPOWER:0x62200000:power HLLOG:0x62300000:log; do
		name="${pair%%:*}"
		rest="${pair#*:}"
		bash tools/check-dll.sh "dist/test/${name}C.DLL" "${rest%%:*}"
		bash tools/check-imports.sh "dist/test/${name}C.DLL" "mods/hlsys/${rest#*:}.allow"
		bash tools/scan-pentium.sh "dist/test/${name}C.DLL"
	done
)

WORK="$(mktemp -d "${TMPDIR:-/tmp}/hostlink-sys.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
export WINEPREFIX="${WINEPREFIX:-${XDG_CACHE_HOME:-$HOME/.cache}/v86-host-link-wine}"
unset WAYLAND_DISPLAY WINEARCH
args=(--dist "$HERE/dist" --display "${HOSTLINK_SYS_DISPLAY:-:186}" --prefix "$WINEPREFIX" --work "$WORK")
[ -z "$LOG" ] || args+=(--log "$LOG")
python3 -I "$HERE/tools/wine_hostlink_sys.py" "${args[@]}"
