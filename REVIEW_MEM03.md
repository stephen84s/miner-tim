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

### Reproduced claims
- Suite (release, `rtk proxy cargo test --release`): lib 254 passed / 4 ignored, bin 25, cli 2. Matches the claim.
  The real-`build_dataset` test is `#[ignore]`, so the suite allocates no real 2 GiB dataset.
- "builds 4 -> 2": confirmed. With the `is_current` block disabled and the test's
  is_none/timing asserts removed, `a_stale_request_neither_evicts_nor_builds` reports
  `left: 4, right: 2`.

### Break-tests (each from a scratchpad copy; sha 4c71483 restored and checked after each)
- M1: production closure in worker_loop -> `|_seed| true`. **Survives** (rotation_tests 9 passed).
- M2: `is_current` block disabled. Caught by 3 tests (no_current_job..., a_stale_request_neither...,
  workers_holding_a_stale_job...).
- M3: evict (`guard.take()` + free) before the `is_current` refusal. Caught by 2 tests.
- M4: `is_current` checked before the cache-hit test. Caught by a_stale_request_for_the_cached_seed_is_still_served.
- M5 / M5b / M5c: keep the old-seed VM across rotate_to_seed (always, or only on the None path).
  All caught, but only by the pre-existing MEM-02 test `the_old_dataset_is_freed_before_the_new_one_is_built`
  (any VM kept across the cache-lock wait holds the old dataset). None of the new tests fails.

### F1 (minor): the fix's only production hook and the guard it now depends on are unguarded
worker_loop has no test caller (only `start` at miner.rs:273). M1 survives. The same applies to
`let ... else { continue }` and to `|| vm.is_none()` in the rotation condition.
`|| vm.is_none()` is now load-bearing for the first time. Before this change `rotate_to_seed`
always left `vm = Some`, so the clause mattered only at startup, where `current_key` is empty
and the seed test fires anyway. Interleaving that reaches it now:
1. worker on A (current_key = A) reads a job on B;
2. rotate_to_seed drops the VM and releases the verifier;
3. the pool flips back to A before this worker gets the cache lock;
4. B misses, is_current(B) is false, returns None, `continue`;
5. next iteration: job seed A == current_key, vm is None -> only `vm.is_none()` forces the rotation.
Drop the clause and `vm.as_mut().unwrap()` panics. The dead worker is noticed only at `stop()`
(the join logs "Worker thread panicked"). Until then the result is a silent hashrate loss, not a
wrong hash. `rotate_like_worker_loop` is a hand-written mirror of the loop, not the loop, so it
cannot catch drift. Suggest: a comment on the clause saying it is load-bearing after a None, or
lift the rotation decision into a testable fn.

### F2 (nit, test quality): the new "no VM left behind" assertions are vacuous where used
In `workers_holding_a_stale_job_end_on_the_one_current_dataset`, stale workers set `w.vm = None`
and `w.verifier.release()` before calling `rotate_like_worker_loop`. So
`assert!(w.vm.is_none())` / `!has_cached_vm()` on the None branch cannot fail there. The defect
class is still caught by the MEM-02 test (M5*), and a kept VM would not be a wrong hash anyway:
current_key is not advanced on None, so a kept VM still matches current_key. Coverage is
mislabelled, not missing.

### F3 (nit): the log line is inaccurate when there is no job
"the pool has moved off the seed this job needs" also fires when get_work() is None
(reconnect, donation relogin drain, an algo-withdrawn job). Suggest "is no longer on (or has
no job for) this seed".
