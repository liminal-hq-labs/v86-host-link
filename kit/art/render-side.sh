#!/usr/bin/env bash
# Renders kit/art/side.svg to the 164 by 328 8-bit bitmap the setup draws beside its pages (and a PNG of the same pixels, for review).
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash kit/art/render-side.sh OUT.bmp [OUT.png]        (needs rsvg-convert, python3 and the DejaVu Sans font; the committed theme names kit/win32/installer/themes/hostlink-classic/side.bmp)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="${1:?usage: render-side.sh OUT.bmp [OUT.png]}"
tmp="$(mktemp -d)"
trap 'rm -r "$tmp"' EXIT
[ -n "$(fc-list 'DejaVu Sans:bold')" ] || { echo "render-side: DejaVu Sans Bold is not installed; the wordmark would be set in another face" >&2; exit 1; }
mkdir -p "$(dirname "$out")"
rsvg-convert -w 164 -h 328 "$here/side.svg" -o "$tmp/side.png"
python3 -I "$here/render-side.py" "$tmp/side.png" "$out"
if [ -n "${2:-}" ]; then
	python3 -I - "$out" "$2" <<'PY'
# Reads the finished bitmap back (palette and indices) and writes it as an RGB PNG, so what is reviewed is what SETUP.EXE draws.
import struct, sys, zlib
data = open(sys.argv[1], "rb").read()
offset = struct.unpack_from("<I", data, 10)[0]
width, height, _, depth, _, _, _, _, used, _ = struct.unpack_from("<iiHHIIiiII", data, 18)
palette = [data[54 + 4 * i : 57 + 4 * i][::-1] for i in range(used)]
stride = (width + 3) // 4 * 4
rows = [b"\0" + b"".join(palette[data[offset + y * stride + x]] for x in range(width)) for y in range(height - 1, -1, -1)]
def chunk(kind, body):
	return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[2], "wb").write(png)
PY
fi
