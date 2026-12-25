# REVIEW CLI-04 (#106), round 2

Reviewer tier: Opus. Commit reviewed: 0c2265a (code and tests only). Base is
origin/main's tip as locally known, 5438e4a (I did not fetch).

## Coverage
1. Correctness: done. F1-F4 of round 1 are fixed
2. Silent failure: done
3. Safety switches: untouched by the diff
4. Tests: done, 15 mutations (below)
5. Resource use: done, nothing
6. Docs/audit: AUDIT entry and task file not written yet, out of scope
7. Concurrency: done, nothing

No JIT, bench or CI files touched: nothing to hand off.

## Findings
No blocker, major or minor.

**N1 (nit, test gap): "all workers stopped" is only tested with one worker.**
Changing `.all(is_finished)` to `.any(is_finished)` in `Miner::state` leaves
every test green, so a regression that announces "all worker threads have
stopped" after one death would pass. The code is right today. Two workers, one
of them dead, would pin it.

**N2 (nit, known limit): some workers dead, others alive, is not shown.** The
line reads as mining, at a lower unmarked rate. Literally true, and round 1 F3
asked only about all of them.

Round 1 nits still open: F5 (rx/2 in a login reply reads "reconnecting") and F6
(up to 5 s in `free_previous_dataset` reads as mining; the build that follows
is counted, so the rates are marked).

## Break-tests (in a scratch copy; this tree was never mutated)
13 of 15 caught: reconnect, relogin, refusal, short job and build each not
counted; every job counted; tracker ignores the counter; tracker ignores the
state; blob limit off by one; shutdown reported as stopped workers; avg mark
dropped; avg marked from the wrong window; login keeps job_refused.
Missed: `.any` for `.all` (N1), and dropping the `!workers.is_empty()` guard,
which matters only between `Miner::new` and `start`, when nothing prints.

## Checked by reading
- Sampling races: state is read before the counter, so an interruption landing
  in between is marked in this sample or the next, never lost. `paused_within`
  takes its cutoff before `rate_over`, so it never covers less than the rate.
- Shutdown: `mining_active` is read after `is_finished`, so a normal stop never
  reads as stopped workers.
- Startup: the first sample has no predecessor and no rate, so nothing to mark.
- Every place that nulls the stream after the first login clears `logged_in`.
- The counter is atomic only; no new lock, `status()` takes only `current_job`.
- Mining, submission, reconnect, failover and donation logic are unchanged.
- Prefixes are static text; the pool address loses its userinfo.

## Results
Full debug suite: 301 lib (4 ignored), 55 bin, 14 cli pass. `status_tests` 6
more times in debug and once in release, no flake. Clippy -D warnings clean.

## Not verified
Live pool, hashrate effect, a real 2 GiB build, x86_64/Linux, a reconnect
timed against the real 10 s loop, mid-run failover display (read only).

## Verdict
Code and tests are mergeable. The PR still needs its AUDIT.md entry and task file.
