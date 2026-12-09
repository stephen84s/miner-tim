# REVIEW_TEST03 — jit-reviewer, round 1

Branch `test-03-native-isubr` (TEST-03, issue #78), commits b5550fe + f76d329 on
main 0307f78. `git fetch`: origin/main still 0307f78 (main has not moved).
Worktree path checked: `.claude/worktrees/test-03-native-isubr`.

## Tier / predictions (sealed before running anything)

- Tier: test-only change to the JIT gate; wrong-hash risk from the change itself
  is nil (no production line), the risk is a test that proves less than claimed.
- Predictions: (P1) break-test with 32-bit negation reproduces: new test fails,
  4 existing pass. (P2) a second, non-TEST-02 mutation of emit_isub_r imm path
  (e.g. ADD instead of SUB) is also caught by the new test only. (P3) a mutation
  of the native-loop *scaffolding* only (not emit_*) is caught by the existing
  tests. (P4) gate 95/95 both profiles. (P5) at least one stale 92/94 count
  remains in a non-historical doc.

## Coverage ledger

| # | Item | Status |
|---|------|--------|
| 1 | Semantics of changed emitted instructions | N/A — no emitter line changed (diff verified: only src/randomx/tests.rs under src/) |
| 2 | Range/bounds asserts | N/A — none changed |
| 3 | native_loop_applies single definition | unchanged; test reference path confirmed below |
| 4 | Memory/ABI, W^X, cache maintenance | N/A — untouched |
| 5 | FPCR | unchanged; helper still resets FPCR before each side |
| 6 | Differential tests genuinely different paths | in progress |
| 7 | make verify-jit 95/95 | pending |

## Findings

(as found)
