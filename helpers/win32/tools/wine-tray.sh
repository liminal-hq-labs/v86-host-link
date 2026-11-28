#!/usr/bin/env bash
# Runs HLTRAY.EXE under Wine: alone, against a fake broker, and against the real helper with this script as the page; keeps screenshots of the windows.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: helpers/win32/tools/wine-tray.sh [--log FILE] [--shots DIR] [--only alone|fake|real]     (build first with helpers/win32/build.sh)
#
# First checks HLTRAY.EXE and its test tool as images (check-imports.sh against each one's own list, scan-pentium.sh), then runs `wine_tray.py`.
# Needs wine, Xvfb and ImageMagick's `import`; exits 0 with a note when they are missing. Uses its own display (HOSTLINK_TRAY_DISPLAY, default
# :190) and the prefix WINEPREFIX (default ~/.cache/v86-host-link-wine). Local only.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
LOG=""
SHOTS=""
ONLY=()
while [ "$#" -gt 0 ]; do
	case "$1" in
	--log)
		LOG="$(mkdir -p "$(dirname "$2")" && cd "$(dirname "$2")" && pwd)/$(basename "$2")"
		shift 2
		;;
	--shots)
		SHOTS="$(mkdir -p "$2" && cd "$2" && pwd)"
		shift 2
		;;
	--only)
		ONLY=(--only "$2")
		shift 2
		;;
	*)
		echo "wine-tray: unknown argument $1" >&2
		exit 2
		;;
	esac
done
for t in wine Xvfb import; do
	command -v "$t" > /dev/null || { echo "wine-tray: $t not found; skipping"; exit 0; }
done
fail() { echo "wine-tray: FAIL: $*" >&2; exit 1; }
if [ ! -f "$HERE/dist/HLTRAY.EXE" ] || [ ! -f "$HERE/dist/test/HLTRAYT.EXE" ]; then
	fail "build helpers/win32/dist first (helpers/win32/build.sh)"
fi
(
	cd "$HERE"
	bash tools/check-imports.sh dist/HLTRAY.EXE tray/imports.allow
	bash tools/scan-pentium.sh dist/HLTRAY.EXE
	bash tools/check-imports.sh dist/test/HLTRAYT.EXE tray/test-imports.allow
	bash tools/scan-pentium.sh dist/test/HLTRAYT.EXE
)
WORK="$(mktemp -d "${TMPDIR:-/tmp}/hostlink-tray.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
export WINEPREFIX="${WINEPREFIX:-${XDG_CACHE_HOME:-$HOME/.cache}/v86-host-link-wine}"
unset WAYLAND_DISPLAY WINEARCH
args=(--dist "$HERE/dist" --display "${HOSTLINK_TRAY_DISPLAY:-:190}" --prefix "$WINEPREFIX" --work "$WORK")
[ -z "$LOG" ] || args+=(--log "$LOG")
[ -z "$SHOTS" ] || args+=(--shots "$SHOTS")
python3 -I "$HERE/tools/wine_tray.py" "${args[@]}" "${ONLY[@]}"
