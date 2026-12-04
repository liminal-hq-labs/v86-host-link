# Architecture

The host link joins a web page running a [v86](https://github.com/copy/v86) machine to a helper program inside the guest, over the guest's first serial port. The Host Link Kit is the set of pieces that makes it feel like guest tools: a capability model, one helper core per guest family with optional channel modules, the page library, a page's glue, and one installable bundle per guest family on one disc. The protocol is [SPEC.md](../SPEC.md); the reasons are [decisions.md](decisions.md).

```text
 Page (the browser tab)                                    Guest (ReactOS, Windows 95+, Linux)
┌───────────────────────────────────────────────┐        ┌──────────────────────────────────────────┐
│ the page's glue (Quill's kit.js, demo/ here)  │        │ HLTRAY.EXE  tray icon, Sound card window │
│   rows, switches, badge, Insert the kit CD    │        │      │ WM_COPYDATA (the broker)          │
│     │ card handle          │ link handle      │        │      ▼                                   │
│     ▼                      ▼                  │        │ HOSTLINK.EXE  owns COM1: clip, file,     │
│ v86-ac97 (elsewhere)   page/ (this repo)      │ COM1   │   display, caps, module loader           │
│ stats, codec, mic      frames, credits, hello,│◄══════►│   ├─ HLAUDIO.DLL  mixer, devices, tone   │
│                        caps, channels, clip   │ serial │   ├─ HLSYS.DLL    power, sys, log        │
│                                               │        │   └─ HLTIME.DLL   time zone              │
│     ▼                      ▼                  │        │ hostlinkd (Linux): the same channels     │
│ v86: PCI, DMA          v86: UART 16550        │        │ Host Link Kit CD: SETUP.EXE, install.sh  │
└───────────────────────────────────────────────┘        └──────────────────────────────────────────┘
```

## Rules that hold the shape

- **The packages do not know each other.** `page/` never imports the sound card; only a page's glue holds both handles (D5, PAGE-2).
- **One owner of the port.** Only one guest process can open COM1, so every guest-side feature goes through the helper: as a module DLL loaded into it, or as a separate program talking to it through the broker (GUEST-3, WIN-4).
- **Page first.** Anything the page can learn from the device itself (the card's rate, buffers, the guest's codec volume) is learnt there, so the kit degrades to page-only with no helper at all.
- **Additive protocol.** Every kit feature is a new `caps` token, channel, key or error code; frames, bodies and credits never change in protocol 1 (HL-10 to HL-12).
- **No allocation, no panics in the guest core.** `host-link-wire` and `host-link-guest` are `no_std` with caller-owned buffers, tested on the host against the shared vectors (GUEST-1, GUEST-2).

## Layout

| Path | What |
|---|---|
| `SPEC.md` | The protocol |
| `vectors/` | `gen_vectors.py` and the frame and message vectors (`data/`) both codecs replay |
| `sessions/` | Conformance sessions and their replayer (WP-HLG-2) |
| `page/` | The TypeScript page library; `page/dist/host-link.js` is the committed, drift-checked build |
| `crates/host-link-wire/` | The Rust codec |
| `crates/host-link-guest/` | The helper's decisions behind `Port` and `Clipboard` |
| `crates/hostlink-modabi/` | The channel module contract (WP-KIT-3) |
| `helpers/win32/` | `HOSTLINK.EXE`, its modules and the tray tool; its own Cargo workspace, target spec, build script, import allowlists and the pinned runtime `w32rt/` |
| `helpers/linux/` | `hostlinkd` (WP-HLG-3, WP-KIT-8) |
| `kit/` | The Windows setup project, the Linux install script, the disc build (WP-KIT-7, WP-KIT-8) |
| `demo/` | A static page showing the link (and the sound card beside it when present) |
| `harness/` | Headless browser, Wine and QEMU checks; `harness/from-quill/` holds Quill's originals for reference |
| `docs/from-quill/` | Quill's plans, as copied: the design this repository builds |

## Where each guest family stands

| Family | Helper | State |
|---|---|---|
| ReactOS 0.4.16, Windows 95 and later | `HOSTLINK.EXE` | Clipboard built and measured in Quill's demo (text, RTF, pictures) and the time zone (`HLTIME.DLL`); files and display planned |
| Linux under X11 | `hostlinkd` | Planned (Quill's WP-HLG-3) |
| Terminal guests | None: OSC 52 through the page | Planned |
| Windows 3.x | `HOSTLNK.EXE` | Later |
