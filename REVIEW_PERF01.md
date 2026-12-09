# Review: branch perf-01-dataset (issue #68), round 1

Reviewer tier: **Opus** (claude-opus-5-5), spawned cold. Scope: `src/randomx/superscalar.rs`,
`src/randomx/dataset.rs`, `src/randomx/tests.rs`. No `src/randomx/jit/`, `vm.rs`, `benches/`,
workflow, Makefile or scripts changes, so nothing is handed off — except that the issue
says any speed-up claim belongs to `jit-reviewer`; none is claimed (see item 6).

Base: `git fetch origin`; `origin/main` = 0307f78 = merge-base. Branch is up to date.
No PR exists, so no CI has run; nothing here is evidenced by CI.

## Predictions (written before running anything)

1. Some construction path bypasses `new` (Default + field edit, `pub imm32` mutation) — expect
   *no current* site, but a latent hazard because fields are `pub` and `reciprocal` is not.
2. Bit-identity will hold (the digest log and design are simple); KATs pass in debug and release.
3. The prefetch has no established gain; commit message does not say so.
4. No `AUDIT.md` entry yet; issue #68's acceptance criterion "dataset build time measured
   before/after, interleaved, n>=3" is likely not met as written.
5. Task ID `PERF-01` may collide with an existing task.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness / construction sites | in progress |
| 2 | Silent failure (debug_assert vs release) | pending |
| 3 | Safety switches | n/a (none touched) |
| 4 | Tests + break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / AUDIT / measurement | pending |
| 7 | Concurrency | pending |

## Findings

(as found)
