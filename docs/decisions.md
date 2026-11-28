# Decisions

Each decision is numbered and stays here even when superseded, with a note on what replaced it. One prefix per area: **D** the repository, **HL-** the protocol and the vectors, **PAGE-** the page library, **GUEST-** the Rust guest core and the module contract, **WIN-** the Win32 helpers, **LNX-** the Linux helper, **KIT-** the installers and the disc, **CI-** the checks. **Assumed** marks a default taken for the owner (also listed in [Owner decisions](#owner-decisions)); **Planned** marks a decision whose package has not built it yet. Rows that restate a Quill decision cite its Quill id, so this file reads on its own.

## Repository

| # | Decision | Choice | Why |
|---|---|---|---|
| D1 | Home | A Liminal HQ Labs experiment at `~/source/liminal-hq-labs/v86-host-link`, **local only**: no remote, push, release, tag, npm publish or Pages deploy until the owner says; later `liminal-hq-labs/v86-host-link` (Quill SITE-129, decided by the owner 2026-11-28) | One repository per concern keeps the link releasable on its own; local first until it can build and test the same bytes as Quill |
| D2 | Licence | `Apache-2.0 OR MIT` | House licence, and the licence of everything copied from Quill |
| D3 | Dependency updates | No Dependabot configuration until the project opts in | Labs repositories stay quiet by default |
| D4 | How the code arrived | Copied from Quill's open branches with `PROVENANCE.md` and a SHA-256 list per Quill commit, not with `git filter-repo` history (**Assumed**) | The sources sat on open pull requests that are still rebased; a filtered history would be rewritten again, and the hash lists keep every file traceable to its origin |
| D6 | Palette | "Patch cable": signal teal `#3fd9b4` for the link and the page, cable copper `#e9a066` for the sound card and the guest's tools, on a teal-tinted near-black, in the hero, the docs' diagrams and the demo page | One palette with the published design artifact, and distinct among the Labs banners |
| D5 | Relation to `v86-devices` | No package dependency either way; the sound card (`v86-ac97`) and the link meet only in a page's own glue (Quill SITE-122, SITE-129) | Each package stays reusable; the page decides what joins what |

## Protocol (HL-)

| # | Decision | Choice | Why |
|---|---|---|---|
| HL-1 | The link | One host link on COM1: `LHQ-PKT` frames with CRC-32, `LHQ-FILE` for the batch-file sender, channels, credits, no resend in version 1 (Quill SITE-30, SITE-15) | v86's serial line is lossless and every guest has a UART; every message is safe to repeat |
| HL-2 | Specification | `SPEC.md` is the protocol; Quill's `docs/host-link.md` becomes a pointer to the vendored version once Quill vendors this repository | One source of truth, kept with the codecs |
| HL-3 | Shared vectors | Written by `vectors/gen_vectors.py` from the specification with zlib's CRC-32, independent of both codecs; each codec replays every vector whole, byte by byte, at every split and at random (Quill SITE-30) | The two codecs can only agree with each other by agreeing with the specification |
| HL-4 | One packet in flight | The helper's window is 4,352 bytes and it credits per packet (Quill WP-HOST-1's measurement) | v86's UART stops delivering when more than one packet waits while the guest transmits |
| HL-5 | Quiet until spoken | The page sends nothing on a cold boot until the guest has spoken; states are saved with the port idle (Quill WP-HOST-3) | Bytes waiting when ReactOS's `serial.sys` enables interrupts leave the guest deaf for good |
| HL-10 | `caps` tokens | A bare name is version 1, `name.N` version N listed beside the bare name, `name-feature` a feature; the highest common version is used; unknown tokens are ignored; `proto` stays 1; optional `mods` key; the 256-byte value limit holds; `SPEC.md` "Capabilities" and the codecs (`page/src/caps.ts`, `host_link_guest::caps`) have it (Quill SITE-121; built, WP-KIT-2) | Additive to protocol 1: an older reader sees exactly what it sees today |
| HL-11 | New channels | `audio`, `power`, `sys`, `log`, later `pointer`; order `ctl`, `clip`, `power`, `pointer`, `time`, `display`, `audio`, `sys`, `log`, `file`; every version 1 message is in `SPEC.md` and in the vectors, and both codecs' closed channel lists know the names (Quill SITE-125; built, WP-KIT-2) | A shutdown notice must not wait behind a file; small, late pointer messages are useless |
| HL-12 | `refused` | A new `ctl` error code: the request was understood and declined; in both codecs and the vectors (Quill SITE-125; built, WP-KIT-2) | Distinguishes "no privilege or no mixer" from "I do not know this" |
| HL-13 | Time in v86 | Set the zone (`SetTimeZoneInformation`, feature `time-zone`), not the clock (Quill SITE-126) | `SetLocalTime` returns TRUE in v86 and the clock does not move; the zone was measured to work |
| HL-14 | Power | The guest's shutdown notice and the page's Shut down the PC request; a guest notice never makes the page close or reload (Quill SITE-127; **Planned**, WP-KIT-5) | The guest cannot act on the host |
| HL-15 | Formats `html` and `png`, print jobs as files | As Quill SITE-82 and SITE-83 (**Planned**, WP-HLG-2) | Additive rows, no codec change |
| HL-16 | A channel its sender did not list | A message on a channel the receiver supports but its sender did not list (or turned off by a new `hello`) is answered `error code=refused`; a channel the receiver does not know stays `unknown` (WP-KIT-2) | The visitor's switch is honest at both ends, and "I will not" is told apart from "I do not know" |
| HL-17 | A `hello` with no `caps` | Read as `clip,file,time,display`, the four channels of the first pages (WP-KIT-2) | A page or a log from before `caps` existed keeps working |
| HL-18 | The codec's lanes | `Mux::new` keeps the five lanes of the first helpers and answers the kit's channels `unknown`; `Mux::with_lanes` has all ten (WP-KIT-2) | `HOSTLINK.EXE` builds with its own five buffers unchanged and stays under its budget (24,064 bytes against 24,576 after the change) |
| HL-19 | `audio stats` | A page-to-guest message of `frames`, `underruns`, `rate` and optional `pitch`, sent only while the guest's sound card window is open and at most twice a second (Quill's tray window plan; WP-KIT-2) | The window can show the page's side of the chain without the page streaming it when nobody looks |
| HL-20 | Conformance sessions | Scripted JSON written from `SPEC.md` by `sessions/gen_sessions.py`, replayed by `tools/hostlink-conformance` against `HOSTLINK.EXE` under Wine, the guest core's `hostlink-sim` on a pty, or any program on a pty or socket; a session the helper's `hello` does not cover is skipped, never failed (WP-HLG-2 and WP-KIT-2) | Every helper is held to the same bytes, and a helper without a channel is not failed for it |
| HL-21 | Versions the guest core keeps | `host_link_guest::caps::PageCaps` keeps versions 1 to 31 of each channel as bits; a higher one is read and dropped (WP-KIT-2) | No helper speaks one, so it can never be the highest common version, and a `u32` is cheaper on a Pentium than a `u128` |

