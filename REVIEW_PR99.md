# REVIEW PR #99 (PERF-04, #70) - jit-reviewer, cold, round 1. Head a5298d4, base 174e87a

## Coverage
1. Semantics: DONE, no defect. All 14 words pinned by the new encoder tests re-assembled with clang: match. x0 overwritten only by the last LDNP; x1 dead (mx consumed it); x2-x7 rewritten before any later read (x4 is prologue-only). mx update still precedes the dataset eors.
2. Bounds: DONE. imm7 signed, -512..504 correct; the only offsets are constants 0/16/32/48.
3. Preconditions: DONE. native_loop_applies unchanged.
4. Memory/ABI: DONE. x4-x7 caller-saved. W^X/icache untouched. Dataset built, then published through the cache Mutex; LDNP relaxes only address-dependency ordering, the lock acquire orders it.
5. FPCR: DONE, untouched.
6. Tests: DONE. 8 mutations in a scratch copy, release, filters jit:: native_loop dataset_nt (baseline 84 pass):
   default false RED(2); Jit setter no-op RED(2); VM setter no-op RED(1); compile ignores flag RED(2); base clobbered first RED(SIGSEGV); mx after dataset eor RED(7); STRM leaked into body JIT RED(4); RandomXVm::dataset_nt() getter constant true SURVIVED (84 pass).
7. make verify-jit: DONE, caffeinate, a5298d4: 101 debug + 101 release, GATE PASSED, exit 0.
Bench: logs recomputed. A/A and swapped-arm control NOT RUN: machine load average ~700 from unrelated work.

## Verdict
Code mergeable: no blocker, no major. Correct the records (M1-M5) before merge.

## Minor
- M1 AUDIT "One-thread results were null" / PR body "Single thread: no measurable difference": uses only the first 3 runs. 8 h logs, runs 1-127: 1-thread +1.76%, CI +1.68..+1.84, 125/127 positive. It falls to about 0 (+0.2 on average) from run 127, while arm A's 1-thread rate mostly stays normal (~585 H/s). So the gain depends on machine state. Neither fact is recorded.
- M2 AUDIT mutation line: the regex names JitCompiler::new, but cargo-mutants --list yields no mutant for it. 23/23 says nothing about the default; break-test (i) does.
- M3 AUDIT "the rebase added no Rust source": false, src/pool_connection.rs +104 lines (NET-18). src/randomx is unchanged, so mutation results carry; the 275-pass full suite predates it.
- M4 Stale/wrong: "+3, +2" from 95 is 100, six tests were added; "branch is not pushed" (AUDIT, CLAUDE.md, tasks); mutation run "pending" (AUDIT Not Established, CLAUDE.md, tasks) though AUDIT records it done; SHAs 136bf19/0be44d3/... and the 11-file stat are pre-rebase.
- M5 "127 quiet runs" (CLAUDE.md, tasks): run 1 was disturbed (3558 H/s, 42% spread). No numeric effect (+0.904 without it). AUDIT should also name the measured commit: the 8 h loop predates the default flip (emitters are identical).
- M6 No A/A control; arm A's VM is always allocated and warmed first. "Small and real" should say so.
- M7 +8/+22% in the xmrig PR body covers two tweaks, the other an early prefetch; AUDIT attributes it to LDNP/STRM alone.
## Nit
- DESIGN_JIT_NATIVE_LOOP.md steps 4 and 6 still describe 8x LDR and 3x PLDL1KEEP.
- bench print_sign comment "default mode's output is unchanged": its arm-B label changed.
- RandomXVm::dataset_nt() has no unit test (the bench's nt arms would catch a constant).

## Exclusion
Honest: disclosed, and it lowers the figure (0.90 vs 1.37). An outcome-blind filter (arm A >= 5100 H/s and spread <= 11%) keeps 124 runs, all <= 127: +0.896, CI +0.815..+0.977.
