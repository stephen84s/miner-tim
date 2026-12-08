# REVIEW_TEST02 — jit-reviewer, round 1

Branch `test-02-isubr` (issue #71, TEST-02), diff `origin/main...HEAD`
(e5ec379, 076c6b0). Worktree `.claude/worktrees/test-02-isubr`.

## Coverage ledger

| # | Item | Status |
|---|------|--------|
| 0 | Upstream vector byte-for-byte vs tests.cpp @9d3e606 | done — matches |
| 1 | Emitted-instruction semantics (emit_isub_r imm path, mov_imm64 for 0xFFFFFFFF80000000) | done — no prod change; encoding traced |
| 2 | Range/bounds asserts | n/a — none touched |
| 3 | native_loop_applies — no 5th condition | done — untouched |
| 4 | Memory / ABI / W^X / cache maintenance | n/a — untouched |
| 5 | FPCR / CFROUND | n/a — untouched |
| 6 | Differential/KAT arms genuinely different paths | done (see F-notes) |
| 7 | make verify-jit 94, debug + release; filters vs --list | done — GATE PASSED Darwin arm64, debug 94 passed (583 s), release 94 passed (241 s), 1 ignored each |
| B | Independent break-tests | done — both new tests fail, only they fail |
| X | No non-test line in src/randomx/jit/ changed | done — 12 added lines, all inside compiler.rs `mod tests`; 0 removed lines in src/ |

## Findings

### Upstream vector (item 0)
Fetched `src/tests/tests.cpp` at 9d3e606b3b (gh api). test_f is lines
1016-1030. `key_u` first 31 bytes == test's key hex (compared). Upstream
`initCache` is `randomx_init_cache(cache, key, N - 1)` with N = sizeof(char[32])
= 32, so it hashes exactly 31 bytes — the dropped byte is dropped by the
template's `N - 1`, not by `strlen` (doc comment says "strlen-based helper";
inaccurate wording, outcome identical — nit N1). Input hex and expected hash
identical (cmp of extracted literals). test_f runs as "1f (interpreter)" and
"2f (compiler)" only on the non-V2 VMs; the expected hash is not
V2-conditional, so naming the test `_v1_` is correct.

### Paths (item 6)
- `vm::calculate_hash` -> `calculate_hash_versioned` passes `jit = None`: pure
  interpreter. Genuine.
- `RandomXVm::new` light: `dataset: None` -> `native_loop_applies` false ->
  body JIT (`jit.compile` + `get_fn`) when `new_jit()` succeeded. If MAP_JIT
  allocation fails it silently becomes the interpreter and the test still
  passes (known GitLab #4 shape; the gate's `full_mode_v1_vm_reports_the_native_loop_effective`
  covers allocation globally). Minor M1: the KAT's "(body JIT on aarch64)"
  label is not asserted by the test itself.
- Native loop: not exercised by either new test (light mode cannot reach it;
  unit test calls `compile`). It shares `emit_body -> emit_instruction ->
  emit_isub_r` (compiler.rs:810), so the same bytes are emitted — coverage by
  construction, not by test. The change makes no native-loop claim. Info I1.

### Encoding (item 1)
emit_isub_r imm path: `mov_imm64(X0, imm); sub_reg(dst, dst, X0)` (64-bit).
mov_imm64(0xFFFF_FFFF_8000_0000): inv=0x7FFF_FFFF, inv_nz=2 < nz=3 -> MOVN
x0,#0xFFFF (x0=0xFFFF_FFFF_FFFF_0000), MOVK x0,#0x8000,lsl16 ->
0xFFFF_FFFF_8000_0000. Correct. Decoder (vm.rs:613-619) sign-extends imm32
via `x as i32 as i64 as u64`, so the unit test's imm is what real decoding
produces.

### Gate count (item 7, --list)
`rtk proxy cargo test --release --locked --lib -- --list`: per filter
randomx::jit:: 67, native_loop_diff_tests:: 4, full_hash_tests:: 17 (1 of
them `#[ignore]` = test_full_mode_matches_light_mode, per `--list --ignored`),
full_hash_v2_tests:: 2, v2_jit_tests:: 2, randomx::vm::native_loop 3. Filters
are disjoint prefixes. 67+4+16+2+2+3 = 94 = EXPECTED_PASSES. Both new tests
present in the list under the expected paths. Script comment counts updated
consistently.

