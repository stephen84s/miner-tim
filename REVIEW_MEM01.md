# REVIEW_MEM01 — branch mem-01-seed-change, round 1

Reviewer: pr-reviewer (Opus 5.5), cold start. Commit under review: 41cde5e.
Base check: `git fetch origin`; merge-base == origin/main tip c799f83. Up to date.
Diff: src/miner.rs only (+453/-44). No jit/, vm.rs, benches/, workflows, Makefile,
scripts/ changes -> nothing to hand off to jit-reviewer / ci-reviewer.
No PR exists, so no CI has run on this branch; nothing here is CI evidence.

## Predictions (written before running anything)

- P1: worker_loop has no test; mutating `pipeline_ready = false` after rotation
  will not be caught by any test (pre-existing gap, now more consequential because
  the VM is fresh with zero pipeline_state).
- P2: no deadlock: nothing outside the worker holds the dataset Arc while blocking
  on the mutex; the 5 s bound is a pure latency cost.
- P3: a seed flip-back thrashes (one full rebuild per flip) exactly as before; no
  new two-resident window except via the 5 s timeout.
- P4: later-rotation JIT mmap failure is reported only by new_jit's error; the
  effective-state line is stale (documented, minor).
- P5: doc drift: `zeroed_for_test`'s doc says its only consumer is the verifier
  rotation test; now false.
- P6: the task ID MEM-01 already exists (test-suite RSS, GitLab #7) — collision.
- P7: the "13 -> 0" claim reproduces on the test, but the test runs on x86-style
  disarmed verifier forced armed; the real RSS claim is one run each, unestablished.

## Coverage ledger

| # | Item | State |
|---|------|-------|
| 1 | Correctness of the change | in progress |
| 2 | Silent failure | pending |
| 3 | Safety switches | pending |
| 4 | Tests / break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit accuracy | pending |
| 7 | Concurrency | pending |

## Break-tests (backup at scratchpad/miner.rs.orig, restored with cmp after each)

Baseline: `rtk proxy cargo test --release --lib miner::rotation_tests` -> 4 passed, 1 ignored.

- a. delete `*vm = None; verifier.release();` -> test 1 FAILED, `left: 12` (old
  ordering: 3 holders x 4 workers; slot already taken). Caught.
- b. delete `guard.take()`/`free_previous_dataset` -> test 1 FAILED (`left: 3`),
  test 3 FAILED. Caught.
- c. replace the `try_unwrap` loop with a bare `drop(previous)` (no wait) -> test 1
  FAILED 20/20 runs (old-dataset refs at build 1..9), test 3 FAILED 20/20. Caught,
  not flaky. Note: the test samples a `Weak` strong count, which cannot tell
  "freed on this thread before allocation" (the stated reason for `try_unwrap`)
  from "count reached zero on another thread mid-free". That sub-claim is unpinned;
  the code is right by reading.
- d. delete `new_vm.set_native_loop(native_loop)` -> test 4 FAILED on this aarch64
  Mac at the `--native-loop off did not reach the new VM` assert. On x86_64
  `native_loop_effective()` is constant false so that assert cannot fail there, and
  `miner::rotation_tests` is not in `scripts/verify-jit.sh`'s JIT_FILTERS. So in CI
  this mutation is caught NOWHERE. See F2.
- e. `set_enabled(verify_shares)` (drop the native_effective term) -> test 4 FAILED
  (`native_loop=false verify=true: verifier armed wrongly`). Fails on x86 too.
- f. `unwrap_or_else(PoisonError::into_inner)` -> `unwrap()` -> test 2 FAILED
  (4 panicked, expected 1). Caught.
- g. delete both `pipeline_ready = false;` in worker_loop -> all 18 `miner::` tests
  pass. Uncaught (prediction P1 confirmed). See F4.

All restores verified with `cmp` against the backup; `git status` shows only the ledger.

## Interleaving probe (temporary test, appended then removed; restore verified)

Stale caller: `get_or_generate_dataset` sequence W0 A -> W0,W1 B -> W2,W3 ask for A
(stale job) -> W2,W3 back to B, timeout 50 ms. Output:
`builds=4 first_wait=54.7ms two_B_resident=true (W0,W1 on B#1; W2,W3 on B#2: true)`.
See F1.

## Findings

### F1 (minor, pre-existing, not a regression) — a stale seed request evicts the newer dataset and leaves two copies of the same seed resident

`worker_loop` reads `job` once at the top of the iteration and passes
`job.seed_hash` to `rotate_to_seed`, which may block on the cache mutex for a full
build (~46 s). If the pool's seed changes again during that build (a seed change
during the startup build, or a flip-back), the blocked worker comes out asking for a
seed that is no longer current. `get_or_generate_dataset` then evicts the current
dataset, waits out the 5 s timeout because the workers mining it never release,
builds the stale seed, and then a second copy of the current seed. Probe above:
4 builds, two B datasets resident (W0/W1 on one, W2/W3 on the other) **until the
next epoch**, about 2.8 days. The old code does the same 4 builds and the same
split, so this is not a regression. The new code is loud about it (two 5 s-timeout
warnings), and peak residency is lower than before. But issue #69's invariant
("never two datasets resident") does not hold in this interleaving, so neither the
PR text nor `AUDIT.md` may state it unconditionally. Cheap fix, for the lead to
decide: re-read `pool.get_work()` after acquiring the lock, or before building in
`rotate_to_seed`, and skip the rotation if the seed is no longer current. The
trigger is rare: a seed change within one build window.

