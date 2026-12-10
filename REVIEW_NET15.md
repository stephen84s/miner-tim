# REVIEW_NET15 — branch net-15-fairness @ d773a1f (NET-15, #84), round 1

Reviewer: pr-reviewer (Opus 5.5), cold start. Diff: `git diff origin/main...HEAD`
(origin/main c799f83 == merge-base: branch is up to date).

Scope: test-only change in `src/pool_connection.rs` tls_tests + dev-dependency.
Nothing under `src/randomx/jit/`, `benches/`, workflows, Makefile, scripts:
no hand-off needed.

## Predictions (written before any break-test ran)

- P1: the probe does not mutate lock state: `unpark_filter` with all-Skip
  touches only the bucket WordLock; `fair_timeout` is consulted only when
  unparked_threads != 0. Expect: no perturbation.
- P2: a forced-unfair parking_lot_core lock fails the handoff assertion at
  iteration 0 on most runs.
- P3: plain `parking_lot::Mutex` passes the new test (equivalent mutant:
  the test thread holds the lock >= 1 ms while polling, so `FairTimeout`
  has expired and the unlock is fair). Same gap NET-07 already disclosed.
- P4: `std::sync::Mutex` shim now fails the "never parked" assertion, not
  the handoff one (implementer's claim 6).
- P5: no NET-15 AUDIT.md entry / task file on the branch yet: doc gap.
- P6: key soundness relies on `RawFairMutex(RawMutex)` being offset 0 without
  `#[repr(transparent)]` — true in practice, not guaranteed; fails loud.

## Coverage ledger

| # | Item | Status |
|---|------|--------|
| 1 | Correctness of change | in progress |
| 2 | Silent failure (probe perturbation) | in progress |
| 3 | Safety switches | n/a (test-only) |
| 4 | Tests / break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency / flake under load | pending |

## Findings

### Item 2 — probe perturbation (source read, parking_lot_core 0.9.12)

`unpark_filter` (parking_lot.rs:1020-1093): takes the bucket WordLock, walks
the queue, compares `key` exactly, calls filter. With all-Skip, `threads` is
empty, so `unparked_threads == 0`, `fair_timeout.should_timeout()` is **not**
called (guarded by `if result.unparked_threads != 0`), callback's token is
applied to nobody, nothing is unparked. The PARKED bit lives in the mutex's
own AtomicU8 and is never touched by unpark_filter. The only side effect is
briefly holding the bucket lock, which can delay a park (never cancel it).
P1 confirmed: no perturbation that could make an unfair lock hand off.

### Item 2b — key soundness

`RawMutex::lock_slow` parks on `self as *const _ as usize` (raw_mutex.rs:248);
`RawFairMutex(RawMutex)` (raw_fair_mutex.rs:12) is a one-field tuple struct;
`lock_api::Mutex::raw()` returns `&self.raw`. Key matches in practice.
- **N1 (nit):** `RawFairMutex` is not `#[repr(transparent)]`, so "field at
  offset 0" is a rustc layout fact, not a language guarantee. Fails loud
  (10 s timeout, "never parked") rather than silent, as the doc says.
  Independently confirmed by every break-test below reaching the handoff
  assertion only after the probe read 1.

### Item 4 — break-tests (all reverted; tree restored by cp from
`/private/tmp/claude-501/s/898787134428/scratchpad/net15/pool_connection.rs.orig`, `cmp` identical, `git status` clean)

Mutation: `#[cfg(test)] type StreamLock<T> = lock_api::Mutex<BargeRaw,T>`,
a hand-written parking_lot_core lock parking on its own address.
- B1 always-barge (release then unpark_one, no handoff): **6/6 FAIL at
  iteration 0 on the handoff assertion.** Reproduces implementer's 5/5.
- B2 50%-random barge (handoff on a coin flip, otherwise barge): **6/6 FAIL**,
  at iterations 0,2,0,4,0,1 — handoff assertion. Partial unfairness caught.
