# CLAUDE.md

A summary of [AGENTS.md](AGENTS.md), which is canonical. Keep the two in sync.

## What this is

v86 Host Link is a Liminal HQ Labs experiment: Guest tools, the other way round: a host link and its kit for any v86 machine. Experimental, so anything may change. The protocol lives in `SPEC.md`, decisions in `docs/decisions.md` (prefixes D, HL-, PAGE-, GUEST-, WIN-, LNX-, KIT-, CI-), the design in `docs/architecture.md`, the packages in `docs/work-packages.md`, the log in `docs/progress.md`. Copied from Quill with `PROVENANCE.md`.

## Rules to remember

- **Local only.** No remote, push, tag, release, npm publish or Pages deploy until the owner says.
- **Canadian English.** Real em dashes. Sentence case. No hard-wrapped markdown prose. Ship the result, not the journey: no "this PR" or reviewer names in code or docs.
- **Conventional Commits.** Body in markdown with bold labels and no headings, hard-wrapped, written to a file and committed with `git commit -F`. End with a `Co-Authored-By` trailer.
- **Git.** Topic branches, merged into `main` with `git merge --no-ff`, branches deleted on merge. Never `git add -A` or `git commit -a`. `PLAN.md` stays out of git. Worktrees under `~/source/worktrees/v86-host-link/<topic>`.
- **Formatting.** Tabs everywhere except YAML. Rust uses rustfmt with hard tabs (`rustfmt.toml`).
- **Headers.** SPDX header on every source, script, YAML, TOML and SVG file: summary line, blank, "(c) Copyright 2026 Liminal HQ, Scott Morris", `SPDX-License-Identifier: Apache-2.0 OR MIT`.
- **Architecture.** SPEC first. A protocol change updates `SPEC.md`, the vector generator, the vectors and both codecs together. The guest core is `no_std`, allocates nothing, never panics. `page/` imports no device package. One owner of COM1. Protocol 1 is additive only. Budgets are checks. `w32rt/` and the `from-quill/` folders keep their provenance.
- **Build output.** `CARGO_TARGET_DIR` under `~/.cache/v86-host-link-target/`, never a `target/` in a worktree.
- **Processes.** Headless browsers; private display with `DISPLAY` explicit and `WAYLAND_DISPLAY` unset; servers on `127.0.0.1` with a PID file; stop by PID.
- **CI.** One job per check, ready and not run until the repository is on GitHub. Dependabot is off.
- **Docs.** Update `SPEC.md` and `docs/decisions.md` in the same change as the behaviour.

## Commands

```sh
make validate                    # the single local gate
make lint-docker                 # markdownlint, shellcheck, actionlint in Docker
bash scripts/check-headers.sh
bash scripts/check-banner.sh     # add --shots /tmp/shots for review frames
```
