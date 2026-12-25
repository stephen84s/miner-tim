# Review of PR #101 (PROC-12), round 1

Reviewer tier: Sonnet. Head `39d19f4`. `origin/main` is `39381be` (via `gh api`;
`git fetch` was refused by the sandbox), equal to the merge-base.

Lead's prediction, from the review brief (not yet in AUDIT or the task file):
"nits at most".

Hand-offs: none. No JIT, benchmark, CI or build files are in the diff.

## Coverage

| Item | Status |
|---|---|
| 1 Correctness of claims | done |
| 2 Silent failure | done (N2) |
| 3 Safety switches | n/a, no code |
| 4 Tests | n/a, no code or tests |
| 5 Resource use | done: agent bars mining and heavy load |
| 6 Docs and audit accuracy | done (M1, N1, N3) |
| 7 Concurrency | n/a |

## Findings

No blocker or major.

- **M1 (minor)** `product-manager.md`, "Before you propose a story" step 4:
  "implementable and testable in this repo on macOS aarch64 and in its CI".
  CI's full `cargo test` runs on x86_64 Linux only; the macOS job runs
  `verify-jit.sh`'s JIT-filtered tests only. So macOS-only runtime behaviour
  (sleep, battery, thermal, which "Whose stories" asks the agent to explore)
  has no CI test. Read strictly, the agent drops those stories, or else
  assumes coverage that does not exist. Suggest: testable on macOS locally,
  and say in the story when CI cannot exercise it.
- **N1 (nit)** `_shared-context.md` intro: the edit removed the "and" before
  "the scout" without adding a comma: "`break-tester`) the scout (...) and the
  `product-manager` alike".
- **N2 (nit)** step 2 uses `gh issue list --state all --limit 100`, which
  truncates silently past 100 (37 issues today). `--search <keyword>`, as
  `upstream-researcher` uses, avoids it.
- **N3 (nit)** AUDIT PROC-12: "does not file issues, decide scope or edit
  files. It has `Bash`, so that last limit is an instruction". Filing issues is
  also possible through `Bash` (`gh issue create`), so that limit is likewise
  only an instruction. The entry is not on `main`, so it can be edited in place.

## Process

The PROC-12 entry needs a `**Review (Sonnet, round 1): ...**` paragraph before
merge, with the prediction, result and this ledger's sha.

## Checked and correct

- AUDIT "Files" matches the six files in the diff.
- "`CLAUDE.md` says to write one when none fits": `CLAUDE.md:230`.
- Frontmatter matches `upstream-researcher` (tools, model, `omitClaudeMd`).
- Files the agent is told to read exist; "Not established" occurs in `AUDIT.md`.
- No agent list in `README.md` or `AGENTS.md` needs the new name.

## Not verified

CI (all six checks in progress when read). The agent was not run. The quoted
user request in the AUDIT entry.

## Verdict

Mergeable once CI is green and the review paragraph is added. M1 is worth a
one-line fix.
