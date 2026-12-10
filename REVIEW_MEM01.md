# REVIEW_MEM01 — branch mem-01-seed-change, round 1

Reviewer: pr-reviewer (Opus 5.5), cold start. Commit under review: 41cde5e.
Base check: `git fetch origin`; merge-base == origin/main tip c799f83. Up to date.
Diff: src/miner.rs only (+453/-44). No jit/, vm.rs, benches/, workflows, Makefile,
scripts/ changes -> nothing to hand off to jit-reviewer / ci-reviewer.
No PR exists, so no CI has run on this branch; nothing here is CI evidence.

## Predictions (written before running anything)

- P1: worker_loop has no test; mutating `pipeline_ready = false` after rotation
  will not be caught by any test (pre-existing gap, now more consequential because
  the VM is fresh with zero pipeline_state).
- P2: no deadlock: nothing outside the worker holds the dataset Arc while blocking
  on the mutex; the 5 s bound is a pure latency cost.
- P3: a seed flip-back thrashes (one full rebuild per flip) exactly as before; no
  new two-resident window except via the 5 s timeout.
- P4: later-rotation JIT mmap failure is reported only by new_jit's error; the
  effective-state line is stale (documented, minor).
- P5: doc drift: `zeroed_for_test`'s doc says its only consumer is the verifier
  rotation test; now false.
- P6: the task ID MEM-01 already exists (test-suite RSS, GitLab #7) — collision.
- P7: the "13 -> 0" claim reproduces on the test, but the test runs on x86-style
  disarmed verifier forced armed; the real RSS claim is one run each, unestablished.

## Coverage ledger

| # | Item | State |
|---|------|-------|
| 1 | Correctness of the change | in progress |
| 2 | Silent failure | pending |
| 3 | Safety switches | pending |
| 4 | Tests / break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit accuracy | pending |
| 7 | Concurrency | pending |

## Findings

(as found)
