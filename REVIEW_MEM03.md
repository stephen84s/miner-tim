# Review: MEM-03 (issue #90), branch mem-03-stale-seed, round 1

Reviewer: pr-reviewer (Opus tier). Subject commit e828b76. Base fcfc772 = origin/main tip
at review time (fetched; merge-base equals origin/main). No PR, so no CI has run.

Scope: diff touches only `src/miner.rs` (dataset cache / worker loop). No JIT, emitter,
benches, workflows, Makefile or scripts. Nothing to hand off.

## Predictions (written before testing)

- P1: worker_loop's `continue` after None is untested; mutating the production `is_current`
  closure to `|_| true` will survive every test.
- P2: no hashing with vm=None is possible (rotation condition includes `vm.is_none()`).
- P3: no lock-order inversion: pool never takes the cache lock.
- P4: no AUDIT.md entry / task file yet; no recorded predictions.

## Coverage ledger

| # | Item | State |
|---|------|-------|
| 1 | Correctness | in progress |
| 2 | Silent failure | pending |
| 3 | Switches | pending |
| 4 | Tests / break-tests | pending |
| 5 | Resources | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency | pending |

## Findings
