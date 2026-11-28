# AGENTS.md

## Table of contents

- [Project status](#project-status)
- [Spelling and writing](#spelling-and-writing)
- [Markdown formatting](#markdown-formatting)
- [Authoring voice](#authoring-voice)
- [Commit messages](#commit-messages)
- [Pull requests](#pull-requests)
- [Git workflow](#git-workflow)
- [Local tooling](#local-tooling)
- [Licence headers](#licence-headers)
- [Architecture rules](#architecture-rules)
- [Testing](#testing)
- [Documentation](#documentation)
- [Repository layout](#repository-layout)

## Project status

v86 Host Link is a [Liminal HQ Labs](https://github.com/liminal-hq-labs) experiment: Guest tools, the other way round: a host link and its kit for any v86 machine. It is **experimental**, so interfaces, file formats and behaviour may change between any two commits. `SPEC.md` is the source of truth for the protocol, `docs/decisions.md` records why, `docs/architecture.md` shows how the pieces fit, `docs/work-packages.md` and `docs/progress.md` say what is being built and what is done. The repository is at [liminal-hq-labs/v86-host-link](https://github.com/liminal-hq-labs/v86-host-link) (D1), and much of it was copied from Quill (`PROVENANCE.md`). The [Labs charter](https://github.com/liminal-hq-labs/.github/blob/main/docs/labs-charter.md) covers what that status means and how a project graduates.

## Spelling and writing

**REQUIREMENT:** Use **Canadian English** in UI strings, comments, commit messages, pull request text and documentation: `colour`, `centre`, `behaviour`, `cancelled`, `licence` (noun) and `license` (verb), and `-ize` endings such as `customize`. Keep American spellings where an API, crate, CSS property or protocol requires them (`color`, `background-color`).

- Use a real em dash (`—`) in prose, never `--`. A command-line flag such as `--check` is not prose.
- Sentence case in the UI and in headings. Title Case for window titles.
- Write tight. No padding, no restating the heading.

## Markdown formatting

**REQUIREMENT:** Do not hard-wrap markdown prose. Write each paragraph or bullet as one line and let the renderer reflow it. This applies to `README.md`, `SPEC.md`, `docs/` and pull request descriptions. Commit message bodies are the one exception: hard-wrap them at roughly 72 characters. Code comments wrap normally.

## Authoring voice

**REQUIREMENT:** Ship the result, not how it was arrived at. Write comments, identifiers, docs and pull request text as the author of the artifact, for the person who meets it later.

- No "this PR", reviewer names or commit hashes in comments or docs. State the fact or the reasoning directly.
- When a comment has been edited more than once, rewrite it as one clean explanation.
- Commit messages and a pull request's `## Test plan` are the exceptions: they are the right place to record why a change happened and how it was checked.

## Commit messages

**Format:** Conventional Commits (`feat`, `fix`, `docs`, `test`, `ci`, `build`, `chore`, `refactor`, `perf`, `style`), with an optional scope.

- The body explains what and why, not how. Use markdown with **bold labels** and no headings. Hard-wrap.
- Backtick every code-level reference (identifiers, paths, config keys, flags, crate names). User-facing strings use quotes.
- End with a `Co-Authored-By:` trailer for the model that wrote the change.
- Write the message to a file with a single-quoted heredoc and commit with `git commit -F <file>`, so backticks and `$()` are not expanded. Check the result with `git log -1 --pretty=fuller`.

## Pull requests

- **Title:** capitalized, imperative, about 70 characters, no Conventional Commit prefix, outcome-focused.
- **Body:** `## Summary` with flat bullets that open with a **bold lead-in**, then `## Test plan` with `- [x]` or `- [ ]` items naming the commands run. Finish with what was not verified.
- **Labels:** one of `enhancement`, `bug`, `documentation`, `testing`, `ci`, `build`, `chore`, plus scope labels where useful.
- Fix a bug with a test that fails before the fix, and state exactly what was and was not run.

## Git workflow

- `main` is the default branch. Work on topic branches (`feat/`, `fix/issue-<n>-…`, `docs/`, `chore/`, `ci/`, `build/`). Never commit to `main`.
- **Merge commits only.** No squash and no rebase merges. Branches are deleted on merge.
- **Never** push, tag, publish or dispatch workflows unless asked.
- **Never** run `git add -A` or `git commit -a`, because checkouts may be shared. Stage explicit paths.
- Prefer the `gh` CLI for GitHub work.
- Planning files such as `PLAN.md` stay out of git.

## Local tooling

- **Editor settings:** `.editorconfig` is authoritative: tabs everywhere except YAML, which uses spaces.
- **Rust**, if the project uses it, is formatted with rustfmt using hard tabs (`rustfmt.toml`). Strictness comes from CI: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and the test suite.
- **Shared CI images** come from [`liminal-hq/.github`](https://github.com/liminal-hq/.github) (`ci-rust`, `ci-web`, `tauri-ci-desktop` and others). Pick the leanest tier that fits and pin it by digest. A project image belongs here only when no shared tier covers it.
- **Dependabot** is off. Add `.github/dependabot.yml` only when the project opts in (see `docs/new-project.md`).

- **Toolchain.** Rust 1.98.0 (`rust-toolchain.toml`, with `rust-src` for the Win32 helpers' `core` built for a Pentium), `cargo nextest`, Bun for `page/`, Python 3 (standard library only) for the vectors and sessions, Wine and Xvfb for the helper checks, headless Chromium and Playwright's Firefox for the page.
- **The single local gate** is `make validate` (formatting, clippy, tests, the vectors, the page library's tests and built-module drift, the Win32 helpers' build, sizes and import checks, headers). `make lint-docker` runs markdownlint, shellcheck and actionlint in Docker.
- **Build output** goes to one shared Cargo target per toolchain under `~/.cache/v86-host-link-target/` (`CARGO_TARGET_DIR=…/host`, and `WIN32_TARGET_DIR=…/win32` for the helpers, which `make` passes on), never a `target/` in a worktree (CI-3). The root workspace is `crates/*`; `helpers/win32` is its own workspace (`.cargo/config.toml`, `win9x.json`, output in the ignored `helpers/win32/dist/`).
- **Processes.** Browsers headless; Wine, Xvfb and QEMU on a private display, with `DISPLAY` set explicitly and `WAYLAND_DISPLAY` unset in every command; servers on `127.0.0.1` with a PID file; every process stopped by its own PID, never `pkill` by name.

## Licence headers

Every source, script, YAML, TOML and SVG file starts with a one-line summary, a blank comment line and the copyright block:

```rust
// One-line summary of the file.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
```

Use `#` comments for shell, YAML, TOML and Dockerfiles, and an XML comment for SVG and `.ui` files. Markdown, JSON and lockfiles don't need one. `scripts/check-headers.sh` enforces it. The project is licensed `Apache-2.0 OR MIT`.

## Architecture rules

- **SPEC first.** A change to behaviour, interfaces, settings or defaults updates `SPEC.md` in the same change.
- **Vectors with the codecs.** A protocol change updates `SPEC.md`, `vectors/gen_vectors.py`, the vectors and both codecs (`crates/host-link-wire`, `page/`) in one change; `--check` fails otherwise.
- **The guest core** (`host-link-wire`, `host-link-guest`, `hostlink-modabi`) is `no_std`, allocates nothing, has no `unsafe` beyond the module ABI's layout and never panics on bad input.
- **No device knowledge in `page/`.** The page library never imports a device package; a page's glue joins them.
- **One owner of COM1.** Guest features go through the helper, as a module or a broker client.
- **Additive protocol 1.** New channels, tokens, keys and codes only; never a change to frames, bodies or credits.
- **Budgets are checks.** `HOSTLINK.EXE` (WIN-2), each module 8 KiB, `HLTRAY.EXE` 16 KiB, the page module 40 KB minified, the kit disc under 1.44 MB.
- **Copied code keeps its provenance.** `helpers/win32/w32rt/` is refreshed only from Quill with `PROVENANCE.md` updated; `docs/from-quill/` and `harness/from-quill/` are never edited.
- **Published.** The repository is on GitHub (D1); nothing is pushed to `main` directly, and no tag, release, npm publish or Pages deploy happens until the owner says.

## Testing

- `make validate` — the single local gate (see [Local tooling](#local-tooling))
- `make lint-docker` — the three Docker checks below
- `bash scripts/check-headers.sh` — SPDX headers
- `bash scripts/check-banner.sh` — hero banner rules and text fit (needs `xmllint`, `rsvg-convert`, `python3` and Chromium; `--shots DIR` writes frames to look at)
- `docker run --rm -v "$PWD:/workdir" davidanson/markdownlint-cli2:v0.17.2 "**/*.md"` — markdown
- `docker run --rm -v "$PWD:/mnt" -w /mnt koalaman/shellcheck:stable scripts/*.sh` — shell scripts
- `docker run --rm -v "$PWD:/repo" -w /repo rhysd/actionlint` — workflows

State exactly what was and was not run when reporting results.

## Documentation

- Update `SPEC.md` when behaviour changes, and add or amend a `docs/decisions.md` entry when a decision is made. A change that alters behaviour without touching the doc that describes it is incomplete.
- `README.md` is for people who want to use or understand the project: short, scannable, no padding. Keep architecture and history out of it, and keep the `> **Status:**` line honest.
- `CLAUDE.md` is a summary of this file. Keep them in sync.

## Repository layout

```text
README.md SPEC.md AGENTS.md CLAUDE.md PROVENANCE.md LICENSE-APACHE LICENSE-MIT
.editorconfig .markdownlint.jsonc .gitignore rustfmt.toml rust-toolchain.toml Cargo.toml Makefile
assets/        hero banner (SVG master)
docs/          decisions, progress, architecture, work packages, one doc per topic; from-quill/ (Quill's plans)
provenance/    SHA-256 lists of the files copied from Quill, per Quill commit
vectors/       the shared frame and message vectors and their generator
sessions/      conformance sessions (WP-HLG-2)
page/          the TypeScript page library; dist/ is its committed build
crates/        host-link-wire, host-link-guest (and hostlink-modabi)
helpers/       win32/ (HOSTLINK.EXE, modules, tray, the pinned runtime), linux/ (hostlinkd)
kit/           the installers and the Host Link Kit disc
demo/          the demo page
harness/       browser, Wine and QEMU checks; from-quill/ (Quill's originals)
scripts/       header check, banner check and its Chromium text-fit harness
.github/       CI workflow (ready, not yet run), issue and pull request templates
```

Evidence (screenshots, logs, recordings) lives outside the repository in `~/Documents/Liminal HQ/v86-host-link/<phase>/`, each with a note saying what it shows and what it does not verify.
