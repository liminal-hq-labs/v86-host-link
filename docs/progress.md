# Progress

Newest first. Each entry says what is done, where its evidence is (`~/Documents/Liminal HQ/v86-host-link/`) and what is next.

## 2026-12-04 — A second time ask is answered at the end of the window

- **Done.** `createTimeAskLimiter` says when to answer rather than whether (PAGE-24): an ask inside the 2 s window is answered once when the window ends, and the answers stay 2 s apart. SPEC.md's Time section says so; `page/test/time.test.ts` covers the trailing answer, the quiet gap and the answers kept apart.
- **Not verified.** A booted guest asking twice in a row, and Quill's glue, which sets the timer in its own change.
- **Next.** Vendor into Quill and set the timer in `kit-link.js`.

## 2026-12-04 — Set the time from the Clock tab

- **Done.** `time ask` (HL-24): the guest asks the page for a fresh `time set`. SPEC.md has it in the Time section; the page library has `isTimeAsk` and `createTimeAskLimiter` (PAGE-23); the guest crate builds and reads it (GUEST-13) and `vectors/data/time-ask` holds it. The Clock tab has *Set from the page now* and a *Last request* row (WIN-42), and the tray asks once at start when it has seen no time (WIN-43). Under Wine, `make wine-tray` has an `ask` scenario with the fake broker.
- **Not verified.** A booted ReactOS or Windows 9x guest, a page that answers (that is Quill's glue, in its own change), and Firefox and Safari.
- **Next.** Vendor into Quill and answer the ask in its page glue.

## 2026-12-04 — Clock tab and standard buttons

- **Done.** *Host Link Status* has a *Clock* tab (WIN-40) between *Sound* and *System*: when the page last set the time, the time it sent, the guest's own time and zone, the page's zone and the next repeat. The tray subscribes to `time` for it. The buttons are the standard 75 by 23 pixels, the action button sized to its label (WIN-41). Under Wine, `make wine-tray` reads the Clock tab's rows and the buttons' sizes back (44 checks); screenshots of the Link, Clock and Sound tabs before and after are in `Quill/Try page polish/host-link-clock-tab/`.
- **Not verified.** A booted ReactOS or Windows 9x guest, and `harness/check-tray.ts`, which predates the five-tab window (its row offsets and golden pixels are for the old 372 by 214 window).
- **Next.** Vendor into Quill.

## 2026-12-04 — The visitor's own time in the guest

- **Done.** `time set` is built. The page library has `timeSetFields`, `TIME_SET_MS` and `setRtcToLocal` (PAGE-22); the helper has `HLTIME.DLL` (WIN-39, GUEST-12), which sets the zone's bias from `local` minus `utc` with `SetTimeZoneInformation`. SPEC.md has a *Time* section and HL-23 has the measurements.
- **Found.** A restored ReactOS shows the moment its state was saved (a desktop saved at 16:32 UTC showed 16:32 at 17:14 UTC), because the kernel reads the machine's clock only at boot. `SetTimeZoneInformation` makes it read the clock again, but ReactOS takes the clock for local time and ignores `RealTimeIsUniversal`, and v86's clock reads UTC, so the zone alone shows UTC. The page therefore moves v86's clock by the browser's offset first. In ReactOS in v86 under headless Chromium, with the browser's zone and clock faked, `sys info` then reported the visitor's time and bias.
- **Not verified.** Windows 9x guests, a real browser's own zone database (the harness fakes the zone with the browser's own switch), and the helper in a state saved with it (the harness starts the new helper from a disc).
- **Next.** Vendor into Quill; the staged desktop must be rebuilt for the helper to ship in its state.

## 2026-12-04 — Status window icon and Power row

