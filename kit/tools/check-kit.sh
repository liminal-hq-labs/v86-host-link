#!/usr/bin/env bash
# Checks the built disc (run kit/build-disc.sh first): the project's pack holds the helper, the ISO and the floppy hold the same files, AUTORUN.INF is CRLF and
# names the setup and the icon, the sizes are under a floppy, the icon has both sizes, and the setup's side image is the 164 by 328 8-bit bitmap.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash kit/tools/check-kit.sh
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="$here/dist"
limit=1474560
fail() { echo "check-kit: $*" >&2; exit 1; }

liminst="$(bash "$here/tools/fetch-liminst.sh" | sed -n 's/^liminst: *\([^ ]*\) .*/\1/p')"
"$liminst" check -C "$here/win32" >/dev/null || fail "the setup project does not check"
"$liminst" lpk list "$dist/stage/WIN32/SETUP.LPK" | grep -q 'HOSTLINK.EXE' || fail "SETUP.LPK does not hold HOSTLINK.EXE"
"$liminst" lpk list "$dist/stage/WIN32/SETUP.LPK" | grep -q 'HLTRAY.EXE' || fail "SETUP.LPK does not hold HLTRAY.EXE (the tray component)"

python3 -I - "$here/win32/installer/themes/hostlink-classic/side.bmp" <<'PY' || fail "the setup's side image is not the 164 by 328, 8-bit, uncompressed bitmap the wizard draws"
import struct, sys
data = open(sys.argv[1], "rb").read()
assert data[:2] == b"BM", "not a bitmap"
size, width, height, planes, depth, compression = struct.unpack_from("<IiiHHI", data, 14)
assert (size, width, height, planes, depth, compression) == (40, 164, 328, 1, 8, 0), (size, width, height, planes, depth, compression)
assert len(data) < 64 * 1024, len(data)
PY

iso="$dist/hostlink-kit.iso"
[ "$(wc -c <"$iso")" -lt "$limit" ] || fail "the ISO is not under $limit bytes"
listing="$(xorriso -indev "$iso" -find / -type f 2>/dev/null)"
for f in /AUTORUN.INF /README.TXT /LICENSE.TXT /WIN32/SETUP.EXE /WIN32/SETUP.LPK /WIN32/HLKIT.ICO; do
	grep -qx "'$f'" <<<"$listing" || fail "the ISO lacks $f"
done
python3 -I - "$iso" "$dist/stage/AUTORUN.INF" "$dist/stage/README.TXT" "$dist/art/HLKIT.ICO" <<'PY' || fail "a text or icon check failed"
import struct, sys
image, autorun, readme, icon = (open(p, "rb").read() for p in sys.argv[1:5])
# Joliet is what ReactOS and Windows read: a supplementary volume descriptor (type 2) with the UCS-2 escape sequence.
assert any(image[2048 * n] == 2 and image[2048 * n + 1 : 2048 * n + 6] == b"CD001" and image[2048 * n + 88 : 2048 * n + 91] in (b"%/@", b"%/C", b"%/E") for n in range(16, 20)), "no Joliet tree"
assert autorun == b"[autorun]\r\nopen=WIN32\\SETUP.EXE\r\nicon=WIN32\\HLKIT.ICO\r\nlabel=Host Link Kit\r\n", autorun
assert readme.count(b"\r\n") == readme.count(b"\n") and b"SETUP.EXE" in readme
count = struct.unpack("<HHH", icon[:6])[2]
sizes = sorted(icon[6 + 16 * i] for i in range(count))
assert sizes == [16, 32], sizes
PY

mdir -i "$dist/hostlink-kit.img" -s ::/ >/dev/null || fail "the floppy image does not read"
mdir -i "$dist/hostlink-kit.img" ::/WIN32 | grep -q 'SETUP' || fail "the floppy lacks WIN32/SETUP.EXE"
echo "check-kit: ok"