- B3 plain `parking_lot::Mutex`: **20/20 PASS** (P3; equivalent mutant —
  the >=1 ms hold while polling expires FairTimeout, so unlock is fair).
  Same gap NET-07 disclosed; not introduced or worsened here (old test held
  100 ms, even longer).
- B4 strict alternating barge: passed 5/5 — mutant design artefact, not a
  test gap: each iteration has 2 slow unlocks (test-thread release, then
  submitter release with the test thread parked), so a parity counter always
  lands "fair" on the critical one. Replaced by B2.
- B5 std::sync::Mutex shim (NET-07's recorded shape): **does not compile**
  as recorded, since the probe needs `raw()`; with `unsafe fn raw(&self)->&Self`
  added it **FAILS at iteration 0 "the submitter never parked" after 10.00 s**.
  Claim 6 confirmed: the handoff assertion is no longer reached by a std
  shim. Still red, right direction.

### Item 7 — flake under load

Host load average ~609 (other agents building in sibling worktrees); no extra
load added. Debug test binary, `--exact`, sequential:
- **new test: 150/150 pass**, max 0.68 s per run (10 s deadline never near).
- **old test (origin/main source, same conditions, run right after): 146/150,
  4 FAIL.** The environment reproduces the flake, so the 150/0 is evidence.
1 ms poll: each poll takes one bucket lock, cannot delay the submitter's park
beyond a bucket-lock hold. Deadline 10 s cannot red-flake in practice.

### Item 4b — same pattern elsewhere

- `stream_lock_held` registration test (~l.3640): holds stream, spawns
  submitter, `sleep(200ms)`, asserts `pending_shares` empty. If the submitter
  has not reached the lock, the assertion is vacuously true: under load it
  **false-passes** against a register-before-write regression; it cannot
  red-flake. **M2 (minor, pre-existing, out of NET-15 scope):** could now
  wait on `threads_parked_on_stream_lock == 1` before asserting.
- ~l.3593 `sleep(100ms) // let it arrive at the insert`: same shape, but the
  submitter blocks on `pending_shares` (std Mutex), which the probe cannot
  see. False-pass direction only. Note.
- ~l.4085 waits on `submits_in_flight` then asserts pending==0: correct
  whether or not parked. OK. 2111/2316 are receiver-start settles in timing
  tests, not park assumptions.

### Item 6 — docs

- **M1 (minor):** the new doc says "Once a thread is in that queue it leaves
  only by being unparked, so there is no remaining timing dependency." That
  drops NET-07's F6 correction: against a barging lock, a test-thread
  preemption between `drop(guard)` and the re-lock still lets the woken
  submitter win an iteration by accident (false pass). Needs 10/10
  iterations to pass, so negligible in practice, but the sentence is the
  same overclaim F6 already corrected once. Also the 10 s deadline is itself
  a timing dependency (red direction). Reword to "no remaining timing
  dependency in the red direction short of the 10 s deadline; a barging lock
  passes an iteration only if the test thread is preempted between release
  and re-lock".
- **N2 (nit):** message "the thread parked on the stream lock is not the
  submitter" overclaims: `submits_in_flight == 1` proves the submitter
  entered `submit_share`, not that it is the parked thread. True here only
  because no receiver is spawned in this test.
- **M3 (minor, process):** no `AUDIT.md` NET-15 entry, no `tasks/NET-15.md`,
  no written prediction for this review on the branch. Expected before merge.
- Doc comment on `threads_parked_on_stream_lock` sits directly on that fn
  (not orphaned); `LIVE_TLS_FINGERPRINT`-style comment below it still owns its
  const. OK.

### Item 5 — resource / dependency

Cargo.lock: +1 line (`parking_lot_core` in minertim's deps list); package
0.9.12 was already locked via parking_lot 0.12.5, so no new crate, one global
parking table. Dev-only, zero release-binary impact. `lock_api` exposes no
waiter count, so the dependency is justified.