### Break-test B (independent reproduction)
Mutation: emit_isub_r imm path -> `mov_imm64(X0, ((imm as i32).wrapping_neg()
as i64) as u64); add_reg(dst,dst,X0)`. This is exactly upstream #326's
defect: equivalent to the correct code for every imm except i32::MIN, so it is
the defect the tests claim to catch, not a broader breakage.
Result (release): test_jit_isub_r_imm_i32_min FAILED (left
18446744071562068068, right 2147483748); test_full_hash_v1_isub_r_imm_i32_min
FAILED at tests.rs:434 on the "RandomXVm light mode (body JIT on aarch64)"
assert — i.e. the interpreter arm passed and the JIT arm failed, proving the
KAT does reach the edge case through the body JIT. Pre-existing
test_jit_isub_r, test_jit_isub_r_imm passed.
Whole gate filter set under the mutation: 114 passed, 2 failed — **only the
two new tests catch it**; no pre-existing KAT/diff test did. So the change
closes a real gap. Source restored from a scratch copy; `git status` clean.

### Gate (item 7, reproduced)
`caffeinate -dimsu make verify-jit` on the clean branch head (rustc 1.97.1,
Darwin arm64): `verify-jit: OK — debug profile ... 94 passed`, `OK — release
profile ... 94 passed`, `GATE PASSED on Darwin arm64 — 94 tests, debug +
release`, exit 0. jit-linux-arm NOT run (no PR, no CI).

### Interpreter-arm break-test
Mutated `execute_bytecode` IsubR imm path to upstream's 32-bit-negate-and-add.
KAT FAILED at tests.rs:432 with message "interpreter". Both arms of the KAT
can fail independently. vm.rs restored from scratch copy; tree clean.

### mutants.sh (reproduced, but weak evidence) — minor M2
`./scripts/mutants.sh emit_isub_r isub_r_imm` -> 4 caught. The 4 mutants are
`replace emit_isub_r with ()` and `<` -> `==`/`>`/`<=` on the src test. All
are generic; the filter `isub_r_imm` also matches the pre-existing
`test_jit_isub_r_imm` (imm=30), which kills all of them on its own. So "4
caught" says nothing about the i32::MIN edge case. cargo-mutants does not
generate the #326 mutation. The hand break-test above is the real evidence.
Do not cite the mutants number as evidence for this change.

### Issue #71 vs delivered
- "explicit-bytecode JIT unit test ... compared against the interpreter":
  the unit test compares against the constant `100 + 0x8000_0000`, not
  `execute_bytecode`. The constant is computed independently and is correct,
  so this is arguably stronger. Nit N2: wording mismatch only.
- "covers the native loop's emitter too, since it shares emit_body": TRUE
  as a statement about the emitter (compiler.rs:810 `compile_native_loop` ->
  `emit_body` -> `emit_instruction` -> `emit_isub_r`). NOT exercised: no test
  runs ISUB_R imm=i32::MIN through the native loop (the mutation run showed no
  native_loop_diff_tests case catches it). The default mining path is
  protected by shared code, not by a test. Minor M3, not an acceptance gap.
  Suggested follow-up: one injected IsubR src=8 imm=0xFFFF_FFFF_8000_0000
  case in native_loop_diff_tests (no 2 GiB dataset needed).

## Findings summary
- N1 (nit): KAT doc comment says upstream's "strlen-based helper" drops the
  32nd byte. Upstream's `initCache` uses template `N - 1` (sizeof) and the
  upstream comment says "last byte is ignored by initCache". Outcome is the
  same, the wording is wrong.
- N2 (nit): unit test checks a constant, issue said "compared against the
  interpreter". Fine as-is.
- M1 (minor): the KAT's light-mode arm is labeled "body JIT on aarch64" but
  does not assert the JIT allocated. On a MAP_JIT failure it silently runs
  the interpreter and passes. Mitigated gate-wide by
  `full_mode_v1_vm_reports_the_native_loop_effective`.
- M2 (minor, evidence): the mutants.sh "4 caught" result does not test the
  edge case (see above).
- M3 (minor): native-loop coverage comes from shared code, not from a test.
- Process nit: the implementer's commits (and this ledger's) lack the
  `Claude-Session:` trailer from working rule 7. No session URL was given to
  this reviewer.
- Ignored artifacts `mutants.out/` and `mutants.out.old/` in the worktree
  (gitignored). My run wrote `mutants.out/`.

## Verdict
**Mergeable. No blockers, no majors.** Test-only plus gate count. Upstream
vector verified byte-for-byte. Both new tests fail on the exact #326 defect,
and only they do. Both KAT arms are independently breakable. 94/94 in debug
and release.
Not verified: jit-linux-arm (no CI run); native-loop execution of the edge
case; Linux aarch64 at all.
