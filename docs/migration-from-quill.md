# Migration from Quill

The host link was built inside Quill for its ReactOS web demo. It moves here in four steps (Quill's plan: [from-quill/host-link-kit.md](from-quill/host-link-kit.md#migration-from-quill)); this file records where each step stands.

| Step | What | State |
|---|---|---|
| 1. Seed | Copy the protocol, the vectors, the page library, the crates and the Windows helper, with provenance | Done 2026-11-28 from Quill's open branches (`f2441e1`, `51c7843`): see [PROVENANCE.md](../PROVENANCE.md) |
| 2. Prove the same bytes | `HOSTLINK.EXE` built here has Quill's normalised digest; the page module passes the same vectors | Done (WP-SEED-2): the overlay build gives Quill's digest exactly, the build here differs only in symbol order (CI-4); the page module passes the 47 shared vectors and its 78 tests. Quill's `check-host-link.ts` with the built module swapped in was not run |
| 3. Vendor back | Quill replaces the moved paths with `site/try-reactos/vendor/v86-host-link/` and the helper binaries under `qagrr/`, with provenance, hash checks and `tools/fetch-v86-host-link.sh <commit>` | WP-VEND-1 |
| 4. Afterwards | Fixes go here first and reach Quill by a refresh; Quill never edits the vendored files | — |

## Rebasing the seed

The seed came from open pull requests (Quill 200, 204 and 215). When they merge, compare each Quill path at the merge commit with the hash list in `provenance/`: `git -C <quill> show <merge>:<path> | sha256sum`. A file that changed in review is brought here by hand in one commit that names the Quill commit, and `PROVENANCE.md` gains that commit's row.

## What Quill keeps

Quill's page glue (`host-link.js`, `sound.js`, `power.js`, `kit.js`), its rich clipboard wiring (WP-ED-6, WP-HOST-7, `[Web] HostPort=LINK`), and its page and state checks (`check-state.ts`) stay in Quill. Quill's `qagrr/quill-run.reg` keeps starting the helper on the demo disk; the kit's own setup is never run there.
