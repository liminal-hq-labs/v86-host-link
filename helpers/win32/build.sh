#!/usr/bin/env bash
# Builds HOSTLINK.EXE and HLCLIP.EXE into helpers/win32/dist/ with no C compiler and no C library: Rust, rust-lld's lld-link and a Pentium target.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: helpers/win32/build.sh       (set CARGO_TARGET_DIR to keep the build output outside the tree)
set -euo pipefail
cd "$(dirname "$0")"
# The target's `core` is built from source (.cargo/config.toml), which needs the nightly-only flag on a stable toolchain.
export RUSTC_BOOTSTRAP=1
cargo build --release --locked -p quill-hostlink-exe
target="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p dist
cp "$target/win9x/release/hostlink.exe" dist/HOSTLINK.EXE
# HLCLIP.EXE is the same package's test-only program (the end-to-end check's RTF copy); it is never put on a product disk.
cp "$target/win9x/release/hlclip.exe" dist/HLCLIP.EXE
# A budget guard keeps the helper tiny: 24 KiB.
size=$(wc -c < dist/HOSTLINK.EXE)
echo "build: dist/HOSTLINK.EXE ($size bytes)"
echo "build: dist/HLCLIP.EXE ($(wc -c < dist/HLCLIP.EXE) bytes)"
[ "$size" -le 24576 ] || { echo "build: HOSTLINK.EXE is over its 24 KiB budget" >&2; exit 1; }