## Page library (PAGE-)

| # | Decision | Choice | Why |
|---|---|---|---|
| PAGE-1 | Shape | A dependency-free TypeScript library in `page/`, built to one ES module `page/dist/host-link.js`, committed and drift-checked (Quill SITE-31) | A page vendors one file and its hash |
| PAGE-2 | No device knowledge | The library never imports the sound card; a page's glue (Quill's `kit.js`, this repository's `demo/`) joins them (Quill SITE-122) | Both packages stay reusable |
| PAGE-3 | Privacy switches | Every channel group is a switch on the page that edits `hello`'s `caps`; `sys` and `log` are asked only while the diagnostics panel is open; nothing leaves the tab (Quill SITE-124; **Planned**, WP-KIT-2 and WP-KIT-5) | The visitor decides what the guest may see |
| PAGE-4 | Volume | The page's slider is the speaker; the guest's volume is shown, and Keep in step (off by default) drives it through `audio set`; the page never writes the codec's registers behind the driver (Quill SITE-123; **Planned**, WP-KIT-4) | Two gains in series must never both follow the slider |
| PAGE-5 | Package name | `v86-host-link` on npm, publishing owner-gated (Quill SITE-89) | The owner publishes |
| PAGE-6 | Transport seam | `attach` takes a `Transport` (`serial(n)` by default) (Quill SITE-81; **Planned**, WP-HLG-2) | Linux guests may use virtio-console; USB CDC serial later |

