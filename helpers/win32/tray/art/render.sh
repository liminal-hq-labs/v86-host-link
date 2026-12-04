#!/usr/bin/env bash
# Renders helpers/win32/tray/art/hltray.svg's four states to 16 by 16 PNGs and packs them as 16-colour icons in helpers/win32/tray/icons/ (the
# files HLTRAY.EXE embeds), and packs the Host Link Kit's 16 and 32 pixel frames (kit/art/hlkit-16.svg, hlkit-32.svg) as icons/app.ico, the
# status window's icon for its title bar, taskbar button and Alt+Tab. `--check` renders into a temporary folder and fails when the committed icons differ. Needs rsvg-convert and python3.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash helpers/win32/tray/art/render.sh [--check] [--sheet SHEET.png]      (SHEET.png: the four states enlarged 12 times on three grounds, for review)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
icons="$here/../icons"
check=""
sheet=""
while [ "$#" -gt 0 ]; do
	case "$1" in
	--check) check=1 ;;
	--sheet) sheet="$2"; shift ;;
	*) echo "render: unknown argument $1" >&2; exit 2 ;;
	esac
	shift
done
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
pairs=()
pngs=()
# The whole strip is rendered once (an element alone would be cropped to its glyph), then each 16 px cell is its own icon.
rsvg-convert "$here/hltray.svg" -o "$work/strip.png"
n=0
for name in connected waiting mic error; do
	pairs+=("$name=$work/strip.png#$n")
	n=$((n + 1))
done
pngs=("$work/strip.png")
# The application icon: the kit's two hand-tuned frames as 32-bit images (what kit/art/ico.py writes), so the window and the kit share one look.
kit="$here/../../../../kit/art"
for size in 16 32; do
	rsvg-convert -w "$size" -h "$size" "$kit/hlkit-$size.svg" -o "$work/app-$size.png"
done
python3 -I "$kit/ico.py" "$work/app.ico" "$work/app-16.png" "$work/app-32.png"
if [ -n "$check" ]; then
	python3 -I "$here/pack.py" "$work" "${pairs[@]}"
	cmp "$work/app.ico" "$icons/app.ico" || { echo "render: icons/app.ico is out of date; run helpers/win32/tray/art/render.sh" >&2; exit 1; }
	for name in connected waiting mic error; do
		cmp "$work/$name.ico" "$icons/$name.ico" || { echo "render: icons/$name.ico is out of date; run helpers/win32/tray/art/render.sh" >&2; exit 1; }
	done
	echo "render: icons are up to date"
else
	mkdir -p "$icons"
	python3 -I "$here/pack.py" "$icons" "${pairs[@]}"
	cp "$work/app.ico" "$icons/app.ico"
	ls -l "$icons"
fi
[ -z "$sheet" ] || python3 -I "$here/pack.py" --sheet "$sheet" 12 "${pngs[@]}"
