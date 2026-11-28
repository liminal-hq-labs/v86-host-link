#!/usr/bin/env bash
# Renders kit/art/hlkit-16.svg and hlkit-32.svg (the hand-tuned frames of hlkit.svg) to 16x16 and 32x32 bitmaps and packs them into HLKIT.ICO (and the two PNGs, for review).
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash kit/art/render.sh [OUT_DIR]        (default kit/dist/art; needs rsvg-convert and python3)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="${1:-$here/../dist/art}"
mkdir -p "$out"
# 16 and 32 px are the hand-tuned pixel frames (hlkit-16.svg, hlkit-32.svg); hlkit.svg is the master for 48 px and up.
for size in 16 32; do
	rsvg-convert -w "$size" -h "$size" "$here/hlkit-$size.svg" -o "$out/hlkit-$size.png"
done
python3 -I "$here/ico.py" "$out/HLKIT.ICO" "$out/hlkit-16.png" "$out/hlkit-32.png"
ls -l "$out"
