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
| 1 | Correctness of the change | done: diff matches claims; F1 (pre-existing), F4 |
| 2 | Silent failure | done: timeout warns; JIT failure logs; F3, F7 |
| 3 | Safety switches | done: native_loop reaches every VM (d), arming re-derived (e); F2 CI gap |
| 4 | Tests / break-tests | done: a-g; 6 of 7 caught locally, g uncaught; d uncaught in CI |
| 5 | Resource use | done: old JIT munmapped before new mmap; no new allocation; F6 |
| 6 | Docs / audit accuracy | done: F5, F6, F8 |
| 7 | Concurrency | done: no deadlock found; stop() during wait OK; F1 interleaving |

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
split, so this is not a regression. **That comparison comes from reading the old code. It was
not run**: the probe exercised only the new `get_or_generate_dataset`. The new code is loud about it (two 5 s-timeout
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

### F5 (minor, process) — the task ID `MEM-01` is already taken

`tasks/MEM-01.md`, `tasks/README.md:24` and `AUDIT.md:3196` already record MEM-01 as
the completed "Test-suite peak RSS (GitLab #7)". The branch, its commit subject and
the brief reuse that ID for issue #69. `grep MEM-01` will then mix two unrelated
records, and CI-02's text cites "MEM-01" for the `RUST_TEST_THREADS=3` decision.
Lead to renumber (MEM-02?) before the AUDIT entry or task file is written.

### F6 (nit) — `RandomXDataset::zeroed_for_test`'s doc is now false

dataset.rs:194 says "Its only consumer is `ShareVerifier`'s seed-rotation test". It
now has a second consumer, `miner::rotation_tests::cheap_build`, which uses it as a
stand-in for *both* seeds' datasets rather than as "a second dataset distinguishable
from the real one". Resource note: test 1 hashes once per worker against a zeroed
dataset. Pages touched become resident, bounded by about 16k item reads x 16 KiB.
All workers use the same blob, so the same pages are touched each time. That is
acceptable.

### F7 (nit, pre-existing shape) — poison recovery turns a non-deterministic build panic into one quietly dead worker

Before this change, a build panic poisoned the mutex and every worker then panicked,
so mining visibly stopped. Now the other workers recover, which is the claimed and
tested improvement (break-test f). But the panicking worker's thread is gone. The
only report is the default panic hook on stderr, plus a join error logged at `stop()`.
The miner keeps running with N-1 workers and nothing in the log says so. A
deterministic panic still kills every worker in turn, one rebuild each. The
`a_panic...` test pins the recovery, not the reporting. Suggest a `log::error!` on
worker-thread exit while `mining_active` is still true. It is out of scope for #69,
so record it. Logger is env_logger (src/bin/minertim.rs:11), which writes to
stderr, the same stream as the panic message. So the panic is visible where the logs
are, and this stays a nit.

### F8 (minor, audit accuracy) — the memory claim and issue #69's acceptance criterion

- Issue #69 acceptance: "A measured peak-RSS reduction across a seed change". The
  implementer's own wording is "RSS reduction NOT established" (one run each). As it
  stands, the acceptance criterion is **unmet**, and the AUDIT entry/PR must say so
  rather than close #69 on the strength of the ordering test. What the tests do
  establish: the old dataset has 0 strong refs at the moment `build` is called
  (baseline green, break-tests a/b/c red). That is an ordering fact, not an RSS fact.
- The metric is ambiguous. The harness doc says `ru_maxrss` ("maximum resident set
  size"). The reported numbers are called "peak footprint". On macOS `/usr/bin/time -l`
  prints both, and they differ. Name which one, and how the "before" number was
  produced: the harness calls the new `rotate_to_seed`, so a "before" run needs a
  reverted build. Record the commit it ran on.
- "13 strong refs before": under break-test a (release removed, `take()` kept) I
  saw 12, because the slot is already emptied. 13 = 1 + 3x4 is right for the
  fully-old code. I did not run the old code, so I accept the 13 by arithmetic and
  have not reproduced it.
- I did **not** reproduce 4.64 -> 2.73 GB. The host had load average ~600 and a live
  `./target/release/minertim` (pid 54642, ~4 cores, an 8 h run is in progress), and two
  ~46 s all-core dataset builds would have perturbed it.
- No `AUDIT.md` entry or task file is on the branch yet. Nothing recorded
  predictions for this review before it ran, other than this ledger's own P1-P7.

## Checks that came up clean

- Base: merge-base == origin/main tip (c799f83) after fetch. No PR, so no CI evidence.
- clippy `--all-targets -D warnings` clean (aarch64 host; x86 lint not run).
- Test counts: lib 245 listed, 4 ignored -> 241; bin 22. Matches the claim. The new
  tests are not matched by verify-jit's filters, so EXPECTED_PASSES=95 is unaffected.
- Deadlock (attack 3): nothing outside a worker holds a dataset `Arc` (`Miner` keeps
  only the cache `Arc`; `get_work` returns `Arc<Job>`; stats hold none). Every
  worker drops VM, verifier dataset and verifier VM before `lock()`. The builder
  waits under the mutex but sleeps-polls, and no holder ever needs the mutex to
  release. So there is no cycle. Worst case is 5 s of extra latency.
- stop() (attack 4): a worker exiting the loop drops its VM/verifier at function end,
  so a builder in `free_previous_dataset` unblocks promptly. It then builds the full
  dataset nobody needs (~46 s shutdown delay). The old code did the same, so this is
  pre-existing.
- new_full vs reinit (attack 5): `pipeline_ready` is reset (line 667 for the new job,
  725 after rotation), so `prepare_scratchpad` runs on the fresh VM before the first
  pipelined hash. nonce/blob are untouched by rotation, as before. `set_native_loop`
  is applied to every VM. The verifier is re-armed from the new VM. The old JIT is
  unmapped before the new `mmap` (`JitMemory: Drop` -> `munmap`).
- Panic safety (attack 6): the slot is `take()`n before `build` and written only after.
  `free_previous_dataset`'s `drop(inner)` cannot panic. The claim holds (break-test f).
- Doc comments: `build_dataset`, `free_previous_dataset`, `rotate_to_seed` and
  `get_or_generate_dataset` each sit directly above their own fn. None is orphaned.

## Not verified

- RSS/footprint numbers (see F8). Mutants run "8 caught, 3 unviable" not re-run;
  break-tests a-g stand in. Full lib/bin suites and full-mode KATs not run by me (the
  diff touches no hashing code, and the host was loaded). x86_64 behaviour reasoned
  about, not run.

## Verdict

**The code is mergeable: no blocker or major.** Before merge, F5 (renumber) and the F8
wording go into the AUDIT entry/PR text. **Issue #69 must NOT be closed by this PR**
unless its acceptance criterion (a *measured* peak-RSS reduction) is either met by a
reproduced measurement on an idle host or explicitly deferred in AUDIT.md. The ordering
test establishes zero references to the old dataset at build time. It does not establish RSS. No blocker or major found. The
ordering change is correct and well tested on aarch64. F1 is pre-existing and rare,
but it bounds what may be claimed. F2 is a cheap test hardening I would take in this
PR. F3, F4, F6 and F7 can be recorded and left.

Prediction scoring: P1 hit (g), P2 hit, P3 hit (and the stale-caller variant was
worse than predicted: two copies of the *current* seed persist), P4 hit (F3), P5 hit
(F6), P6 hit (F5), P7 hit (F8). Not predicted: F2 (CI-vacuous guard), F7.
