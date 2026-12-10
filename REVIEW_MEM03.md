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
| 1 | Correctness | done: no hashing without a VM for the job's seed; see Notes |
| 2 | Silent failure | done: F1 (a dead worker is visible only at stop()), F3 |
| 3 | Switches | done: not touched; verifier re-armed on every successful rotation |
| 4 | Tests / break-tests | done: M1-M5c, mutants 10 caught / 2 unviable reproduced; F1, F2 |
| 5 | Resources | done: no new allocation; the None path holds no dataset |
| 6 | Docs / audit | done: no AUDIT entry or task file yet (pre-PR); F3 |
| 7 | Concurrency | done: no lock inversion, no spin, no thrash; see Notes |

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

### Mutation run (reproduced)
`./scripts/mutants.sh 'get_or_generate_dataset|job_is_on_seed|rotate_to_seed' rotation_tests`:
12 mutants, 10 caught, 2 unviable. This matches the claim. The two unviable mutants are
`get_or_generate_dataset -> Some(Arc::new(Default::default()))` (T has no Default) and `&&`->`||`
in the let-chain. They are not the `?` or the let-else. The scope does not include worker_loop,
so M1 is outside what this run can see. `mutants.out/` (gitignored) was left by this run.

Clippy: `cargo clippy --all-targets -- -D warnings` clean.

## Notes (checked, not findings)
- **After a None.** rotate_to_seed sets `*vm = None` and calls `verifier.release()` before the
  lookup. On None, `current_key` is not advanced. The next iteration rotates because of
  `vm.is_none()` (F1). It resets pipeline_ready (`= false`) on success. New-job blobs are reset
  by `is_new_job`, and `nonce` continues as before (not reset per job, which is pre-existing). The verifier keeps
  its old `enabled` flag with no dataset. That is harmless only because no hash can run before
  a successful rotation, which calls `rekey` + `set_enabled`.
- **Spin.** The None path has no sleep. It converges because the next top-of-loop `get_work`
  returns the job the predicate just saw (or a newer one). It can repeat only if the pool's job
  changes between two adjacent reads every time. With no job, the loop idles at 100 ms.
- **Thrash.** A refused request evicts nothing, so a refusal never forces a rebuild. Builds
  happen only for the seed that is current under the lock.
- **Lock order.** `is_current` takes `current_job` while holding the cache lock. Every
  `current_job` lock in pool_connection.rs (lines 835, 846, 1266, 1334, 1393, 1427) is a short
  assignment or clone that calls nothing in miner code. Nothing outside the workers touches
  the cache: stats and stop() never lock it. No inversion.
- **Poisoned `current_job`.** `get_work` returns None, so the predicate is always false. The
  top-of-loop read idles too. Pre-existing.
- **Donation.** `relogin_as` uses the same PoolConnection, so the predicate follows the
  donation pool's seed. The relogin drain (`current_job = None`) makes misses refuse and idle.
  Two full builds per slice when the donation pool is on another seed is pre-existing (MEM-02
  behaviour) and only possible near a seed-epoch boundary. Out of scope.
- **Flip-backs.** A->B->A: A is current, so it evicts B and builds A (tested). Workers still
  on B jobs then miss, are refused, re-read and hit A.
- **Wrong hashes.** VM, dataset and job seed always agree. `new_full(seed_hash, dataset)` gets a
  dataset for `seed_hash` from a hit or a build, and `current_key = job.seed_hash`. A stale hit
  mines at most one hash on a stale job with correct hashes, which is pre-existing.
- **stop().** No new blocking. A None returns to the `mining_active` check at once.
- Not verified: worker_loop end-to-end (no harness), live seed rotation against a pool, CI
  (there is no PR, so CI has not run), x86_64 behaviour beyond this aarch64 host.

## Predictions vs result
P1 confirmed (M1 survives). P2 confirmed: no VM-less hashing, but only through the `vm.is_none()`
clause (F1). P3 confirmed. P4 confirmed: no AUDIT.md entry, no tasks/MEM-03.md, and no
pre-review predictions from the author. Expected pre-PR. The lead must add them.

## Verdict
**Mergeable**, with F1 (minor) and F2/F3 (nits) recommended but not blocking. No wrong-hash,
memory-safety or deadlock path found. Before merge: the AUDIT.md entry and the task file, a
review paragraph naming this tier (Opus, round 1), and a CI run once a PR exists.

## Addendum
- M6 (run): removed `|| vm.is_none()` from worker_loop's rotation condition. **Survives**
  (rotation_tests 9 passed). This turns F1's reasoning into an observation. Restored; sha 4c71483 re-checked.
- Item 6, doc-comment orphan check: `job_is_on_seed` was inserted above
  `#[allow(clippy::too_many_arguments)] fn worker_loop`. worker_loop had no doc comment, so
  nothing was orphaned. The doc comments of rotate_to_seed and get_or_generate_dataset still
  sit on their functions.
- `mutants.out/` (from this reviewer's run) removed. Tree clean apart from this ledger.
- Verdict refined: mergeable **conditional on** a PR with green CI (x86_64 runs of the new
  strong-count/timing assertions are unobserved), plus the AUDIT.md entry and task file.
