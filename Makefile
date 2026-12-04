# The single local gate: everything that runs without an emulator. `make lint-docker` adds the checks that run in Docker.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

.PHONY: validate fmt clippy test vectors sessions page kit-rules sys-rules win32 win32-images wine-modules wine-sys headers lint-docker markdown shell actionlint conformance conformance-core conformance-wine demo e2e e2e-audio e2e-sys e2e-tray wine-tray tray-icons kit kit-e2e

validate: fmt clippy test vectors sessions page kit-rules sys-rules win32 headers
	@echo "validate: ok"

# The Win32 helpers are their own workspace and build `core` from source, which needs RUSTC_BOOTSTRAP on a stable toolchain.
# WIN32_TARGET_DIR, when set, keeps their build output apart from the host workspace's CARGO_TARGET_DIR.
WIN32_ENV = $(if $(WIN32_TARGET_DIR),CARGO_TARGET_DIR=$(WIN32_TARGET_DIR))
WIN32 = cd helpers/win32 && RUSTC_BOOTSTRAP=1 $(WIN32_ENV)

fmt:
	cargo fmt --all -- --check
	$(WIN32) cargo fmt --all -- --check

# `manual_c_str_literals` is allowed in the Win32 helper: its nul-terminated strings are the bytes that were proved against Quill's.
clippy:
	cargo clippy --workspace --all-targets --locked -- -D warnings
	$(WIN32) cargo clippy --release --locked --workspace -- -D warnings -A clippy::manual_c_str_literals

test:
	cargo nextest run --workspace --locked

vectors:
	python3 -I vectors/gen_vectors.py --check

sessions:
	python3 -I sessions/gen_sessions.py --check

page:
	cd page && bun install --frozen-lockfile
	cd page && bun test
	cd page && bun run typecheck
	cd page && bun run check:built

# The demo's audio rules (taper, echo rules of Keep in step, the badge) and the 1,000 seeded sequences: pure functions, no browser.
kit-rules:
	cd harness && bun test rules.test.ts

# The demo's system glue (the switches' tokens, the poller's timers, the log buffer, the System row's words): pure functions, no browser.
sys-rules:
	cd harness && bun install --frozen-lockfile
	cd harness && bun test --preload ./sys-preload.ts sys.test.ts

# Builds HOSTLINK.EXE, HLAUDIO.DLL, HLSYS.DLL, HLPOWER.DLL, HLLOG.DLL, HLTIME.DLL and HLCLIP.EXE (their budgets are in build.sh) and the test pieces in dist/test/ (HLTEST.DLL and its variants, HLBRK.EXE,
# a helper Wine can read), then checks the imports, the instruction set and each module's image.
win32:
	$(WIN32_ENV) bash helpers/win32/build.sh
	bash helpers/win32/tools/check-imports.sh
	bash helpers/win32/tools/scan-pentium.sh
	python3 -I helpers/win32/tools/pe-digest.py helpers/win32/dist/HOSTLINK.EXE helpers/win32/dist/HLCLIP.EXE
	$(MAKE) win32-images

