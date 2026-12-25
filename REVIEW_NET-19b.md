# REVIEW NET-19 (PR #110), round 2. Reviewer: Sonnet 5.6

Head reviewed: cf4481d. origin/main 154c720 equals the merge-base.
Scope: no jit/, vm.rs, benches or CI files; nothing handed off.

## Findings
None (no blocker, major, minor or new nit).

## Coverage
1. Correctness: done. connect_timeout_ms defaults to CONNECT_TIMEOUT and is read
   at the one call site.
2. Silent failure: done. The `listen` result is asserted; the probe must time out.
3. Safety switches: none touched.
4. Tests: done, below.
5. Resources: test only; bounded (under 16 queued sockets).
6. Docs: AUDIT NET-19 entry, task file, README line and CLAUDE.md line agree with
   the code, the round 1 ledger and the runs below.
7. Concurrency: helper threads cannot hang the test process.

## Unsafe declaration
`int listen(int, int)` matches `(i32, i32) -> i32` on macOS and Linux; edition
2024 `unsafe extern`; the fd is owned by a live listener. A second `listen` on a
listening socket only changes the backlog.

## Verified
- macOS, outside the sandbox (it refuses loopback bind): release suite three
  times, lib 283 passed / 4 ignored, bin 30, CLI 2. New test alone 20/20 (2.5 s).
- clippy --all-targets -D warnings clean.
- Break-tests, each failed the expected test: plain connect in a closure and
  directly; Duration::MAX; 75 s default; stop after first error; queue not
  filled (probe assertion); backlog not shrunk (16-socket assertion).
  Source restored, `cmp` identical.
- Linux x86_64 CI `test` job passed on merge of cf4481d into 154c720; its log
  shows startup_gives_up_on_a_hanging_pool_and_reaches_the_backup ... ok.
- AUDIT failover totals: reconnect() sleeps before each attempt, so 3 x (5+10)
  = 45 s and 3 x (5+30) = 105 s.

## Not verified
Break-tests on Linux; the OS give-up time on Linux; the author's "five runs" and
the mutants.sh history; a real unreachable host. jit-macos and jit-linux-arm do
not run this test.

## Lead to-do
Add the round 2 review paragraph to AUDIT.md with this ledger's sha.

## #105 failover criterion
Considered met: the new test covers startup failover through the real
`connect()`, which `reconnect()` also calls. Mid-session failover against a
hanging pool is untested, and AUDIT.md says so.

The "do not run this test" line above was checked against JIT_FILTERS in
scripts/verify-jit.sh: no filter matches it.

## Verdict
No findings. Mergeable once jit-macos is green; it was still pending at the last
query. All other checks pass.
