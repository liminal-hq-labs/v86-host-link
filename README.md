# v86 Host Link

<p align="center"><img src="assets/hero.svg" alt="v86 Host Link — Guest tools, the other way round: a host link and its kit for any v86 machine" width="100%"></p>

<p align="center">
  <a href="https://github.com/liminal-hq-labs/v86-host-link/actions/workflows/ci.yml"><img src="https://github.com/liminal-hq-labs/v86-host-link/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <img src="https://img.shields.io/badge/status-experimental-a3e635" alt="Status: experimental">
  <img src="https://img.shields.io/badge/licence-Apache--2.0%20OR%20MIT-3fb950" alt="Licence: Apache-2.0 OR MIT">
</p>

Guest tools, the other way round: a host link and its kit for any v86 machine.

VMware Tools and VirtualBox Guest Additions join a guest to its hypervisor. The host link does the same from the browser's side: a web page running a [v86](https://github.com/copy/v86) machine and a small helper inside the guest share the clipboard (text, formatted text and pictures), and with the **Host Link Kit** files, the clock, the screen's size, the sound card's state and volume, power and system information. It needs nothing but the guest's first serial port.

> **Status:** experimental, no releases. With ReactOS 0.4.16 in v86, the clipboard, the sound card's state and volume, a test sound, system information, the helper's log and Shut down the PC work end to end, from a Host Link Kit CD whose setup installs the helper, its modules and a tray tool; Windows 95 to XP, Linux and Windows 3.x guests are not done yet.

## What it's for

- A v86 demo page where a visitor copies text from the page into a program in the guest, and back.
- Telling a visitor why they hear nothing: the guest has muted its own sound card.
- Installing guest tools from a CD the page inserts, then seeing the guest's state in the page's diagnostics.
- Writing a helper for another guest (Linux, Windows 3.x) against one specification and one set of test vectors.

## Use it in a page

```js
import { attach } from "./host-link.js";

const emulator = new V86({ /* … serial0 is the guest's COM1 … */ });
const link = attach(emulator);
link.on("message", (message) => console.log(message.channel, message.op));
link.on("state", (state) => console.log("link", state));
```

`page/dist/host-link.js` is the whole library, one ES module with no dependency. The guest needs `HOSTLINK.EXE` (Windows 95 and later, ReactOS) started at logon.

## Build and test

```sh
make validate          # formatting, clippy, tests, vectors, the page library, the Win32 helper and its checks
make lint-docker       # markdownlint, shellcheck and actionlint in Docker
```

## Documentation

- [SPEC.md](SPEC.md) — behaviour and interfaces
- [docs/architecture.md](docs/architecture.md) — how the pieces fit
- [docs/decisions.md](docs/decisions.md) — decisions and why
- [docs/work-packages.md](docs/work-packages.md) and [docs/progress.md](docs/progress.md) — what is being built
- [PROVENANCE.md](PROVENANCE.md) — what came from Quill
- [AGENTS.md](AGENTS.md) — contributor and agent rules

## Contributing

Issues and pull requests are welcome. The house rules are in [AGENTS.md](AGENTS.md); run the checks it lists before opening a pull request.

## Part of Liminal HQ Labs

v86 Host Link is a [Liminal HQ Labs](https://github.com/liminal-hq-labs) experiment. Experiments from Liminal HQ — early, rough and open. If it proves itself, it [graduates](https://github.com/liminal-hq-labs/.github/blob/main/docs/labs-charter.md#graduation) to [Liminal HQ](https://github.com/liminal-hq).

## Licence

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT licence](LICENSE-MIT), at your option.
