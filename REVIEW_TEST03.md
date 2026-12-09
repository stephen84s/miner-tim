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
| 6 | Differential tests genuinely different paths | done — new arm reaches interpreter (M5); BodyJit arm still distinct from native loop (M4) |
| 7 | make verify-jit 95/95 | done — 95 passed debug (558.9 s) + release (163.4 s), GATE PASSED, Darwin arm64 only |

## Findings

(as found)

### Baseline
`rtk proxy cargo test --release --lib native_loop_diff_tests`: 5 passed, 0 failed,
225 filtered out (195.75 s) on clean branch HEAD.

### Break-tests (release, all 5 diff tests each time; each mutant's
`git diff --stat src/` confirmed exactly one file changed, restored by `cp` from
a scratchpad copy)

- M1 (TEST-02's defect: `mov_imm64(X0, -(imm as u32 as i32))` + `add_reg`):
  new test FAILED, 4 existing ok. r[3] native 13688477218183675697 vs
  interpreter 13688477222478642993 — delta exactly 2^32. P1 confirmed.
- M2 (different defect: imm zero-extended, `ibc.imm & 0xFFFF_FFFF`): new test
  FAILED, 4 existing ok. Same wrong r[3] as M1 — both compute r - 2^31 instead
  of r + 2^31 — so a distinct code defect but the same observable.
- M3 (register-form ISUB_R operand swap, `sub_reg(dst, src, dst)` — not the
  planted imm form): new test FAILED (r-file diverges broadly), 4 existing ok.
  P2-adjacent but stronger than predicted: the new test is a whole-program
  interpreter differential for seed 5 (255 seed-derived slots + the plant), so
  it catches emitter defects in any instruction type seed 5 exercises, not only
  ISUB_R-imm. All four BodyJit tests MISSED a register-form ISUB_R defect —
  concrete evidence of the remaining gap (see F3).
- M4 (native-loop-only scaffolding: `emit_iteration_post` spMix2 uses
  read_reg2 twice): 3 existing (c1, matches_interpreter, full_program) + new
  test FAILED; zero_iterations ok (runs no iteration — expected). P3 confirmed:
  the refactored BodyJit arm still catches scaffolding defects, so the
  existing tests' arm is still a genuinely different path from the native loop.
- Restore verified: `diff -q` vs scratchpad originals and `git diff --quiet HEAD -- src` clean.

### Refactor equivalence (read)
`assert_paths_agree_with` now calls `assert_native_loop_matches(..,
Reference::BodyJit)` → `Some(JitCompiler::new().expect("jit"))` →
`ref_jit.as_mut()` = `Some(&mut jit)`, identical to the old
`Some(&mut ref_jit)`. Body of the comparison is unchanged (diff shows only the
ref_jit lines). All four existing callers unchanged. Equivalent.

### Interpreter arm (read)
`Reference::Interpreter` → jit `None` → `execute_vm_for_test(.., None, ..)` →
`execute_vm` → `execute_vm_inner` with `use_native_loop=false`, so
`native_loop_applies` is false and `jit_fn = None.map(..) = None` → the loop
calls `execute_bytecode`. No JIT is constructed on that side. Empirical
confirmation: M5 below.

### Slot-255 reasoning
CBRANCH target = `register_usage[creg]`, set from earlier indices only (< i),
so every branch is backward; slot 255 has no instruction after it, so it runs
exactly once per iteration, last, for every iteration count. Planting it
changes no earlier slot's decode (register_usage only affects later slots).
For iters=1, after slot 255 the tail XORs r with the same dataset item on both
sides (read address from pre-mix ma), which preserves inequality — the iters=1
case fails deterministically, independent of seed 5's other instructions (any
r[3] value gives (r+2^31) != (r-2^31) mod 2^64). iters 2,3 add nothing
load-bearing but cost little. Not fragile on seed choice. Observed delta
exactly 2^32 (M1).
- M5 (reference side: interpreter `IsubR` `wrapping_sub` -> `wrapping_add`
  in `execute_bytecode`): new test FAILED, 4 BodyJit tests ok. Empirical proof
  that `Reference::Interpreter` reaches `execute_bytecode`, and that the four
  existing tests never touch the interpreter at all.
- M6a (cost/feasibility of the follow-up: all four existing callers flipped to
  `Reference::Interpreter`, no mutation, release): 5/5 pass, 170.5 s libtest
  (vs 195.8 s baseline — within run-to-run noise; dataset init dominates).
  The interpreter agrees with the native loop bit-for-bit on seeds 0..,
  the c1 case and the 2048-iteration seed-11 program, FPCR included.