# One import list for each binary, one instruction scan for each, and `check-dll.sh` for each module (its base, its two exports, its entry stub).
win32-images:
	for pair in HLSYS:0x62100000:sys HLPOWER:0x62200000:power HLLOG:0x62300000:log HLTIME:0x62400000:time; do name=$${pair%%:*}; rest=$${pair#*:}; for file in dist/$$name.DLL dist/test/$${name}C.DLL; do bash helpers/win32/tools/check-dll.sh helpers/win32/$$file $${rest%%:*} && (cd helpers/win32 && bash tools/check-imports.sh $$file mods/hlsys/$${rest#*:}.allow && bash tools/scan-pentium.sh $$file) || exit 1; done; done
	for name in HLTEST HLTESTC HLTESTB HLTESTM HLTESTO; do bash helpers/win32/tools/check-dll.sh helpers/win32/dist/test/$$name.DLL 0x62F00000 || exit 1; done
	bash helpers/win32/tools/check-dll.sh helpers/win32/dist/test/HLTESTR.DLL 0x00400000
	for name in dist/HLAUDIO.DLL dist/test/HLAUDIOC.DLL dist/test/HLAUDIOP.DLL; do bash helpers/win32/tools/check-dll.sh helpers/win32/$$name 0x62000000 || exit 1; done
	cd helpers/win32 && for name in dist/HLAUDIO.DLL dist/test/HLAUDIOC.DLL; do bash tools/check-imports.sh $$name mods/hlaudio/imports.allow && bash tools/scan-pentium.sh $$name || exit 1; done
	cd helpers/win32 && bash tools/check-imports.sh dist/test/HLAUDIOP.DLL mods/hlaudio/probe-imports.allow && bash tools/scan-pentium.sh dist/test/HLAUDIOP.DLL
	cd helpers/win32 && for name in HLTEST HLTESTC HLTESTR HLTESTB HLTESTM HLTESTO; do bash tools/check-imports.sh dist/test/$$name.DLL mods/hltest/imports.allow && bash tools/scan-pentium.sh dist/test/$$name.DLL || exit 1; done
	cd helpers/win32 && bash tools/check-imports.sh dist/test/HLBRK.EXE mods/hlbrk/imports.allow && bash tools/scan-pentium.sh dist/test/HLBRK.EXE
	cd helpers/win32 && bash tools/check-imports.sh dist/HLTRAY.EXE tray/imports.allow && bash tools/scan-pentium.sh dist/HLTRAY.EXE
	cd helpers/win32 && bash tools/check-imports.sh dist/test/HLTRAYT.EXE tray/test-imports.allow && bash tools/scan-pentium.sh dist/test/HLTRAYT.EXE
	cd helpers/win32 && bash tools/check-imports.sh dist/test/HOSTLINKW.EXE && bash tools/scan-pentium.sh dist/test/HOSTLINKW.EXE

# The loader and the broker under Wine: 200 load-and-free cycles, refused modules, the module's hello and routing, HLAUDIO.DLL on a winmm with no
# hardware, subscribers. Not part of `validate` (needs Wine and Xvfb). HOSTLINK_MODULES_LOG names a file for the run's log.
wine-modules: win32
	DISPLAY= WAYLAND_DISPLAY= bash helpers/win32/tools/wine-hostlink-modules.sh $(if $(HOSTLINK_MODULES_LOG),--log "$(HOSTLINK_MODULES_LOG)")

# HLTRAY.EXE under Wine: alone, then against a fake broker with the Sound card window open (needs Wine, Xvfb and ImageMagick). TRAY_SHOTS names a folder for
# screenshots, TRAY_LOG a file for the run's log. Not part of `validate`.
wine-tray: win32
	DISPLAY= WAYLAND_DISPLAY= bash helpers/win32/tools/wine-tray.sh $(if $(TRAY_LOG),--log "$(TRAY_LOG)") $(if $(TRAY_SHOTS),--shots "$(TRAY_SHOTS)")

# The tray's four icons: the committed files in helpers/win32/tray/icons/ against what the SVG master renders to (needs rsvg-convert).
tray-icons:
	bash helpers/win32/tray/art/render.sh --check

# The system, power and log modules under Wine: HLSYS.DLL's answers, `log level`, WM_QUERYENDSESSION as `power ending`, the switches' refusals,
# and what Wine's ExitWindowsEx does with `power shutdown` (it ends the helper's own process only). Not part of `validate` (needs Wine and Xvfb).
wine-sys: win32
	DISPLAY= WAYLAND_DISPLAY= bash helpers/win32/tools/wine-hostlink-sys.sh $(if $(HOSTLINK_SYS_LOG),--log "$(HOSTLINK_SYS_LOG)")

headers:
	bash scripts/check-headers.sh

lint-docker: markdown shell actionlint

markdown:
	docker run --rm -v "$(CURDIR):/workdir" davidanson/markdownlint-cli2:v0.17.2 "**/*.md" "#page/node_modules" "#harness/node_modules"

shell:
	docker run --rm -v "$(CURDIR):/mnt" -w /mnt koalaman/shellcheck:stable scripts/*.sh helpers/win32/build.sh helpers/win32/tools/*.sh helpers/win32/tray/art/render.sh kit/*.sh kit/*/*.sh harness/*.sh

actionlint:
	docker run --rm -v "$(CURDIR):/repo" -w /repo rhysd/actionlint

# The conformance sessions (sessions/data) replayed against a helper. Not part of `make validate`: the first needs a build of the guest core's
# test helper, the second Wine, Xvfb and `make win32`. A session the helper's `hello` does not cover is skipped, never failed.
# `conformance-core` runs `hostlink-sim` (host-link-guest behind a fake clipboard) on a pty; `conformance-wine` runs HOSTLINK.EXE with COM1
# linked to a pty in its own WINEPREFIX on a private Xvfb display (CONFORMANCE_DISPLAY, default :197). CONFORMANCE_REPORT names a file for the table.
SIM = $(or $(CARGO_TARGET_DIR),target)/debug/examples/hostlink-sim
CONFORMANCE_REPORT_ARG = $(if $(CONFORMANCE_REPORT),--report "$(CONFORMANCE_REPORT)")

conformance: sessions conformance-core

conformance-core:
	cargo build -p host-link-guest --example hostlink-sim
	python3 -I tools/hostlink-conformance/run.py --command "$(SIM)" --copy-command '\x1b!copy-rtf\n' $(CONFORMANCE_REPORT_ARG)

conformance-wine:
	$(WIN32_ENV) bash helpers/win32/build.sh
	DISPLAY= WAYLAND_DISPLAY= python3 -I tools/hostlink-conformance/run.py --wine helpers/win32/dist/HOSTLINK.EXE --display $(or $(CONFORMANCE_DISPLAY),:197)

# The demo page on 127.0.0.1 (PORT 8180 to 8199, default 8180); needs the fetched emulator. Not part of `validate`.
demo:
	bash scripts/fetch-v86.sh
	bun demo/serve.ts

# The end-to-end check: a ReactOS guest in headless Chromium and Firefox with the helper from the test media. Not part of `validate`.
e2e: win32
	bash scripts/fetch-v86.sh
	bash harness/make-test-media.sh
	cd harness && bun install --frozen-lockfile
	cd harness && bun check-demo.ts
	cd harness && BROWSER=firefox bun check-demo.ts

# The Host Link Kit's Windows setup and disc: the helpers, the pinned Liminal Installer (kit/win32/liminst.rev, built into the shared caches),
# the setup, and kit/dist/hostlink-kit.iso with its floppy image. Not part of `validate`: the first run builds `liminst` (about 4 minutes).
kit: win32 tray-icons
	bash kit/build-disc.sh
	bash kit/tools/check-kit.sh

# Level 3 for the kit: the disc in a ReactOS guest, SETUP.EXE through the wizard, the link up, then the uninstall. Not part of `validate`.
kit-e2e: kit
	bash scripts/fetch-v86.sh
	cd harness && bun install --frozen-lockfile
	cd harness && bun check-kit-setup.ts

# The audio channel end to end in the same guest, with Quill's sound card attached (HL_MACHINE_DIR names the staged machine whose lib/ac97.js has
# `codec()`; the default is the Host Link Kit's worktree in Quill). Not part of `validate`.
e2e-audio: win32
	bash scripts/fetch-v86.sh
	bash harness/make-test-media.sh
	cd harness && bun install --frozen-lockfile
	cd harness && bun check-audio.ts
	cd harness && BROWSER=firefox bun check-audio.ts

# The tray icon and the Sound card window end to end in the same guest, with the sound card attached: HLTRAY.EXE from the test disc beside the helper.
# Not part of `validate`.
e2e-tray: win32
	bash scripts/fetch-v86.sh
	bash harness/make-test-media.sh
	cd harness && bun install --frozen-lockfile
	cd harness && PORT=$${PORT:-8191} bun check-tray.ts
	cd harness && BROWSER=firefox PORT=$${PORT:-8191} bun check-tray.ts

# Level 3 for the system, power and log channels: the rows, the switches, `/quit`, Shut down the PC (the ACPI write) and the kit's uninstall after `/quit`,
# in Chromium and Firefox. Needs `make kit` for the third scenario. Not part of `validate`.
e2e-sys: win32
	bash scripts/fetch-v86.sh
	bash harness/make-test-media.sh
	cd harness && bun install --frozen-lockfile
	cd harness && bun check-sys.ts
	cd harness && BROWSER=firefox bun check-sys.ts
