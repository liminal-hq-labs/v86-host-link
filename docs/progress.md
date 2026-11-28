# Progress

Newest first. Each entry says what is done, where its evidence is (`~/Documents/Liminal HQ/v86-host-link/`) and what is next.

## 2026-11-28 — Phase 1: the seed builds

- **Done.** WP-SEED-2: the copied code builds and tests green here. The crates are `host-link-wire` and `host-link-guest`; `make validate` runs formatting, clippy, 49 Rust tests, the 47 vectors, the page library's 78 tests, its types and built-module drift, the Win32 helper's build within 24 KiB with its import and Pentium checks, and the headers; `make lint-docker` runs markdownlint, shellcheck and actionlint. `.github/workflows/ci.yml` has 15 jobs, one per check, actions pinned by SHA, never run. Sizes: `HOSTLINK.EXE` 22,016 bytes, `HLCLIP.EXE` 3,072, the page module 35,121 minified. The same-bytes proof holds through the overlay build (CI-4).
- **Next.** WP-KIT-2 (caps, channels, sessions) running; WP-DEMO-1 (demo page and harness) waiting for a builder slot.

## 2026-11-28 — Phase 1: the seed

- **Done.** The repository started from `labs-template` (`7826440`) and its placeholders were filled. The host link was copied from Quill with provenance (WP-SEED-1): the protocol, the vectors, both crates, the page library with the clipboard, the Windows helper and its checks from `f2441e1` (pull requests 200 and 204, open), the Win32 runtime and module loader from `51c7843` (pull request 215, open), and Quill's plans. `SPEC.md`, the decisions, the architecture, the work packages and the migration notes were written.
- **Running.** WP-SEED-2 (build the seeded layout); in Quill, WP-KIT-1 (the sound card's telemetry and the Muted in the PC badge), stacked on pull request 198.
- **Next.** WP-HLG-2 (conformance sessions and the seams), then WP-KIT-2 (the capability model and the new channels), and WP-DEMO-1 (the demo page and the harness).
