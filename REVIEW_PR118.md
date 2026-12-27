# REVIEW PR #118 (BENCH-03), round 2: head b6201f6, base 0664fe9

Docs only: README.md, AUDIT.md, CLAUDE.md, tasks/. Round 1 ledger: `git show 21b7c6c:REVIEW_PR118.md`.
Scope: hashrate and speed-up claims fall under jit-reviewer by the agent files. Round 1 is recorded
as that reviewer; round 2 was assigned here and covers the round-1 fixes.

## Coverage
| Item | Result |
|---|---|
| 1 correctness of the fixes against sources | Done, see below |
| 2 silent failure | N/A: no source change |
| 3 safety switches | N/A: no source change |
| 4 tests | N/A: no tests changed, nothing to break |
| 5 resource use | N/A |
| 6 documentation and audit accuracy | Done: R1 minor, R2 nit |
| 7 concurrency | N/A |

## Checked
- Backup counts (python -I on results.jsonl): 133 timed units (rss excluded) starting from 14:05,
  68 not quiet, 55 of those with a backup sample. Exact. Last backup sample 19:00:05. 240 timed, 65 quiet.
- F1: 43.89% mid, 43.96% end, recomputed from the rss outputs. AUDIT, tasks/BENCH-03.md and the PR body agree.
- F2: fixed, no contradiction left in the paragraph.
- F3: README "live mining" labels match the DOC-05 entry (8 h live run).
- F4: added to README and AUDIT. measure-seed-rss.py builds with plain cargo; RUSTFLAGS unset here.
- F6 text in the review paragraph: 3,800 is 28% below 5,280 and 20% below 4,743. Correct.
- Review paragraph finding counts match the round-1 ledger. No REVIEW_ file tracked at b6201f6.
- origin/main 0664fe9 equals the merge-base after fetch.

## Findings
- R1 minor: AUDIT now says "Low Power Mode was read before and after, not sampled per unit."
  No "before" reading is recorded in the run logs, driver, RULES.txt or round-1 ledger. Round 1 has one
  reading after the sweep ("on AC now"), and it is 0 on AC today. Not traceable, not shown false.
  Cite the reading, or say only what was recorded. F5's fix introduced this sentence.
- R2 nit: README says "from a local build tuned to this chip" for the benchmark and startup figures only.
  DOC-05 records the live-mining rows as target-cpu=native too, so a reader may infer they are not.

## Not verified
- "Expectation sealed before spawn" and the reviewer tier: nothing in the repo records either before the review.
- jit-macos, jit-linux-arm, test and mutation CI still pending. audit and lint pass.
- Benchmarks not rerun.

## Follow-up for the lead
AUDIT entry needs a round 2 paragraph (tier, verdict, what round 1 missed, false positives) and this ledger's sha.

## Verdict
Mergeable once pending CI is green. No blocker, no major, one minor (R1), one nit (R2).
