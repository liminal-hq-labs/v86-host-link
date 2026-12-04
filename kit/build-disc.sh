#!/usr/bin/env bash
# Builds the Host Link Kit disc: kit/dist/hostlink-kit.iso (ISO 9660 with Joliet) and kit/dist/hostlink-kit.img (a 1.44 MB floppy of the same files).
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash kit/build-disc.sh        (build the helpers first: `make kit` does)
# Needs the helpers in helpers/win32/dist, the pinned `liminst` and Win32 runtime (kit/tools/fetch-liminst.sh), rsvg-convert, python3, xorriso
# and mtools. Liminal Installer's media builder (`li-media`) cannot yet hold a second guest family's folder, so the disc is made here with
# `xorriso` (KIT-4's fallback); the Windows half comes from `liminst build -t windows-x86`.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/.." && pwd)"
dist="$here/dist"
project="$here/win32"
stage="$dist/stage"
helpers="$root/helpers/win32/dist"
limit=1474560

[ -f "$helpers/HOSTLINK.EXE" ] || { echo "build-disc: $helpers/HOSTLINK.EXE is missing; run helpers/win32/build.sh first" >&2; exit 1; }
liminst=""
runtime=""
eval "$(bash "$here/tools/fetch-liminst.sh" | sed -n 's/^liminst: *\([^ ]*\) .*/liminst=\1/p; s/^SETUP.EXE: *\([^ ]*\) .*/runtime=\1/p')"

rm -rf "$dist"
mkdir -p "$dist/art" "$stage/WIN32"

# The project's payload: every helper that exists. A component that is commented out in components.toml never reads its file.
payload="$project/installer/dist/windows-x86"
rm -rf "$payload"
mkdir -p "$payload"
for f in HOSTLINK.EXE HLAUDIO.DLL HLSYS.DLL HLPOWER.DLL HLLOG.DLL HLTIME.DLL HLTRAY.EXE; do
	[ -f "$helpers/$f" ] && cp "$helpers/$f" "$payload/$f"
done

# The wizard's side image: rendered from art/side.svg into the theme the setup project names (it is not kept in git).
bash "$here/art/render-side.sh" "$project/installer/themes/hostlink-classic/side.bmp" "$dist/art/side-preview.png"

if [ -z "$liminst" ] || [ -z "$runtime" ]; then
	echo "build-disc: fetch-liminst.sh named no liminst or SETUP.EXE" >&2
	exit 1
fi
"$liminst" check -C "$project"
"$liminst" build -C "$project" -t windows-x86 --win32-runtime "$runtime" -o "$dist/liminst"
cp "$dist/liminst/win32/SETUP.EXE" "$dist/liminst/win32/SETUP.LPK" "$stage/WIN32/"

bash "$here/art/render.sh" "$dist/art" >/dev/null
cp "$dist/art/HLKIT.ICO" "$stage/WIN32/HLKIT.ICO"

# Plain text for every Windows: CRLF, short lines.
crlf() { sed 's/$/\r/'; }
crlf >"$stage/AUTORUN.INF" <<'TXT'
[autorun]
open=WIN32\SETUP.EXE
icon=WIN32\HLKIT.ICO
label=Host Link Kit
TXT
crlf >"$stage/README.TXT" <<'TXT'
Host Link Kit
=============

Guest tools for a PC running in a web page. The Host Link connects this PC to the page that hosts it, so the two can share the clipboard.

To install on Windows 95 or later (or ReactOS): open this disc in My Computer and run WIN32\SETUP.EXE, then follow the pages. The kit
starts when you restart the PC, or run Host Link from the Start menu.

To remove it: Control Panel, Add/Remove Programs, Liminal Host Link Kit.

The kit is free software under the Apache License 2.0 or the MIT licence (LICENSE.TXT). Source: https://github.com/liminal-hq-labs/v86-host-link
TXT
crlf >"$stage/LICENSE.TXT" <<'TXT'
Host Link Kit
(c) Copyright 2026 Liminal HQ, Scott Morris

Licensed under either of the Apache License, Version 2.0 or the MIT licence, at your option.
SPDX-License-Identifier: Apache-2.0 OR MIT
The licence texts are LICENSE-APACHE and LICENSE-MIT in the source.

Source offer: the complete source of this kit is at https://github.com/liminal-hq-labs/v86-host-link, and a copy on request from Liminal HQ.
TXT

xorriso -as mkisofs -quiet -iso-level 1 -no-pad -J -V HOSTLINK_KIT -o "$dist/hostlink-kit.iso" "$stage"

total=0
while IFS= read -r f; do total=$((total + $(wc -c <"$f"))); done < <(find "$stage" -type f)
iso_bytes="$(wc -c <"$dist/hostlink-kit.iso")"
if [ "$total" -le "$limit" ]; then
	mformat -C -f 1440 -v HOSTLINK -i "$dist/hostlink-kit.img" ::
	mcopy -s -i "$dist/hostlink-kit.img" "$stage"/* ::
	floppy="$dist/hostlink-kit.img ($(wc -c <"$dist/hostlink-kit.img") bytes, files $total bytes)"
else
	floppy="not made: the files are $total bytes, over $limit"
fi

echo "build-disc: files on the disc"
(cd "$stage" && find . -type f -printf '%8s  %P\n' | sort -k2)
echo "build-disc: hostlink-kit.iso $iso_bytes bytes; floppy: $floppy"
[ "$iso_bytes" -lt "$limit" ] || { echo "build-disc: the ISO is $iso_bytes bytes, over the floppy's $limit" >&2; exit 1; }
