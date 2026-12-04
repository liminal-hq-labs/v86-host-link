#!/usr/bin/env bash
# Builds HOSTLINK.EXE, HLAUDIO.DLL, HLTRAY.EXE and HLCLIP.EXE into helpers/win32/dist/ with no C compiler and no C library: Rust, rust-lld's lld-link and a
# Pentium target. The test pieces (HLTEST.DLL and its variants, HLAUDIOC.DLL, the audio probe, HLBRK.EXE, a helper for Wine) go to dist/test/,
# which no disc ever takes.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT
#
# usage: helpers/win32/build.sh [--no-test]       (set CARGO_TARGET_DIR to keep the build output outside the tree)
#   --no-test  builds only dist/HOSTLINK.EXE, dist/HLAUDIO.DLL, dist/HLTRAY.EXE and dist/HLCLIP.EXE
#
# One build id (HOSTLINK_BUILD_ID: the first eight hex digits of HEAD, the top bit set when the tree has uncommitted changes) goes to the helper
# and every module, so they come from one build: a clean build takes only its own modules (the release policy), a dirty one takes another with
# a note (the development policy). The test variants are the same code linked or labelled differently, so a test can tell a refusal from an
# acceptance.
set -euo pipefail
cd "$(dirname "$0")"
# The target's `core` is built from source (.cargo/config.toml), which needs the nightly-only flag on a stable toolchain.
export RUSTC_BOOTSTRAP=1
commit="$(git rev-parse --short=8 HEAD)"
build=$((0x$commit & 0x7fffffff))
if [ -n "$(git status --porcelain)" ]; then build=$((build | 0x80000000)); fi
export HOSTLINK_BUILD_ID
HOSTLINK_BUILD_ID="$(printf '%08x' "$build")"
target="${CARGO_TARGET_DIR:-$PWD/target}"
# Link with the toolchain's own LLD (rust-lld, called as lld-link) so every machine links alike (CI-21): a distribution's lld-link can be too old
# for the `/export:NAME,EXPORTAS,NAME` form rustc writes for a DLL's exports (Ubuntu 24.04's is). HOSTLINK_LLD=system keeps the lld-link on PATH.
if [ "${HOSTLINK_LLD:-toolchain}" = toolchain ]; then
	lld_dir="$target/toolchain-lld"
	mkdir -p "$lld_dir"
	ln -sf "$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-lld" "$lld_dir/lld-link"
	export PATH="$lld_dir:$PATH"
fi

# The budgets, in bytes. HOSTLINK.EXE: see docs/decisions.md WIN-2.
BUDGET_HOSTLINK=37888
BUDGET_MODULE=8192
# HLAUDIO.DLL sits on the 8 KiB line, and the build id alone moved it a 512-byte step over; 9 KiB until it is trimmed (WIN-20).
BUDGET_HLAUDIO=9216
BUDGET_HLBRK=8192
# HLTRAY.EXE with its four icons (WIN-5): 16 KiB.
BUDGET_HLTRAY=32768

mkdir -p dist
over() { echo "build: $1 is $2 bytes, over its budget of $3" >&2; exit 1; }

cargo build --release --locked -p hostlink-exe
cp "$target/win9x/release/hostlink.exe" dist/HOSTLINK.EXE
# HLCLIP.EXE is the same package's test-only program (the end-to-end check's RTF copy); it is never put on a product disk.
cp "$target/win9x/release/hlclip.exe" dist/HLCLIP.EXE
size=$(wc -c < dist/HOSTLINK.EXE)
echo "build: dist/HOSTLINK.EXE ($size bytes, budget $BUDGET_HOSTLINK)"
echo "build: dist/HLCLIP.EXE ($(wc -c < dist/HLCLIP.EXE) bytes)"
[ "$size" -le "$BUDGET_HOSTLINK" ] || over HOSTLINK.EXE "$size" "$BUDGET_HOSTLINK"
# HLAUDIO.DLL, the audio channel's module (WP-KIT-4): the product's own build id, so a helper of any tree takes it from a disc.
cargo build --release --locked -p hostlink-mod-audio
cp "$target/win9x/release/hlaudio.dll" dist/HLAUDIO.DLL
size=$(wc -c < dist/HLAUDIO.DLL)
echo "build: dist/HLAUDIO.DLL ($size bytes, budget $BUDGET_HLAUDIO)"
[ "$size" -le "$BUDGET_HLAUDIO" ] || over HLAUDIO.DLL "$size" "$BUDGET_HLAUDIO"
# HLTRAY.EXE, the tray icon and the Sound card window (WP-KIT-6): a broker client, so it needs no build id.
cargo build --release --locked -p hostlink-tray
cp "$target/win9x/release/hltray.exe" dist/HLTRAY.EXE
size=$(wc -c < dist/HLTRAY.EXE)
echo "build: dist/HLTRAY.EXE ($size bytes, budget $BUDGET_HLTRAY)"
[ "$size" -le "$BUDGET_HLTRAY" ] || over HLTRAY.EXE "$size" "$BUDGET_HLTRAY"
# The system, power, log and time modules (WP-KIT-5), one DLL for each channel from one source: the product's own build id, so a helper of any tree takes
# them from a disc. A module serves one channel (GUEST-4), which is why there are four.
# sys: begin
hlsys() { # the feature, the product file's stem, then the variables to set (VAR=value ...) and the destination folder after `--`
	local feature="$1" name="$2" folder
	shift 2
	local vars=()
	while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
		vars+=("$1")
		shift
	done
	folder="${2:-dist}"
	env "${vars[@]}" cargo build --release --locked -p hostlink-mod-sys --no-default-features --features "$feature"
	cp "$target/win9x/release/hlsys.dll" "$folder/$name.DLL"
	local got
	got=$(wc -c < "$folder/$name.DLL")
	echo "build: $folder/$name.DLL ($got bytes, budget $BUDGET_MODULE)"
	[ "$got" -le "$BUDGET_MODULE" ] || over "$name.DLL" "$got" "$BUDGET_MODULE"
}
mkdir -p dist/test
hlsys sys HLSYS HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" --
hlsys power HLPOWER HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" --
hlsys log HLLOG HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" --
hlsys time HLTIME HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" --
# sys: end
[ "${1:-}" != "--no-test" ] || exit 0

