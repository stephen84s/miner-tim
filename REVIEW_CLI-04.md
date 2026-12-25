# REVIEW CLI-04 (#106), round 1

Reviewer tier: Opus. Commit reviewed: 623ba54. Base is origin/main's tip as
locally known, 5438e4a (I did not fetch).

## Coverage
1. Correctness vs issue: done
2. Silent failure: done, probes run
3. Safety switches: untouched by the diff
4. Tests: done. 296 lib + 54 bin + 14 cli pass, 4 ignored; clippy -D warnings clean
5. Resource use: done, nothing
6. Docs/audit: AUDIT entry not written yet, out of scope this round
7. Concurrency: done, nothing. status() takes only current_job, never nested

No JIT, bench or CI files touched: nothing to hand off.

## Findings
**F1 (major): an ordinary reconnect is often missed, so its rate is unmarked.**
`paused_within` sees only the state at each 10 s tick. RECONNECT_DELAY is 5 s,
so a first-try reconnect pauses for about 5 s and falls between ticks about
half the time. The 1m rate then dips roughly 10% with no `*`, so criterion 3 is
not met for it. Donation relogins have the same blind spot but should be much
shorter (read, not measured). The doc comment admits the limit. Direction:
latch "a pause happened since the last sample" where the session or job is
withdrawn, instead of sampling the state at the tick. Shown on a
synthetic tracker plus the constants, not with a live reconnect.

**F2 (minor): a job with a blob under 43 bytes reads as Mining.** `parse_job`
accepts it, `has_job` is true, and every worker sleeps in the short-blob
branch. Probe through the real worker loop: `state=Mining`, `H/s 1m:0.0`, no
prefix, no mark. A warning is logged once per job per worker.

**F3 (minor): with every worker dead the line still says Mining.** Probe: a
panicking build, 2 workers, both `is_finished()`, `state=Mining`, `H/s 1m:0.0`.
The flag is cleared correctly; nothing looks at the workers.

**F4 (minor): `avg` is derived from the marked rate but is not marked.** During
and after a pause it overstates the time between shares. Read, not run.

**F5 (nit): an rx/2 job inside a login reply reads as "reconnecting".** `login`
returns an error, so the retry loop never sets `job_refused`. Read, not run.

**F6 (nit): the wait of up to 5 s in `free_previous_dataset` reads as Mining**,
because the flag goes up only around `build`. Normally milliseconds.

## Break-tests (each restored from a copy; tree verified clean)
All 12 turned at least one new test red: flag never dropped; flag not wired in
the worker; tracker always told "mining"; pool shown without backups;
active_pool returns the backup (caught only by the userinfo test); current_pool
ignores failover (caught by the failover test); reconnect keeps logged_in; relogin keeps logged_in; `connected`
used for `logged_in`; login keeps job_refused; job push keeps job_refused;
status() takes the stream lock.

## The brief's priorities
1. Behaviour unchanged: yes. The new atomics are only read by status().
2. Locks: no new lock on the hash path; status() never takes the stream lock.
3. States that stick or lie: F1, F2, F3, F5, F6. No flag sticks.
4. Secrets: prefixes are static; the pool address goes through
   without_userinfo; the CLI test checks wallet, pass and rig-id are absent.
5. Seam: start() is start_with(build_dataset); private, no cfg(test) branch.

## Not verified
Mid-run failover display (tests cover startup failover only; the rest is read).
Live pool, hashrate effect, a real 2 GiB build, a real seed rotation, x86_64/Linux.

## Verdict
Not mergeable until F1 is fixed or explicitly accepted. No blockers. Hashing,
submission, reconnect, failover and rotation logic are unchanged by the diff.
