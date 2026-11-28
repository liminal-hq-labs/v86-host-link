#!/usr/bin/env bash
# Proves this repository's HOSTLINK.EXE sources are Quill's: builds them inside a throwaway Quill checkout and compares normalised digests.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: scripts/prove-quill-digest.sh QUILL_WORKTREE
#   QUILL_WORKTREE is a clean, detached Quill worktree at f2441e1 (`git -C <quill> worktree add --detach <path> f2441e1`). The script builds
#   Quill's HOSTLINK.EXE there, copies this repository's helper and crate sources over Quill's (the crate names are the ones Quill uses, so
#   it only works before the rename), builds again, restores the checkout and requires the two digests to match.
#
# Why not compare this repository's own build with Quill's: Cargo hashes the absolute path of a path dependency outside the workspace into
# each crate's symbol hashes, so the same source built in two folders lays its functions out in a different order and the digest differs.
# Building in Quill's own folder removes that variable. Set CARGO_TARGET_DIR to keep the build output outside the tree.
set -euo pipefail
quill="${1:?usage: prove-quill-digest.sh QUILL_WORKTREE}"
root="$(cd "$(dirname "$0")/.." && pwd)"
quill="$(cd "$quill" && pwd)"
[ "$(git -C "$quill" rev-parse HEAD)" = "f2441e1df928775b256031fd8f87753c531efdc7" ] || { echo "prove: $quill is not at f2441e1" >&2; exit 1; }
[ -z "$(git -C "$quill" status --porcelain)" ] || { echo "prove: $quill is not clean" >&2; exit 1; }
export RUSTC_BOOTSTRAP=1
flags=(-C link-arg=/NODEFAULTLIB -C link-arg=/ENTRY:start -C link-arg=/SUBSYSTEM:WINDOWS,4.0 -C link-arg=/FIXED -C link-arg=/DYNAMICBASE:NO -C llvm-args=-min-jump-table-entries=1000)
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; echo "${flags[*]}")
export CARGO_ENCODED_RUSTFLAGS
target="${CARGO_TARGET_DIR:-$quill/target}"
digest() {
	(cd "$quill/win9x" && cargo build --release --locked -p quill-hostlink-exe 2>/dev/null)
	python3 -I "$root/helpers/win32/tools/pe-digest.py" "$target/win9x/release/hostlink.exe" | cut -d' ' -f1,2
}
theirs="$(digest)"
cp -r "$root/crates/host-link-wire/src/." "$quill/crates/quill-hostlink/src/"
cp -r "$root/crates/host-link-guest/src/." "$quill/crates/quill-hostlink-guest/src/"
cp -r "$root/helpers/win32/hostlink/src/." "$quill/win9x/hostlink/src/"
ours="$(digest)"
git -C "$quill" checkout -- crates/quill-hostlink crates/quill-hostlink-guest win9x/hostlink
echo "quill digest and size: $theirs"
echo "ours  digest and size: $ours"
[ "$theirs" = "$ours" ] || { echo "prove: the digests differ" >&2; exit 1; }
echo "prove: same bytes"