# The test pieces. `clean` and `other` are the ids a release-policy helper accepts and refuses.
mkdir -p dist/test
clean="$(printf '%08x' $((build & 0x7fffffff)))"
other="$(printf '%08x' $(((build & 0x7fffffff) ^ 1)))"
hltest() { # the file's stem, then the variables to set (VAR=value ...) and cargo's own arguments after `--`
	local name="$1"
	shift
	local vars=() args=()
	while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
		vars+=("$1")
		shift
	done
	[ "${1:-}" != "--" ] || shift
	args=("$@")
	env "${vars[@]}" cargo build --release --locked -p hostlink-mod-test "${args[@]}"
	cp "$target/win9x/release/hltest.dll" "dist/test/$name.DLL"
	local got
	got=$(wc -c < "dist/test/$name.DLL")
	[ "$got" -le "$BUDGET_MODULE" ] || over "$name.DLL" "$got" "$BUDGET_MODULE"
}
# HLTEST.DLL carries the product's own id, so a dirty tree's HOSTLINK.EXE (development policy) and a clean one both take it from a disc; the others carry the
# clean id (or its neighbour) because the Wine helper is built clean.
hltest HLTEST HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" HLTEST_MAP=HLTEST.MAP --
hltest HLTESTC HOSTLINK_BUILD_ID="$clean" HLTEST_MAP=HLTESTC.MAP --
hltest HLTESTR HOSTLINK_BUILD_ID="$clean" HLTEST_BASE=0x00400000 HLTEST_MAP=HLTESTR.MAP --
hltest HLTESTB HOSTLINK_BUILD_ID="$other" HLTEST_MAP=HLTESTB.MAP --
hltest HLTESTM HOSTLINK_BUILD_ID="$clean" HLTEST_MAP=HLTESTM.MAP -- --features wrong-major
hltest HLTESTO HOSTLINK_BUILD_ID="$clean" HLTEST_MAP=HLTESTO.MAP -- --features old-table
# The audio module with the clean id, for the Wine helper's release policy, and the probe build (the same module with `audio probe`, which asks
# the guest's mixer and wave drivers what they say; docs/audio-probe.md). The probe has no budget: it never goes on a disc but the probe's own.
HOSTLINK_BUILD_ID="$clean" HLAUDIO_MAP=HLAUDIOC.MAP cargo build --release --locked -p hostlink-mod-audio
cp "$target/win9x/release/hlaudio.dll" dist/test/HLAUDIOC.DLL
HOSTLINK_BUILD_ID="$HOSTLINK_BUILD_ID" HLAUDIO_MAP=HLAUDIOP.MAP cargo build --release --locked -p hostlink-mod-audio --features probe
cp "$target/win9x/release/hlaudio.dll" dist/test/HLAUDIOP.DLL
# sys: begin
# The same four with the clean id, for the Wine helper's release policy (and a map of their own, so the product's survives).
for pair in sys:HLSYS power:HLPOWER log:HLLOG time:HLTIME; do
	hlsys "${pair%%:*}" "${pair##*:}C" HOSTLINK_BUILD_ID="$clean" HLSYS_MAP="${pair##*:}C.MAP" -- dist/test
done
# sys: end
# A test client and a helper that Wine can read COM1 for: both with the clean id, so the release policy applies.
HOSTLINK_BUILD_ID="$clean" cargo build --release --locked -p hostlink-brk
cp "$target/win9x/release/hlbrk.exe" dist/test/HLBRK.EXE
got=$(wc -c < dist/test/HLBRK.EXE)
[ "$got" -le "$BUDGET_HLBRK" ] || over HLBRK.EXE "$got" "$BUDGET_HLBRK"
# The tray's test tool: a fake broker and a reader of the tray's windows (Wine check, `tools/wine-tray.sh`).
cp "$target/win9x/release/hltrayt.exe" dist/test/HLTRAYT.EXE
# Wine's overlapped ReadFile on a pty-backed COM1 never completes (CI-6); this variant reads without OVERLAPPED. Test only.
HOSTLINK_BUILD_ID="$clean" cargo build --release --locked -p hostlink-exe --features wine-poll
cp "$target/win9x/release/hostlink.exe" dist/test/HOSTLINKW.EXE
# Leave the product's own build in the target folder last, so a later `cargo build` is not a surprise.
cargo build --release --locked -p hostlink-exe
echo "build: dist/test/ ($(find dist/test -maxdepth 1 -type f | wc -l) files; HLTEST.DLL $(wc -c < dist/test/HLTEST.DLL) bytes, HLBRK.EXE $(wc -c < dist/test/HLBRK.EXE) bytes)"
