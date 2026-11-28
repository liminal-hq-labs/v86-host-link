# The single local gate: everything that runs without an emulator. `make lint-docker` adds the checks that run in Docker.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

.PHONY: validate fmt clippy test vectors sessions page win32 headers lint-docker markdown shell actionlint conformance conformance-core conformance-wine demo e2e

validate: fmt clippy test vectors sessions page win32 headers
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
	$(WIN32) cargo clippy --release --locked -p hostlink-exe -- -D warnings -A clippy::manual_c_str_literals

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

# Builds HOSTLINK.EXE and HLCLIP.EXE (24 KiB budget for HOSTLINK.EXE), then checks the imports and the instruction set.
win32:
	$(WIN32_ENV) bash helpers/win32/build.sh
	bash helpers/win32/tools/check-imports.sh
	bash helpers/win32/tools/scan-pentium.sh
	python3 -I helpers/win32/tools/pe-digest.py helpers/win32/dist/HOSTLINK.EXE helpers/win32/dist/HLCLIP.EXE

headers:
	bash scripts/check-headers.sh

lint-docker: markdown shell actionlint

markdown:
	docker run --rm -v "$(CURDIR):/workdir" davidanson/markdownlint-cli2:v0.17.2 "**/*.md" "#page/node_modules"

shell:
	docker run --rm -v "$(CURDIR):/mnt" -w /mnt koalaman/shellcheck:stable scripts/*.sh helpers/win32/build.sh helpers/win32/tools/*.sh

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
