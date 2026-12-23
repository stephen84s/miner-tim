# REVIEW PR #99 (PERF-04, #70) - jit-reviewer, cold, round 1. Head a5298d4, base 174e87a

## Coverage
1. Emitted semantics: DONE, no defect. 14 words assembled with clang, all match. x0 overwritten only by last LDNP; x1 dead (mx consumed), x2-x7 rewritten before any later read (x4 prologue-only).
2. Bounds: DONE. imm7 signed -512..504 correct; offsets are constants 0/16/32/48.
3. Preconditions: DONE. native_loop_applies unchanged; nt is a style, not a precondition.
4. Memory/ABI: x4-x7 caller-saved. W^X/icache untouched. Dataset publication: in progress.
5. FPCR: untouched.
6. Differential tests / break-tests: in progress (in a scratch copy).
7. make verify-jit: in progress.
Bench: logs recomputed; A/A control: in progress.

## Findings so far
- AUDIT "One-thread results were null" is contradicted by the lead's own 8 h logs (runs 1-127: +1.76%, CI +1.68..+1.84, 125/127 positive).
- AUDIT "+3 ... +2" = 100, not 101; six tests were added.
- AUDIT "the rebase added no Rust source" false: src/pool_connection.rs (+104).
- Stale: "not pushed", mutation "pending" (AUDIT Not Established, tasks, CLAUDE.md), pre-rebase SHAs and stat.
- xmrig +8/+22% covers two tweaks per PR body (early prefetch too).
- Run 1 of the "127 quiet runs" was disturbed (3558 H/s, 42% spread); no effect on headline (+0.904 without).
