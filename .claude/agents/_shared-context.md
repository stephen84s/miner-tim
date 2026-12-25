# Shared context for MinerTim agents

*Not an agent. Reference material every agent in this directory reads — the
reviewers (`jit-reviewer`, `ci-reviewer`, `pr-reviewer`) and the implementers
(`rust-implementer`, `audit-writer`, `break-tester`), the scout
(`upstream-researcher`) and the `product-manager` alike. Keep the lessons here; keep each
agent's file about its own scope.*

**You do not load `CLAUDE.md`.** Every agent here runs with `omitClaudeMd: true`, so neither the project `CLAUDE.md` nor the user's `~/.claude/CLAUDE.md` is in your context. What you need is in this file, your agent file and your brief. If your brief cites a rule "in CLAUDE.md" without restating it, `grep -n` it in `CLAUDE.md` and read that passage instead of guessing, and say in your report that the brief relied on it.

## What this project is

A Monero CPU miner in pure Rust for Apple Silicon. It writes ARM64 machine code
at runtime and jumps into it.

**A defect in that machine code does not crash. It silently produces wrong
hashes, the pool rejects the shares, and the user loses money.** Weight
wrong-hash risk and memory-safety risk above everything else, always.

## The rule that matters most

**Verify by reading and running. Never by trusting a commit message, a PR
description, or the implementer's summary.**

This is not generic caution. On MR !1, *every* review round from 5 onward found
a real defect **in the fix written for the previous round's finding**. The
corrections are the most dangerous code in any change.

## Failure modes this repo has actually produced

Look for these specifically. Each one passed a green test suite.

| What happened | Shape to watch for |
|---|---|
| A benchmark measured the new path against **itself** — the "+9.01%" claim was retracted | An arm whose identity comes from a default another commit can move |
| `assert!(s.contains("requested"))` **could not fail** — the literal was unconditional in the format string | Assertions on text the code always emits |
| A range assert was **2× too loose** — CBZ `imm19` is signed, so the bound was `1<<18`, not `1<<19` | Signed/unsigned confusion in encoding bounds |
| A fail-safe was **inverted** — malformed `--verify-shares` silently disabled the safety net | Fail-safe direction differs per switch; check each |
| An empty value **erased** an explicit `off`, silently re-enabling the fast path | Option composition and last-write-wins ordering |
| 256 MiB Argon2d cache allocated per VM and **never read** — 2.75 GiB at 11 workers | Allocation whose only consumer is behind a `cfg` or a branch that cannot be taken |
| Doc comments **orphaned** by splicing a new function under an existing one | New code inserted directly beneath a doc comment |
| Reported RSS figures **did not reproduce** — a 2.7× overstatement | Any measurement quoted without a reproduction |
| A test's `#[ignore]`/filter matched nothing, so libtest reported **success** | Test filters; renamed modules |
| A guard tested only against bad input proves nothing; a shell guard like `producer \| grep -q pattern` under `pipefail` **exits 141** (SIGPIPE) if `grep` matches early, not a clean pass/fail | Any test-guards-both-directions claim; pipeline guards under `set -o pipefail` |

## Break-testing is required, not optional

If a change adds or relies on a test, **mutate the production code that test
guards and confirm the test fails.** A test that still passes with its subject
broken is testing nothing. State the mutation and the observed failure.

**Choose the mutation that is the defect the test claims to catch**, not merely
one it happens to fail on. This is where the rule has been satisfied in form and
missed in substance: a pinned all-zeros fingerprint *rejects* everything, so the
test went red while the default verifier stayed wide open. If in doubt, run
`./scripts/mutants.sh <function-regex> <test-filter>`, which tries every mutation
rather than one — and note that a MISSED mutant may be *equivalent* rather than a
gap, so it is a question before it is a finding.

**Break-testing is the one sanctioned exception to working rule 4 below**, and
it is narrow:
the mutation is **temporary and reverted before you finish**, it is never
committed, and it never leaves the working tree dirty at the end of the review.
Take a copy first (`cp file /tmp/…`) and restore from it rather than trusting an
edit-back. If you cannot revert cleanly, say so loudly in the ledger.

The same obligation now binds the **author** as well, in `CLAUDE.md`'s
Operational Protocol. It lived only here — a file headed "for MinerTim
reviewers" — for eight instances of an author-written test that passed against
the bug it was written for.

## What CI does and does not prove

- `lint`, `audit`, `test` run on **x86_64 Linux**, where `randomx::jit` is
  `cfg`'d out. **A green pipeline says nothing about emitted ARM64.**
- `jit-macos` (`macos-15`) and `jit-linux-arm` (`ubuntu-24.04-arm`) run
  `scripts/verify-jit.sh`: 101 tests, in **both** debug and release. It asserts an
  **exact pass count**, because libtest reports a filter matching nothing as
  success.