### F2 (minor) — the `--native-loop` switch's new per-rotation guard runs nowhere in CI

Rebuilding the VM on every rotation means `set_native_loop(native_loop)` is now the
only thing carrying `--native-loop off` to the mining VM. That flag is the escape
hatch the Withhold message tells users to use. Break-test d shows that the only
assertion catching its removal is effective only on aarch64. `miner::rotation_tests`
runs in CI only in the x86_64 `test` job, where the assertion is vacuous. Code is
correct today. The gap is regression protection. Fix options: add
`miner::rotation_tests::rotation_arms` to JIT_FILTERS and bump EXPECTED_PASSES, or
assert `!vm.uses_native_loop()` (test-only accessor, target-independent) when
`native_loop` is false. The second needs no CI change. Hand the CI side to
ci-reviewer if the first is chosen.

### F3 (nit, new failure mode documented) — a JIT allocation failure on a later rotation does not refresh the per-worker state line

`reinit` kept the JIT. `new_full` re-`mmap`s it on every rotation, so a MAP_JIT
failure can now first appear on rotation N>1. The verifier is correctly disarmed
(break-test e covers the arming term), and `new_jit` logs an error. But the
"native-loop JIT on | share verification on" line printed on the first rotation is
now stale, and the louder `native-loop JIT was requested but is NOT active` warn is
never emitted. The doc comment on `rotate_to_seed` says this honestly. Suggest
keying the report on a change in `native_effective` rather than on
`reported_effective_state`. The old JIT region is unmapped first: `JitMemory: Drop`
calls `platform::dealloc` -> `munmap`, and the old VM is dropped before the new
`new_full`. So there is no per-epoch leak.

### F4 (minor, pre-existing coverage gap, sharper now) — nothing tests the scratchpad re-prepare after a rotation

Break-test g: removing both `pipeline_ready = false` lines leaves every test green.
After this change, a missed reset would run the first `calculate_hash_pipelined` on a
freshly built VM with a zeroed `pipeline_state`/scratchpad. That gives a wrong hash for
that nonce, and the verifier would withhold it if it met target. Today it is
correct: a seed change always arrives on a new `Arc<Job>`, so line 667 resets, and
line 725 is effectively an equivalent mutant. Not a defect in this diff. Record it
as untested.
