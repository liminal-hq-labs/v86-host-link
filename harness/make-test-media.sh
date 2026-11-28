#!/usr/bin/env bash
# Builds the demo's test media from helpers/win32/dist into harness/media/: HOSTLINK.ISO (a Joliet CD) and HOSTLINK.IMG (a 1.44 MB FAT floppy).
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash harness/make-test-media.sh      (build the helpers first: `make win32`)
# Each holds HOSTLINK.EXE and HLCLIP.EXE, the way the kit's disc will carry the helper, and the test channel module HLTEST.DLL when
# `build.sh` made it (dist/test/): the helper loads it from its own folder and lists its channel, so the check can see a module work. They also
# hold HLAUDIO.DLL, the audio channel's module, and HLTRAY.EXE, the tray icon and Sound card window; HLAUDIO_DLL names another build to put there under that name (the probe build, dist/test/HLAUDIOP.DLL).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="$root/helpers/win32/dist"
out="$root/harness/media"
for f in HOSTLINK.EXE HLCLIP.EXE; do
	[ -f "$dist/$f" ] || { echo "make-test-media: $dist/$f is missing; run helpers/win32/build.sh first" >&2; exit 1; }
done
mkdir -p "$out"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp "$dist/HOSTLINK.EXE" "$dist/HLCLIP.EXE" "$stage/"
if [ -f "$dist/test/HLTEST.DLL" ]; then cp "$dist/test/HLTEST.DLL" "$stage/"; fi
audio="${HLAUDIO_DLL:-$dist/HLAUDIO.DLL}"
if [ -f "$audio" ]; then cp "$audio" "$stage/HLAUDIO.DLL"; fi
# HLTRAY.EXE, the tray icon and the Sound card window (WP-KIT-6).
if [ -f "$dist/HLTRAY.EXE" ]; then cp "$dist/HLTRAY.EXE" "$stage/"; fi

xorriso -as mkisofs -quiet -J -r -V HOSTLINK -o "$out/HOSTLINK.ISO" "$stage"
rm -f "$out/HOSTLINK.IMG"
mformat -C -f 1440 -v HOSTLINK -i "$out/HOSTLINK.IMG" ::
mcopy -i "$out/HOSTLINK.IMG" "$stage"/* ::
ls -l "$out"
