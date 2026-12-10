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
| 1 | Correctness of change | done |
| 2 | Silent failure (probe perturbation) | done |
| 3 | Safety switches | n/a (test-only) |
| 4 | Tests / break-tests | done |
| 5 | Resource use | done |
| 6 | Docs / audit | done |
| 7 | Concurrency / flake under load | done |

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

### Corrections to my own entries above (advisor pass)

- **N1 evidence corrected:** my break-tests prove the probe works for my own
  `BargeRaw` (parks on its own address), not that `RawFairMutex`'s newtype is
  at offset 0. The evidence for the real key is the *unmodified* test passing
  150/150 under load: it cannot pass the "never parked" assert unless the
  probe read 1 on the real `FairMutex`.
- **B3 qualified:** `FairTimeout::should_timeout` (parking_lot_core
  parking_lot.rs:130) resets to now + U(0,1ms) on each fair unlock in the
  bucket, consulted only when a thread is unparked. The poll loop does not
  guarantee a >=1 ms hold: if the submitter parks before the first probe, no
  sleep runs, and spawn+park can be well under 1 ms. So plain
  `parking_lot::Mutex` is a *near*-equivalent mutant (probabilistically fair,
  20/20 observed), not strictly equivalent. Unchanged from NET-07's disclosed
  gap; the old 100 ms sleep made it strictly equivalent, so if anything the
  new test is very slightly *more* able to catch it.
- **Old-test attribution:** a second 150-run of the old binary went 150/0
  (concurrently with my full-suite run), and the first run's 4 failures were
  not captured by assertion. My load-loop comparison is therefore
  suggestive, not attribution. Deterministic injection below replaces it.
- **SAFETY comment (N3, nit):** `unpark_filter`'s `# Safety` also says "only
  call this with an address that you control ... could otherwise interfere
  with other synchronization primitives". The SAFETY comment covers the
  no-panic/no-reentry clause but not this one. Skip-only cannot interfere
  (source read above), so it is sound; the comment should say so.
- **~l.4087** (wait on `submits_in_flight`, then "still blocked on the stream
  lock" pending==0): same vacuity shape as M2 for its precondition (in-flight
  increments at entry, not at park). False-pass only; its subject is the
  counter. Note only.
- **M3 reframed:** an AUDIT.md entry recording this review cannot predate it;
  its absence now is expected, required before merge. The actual gap: no lead
  prediction was written to the branch before this review started.

### Item 1 — deterministic reproduction of the race (injection)

Mutation: `std::thread::sleep(200ms)` inserted in `submit_share` *after*
`submits_in_flight.fetch_add` + `InFlight` guard (so the old test's in-flight
wait cannot absorb it), applied to origin/main's file and to the branch's
file, both binaries built, source restored by cp, `cmp` identical, tree clean.
- old test + injection: **3/3 FAIL, iteration 0, handoff assertion**, on a
  correct FairMutex. That is the claimed race: false red.
- new test + injection: **3/3 PASS** (2.4-2.7 s: 10 x 200 ms + waits).
Implementer's 3/3 / 3/3 reproduced. Root cause and fix confirmed.

### Full suite and clippy (branch head, unmodified)

`cargo test`: lib **237 passed, 0 failed, 3 ignored (240 total)**; bin 22
passed; a third target 0 passed/0 total (no tests in it, not a filter).
`cargo clippy --all-targets -- -D warnings`: clean.
The third `0 passed` target is the lib doctests: `tests/` holds only
`fixtures/`, no integration-test files (`cargo test --no-run` lists two
executables, lib and bin). Not a broken filter.

## Verdict

**Code passes, not mergeable yet.** No blocker, no major. The fix itself
needs no code change. Gating merge: M1 (doc-comment reword in `src/`, needs
a branch commit) and M3 (NET-15 AUDIT.md entry + task file, including M4).
M2 and the nits do not block.
- M4 (minor, audit accuracy): NET-07's entry on origin/main records the
  `std::sync::Mutex` shim break-test as needing no call-site change and
  failing T2 on the handoff assertion ("T2 is the reliable regression
  gate"). B5 shows both are now stale: the recorded shim does not compile
  without a `raw()`, and with one it fails "never parked" after 10 s. The
  NET-15 entry must append that correction (NET-07 is on main: append, not
  edit in place), and name the barging parking_lot_core lock as the
  break-test that now reaches the handoff assertion.
- M1 (minor): reword "no remaining timing dependency" (drops NET-07 F6
  caveat; also the 10 s deadline).
- M2 (minor, pre-existing, optional follow-up): ~l.3640 registration test's
  200 ms sleep is vacuous under load; can use the new probe.
- M3 (minor, process): no prediction written before this review; AUDIT.md
  NET-15 entry + task file required before merge (expected absent now).
- N1, N2, N3 nits (repr(transparent), assertion message, SAFETY clause).

Predictions vs result: P1 hit, P2 hit, P3 hit (qualified to near-equivalent),
P4 hit, P5 hit, P6 hit. Missed in prediction: M1 (F6 regression), M2.

Not verified: the implementer's "13 captured failures all read 0 parked"
(no logs on branch); the 11/150 old-test figure (my runs: 4/150 then 0/150,
unattributed); x86_64 Linux / CI (no PR, so no CI has run); Linux-arm.