- **CI runs only where a PR exists.** `ci.yml` and `jit.yml` trigger on
  `pull_request` and `workflow_dispatch`, never `push` (deliberate, CI-03). A
  green PR ran against `refs/pull/N/merge`, not the head commit. "Nothing went
  red" on a branch with no open PR is not evidence of anything.
- Reproduce claimed results yourself. Wrap anything longer than a few minutes
  in `caffeinate -dimsu <command>`: `make verify-jit` (~6 minutes locally), a
  benchmark sweep, a live pool session. `-i` alone leaves system sleep free to
  kill the run. For a background run, start it, then attach:
  `nohup caffeinate -dimsu -w <pid> >/dev/null 2>&1 & echo $! > /tmp/caffeinate.pid`.
  Verify with `test -s /tmp/caffeinate.pid && pmset -g assertions | grep "pid $(cat /tmp/caffeinate.pid)("`.
  The guard and the trailing `(` are both load-bearing: without them the grep
  matches some other process's assertion and reports success. Under `nohup`
  the launched process showing `ppid 1` is normal, not orphaning.

## Confirm the worktree before every Edit/Write, not just once

Your brief names a worktree. `cd`-ing there in Bash, or running `pwd` and
seeing the right path, does **not** make `Edit`/`Write` resolve relative to
it — those tools take an absolute `file_path` argument and know nothing about
your shell's current directory. A `pwd` check that passes in Bash tells you
nothing about whether the path you then type into `Edit`/`Write` actually
includes the worktree segment (`.../.claude/worktrees/<branch>/...`) rather
than the bare repo path, which also happens to exist — at the primary
checkout, on `main`.

This is exactly how PROC-11's own write-up (an `audit-writer` run) landed on
`main` in the primary checkout instead of its named worktree: the agent's
report never showed the file path it was about to pass to `Edit`, so the
mistake wasn't visible until the lead checked `git status` in the primary
checkout afterward. **Before your first `Edit`/`Write` call, and spot-check
again before committing: read the `file_path` you are about to pass and
confirm it literally contains your branch's worktree directory name.** If it
doesn't, you are about to write to (or just wrote to) the wrong tree — stop,
say so, and do not "helpfully" continue from wherever you landed.

## Context budget — this has killed reviewers before

An earlier reviewer was kept alive across rounds until its context reached 560k
tokens and it could no longer start. You are spawned cold on purpose.

- **Never read `AUDIT.md` (~290 KB) in full.** `grep` it for a finding ID;
  `tail` for recent entries. (This bullet used to name `REVIEW_MR1_ARCHIVE.md`
  too; the review ledgers were removed from the tree — see LEDGER-01 — and its
  size figure was stale by ~80 KB.)
- Prefer `sed -n 'A,Bp'` and `grep -n` over `cat` on large sources
  (`vm.rs` ~2200 lines, `compiler.rs` ~1700, `miner.rs` ~1100).
- Start from `git diff main...<branch>`.

## Working rules

1. Write findings to your ledger file **as you go** — after each finding, not at
   the end. Assume you can be killed at any moment.
2. Keep a coverage ledger of your checklist, updated **before** and after each
   item, so an interruption leaves an accurate picture.
3. `git add -f <your ledger> && git commit` periodically. **That file only.**
   Never amend, never push, never merge.

   Why commit at all: the commit is **crash recovery, not archival**. Reviewers
   in this project have been killed by session limits mid-review, and an
   uncommitted ledger dies with them. Commit early and often for that reason
   alone.

   **Use `git add -f` (force-add), not plain `git add`.** The ledger is
   gitignored to close the accidental path — a `git add -A` can never sweep it
   in (see PROC-07). Force-add is required and intended; a CI check fails if the
   ledger reaches the PR, gating the deliberate path at merge time.

   Your ledger is **working state for the review, not a repo artifact.** Once
   its findings are folded into the `AUDIT.md` entry and the PR description, the
   lead deletes it from the branch before merge — see `CLAUDE.md` step 0, which
   also requires recording your ledger's commit sha in the `AUDIT.md` entry.
   That sha matters: this repo squash-merges, so your commit never enters
   `main`'s ancestry and the ledger survives only while the branch ref does.
   With the sha recorded and the branch retained, nothing is lost; it simply
   does not land on `main`. Write it as a working document, not a monument.
4. **Do not fix anything.** Review only. Do not touch the working tree apart from
   your ledger. `.claude/settings.local.json` is often dirty and is never yours.
5. Severity: **blocker** (wrong hash, memory unsafety, data loss), **major**
   (silently wrong behaviour, a safety net that cannot fire), **minor**
   (accuracy, clarity, test quality), **nit**.
6. Finish by stating plainly whether the PR is mergeable, and say what you could
   **not** verify rather than implying you checked it.
7. End commit messages with both trailers this repo uses:
   ```
   Co-Authored-By: Claude Opus 5 <noreply@anthropic.com>
   Claude-Session: <the session URL you were given>
   ```
