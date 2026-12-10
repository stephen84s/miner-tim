# REVIEW_NET15 — branch net-15-fairness @ d773a1f (NET-15, #84), round 1

Reviewer: pr-reviewer (Opus 5.5), cold start. Diff: `git diff origin/main...HEAD`
(origin/main c799f83 == merge-base: branch is up to date).

Scope: test-only change in `src/pool_connection.rs` tls_tests + dev-dependency.
Nothing under `src/randomx/jit/`, `benches/`, workflows, Makefile, scripts:
no hand-off needed.

## Predictions (written before any break-test ran)

- P1: the probe does not mutate lock state: `unpark_filter` with all-Skip
  touches only the bucket WordLock; `fair_timeout` is consulted only when
  unparked_threads != 0. Expect: no perturbation.
- P2: a forced-unfair parking_lot_core lock fails the handoff assertion at
  iteration 0 on most runs.
- P3: plain `parking_lot::Mutex` passes the new test (equivalent mutant:
  the test thread holds the lock >= 1 ms while polling, so `FairTimeout`
  has expired and the unlock is fair). Same gap NET-07 already disclosed.
- P4: `std::sync::Mutex` shim now fails the "never parked" assertion, not
  the handoff one (implementer's claim 6).
- P5: no NET-15 AUDIT.md entry / task file on the branch yet: doc gap.
- P6: key soundness relies on `RawFairMutex(RawMutex)` being offset 0 without
  `#[repr(transparent)]` — true in practice, not guaranteed; fails loud.

## Coverage ledger

| # | Item | Status |
|---|------|--------|
| 1 | Correctness of change | in progress |
| 2 | Silent failure (probe perturbation) | in progress |
| 3 | Safety switches | n/a (test-only) |
| 4 | Tests / break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency / flake under load | pending |

## Findings

