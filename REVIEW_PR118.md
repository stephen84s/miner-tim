# REVIEW PR #118 (BENCH-03), round 3: head a68ff36, base 0664fe9

Scope: `git show a68ff36` only (round-2 fixes plus ledger removal). Docs only.
Speed claims are jit-reviewer territory; this round was assigned here. Round 2: `git show b55f856:REVIEW_PR118.md`.

## Coverage
| Item | Result |
|---|---|
| 1 correctness of the fixes | Done: R1, R2 |
| 2 silent failure | N/A: no source change |
| 3 safety switches | N/A |
| 4 tests | N/A: none changed, nothing to break |
| 5 resource use | N/A |
| 6 documentation and audit accuracy | Done: R1 minor, R2 minor, R3 nit |
| 7 concurrency | N/A |

## Findings
- R1 minor, fix before merge: AUDIT.md:10151 "read once, at 19:07 during the final memory block" is false.
  results.jsonl samples (local time): nt-aa cycle 59 ended 19:06:53; nt-ab cycle 59 ran 19:07:23 to
  19:09:49; rss end ran 19:10:19 to 19:22:51. 19:07 is before the memory block, in the last benchmark
  cycle (cooldown or the start of its last unit; minute precision cannot say which).
- R2 minor, same sentence: "read once" does not hold. The round 1 ledger (21b7c6c, line 19) records its own
  reading, "lowpowermode 0 on AC now", after the sweep. The round 2 paragraph's "when one reading exists"
  repeats this: round 2 knew of round 1's reading, not the 19:07 one.
  Suggested: "Low Power Mode was not sampled per unit. It read off at 19:07, about three minutes before the
  final memory block, and off again when the round 1 reviewer checked after the sweep."
  This sentence has now been wrong in two consecutive fixes; check the replacement against results.jsonl.
- R3 nit: README.md:276-280 is wrapped unevenly.

## Checked and holds
- README "benchmark, startup and live-mining figures all come from builds tuned to this chip": DOC-05 records
  the 8 h live run (peak and mean) as target-cpu=native; the sweep's builds and measure-seed-rss.py use the
  repo config with RUSTFLAGS not set by the driver. Release is apple-m1 (Makefile dist).
- AUDIT round 2 paragraph: verdict, counts, tier, ledger sha and false positives match the round 2 ledger.
- The edited AUDIT entry is not on origin/main, so editing in place is allowed.
- No REVIEW_ file tracked at a68ff36.
- ls-remote over https: main is 0664fe9 (equals merge-base), branch is a68ff36. `git fetch` itself failed (sandbox).

## Not verified
- The 19:07 time and the "off" value: lead's report; run.py never samples Low Power Mode.
- CI status and PR body (`gh` failed on TLS in the sandbox).
- "No expectation was sealed" (nothing in the repo records it either way). Benchmarks not rerun.

## Follow-up for the lead
Add a round 3 paragraph to the AUDIT entry with this ledger's sha; delete this file before merge.

## Verdict
No blocker, no major, two minor (both one sentence), one nit. Mergeable after that sentence is corrected
and CI is green.