- **Done.** The Host Link Status window has an application icon (WIN-38): the kit's 16 and 32 pixel frames, in the title bar, on the taskbar button and in Alt+Tab. The System tab's *Power* row looked for `power-shutdown` in the page's `hello`, which no page lists, so it always said the page could not shut the PC down; it now looks for the `power` channel.
- **Not verified.** The taskbar button and Alt+Tab (Wine's desktop has neither) and a booted ReactOS or Windows 9x guest.
- **Next.** Vendor the new `HLTRAY.EXE` into Quill.

## 2026-12-03 — Guest polish

- **Done.** The Host Link Status window with four tabs (WIN-37); credits that survive a burst, a keepalive and a timeout answer while a paste is awaited, a given-up frame that is credited (WIN-35); the page's text written as `CF_UNICODETEXT` and `CF_TEXT`, and the clipboard's sequence read four times a second (WIN-36). Evidence: `Guest polish/`.
- **Found.** The owner's saved desktop is restored with COM1's interrupt pending (`ints` 4100), so the guest hears nothing until the page clears it, and a receive interrupt can then be lost again; with the page clearing it and nudging the line (lower, then raise the IRQ) while bytes wait, the Sound tab fills in and a 103,500-byte paste arrives. That is the page's part (CI-8).
- **Next.** Vendor the new builds into Quill.

## 2026-12-03 — The setup's window and side image

- **Done.** The kit setup opens a 500 by 380 client area (506 by 412 under Wine, 506 by 405 on ReactOS) instead of 520 by 534, and the teal bar is a side image: `kit/art/side.svg` (the page and the machine's desktop as two GNOME-style windows joined by a glowing link, Afterglow dusk palette, the name set in it), rendered by `kit/art/render-side.sh` to a 164 by 328 8-bit bitmap that `kit/build-disc.sh` puts in the theme (KIT-21). The runtime change is Liminal Installer's (D130), and `kit/win32/liminst.rev` points at its merge commit. Evidence: `~/Documents/Liminal HQ/v86-host-link/Guest polish/installer/` (Wine before and after, ReactOS before and after).
- **Not verified.** Real Windows 95 to Me, a display of 256 colours or fewer, and `harness/check-kit-setup.ts` (its wizard crop was resized without a run).
- **Next.** Vendor the new kit disc into Quill.

## 2026-11-28 — Tray icons without a tile

- **Done.** The four tray icons are free-form glyphs on a transparent background (WIN-34): no tile and no rim, a one-pixel near-black outline on the plug itself so it reads on a dark and a light taskbar, the same Patch cable palette and state colours. `hltray.svg` is still the master; `make tray-icons` checks the packed icons against it. `HLTRAY.EXE` is 15,872 bytes of 16 KiB. `check-tray.ts` finds the glyph's own pixels in the guest's taskbar, and the connected plug is told from the microphone's by the red dot. Evidence: `Icon makeover/tray-no-tile/` (a contact sheet on three grounds, and the icon in a ReactOS taskbar).
- **Not verified.** A full `make e2e-tray` run: the staged Quill machine it needs (`kit-audio-telemetry`) is gone, so against Quill's `vendor-v86-host-link` machine the connected icon is found in Chromium and Firefox but the run stops at the audio statistics (that machine has no telemetry), so the microphone and error icons were not matched in a guest.
- **Next.** Re-run `make e2e-tray` against a machine with the telemetry.

## 2026-11-28 — Icon makeover

- **Done.** The kit icon and the four tray icons are in the Liminal HQ app-icon finish (WIN-33): `kit/art/hlkit.svg` with hand-placed 16 and 32 px frames, and `helpers/win32/tray/art/hltray.svg` with a new `pack.py` palette. `make tray-icons` checks the tray icons against the master; `kit/art/render.sh` builds `HLKIT.ICO` from the frames. `HLTRAY.EXE` is 15,872 bytes of 16 KiB. Evidence: `Icon makeover/`.
- **Not verified.** The icons in a booted ReactOS or Windows 9x guest; `make e2e-tray` finds the icon by its pixels, so it needs re-running in Chromium and Firefox.
- **Next.** Whatever the owner picks; icon resources on the executables need a resource compiler (WIN-21).

## 2026-11-28 — Modules hear the page, and Quill vendors the kit

- **Done.** Pull request 2: the Win32 helpers link with the toolchain's own LLD (CI-21), and all 20 CI jobs pass on GitHub's runners, Wine included. Pull request 1 (WP-FIX-1): modules hear the page's `hello` through an optional `link` entry in the module contract, so `HLAUDIO.DLL` re-sends `devices` and `mixer`; the broker keeps the card's last state for tools that subscribe late, and the tray fills its window from it; six module slots; a subscriber is dropped only after three timeouts. `HOSTLINK.EXE` is 34,816 bytes, exactly its budget. Quill pull requests 228 and 229 vendor `f2fd791` from GitHub and pass their level 4 checks in Chromium and Firefox.
- **Next.** Quill merges and the demo's rebuild ([What the Quill demo's rebuild must do](migration-from-quill.md#what-the-quill-demos-rebuild-must-do)); then WP-SIZE-1, the Liminal Installer's `startup` place for WP-KIT-7, and the Linux kit.

## 2026-11-28 — On GitHub

- **Done.** The owner published the repository at [liminal-hq-labs/v86-host-link](https://github.com/liminal-hq-labs/v86-host-link) (public, merge commits only, branches deleted on merge, labels including `kit`, `guest`, `page`, `audio`, `win32` and `vectors`); `main` at `cf26b48` was the one direct push. From here every change is a pull request. WP-VEND-1 opened Quill pull requests 228 (the vendored page module, helper, modules, tray and kit CD, with hashes and a fetch script) and 229 (Quill's `kit-link.js`: the PC sound line, the badge button, Keep in step, the test sound, the *System* and *Log* rows, the switches, Shut down the PC and Insert the Host Link Kit CD), both against Quill's `main`, vendoring `776f072`.
- **CI.** The first hosted run passed 16 of 20 jobs; the Win32 builds failed on Ubuntu's older `lld-link` and shellcheck flagged one line (pull request 2, CI-21).
- **Next.** WP-FIX-1 (pull request 1), then refresh Quill's vendored files from the merged `main`.

## 2026-11-28 — Phase 5: the tray tool, power, system and log

- **Done.** WP-KIT-6: `HLTRAY.EXE` (15,872 bytes of 16 KiB), a broker client with four icon states drawn from `helpers/win32/tray/art/hltray.svg`, the tooltip, its menu and the Sound card window with Play a test sound; `audio watch` (HL-30) tells the page when to send `audio stats`; Wine 31 of 31, ReactOS in v86 29 of 29 in Chromium and in Firefox (the icon found in the taskbar, `audio stats` only while the window is open, the tone counted, the microphone dot). WP-KIT-5: `HLSYS.DLL`, `HLPOWER.DLL` and `HLLOG.DLL` (one channel per module, GUEST-4), the *System* and *Log* rows asked only while the panel is open, a switch per channel group, Shut down the PC (the ACPI write 5.5 to 6.7 s after the click), and `HOSTLINK.EXE /quit` (34,304 bytes), after which the kit's uninstall succeeds. The kit disc carries every component: 258,048 bytes. `make validate` is green on `main` at `776f072`. Evidence: `phase-5-tray/`, `phase-3-sys/`.
- **Found.** ReactOS 0.4.16 has `GetSystemTimes` and reports itself as Windows 5.2.3790. ReactOS in v86 stalls after `ExitWindowsEx` until a byte arrives on COM1, so the page sends `ctl resume` while shutting down (PAGE-10). ReactOS sent the helper no `WM_QUERYENDSESSION` when the page asked for the shutdown. A module does not hear a new `hello`, so the tray reads the card through WINMM itself; WP-FIX-1 closes that.
- **Next.** WP-VEND-1 (the Quill pull requests) is running; WP-FIX-1.

## 2026-11-28 — Phase 3: the audio channel

- **Done.** WP-KIT-4 (the audio channel): `HLAUDIO.DLL` (8,192 bytes of 8 KiB; `devices`, `mixer` with `source=user` and `self`, `set`, `play`, `played`; no polling), `page/src/audio.ts` (page module 38,048 bytes, +1,549), the demo's Audio rows, Keep in step, the badge button and Play a test sound (`demo/kit.js`, `demo/rules.js`), `docs/audio-probe.md`. Checked: `make validate`, the Wine `audio` scenario (14 checks, no audio driver), `check-audio.ts` 28 of 28 in Chromium 156 and Firefox, `check-demo.ts` 14 of 14 in both, the rules' 1,000 seeded sequences.
- **Found.** The mixer is not empty and drives the codec; the driver is linear in decibels, so the page owns the taper; the tone must be stereo; the demo's policy had to allow `blob:` scripts or the card falls back to a script processor and ReactOS replays a sound for 15 s.
- **Next.** WP-KIT-5 (power, sys, log, `/quit`) is running; then the tray tool (WP-KIT-6).

## 2026-11-28 — Phase 4: the Windows setup and the Host Link Kit CD, first cut

- **Done.** WP-KIT-7a: `kit/win32/` is a Liminal Installer project built with a pinned export of the installer (`bf44a32`, `kit/win32/liminst.rev`, `kit/tools/fetch-liminst.sh`), with the **Host link** component and the other three written as one-line enables; `kit/build-disc.sh` makes `hostlink-kit.iso` (235,520 bytes, ISO 9660 and Joliet, by `xorriso` because the installer's media builder is not built) and a floppy image, with `AUTORUN.INF`, `README.TXT`, `LICENSE.TXT`, `WIN32\SETUP.EXE`, `SETUP.LPK` and an icon drawn from `kit/art/hlkit.svg`. Level 3 (`make kit-e2e`): in a restored ReactOS, the CD goes in, `D:\WIN32\SETUP.EXE` runs through the Run dialog, the wizard is driven by keyboard, Host Link starts from the Start menu and the link comes up in 0.6 s, and Add/Remove Programs removes it — 14 of 14 in Chromium and in Firefox. Evidence: `phase-4-kit-disc/`.
- **Found.** ReactOS does not auto-run the disc. Uninstalling while the helper runs (or after it ran) is refused with Windows error 5 and leaves the install whole; the helper's `/quit` (WP-KIT-5) and, from the installer, a pre-uninstall command, shortcut arguments and delete-at-restart are needed (KIT-7). The installer has no `startup` place (INS-30, queued with its lead), so the setup's last page says how to start Host Link.
- **Next.** WP-KIT-4 (audio) and WP-KIT-5 (power, sys, log, `/quit`) are running; then WP-KIT-6 (the tray tool) and vendoring into Quill.

## 2026-11-28 — Phase 3: channel modules and the broker

- **Done.** WP-KIT-3: `crates/hostlink-modabi` (the module contract, layouts tested); the pinned runtime builds in the Win32 workspace with `hostlink-modabi` (its local changes in `PROVENANCE.md`); `HOSTLINK.EXE` loads `HLAUDIO.DLL`, `HLSYS.DLL` and `HLTEST.DLL` from beside itself, lists their channels in `caps` and names them in `mods`, routes messages to them, and serves up to four window tools by `WM_COPYDATA`; a test module `HLTEST.DLL` and a test client `HLBRK.EXE`. The helper repeats its `hello` until a page answers (HL-22), which ends the 5 s wait seen in WP-DEMO-1. Wine (with the test-only `wine-poll` feature): 28 of 28 module and broker checks, 34 sessions pass and 3 are skipped; ReactOS in v86: 14 of 14 in Chromium and in Firefox, with `HLTEST.DLL` loaded from the CD and answering `sys get`. Evidence: `phase-3-modules/`.
- **Over budget.** `HOSTLINK.EXE` is 33,792 bytes, not the plan's 26 KiB: the loader and the broker cost 9.7 KB, not about 3.5. The budget is 34 KiB (WIN-2, an owner decision); WP-SIZE-1 may win some back later.
- **Next.** WP-KIT-4 (audio) and WP-KIT-7a (the setup and the CD) are running; WP-KIT-5 (power, sys, log) follows.

## 2026-11-28 — Phase 2: the link end to end in a guest

- **Done.** WP-DEMO-1: `demo/` is a static page (Patch cable palette) that restores a v86 machine, attaches the page library and shows the *Link* row, clipboard buttons and Insert disc; `make e2e` restores Quill's staged ReactOS 0.4.16 desktop in headless Chromium 156 and Firefox 159, inserts a CD built from this repository's `HOSTLINK.EXE` (as `D:`; a floppy as `A:` works too), starts it through Win+R, and passes 11 of 11 checks in each: the link up with `HOSTLINK/0.1.0`, the page's text pasted into Notepad, Notepad's copy back byte for byte, an RTF offer, zero link errors, no request off `127.0.0.1`, nothing sent before the guest spoke. Evidence: `phase-2-demo/`.
- **Found.** Quill's staged desktop was saved with COM1's interrupt pending (`ints` 4100), so the page clears it after a restore (CI-8); the demo rebuild in Quill must save its state with an idle line. The helper's first `hello` can be sent before it reads its port, losing the page's answer until the 5 s retry; WP-KIT-3 fixes it in the helper.
- **Next.** WP-KIT-3 (modules, broker, the hello fix) and WP-KIT-7a (the setup and the CD) are running.

## 2026-11-28 — Phase 2: caps tokens, the kit's channels, conformance sessions

- **Done.** WP-KIT-2: `SPEC.md` specifies the `caps` tokens and negotiation, `mods`, the channels `audio` (with `audio stats`), `power`, `sys`, `log` and `pointer`, the new send order and `refused` (HL-10 to HL-12, HL-16 to HL-19). Both codecs and the vectors know them. The page library has `caps.ts`, a `caps` option and `setCaps` (a new `hello`); the guest core parses the page's caps and builds its own in a fixed buffer. 37 conformance sessions (`sessions/gen_sessions.py`) replay through `tools/hostlink-conformance`: 32 pass and 5 are skipped by caps against the guest core on the host. Sizes: the page module 36,499 bytes (+1,378), `HOSTLINK.EXE` 24,064 bytes (+2,048, 512 bytes under 24 KiB). Evidence: `phase-2-caps/`.
- **Not verified.** `HOSTLINK.EXE` against sessions that send it input: under Wine 11.21 its overlapped `ReadFile` on a pty-backed COM1 never completes (CI-6); the real helper is checked end to end in v86 by WP-DEMO-1 instead.
- **Next.** WP-KIT-3 (the module loader, the broker, the 26 KiB budget) and WP-DEMO-1.

## 2026-11-28 — WP-KIT-1 in Quill

- **Done.** WP-KIT-1 (the sound card's telemetry in Diagnostics and the Muted in the PC badge) is Quill pull request 222, stacked on pull request 198 and open: the `ac97` package gains `codec()` and `onCodec` (+592 bytes, 31,085 in all), a new `site/try-reactos/kit.js` (7,042 bytes) draws the *Audio* row only while the panel is open and shows the badge; 52 level 4 checks pass in Chromium and in Firefox, on the saved desktop and a cold boot. On a cold boot ReactOS's `ac97.sys` unmutes the codec 36 to 41 s after Start, before any sound, so the cold-boot badge was tested by writing the mute bit through the model. Evidence: `~/Documents/Liminal HQ/Quill/Web demo/host-link-kit/WP-KIT-1/`.
- **Next.** Quill's `kit.js` is where WP-VEND-1 adds the kit's rows and switches.

## 2026-11-28 — Phase 1: the seed builds

- **Done.** WP-SEED-2: the copied code builds and tests green here. The crates are `host-link-wire` and `host-link-guest`; `make validate` runs formatting, clippy, 49 Rust tests, the 47 vectors, the page library's 78 tests, its types and built-module drift, the Win32 helper's build within 24 KiB with its import and Pentium checks, and the headers; `make lint-docker` runs markdownlint, shellcheck and actionlint. `.github/workflows/ci.yml` has 15 jobs, one per check, actions pinned by SHA, never run. Sizes: `HOSTLINK.EXE` 22,016 bytes, `HLCLIP.EXE` 3,072, the page module 35,121 minified. The same-bytes proof holds through the overlay build (CI-4).
- **Next.** WP-KIT-2 (caps, channels, sessions) running; WP-DEMO-1 (demo page and harness) waiting for a builder slot.

## 2026-11-28 — Phase 1: the seed

- **Done.** The repository started from `labs-template` (`7826440`) and its placeholders were filled. The host link was copied from Quill with provenance (WP-SEED-1): the protocol, the vectors, both crates, the page library with the clipboard, the Windows helper and its checks from `f2441e1` (pull requests 200 and 204, open), the Win32 runtime and module loader from `51c7843` (pull request 215, open), and Quill's plans. `SPEC.md`, the decisions, the architecture, the work packages and the migration notes were written.
- **Running.** WP-SEED-2 (build the seeded layout); in Quill, WP-KIT-1 (the sound card's telemetry and the Muted in the PC badge), stacked on pull request 198.
- **Next.** WP-HLG-2 (conformance sessions and the seams), then WP-KIT-2 (the capability model and the new channels), and WP-DEMO-1 (the demo page and the harness).
