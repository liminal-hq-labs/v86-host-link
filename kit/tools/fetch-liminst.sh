#!/usr/bin/env bash
# Exports the pinned Liminal Installer (kit/win32/liminst.rev) and builds `liminst` and the Win32 runtime's SETUP.EXE from it.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: bash kit/tools/fetch-liminst.sh        (prints the two paths; nothing is built twice)
# LIMINST_REPO names the installer's checkout (default ~/source/liminal-hq-labs/liminal-installer); it is only read, through `git archive`.
# The export goes to ~/.cache/v86-host-link-liminst/<rev>/ and the build output to ~/.cache/v86-host-link-target/liminst-host and
# liminst-win32 (override with LIMINST_CACHE and LIMINST_TARGET_ROOT). The finished programs are copied to <export>/../bin-<rev>/.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rev="$(tr -d '[:space:]' <"$here/../win32/liminst.rev")"
repo="${LIMINST_REPO:-$HOME/source/liminal-hq-labs/liminal-installer}"
cache="${LIMINST_CACHE:-$HOME/.cache/v86-host-link-liminst}"
targets="${LIMINST_TARGET_ROOT:-$HOME/.cache/v86-host-link-target}"
src="$cache/${rev:0:7}"
bin="$cache/bin-${rev:0:7}"

if [ ! -f "$src/Cargo.toml" ]; then
	mkdir -p "$src"
	git -C "$repo" archive "$rev" | tar -x -C "$src"
fi
mkdir -p "$bin"

if [ ! -x "$bin/liminst" ]; then
	(cd "$src" && CARGO_TARGET_DIR="$targets/liminst-host" cargo build --release --locked -p li-cli)
	cp "$targets/liminst-host/release/liminst" "$bin/liminst"
fi
if [ ! -f "$bin/SETUP.EXE" ]; then
	(cd "$src" && CARGO_TARGET_DIR="$targets/liminst-win32" bash win32/build.sh)
	cp "$src/win32/dist/SETUP.EXE" "$bin/SETUP.EXE"
fi
echo "liminst:   $bin/liminst ($(wc -c <"$bin/liminst") bytes)"
echo "SETUP.EXE: $bin/SETUP.EXE ($(wc -c <"$bin/SETUP.EXE") bytes)"