## Guest core (GUEST-)

| # | Decision | Choice | Why |
|---|---|---|---|
| GUEST-1 | The codec crate | `host-link-wire` (from Quill's `quill-hostlink`): `no_std`, no `alloc`, `forbid(unsafe_code)`, no panics, integer-only | It runs inside every helper, on every guest family |
| GUEST-2 | The helper's decisions | `host-link-guest` (from `quill-hostlink-guest`): the helper's state machine behind `Port` and `Clipboard` traits, tested on the host (Quill SITE-80) | Each guest family's helper is only its system calls |
| GUEST-3 | Channel modules | Win32 DLLs on the pinned runtime's loader with their own `hostlink-modabi` contract (`ChanInfoV1`, `ChanTableV1`, `HostV1`), two exports by name (Quill ARCH-50; **Planned**, WP-KIT-3) | Only one process can own COM1; DLLs keep the core small and make every channel optional |

## Win32 helpers (WIN-)

| # | Decision | Choice | Why |
|---|---|---|---|
| WIN-1 | `HOSTLINK.EXE` | Owns COM1 from logon, watches the clipboard through the viewer chain, the one sender for every other program; Rust `no_std`, no C runtime, Pentium code, ANSI imports on an allowlist (Quill SITE-32) | Runs on Windows 95 and ReactOS 0.4.16, which has no clipboard format listener |
| WIN-2 | Size budget | 24 KiB while it is the clipboard helper; 26 KiB once the module loader and broker are in (**Assumed**) | The loader and broker cost about 1.6 to 2.5 KiB [E]; the alternative is moving `time` and `display` into `HLSYS.DLL` |
| WIN-3 | Runtime | `helpers/win32/w32rt/` is a pinned copy of Quill's `quill-w32rt` with provenance, outside the Win32 workspace until WP-KIT-3 gives it `hostlink-modabi` (**Assumed**) | Reuses Quill's no-CRT runtime and loader without a dependency on Quill; a shared Labs crate is the later swap |
| WIN-4 | Modules and broker | `HL*.DLL` beside the helper, found by full path at start, bases `0x62000000` (`HLAUDIO`) and `0x62100000` (`HLSYS`); window tools subscribe by `WM_COPYDATA` (`dwData` `0x484C4B01` and `0x484C4B02`), at most four (Quill ARCH-50; **Planned**, WP-KIT-3) | A missing module is a channel not offered; a tool's crash does not take the link down |
| WIN-5 | Tray tool | `HLTRAY.EXE`, a separate broker client with the Sound card window; a Control Panel page later (**Assumed**, WP-KIT-6) | A tray icon is what guest tools taught people to look for |

## Linux helper (LNX-)

| # | Decision | Choice | Why |
|---|---|---|---|
| LNX-1 | `hostlinkd` | Rust `std`, static i686 musl, `ttyS1` (or `hvc0`), X11 `CLIPBOARD` through XFixes, channels as Rust features (Quill SITE-85; **Planned**, WP-HLG-3 and WP-KIT-8) | One small binary for any Linux image |

## Kit (KIT-)

| # | Decision | Choice | Why |
|---|---|---|---|
| KIT-1 | Name | **Host Link Kit** for people; `kit/` in this repository for code; no separate kit repository (Quill SITE-120) | The kit is how the helpers reach a guest and versions with them |
| KIT-2 | Bundles and disc | One bundle per guest family on one ISO under 1.44 MB (also a floppy image) with `AUTORUN.INF`, mounted by the page's Insert button (Quill SITE-128; **Planned**, WP-KIT-7) | One disc per kit, as guest tools always came |
| KIT-3 | Starting the helper | A Startup-folder shortcut through Liminal Installer's shortcut place `startup`; until it exists, the setup's last page says how to start it (Quill INS-30; **Assumed**) | Visible to the person and undone by the installer's own record |
| KIT-4 | Disc builder | Liminal Installer's media builder, an `xorriso` script as the fallback (Quill INS-31; **Assumed**) | Reuse the installer's media; fall back if it cannot hold a second family |
| KIT-5 | Back into Quill | Quill vendors the built files with `PROVENANCE.md` and hash checks; no npm or git dependency (Quill SITE-129, SITE-104's pattern) | Quill's build stays offline and reproducible |

## Checks (CI-)

| # | Decision | Choice | Why |
|---|---|---|---|
| CI-1 | Workflows | `.github/workflows/` with one job per check, written and kept ready but never run until the repository is on GitHub | The owner pushes; the checks are ready when he does |
| CI-2 | Local gate | `make validate` is the one local gate | Every agent runs the same checks |
| CI-4 | Proof of the same bytes | `HOSTLINK.EXE`'s normalised digest equals Quill's when this repository's sources are built in Quill's tree; built here it differs only in the order of functions and constants (`PROVENANCE.md`) | Cargo hashes crate paths and names into symbols, so no build in another folder can match byte for byte |
| CI-5 | Win32 lints | `clippy` on the helpers with `clippy::manual_c_str_literals` allowed for the copied helper | The four hits are in code proved byte for byte against Quill; fixed when the helper next changes |
| CI-6 | Conformance targets | `make conformance` replays the sessions against the guest core on the host (`hostlink-sim`); `make conformance-wine` runs `HOSTLINK.EXE` under Wine separately, and the real helper is held to the link end to end in v86 (WP-DEMO-1) | Wine 11.21's overlapped `ReadFile` on a pty-backed COM1 never completes, so a Wine run cannot be a gate |
| CI-7 | The guest end to end | `make e2e` restores Quill's staged ReactOS 0.4.16 desktop read-only in headless Chromium and Firefox, inserts a CD (or floppy) built from this repository's helpers, starts `HOSTLINK.EXE` through the Run dialog and checks the link and the clipboard both ways | The way the kit reaches a real guest, without building a 4 GB image |
| CI-8 | A staged state with COM1's interrupt pending | The demo clears the UART's pending interrupt after a restore (`unstick`, pinned to v86 0.5.473) until a state saved with an idle line exists (**Assumed**) | Quill's current saved desktop was taken with `ints` 4100, so the guest never reads what the page sends (HL-5) |
| CI-3 | Build output | One shared Cargo target per toolchain under `~/.cache/v86-host-link-target/`, never a `target/` in a worktree | The machine's disk is near full and several agents build at once |

## Owner decisions

Each is taken with the default so no package waits.

| Question | Default taken | Where to swap |
|---|---|---|
| History from Quill with `git filter-repo`, or a copy with provenance | A copy with provenance (D4) | Re-seed with `git filter-repo` from Quill once pull requests 200, 204 and 215 merge |
| `HOSTLINK.EXE`'s budget with the loader and broker | 26 KiB (WIN-2) | The budget line in `helpers/win32/build.sh` |
| The Win32 runtime | A pinned copy of `quill-w32rt` (WIN-3) | `helpers/win32/w32rt/` and its provenance; a shared Labs crate later |
| How the setup starts the helper | A Startup-folder shortcut (KIT-3) | `kit/win32/`'s shortcut place; a Run value instead |
| The disc builder | Liminal Installer's media, `xorriso` as the fallback (KIT-4) | `kit/build-disc.sh` |
