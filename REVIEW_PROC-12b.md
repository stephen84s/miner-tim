# Review of PR #101 (PROC-12), round 2

Reviewer tier: Sonnet. Head `4d907b1`. `origin/main` is `39381be` (confirmed
with `git ls-remote`; equal to the merge-base).

Hand-offs: none. No JIT, benchmark, CI or build files are in the diff.

## Coverage

| Item | Status |
|---|---|
| 1 Correctness of round 1 fixes | done (R1) |
| 2 Silent failure | done: limit 500, 37 issues today |
| 3, 4, 7 Switches, tests, concurrency | n/a, documentation only |
| 5 Resource use | n/a |
| 6 Docs and audit accuracy | done (R1, R2) |

## Findings

- **R1 (minor)** `AUDIT.md`, PROC-12 "Behaviour": "it does not file issues,
  decide scope or edit files. It has `Bash`, so the last two limits are
  instructions". The last two are "decide scope" and "edit files", so filing
  issues, the subject of round 1's N3, is still left out, which implies it is
  enforced. It is not (`gh issue create` runs through `Bash`). The paragraph
  below then records N3 as addressed. Fix: "so all three limits are
  instructions". The entry is not on `main`; edit in place.
- **R2 (nit)** The round 1 review paragraph does not say what the review
  missed, which `CLAUDE.md` asks each one to name. "Missed: nothing known so far"
  would do.

- **R3 (nit)** Same paragraph: "required stories to be testable in macOS CI,
  which cannot run the full suite". The old text said "on macOS aarch64 and in
  its CI", not "macOS CI", and the macOS job does not run the full suite rather
  than cannot. Fix: "required stories to be testable in CI as well as on
  macOS, but the full suite runs only on x86_64 Linux and the macOS job runs
  only the JIT gate".

## Checked and correct

- M1: `ci.yml` runs `cargo test --release` only on `ubuntu-24.04`; `jit-macos`
  runs only `make verify-jit`. The new step 4 is accurate.
- N1: fixed. N2: `--limit 500`; 37 issues.
- `tasks/PROC-12.md` "both by instruction" is accurate.
- `git show 9dae571:REVIEW_PROC-12.md` resolves; R3 aside, the paragraph's account of
  round 1 matches it. `AUDIT.md` "Files" matches the six files in the diff.
- The donation behaviour the agent may not change exists (`src/donate.rs`).
  `CLAUDE.md:231` says to write an agent when none fits.
- PR body matches the diff. Ledger `REVIEW_PROC-12.md` is gone from the tree.

## Not verified

CI: the four checks listed for `4d907b1` were pending; no JIT jobs were listed.
The quoted user request. The agent was not run.

## Verdict

No blocker or major. Mergeable after R1 (one phrase; R2 and R3 optional), once CI is green, this
round is recorded in `AUDIT.md` and this ledger is removed.
