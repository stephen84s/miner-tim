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
| 7 | make verify-jit 94, debug + release; filters vs --list | --list done (67+4+16+2+2+3=94); verify-jit running |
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
