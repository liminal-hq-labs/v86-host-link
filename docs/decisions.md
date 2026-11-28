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
| HL-22 | The helper says hello again | Until a page has said hello the helper repeats its `hello` after 1 s and every second, at most five times (WP-KIT-3) | In v86 with ReactOS the page's answering `hello` was lost on a cold start (a receive interrupt that arrives with the transmit-empty one the helper's own write raised); a new transmission raises a new interrupt, which reads what is waiting, so the link is up in about a second instead of at the page's 5 s retry |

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
| GUEST-3 | Channel modules | Win32 DLLs on the pinned runtime's loader with their own `hostlink-modabi` contract, **built** (WP-KIT-3): `ChanInfoV1` (96 bytes: size, ABI major and minor, build id, channel name, channel version, feature list), `ChanStartV1` (20), `ChanTableV1` (`start`, `message`, `window`, `tick`, `stop`) and `HostV1` (`send`, `log`, `hwnd`, `now_ms`), two exports by name, cdecl, `HostLinkModuleInfo` and `HostLinkModuleStart`; a status crosses as a `u32` and becomes the `Status` enum only through `Status::from_raw`, so a module cannot hand the helper an invalid value; a message crosses as the link's own body (`op` line, fields, empty line, data), so a module reads it with `host_link_wire::Body` (Quill ARCH-50) | Only one process can own COM1; DLLs keep the core small and make every channel optional. The body, not `(op, fields, data, len)`, because the helper keeps one copy and the module needs no second parser |
| GUEST-4 | Who may serve a channel | One module serves one channel, and only the kit's (`audio`, `power`, `sys`, `log`, `pointer`) at version 1; a second module for a channel, a channel the helper keeps (`ctl`, `clip`, `file`, `time`, `display`), a bad feature (not `name-feature` of its own channel) or a full `caps` is refused and freed; `mods` shows the file's stem and the kit's version (`HLTEST/0.1.0`) (WP-KIT-3) | The visitor's switches name channels; a second owner or a stolen channel would make them lie. A module cannot know a version the helper does not speak |
| GUEST-5 | Calls into a module | The helper queues the page's message for the shell (a re-encoded body, 1,152 bytes at most), and the shell calls the module; the module's status becomes the page's error (`Unsupported` is `unknown`, `Corrupt` `malformed`, `TooLarge` `too-large`, anything else but `Ok` `refused`); a module sends only on a channel a module serves, only with a session and only when the page listed it (HL-16); a window message the helper does not handle goes to each module until one answers `Ok`; every loop pass gives each module a tick (WP-KIT-3) | One thread, no re-entrancy: a module's `send` only queues; the decisions are in `host-link-guest` where the host tests reach them |
| GUEST-6 | The broker's messages | A tool's request is `WM_COPYDATA` with `dwData` `0x484C4B01` and a body: `op=subscribe channels=…` (the clipboard and files are never carried), `op=unsubscribe`, `op=send channel=…` with the message as the data; the helper answers with `0x484C4B02`: `op=subscribed n=`, `op=unsubscribed n=`, `op=error` with `code` `refused`, `malformed`, `unknown`, `too-large` or `full`, `op=link` with `state` `up` or `down` and the page's `caps` (at subscribe and at every page `hello` and `bye`) and copies as `op=msg` with `channel` and `dir` (`in` for the page's message, `out` for the guest's) and the message as the data, never echoed to the sender. A send on `clip`, `file`, `ctl` or a channel the tool did not subscribe to is `refused`. At most four windows; a window that is gone (`IsWindow`) or does not answer in 250 ms is dropped (WP-KIT-3) | The tool needs the channel and the direction, which a bare body does not say; a wrapper has no field limit; the tool's own words never reach the link control or the clipboard |
| GUEST-7 | The helper's log | `HostV1.log` and the helper's own refusals (`HLSYS.DLL: VERSION`, with the system's error number when there is one) are `log line` messages (`src=hostlink`) sent when the page lists `log`; before a page has said hello, four lines of 60 bytes are kept until one that lists `log` does (WP-KIT-3) | The modules load before the first `hello`, when nobody is there to tell; the visitor decides whether the guest may log at all |

## Win32 helpers (WIN-)

| # | Decision | Choice | Why |
|---|---|---|---|
| WIN-1 | `HOSTLINK.EXE` | Owns COM1 from logon, watches the clipboard through the viewer chain, the one sender for every other program; Rust `no_std`, no C runtime, Pentium code, ANSI imports on an allowlist (Quill SITE-32) | Runs on Windows 95 and ReactOS 0.4.16, which has no clipboard format listener |
| WIN-2 | Size budget | **Assumed, changed by measurement** (WP-KIT-3): 24 KiB until the loader and broker, then 34 KiB (34,816 bytes; built 33,792). `build.sh` checks it, each module at 8 KiB and `HLBRK.EXE` at 8 KiB | The plan's 26 KiB estimated the loader at about 1.6 KB and the broker at about 0.9 KB; built, the loader and its dispatch are about 4.6 KB, the broker about 4 KB (half of it in `host-link-guest`) and the kit's lanes and routing the rest, 9.7 KB in all. The plan's other way out, moving `time` and `display` into `HLSYS.DLL`, has nothing to move: the helper has neither. OWNER DECISION below |
| WIN-3 | Runtime | `helpers/win32/w32rt/` is a pinned copy of Quill's `quill-w32rt` with provenance, now a member of the Win32 workspace on `hostlink-modabi`; every local change is in `PROVENANCE.md` "Local changes" (**built**, WP-KIT-3). A shared Labs crate is the later swap | Reuses Quill's no-CRT runtime and loader without a dependency on Quill; `/ENTRY` and `/FIXED` moved from the shared flags into each program's `build.rs` so a DLL is not linked as a fixed program |
| WIN-4 | Modules and broker | **Built** (WP-KIT-3): the helper looks for `HLAUDIO.DLL`, `HLSYS.DLL` and `HLTEST.DLL` beside itself, a fixed list rather than `FindFirstFileA`, by full path from `GetModuleFileNameA`, at start only, under `SetErrorMode`; bases `0x62000000` (`HLAUDIO`), `0x62100000` (`HLSYS`) and `0x62F00000` (`HLTEST`); window tools subscribe by `WM_COPYDATA` (`dwData` `0x484C4B01` and `0x484C4B02`, GUEST-6), at most four; the new `USER32` imports are `IsWindow` and `SendMessageTimeoutA` (a hung tool must not hang the link) | A missing module is a channel not offered; a tool's crash or hang does not take the link down; a list is smaller than a directory scan and a stray `HL*.DLL` does not load |
| WIN-5 | Tray tool | `HLTRAY.EXE`, a separate broker client with the Sound card window; a Control Panel page later (**Assumed**, WP-KIT-6) | A tray icon is what guest tools taught people to look for |
| WIN-6 | The build id and its policy | `build.sh` gives the helper and every module one id (the first eight hex digits of `HEAD`, the top bit set when the tree is dirty); a clean build takes only its own id and a dirty one takes another with a note, as Quill's loader does; each side checks the other, so a dirty helper refuses a clean module. `HLTEST.DLL` carries the product's own id, the Wine tests' files the clean one (WP-KIT-3) | Staged builds come from clean commits; a builder's tree may rebuild one side |
| WIN-7 | Test pieces | `HLTEST.DLL` (channel `sys`, feature `sys-cpu`, a fixed `info` where `uptime` counts ticks and `idle` counts `WM_APP + 1` messages), `HLBRK.EXE` (a broker client and a loader loop), `HLTESTB`, `HLTESTM`, `HLTESTR` (another build, another major, linked at the program's own base) and `HOSTLINKW.EXE` are built into `dist/test/`; no disc takes them except `HLTEST.DLL` on the test media (WP-KIT-3) | One disc layout for the product; the harness needs one module to show the loader work in a guest |
| WIN-8 | COM1 input under Wine | A test build of the helper, feature `wine-poll`, opens COM1 without `FILE_FLAG_OVERLAPPED` and reads it with time-outs that return at once (`dist/test/HOSTLINKW.EXE`); the product reads overlapped and is not changed (WP-KIT-3) | Wine 11.21 completes no overlapped read on a pty-backed COM1 (CI-6); the polled read does, so the whole conformance suite and the module checks run against the real helper's code |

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
| CI-9 | Modules and broker under Wine | `make wine-modules` (CI job `wine-modules`) runs `helpers/win32/tools/wine-hostlink-modules.sh`: 200 load-and-free cycles of a module and of one linked at the program's own base, a missing, another-build, not-an-image and wrong-major module refused with no system box, a second module for a channel refused, the helper's `caps` and `mods`, the page's message routed to the module, window messages and ticks, a subscriber told `op=link`, a window that dies, the limit of four and a tool's refused sends (28 checks) (WP-KIT-3) | The helper's code runs for real with no emulator; level 3 (`make e2e`) shows the same module load in ReactOS |
| CI-3 | Build output | One shared Cargo target per toolchain under `~/.cache/v86-host-link-target/`, never a `target/` in a worktree | The machine's disk is near full and several agents build at once |

## Owner decisions

Each is taken with the default so no package waits.

| Question | Default taken | Where to swap |
|---|---|---|
| History from Quill with `git filter-repo`, or a copy with provenance | A copy with provenance (D4) | Re-seed with `git filter-repo` from Quill once pull requests 200, 204 and 215 merge |
| `HOSTLINK.EXE`'s budget with the loader and broker | 34 KiB, 34,816 bytes (WIN-2; 26 KiB did not hold: the built loader and broker cost 9.7 KB, the plan estimated under 3.5) | `BUDGET_HOSTLINK` in `helpers/win32/build.sh` |
| The Win32 runtime | A pinned copy of `quill-w32rt` (WIN-3) | `helpers/win32/w32rt/` and its provenance; a shared Labs crate later |
| How the setup starts the helper | A Startup-folder shortcut (KIT-3) | `kit/win32/`'s shortcut place; a Run value instead |
| The disc builder | Liminal Installer's media, `xorriso` as the fallback (KIT-4) | `kit/build-disc.sh` |
