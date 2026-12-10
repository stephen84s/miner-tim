# REVIEW_NET17 — net-17-failover, round 1

Reviewer: pr-reviewer (Opus tier). Branch `net-17-failover`, commits 9c25cb6, 1e9c887.
Base: merge-base == origin/main == fcfc772 (fetched 2026-12-11) — up to date. No PR, so no CI has run.
Scope: Makefile hunk handed to ci-reviewer (concurrent). No JIT/bench/workflow files touched.

## Predictions (written before testing)

- P1: no cross-pool share leak — `generation` check under the stream lock already covers it.
- P2: a pin + a CA-signed backup is accepted at startup and only fails during the outage.
- P3: `reconnect()` captures `wallet` once, so a long failover mid-donation logs into the backup with the donation wallet (self-corrects on the next rotation; pre-existing).
- P4: no task file / AUDIT entry / pre-review predictions on the branch.
- P5: tests of counter semantics can be passed by an off-by-one mutant (`<=`).

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness vs claim | in progress |
| 2 | Silent failure | pending |
| 3 | Switches / fail-safe / composition | pending |
| 4 | Tests (break-tests) | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency | pending |

## Findings