- M6b (flipped + M3): c1, matches_interpreter, full_program and the new test
  all FAIL. The flip closes the gap M3 demonstrated.
- M7 (debug cost of the flip, `native_loop_matches_interpreter_full_program`
  alone, one sample each, dataset init included): BodyJit 482.6 s,
  Interpreter 507.3 s — about +25 s (~5%) in debug for the 2048-iteration case.
  Single samples: indicative, not a measured interval.
- Tree restored after M5-M7: `diff -q` vs originals clean, `git diff --quiet HEAD -- src` clean.

## Findings (severity)

**F1 — minor. Docs still say the differential tests compare against the
interpreter; four of five do not.** The belief behind #78 survives in:
`CLAUDE.md:513` ("the native-loop differential tests against the
interpreter" — the branch edited line 512 and left this one), the
`tests.rs:1065` module banner ("differential test against the interpreter"),
the test names `native_loop_matches_interpreter{,_full_program}`, the comment
above the reference side ("the interpreter/body-JIT path"), and
`jit-reviewer.md` item 6. `scripts/verify-jit.sh:37-41` was corrected and is
now the only accurate description. Either fix the wording, or make it true
with F3.

**F2 — nit. Stale gate counts outside the branch's sweep.**
`PERF1_CRITERION.md:91` "92 tests" (stale since TEST-02, pre-existing);
`AIDLC_MIGRATION_PLAN_RESEARCH.md:483` "92-test exact count" (research doc).
`tasks/*.md` mentions of 92/94 are dated historical records and are correct
as such. Every live gate statement (verify-jit.sh, jit.yml x2, CLAUDE.md:512,
RELEASING.md, three agent files) reads 95; the breakdown
67+5+16+2+2+3 = 95 is right. The jit-reviewer brief this review was spawned
with said "92", while the branch's jit-reviewer.md says 95 (94 on main), so
the spawn prompt is stale, not the file.

**F3 — recommended follow-up (not blocking this change). Flip the four
existing cases to `Reference::Interpreter`.** Evidence: M3, a register-form
ISUB_R emitter defect, passes all four BodyJit tests and is caught only by
the new test, and only because seed 5 happens to contain register-form ISUB_R.
Any emitter defect for an instruction seed 5 doesn't exercise, or exercises
only harmlessly, is invisible to the whole native-loop module. Flipping the
four callers is a one-token change in `assert_paths_agree_with`. All pass
today (M6a), it catches M3 (M6b) and still catches scaffolding defects (the
interpreter shares nothing with either JIT, so it subsumes the BodyJit arm's
coverage of the loop scaffolding). Cost: no measurable release cost; about
+25 s debug on the 2048-iteration case (single sample). What you lose: you
can no longer tell "scaffolding" from "emitter" from which arm failed. Keep
one BodyJit case as an extra arm if that diagnosis matters. Same blindness,
out of scope: the share verifier compares two `emit_body` users (LIVE-01,
miner.rs).

**F4 — nit. The new test is broader than its doc comment says.** It is a
whole-program interpreter differential for seed 5 (M3 proves it), not only a
pin on slot 255. That is good, but a future failure in it may be an unrelated
emitter defect, not #326. One sentence in the doc comment would save the next
debugger time.

**Note — trailer.** `Co-Authored-By: Claude Opus 5.5` matches the attribution
the session's system reminder prescribes, and history has both Opus 5.5 (66)
and Sonnet 5.5 (38). It is not an error by the evidence available here.

## Predictions vs outcome
P1 confirmed. P2 confirmed (M2), and M3 showed more breadth than predicted.
P3 confirmed (M4). P4 confirmed (95/95 both profiles). P5 confirmed (F2; both pre-existing).

## Verdict
MERGEABLE. No blocker, no major. The new test does what it claims. It
catches TEST-02's mutation, a second imm-form defect, and a register-form
defect that all four existing tests miss. Its reference side is proven to be
the interpreter (M5). The refactor leaves the existing four cases
equivalent. No non-test line in src/ changed. Gate 95/95 debug and release on
Darwin arm64; jit-linux-arm has not run (no PR yet). F1 and F2 are wording
fixes. F3 is a cheap, strongly recommended follow-up that makes F1's wording
true.
