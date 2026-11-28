# Provenance

The host link was built in Quill (`liminal-hq-labs/quill`) for the ReactOS web demo and moved here, to [liminal-hq-labs/v86-host-link](https://github.com/liminal-hq-labs/v86-host-link), on 2026-11-28 (SITE-129: the owner made `v86-host-link` its own repository). The files below were copied from Quill commits, unchanged in the first commit that holds them, and adapted to this repository's layout afterwards. The SHA-256 of every source file, under its Quill path and at its Quill commit, is in `provenance/quill-<commit>.sha256`, so a copy can always be compared with its origin (`git -C <quill> show <commit>:<path> | sha256sum`).

Quill keeps the source of truth for nothing listed here once Quill vendors this repository's built files back (see [docs/migration-from-quill.md](docs/migration-from-quill.md)). Until then, a fix made in Quill to one of these paths is brought here by hand and noted in [docs/progress.md](docs/progress.md).

## Sources

| Quill commit | What it is | Hash list |
|---|---|---|
| `f2441e1df928775b256031fd8f87753c531efdc7` | The tip of `feat/page-clipboard` (pull request 204, stacked on pull request 200, `feat/host-guest-helper`), both open when copied: the protocol, the vectors, both crates, the page library with the clipboard, the Windows helper, its build and checks | [provenance/quill-f2441e1.sha256](provenance/quill-f2441e1.sha256) |
| `51c7843b55ec2f16832fee0847276c713f2ee687` | The tip of `feat/win32-module-loader` (pull request 215), open when copied: the no-CRT Win32 runtime and module loader `quill-w32rt`, the DLL and digest checks, and the module plan | [provenance/quill-51c7843.sha256](provenance/quill-51c7843.sha256) |
| `f1c37e8d3d5f7f069e9114520d0d33051c1f2fc1` | The tip of `docs/host-link-kit-plan` (pull request 220), open when copied: the Host Link Kit plan | [provenance/quill-f1c37e8.sha256](provenance/quill-f1c37e8.sha256) |
| `e583502f5c54087bf34d5fe60d92f178b699c49b` | Quill's `main`: the plan for the other guests (pull request 213, merged) | [provenance/quill-e583502.sha256](provenance/quill-e583502.sha256) |

## Where each path went

| Quill path | Here |
|---|---|
| `docs/host-link.md` | `SPEC.md` (rewritten as this repository's specification; the copy as it was is `docs/from-quill/host-link.md`) |
| `docs/plans/host-integration.md`, `docs/plans/host-link-guests.md`, `docs/plans/host-link-kit.md`, `docs/plans/modules.md` | `docs/from-quill/` (reference only: Quill's plans, never edited here) |
| `tests/host-link/gen_vectors.py`, `tests/host-link/vectors/` | `vectors/gen_vectors.py`, `vectors/data/` |
| `crates/quill-hostlink/` | `crates/host-link-wire/` (the crate renamed `host-link-wire`) |
| `crates/quill-hostlink-guest/` | `crates/host-link-guest/` (renamed `host-link-guest`) |
| `site/try-reactos/packages/host-link/` | `page/` |
| `site/try-reactos/lib/host-link.js` | `page/dist/host-link.js` |
| `win9x/hostlink/` | `helpers/win32/hostlink/` (the package renamed `hostlink-exe`; the programs are still `hostlink.exe` and `hlclip.exe`) |
| `win9x/win9x.json`, `win9x/.cargo/`, `win9x/rustfmt.toml`, `win9x/build.sh`, `win9x/Cargo.toml` | `helpers/win32/` (the build, cut down to the helpers; its own Cargo workspace with a new lockfile, the same `.gitignore`) |
| `win9x/tools/hostlink-imports.allow`, `check-imports.sh`, `scan-pentium.sh` (at `f2441e1`); `check-dll.sh`, `pe-digest.py`, `wine-modules.sh` (at `51c7843`) | `helpers/win32/tools/` |
| `win9x/quill-w32rt/` (at `51c7843`) | `helpers/win32/w32rt/` (a pinned copy, package name `quill-w32rt` kept; outside the workspace until `hostlink-modabi` replaces its optional `quill-modabi` dependency; refreshed only from Quill by hand with this file updated) |
| `site/try-reactos/host-link.js`, `site/try-reactos/harness/check-host-link.ts`, `host-link-boot.ts`, `host-link-disk.sh`, `host-link-nohelper-state.ts` | `harness/from-quill/` (Quill's page glue and end-to-end checks, kept as the reference the demo page and the harness here are built from) |
| `rust-toolchain.toml` | `rust-toolchain.toml` |

## The same bytes

`HOSTLINK.EXE` built here is not byte-identical to Quill's, and cannot be: Cargo hashes the absolute path and the name of each path-dependent crate into its symbols, which changes the order of functions and constants. The check that holds is the overlay: this repository's helper sources copied over Quill's tree at `f2441e1`, built in Quill's own folder, give Quill's normalised digest exactly (`5e3767cf…`, 22,016 bytes; only six comment lines differ). Built here, the helper is the same 22,016 bytes with the same 5,447 instructions in another order (digest `ca3903ed…` after the crate renames). The proof script is in this repository's history (`scripts/prove-quill-digest.sh`, commit `0ee3a6b`). Recorded as CI-4.

## Local changes

What was changed in a pinned copy after it was copied, so a refresh from Quill by hand knows what to carry over. The "Where each path went" row for `helpers/win32/w32rt/` above says the copy sits outside the workspace until `hostlink-modabi` replaces `quill-modabi`; both have happened (WIN-3), and the copy is a workspace member.

`helpers/win32/w32rt/` (Quill `51c7843`, package name `quill-w32rt` kept):

- `Cargo.toml`: the optional dependency `quill-modabi` is `hostlink-modabi` (`crates/hostlink-modabi`); the `dll` and `loader` features name it.
- `src/lib.rs`: the build id is read from `HOSTLINK_BUILD_ID`, not `QUILL_BUILD_ID`; `policy_for` and `dll::struct_at` and `plain_at` use `hostlink_modabi`'s `Policy` and `Status` (`Status::Corrupt` for a null, misaligned or short struct). `QuillDllEntry@12` and `runtime!` are unchanged.
- `src/module.rs`: the loader is written against `ChanInfoV1`, `ChanStartV1` and the `Status` enum, and exports `HostLinkModuleInfo` and `HostLinkModuleStart`. A module has no kind: `load`, `file_name` and `name_of` are gone, and `load_file` takes the file's name and the helper's build id only. `Line` and `log_line` are gone (`core::fmt` costs about 3 KiB in a helper that has no other use for it). `beside` and `symbol` slice with `get` and `get_mut`, so they hold no panic path.
- Every file: formatted by `cargo fmt` with `helpers/win32/rustfmt.toml`, which the workspace's `cargo fmt --all -- --check` now covers.
- Not changed: the runtime macros, `sys.rs`, the entry stub, the panic handler's exit code 3 and the 64-bit division helpers.

`helpers/win32/.cargo/config.toml` (from `win9x/.cargo/config.toml` at `f2441e1`): `/ENTRY:start` and `/FIXED` moved out of the shared flags into `hostlink/build.rs` and `mods/hlbrk/build.rs` (`-bins` only), as Quill's `win9x/quill-win9x/build.rs` does, so a DLL in the workspace is not linked as a fixed program (W9X-132). The program's link line is the same.

`helpers/win32/tools/check-dll.sh` (Quill `51c7843`): expects the exports `HostLinkModuleInfo` and `HostLinkModuleStart`.

## Licences

Every file copied is Quill's own, `Apache-2.0 OR MIT`, (c) Copyright 2026 Liminal HQ, Scott Morris, the same as this repository.
