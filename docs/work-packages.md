# Work packages

Each package has one builder, a topic branch in a worktree under `~/source/worktrees/v86-host-link/<topic>` (or `~/source/worktrees/quill/<topic>` for a Quill package), and a brief with its finish line, the files it owns, what it must not touch, its budgets and its tests. Packages that touch the same files do not run together. The lead merges into `main` with `git merge --no-ff` once the package is green and reviewed. The full designs are in [from-quill/host-link-kit.md](from-quill/host-link-kit.md) ("Work packages") and [from-quill/host-link-guests.md](from-quill/host-link-guests.md); this file is the order and the state here.

## Order

| # | Package | Plain name | Where | Starts when | State |
|---|---|---|---|---|---|
| 1 | WP-SEED-1 | Copy the host link from Quill with provenance | here | — | Done |
| 1 | WP-SEED-2 | Build the seeded layout: paths, crate names, `make validate`, the same `HOSTLINK.EXE` bytes, CI files | here | WP-SEED-1 | Done |
| 1 | WP-KIT-1 | The sound card's telemetry in Diagnostics and the Muted in the PC badge (page only) | Quill | Quill pull request 198 (stacked on it until it merges) | Done: Quill pull request 222, stacked on 198, open |
| 2 | WP-KIT-2 | The capability model, the new channels in the specification, both codecs and the vectors, and the conformance sessions (the part of WP-HLG-2 the kit needs) | here | WP-SEED-2 | Done |
| 2 | WP-DEMO-1 | The demo page and the headless v86 harness (Chromium and Firefox), the helper started from a disc in a restored ReactOS | here | WP-SEED-2 | Done |
| — | WP-HLG-2b | The rest of WP-HLG-2: the `Transport` seam, `GuestClipboard`, `html` and `png`, the streaming lane | here | WP-KIT-2 | Later, with the Linux helper |
| 3 | WP-KIT-3 | The helper's module loader, the broker and the budget | here | WP-KIT-2 | Done |
| 4 | WP-KIT-4 | The audio channel: `HLAUDIO.DLL`, Keep in step, Play a test sound | here | WP-KIT-3 | Done |
| 4 | WP-KIT-5 | Power, system information and log: `HLSYS.DLL`, the rows, Shut down the PC | here | WP-KIT-3 | Done (`HLSYS.DLL`, `HLPOWER.DLL`, `HLLOG.DLL`, the helper's `/quit`) |
| — | WP-SIZE-1 | Bring `HOSTLINK.EXE` back toward 26 KiB (the loader and broker cost 9.7 KB) | here | WP-KIT-6 | Later, optional |
| 5 | WP-KIT-6 | The tray icon and the sound card window: `HLTRAY.EXE` | here | WP-KIT-4 | Done |
| 6 | WP-KIT-7a | The Windows setup (Liminal Installer) and the Host Link Kit CD, first cut with the helper alone; later packages enable their components | here | WP-DEMO-1 | Done |
| 6 | WP-KIT-7 | The setup and the CD with every component, the Startup shortcut once Liminal Installer has the place | here | WP-KIT-4 to WP-KIT-6, INS-30 | Every component is on the disc; the Startup shortcut, an Uninstall item and running `/quit` before uninstalling wait for Liminal Installer (INS-30 and its follow-ups) |
| 7 | WP-VEND-1 | Vendor the built kit into the Quill Remix | Quill | WP-KIT-6 | Done: Quill pull requests 228 and 229, open against Quill's `main`, vendoring `f2fd791` |
| 7 | WP-FIX-1 | Modules hear the page's `hello` (so `HLAUDIO.DLL` re-sends `devices` and `mixer`), more module slots, the broker's patience with a busy tool | here | WP-KIT-6 | Done (pull request 1) |
| 7 | WP-TIME-1 | The visitor's own time in the guest: `HLTIME.DLL`, `time set`, the clock move | here, then Quill | WP-VEND-1 | Done here; Quill's pull request vendors it and sends the time |
| 8 | WP-KIT-8 | The Linux kit: `hostlinkd`'s channels and `install.sh` | here | WP-HLG-3 | Later |
| 8 | WP-KIT-9 | Pointer feedback for Follow | here | WP-KIT-3 and Quill's WP-PTR-4 | Later |

At most two builders run at once while the machine is shared (the owner's limit for this product).

## WP-SEED-2 Build the seeded layout

- **Finish line.** The copied code builds and tests green in this layout: paths fixed, crates renamed `host-link-wire` and `host-link-guest`, `HOSTLINK.EXE`'s normalised digest equal to Quill's at `f2441e1` before the rename (and any difference after it explained), `make validate`, `.github/workflows/ci.yml` with one job per check.
- **Files owned.** `crates/**`, `page/**`, `helpers/**`, `vectors/**`, `harness/**` (path fixes only), the root `Cargo.toml`, `Makefile`, new scripts, `.gitignore`, `.github/workflows/**`.
- **Must not touch.** `SPEC.md`, `README.md`, `AGENTS.md`, `CLAUDE.md`, `docs/**`, `assets/**`, `PROVENANCE.md`.
- **Budgets.** `HOSTLINK.EXE` 24,576 bytes; the page module 40 KB minified.

## WP-HLG-2 Conformance sessions and seams

- **Finish line.** As Quill's plan (from-quill/host-link-guests.md, WP-HLG-2) in this layout: `sessions/` with at least 20 scripted sessions written by `sessions/gen_sessions.py`, `tools/hostlink-conformance` (Python, standard library only) replaying them against a helper over a pty or a socket, `HOSTLINK.EXE` passing them under Wine; `attach` takes a `Transport`; `clip/state.ts` talks through `GuestClipboard`; `html` and `png` accepted when `hello` lists them; a streaming lane in `host-link-guest`; HL-15 and PAGE-6 updated.

## WP-KIT-2 to WP-KIT-9

As Quill's plan (from-quill/host-link-kit.md, "Work packages"), with its paths mapped: `crates/quill-hostlink` to `crates/host-link-wire`, `crates/quill-hostlink-guest` to `crates/host-link-guest`, `win9x/hostlink/` to `helpers/win32/hostlink/`, the page package to `page/`, `tests/host-link/` to `vectors/` and `sessions/`, `kit.js`'s parts to `demo/` here (and to Quill's `kit.js` through WP-VEND-1), `kit/` to `kit/`. Decision ids are this repository's (HL-, PAGE-, GUEST-, WIN-, LNX-, KIT-, CI-), each citing the Quill id it carries.

## WP-DEMO-1 The demo page and the harness

- **Finish line.** `demo/`: a static page that runs a v86 guest with the link attached and the diagnostics rows (*Link*, and the kit's rows as their packages land), served from `127.0.0.1`; `harness/`: headless Chromium and Playwright Firefox checks of the page with a guest and a helper, and the Wine runs; no request leaves the origin.

## WP-VEND-1 Vendor the kit into the Quill Remix

- **Finish line.** Quill pull requests from `origin/main` that add `site/try-reactos/vendor/v86-host-link/` (the built module, its types, `PROVENANCE.md` with this repository's commit and the SHA-256s), the helper binaries under `qagrr/` with a hash check in the build, `tools/fetch-v86-host-link.sh <commit>`, and Quill's `kit.js` rows and switches; the list of what the demo's rebuild (Quill WP-WEB-8 / WP-PACK-6) must do.
