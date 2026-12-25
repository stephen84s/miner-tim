# REVIEW NET-19 (PR #110), round 1. Reviewer: Sonnet 5.6

Head reviewed: 361fcf9. Base 154c720 equals origin/main (`git ls-remote`).

Lead's expectation, stated in the brief before the review: mergeable, with the
call-site test gap and possibly the failover-test criterion as minors.

Scope: no jit/, vm.rs, benches or CI files in the diff; nothing handed off.

## Coverage
1. Correctness: done, no defect
2. Silent failure: done, none found (last error is returned and logged)
3. Safety switches: n/a, none touched
4. Tests: done, findings 1 and 2
5. Resources: done, nothing allocated
6. Docs/AUDIT: done, findings 1, 3, 4
7. Concurrency: done, connect runs outside the stream lock, as before

## Findings (no blocker, no major)

1. MINOR. #105 criterion "A local test shows failover within the bound" is not
   met, and neither AUDIT.md nor tasks/NET-19.md says so. Both say Completed.
   The only real-socket new test falls through an instantly refused port
   between two addresses: no timeout, no pool switch. The existing failover
   tests have no unresponsive endpoint. Before #105 is closed: add a test, or
   record the criterion as not met.
   Probe (this Mac): a loopback listener with a full accept queue (128) does
   blackhole, but the kernel returns ETIMEDOUT (os error 60) after about 7.8 s
   even for plain `TcpStream::connect` (one `connect_timeout(10s)` run took
   10.0 s). A temporary `connect_first` failover test built on it passed both
   with the fix and with the call site reverted, so it proves nothing about the
   10 s bound on macOS. An injectable connector/timeout on PoolConnection would
   work. A Linux-only blackhole test might (not tried).

2. MINOR (disclosed). Call site untested: `|a, _| TcpStream::connect(a)` in
   `connect()` leaves lib 281 passed/4 ignored, bin 30, CLI 2, and clippy
   `--all-targets -D warnings` clean. Reproduced.

3. NIT. AUDIT gives N x 10 s per attempt but not the failover total: three
   attempts plus 5 s delays is about 45 s for one blackholed address, 105 s for
   three, before DNS/TLS/login.

4. NIT. Comment in `connect()` still names `TcpStream::connect` and 75 s. It
   reads as history; harmless.

Lead to-do, not a defect: add the `**Review (...)**` paragraph, with the prior
expectation above (the branch does not record it yet) and this ledger's sha.

## Verified
- Release tests: lib 281 passed, 4 ignored; bin 30; CLI 2. Clippy clean.
- Stop after first address: 4 of the 5 new tests fail. Confirmed.
- `Duration::MAX` in helper: the bound test fails. Confirmed.
- `scripts/mutants.sh connect_any connect_`: 1 mutant, unviable. Confirmed.
- macOS `net.inet.tcp.keepinit` = 75000.
- `connect_first`, `note_failed_attempt`, `check_pool`, TLS setup: not in diff.
- CI at last query: all pass except jit-macos, still pending.
- All temporary edits restored; `cmp` against the saved copy, tree clean.

## Not verified
std's `connect_timeout` source (rust-src not found); a real remote blackhole;
Linux behaviour of the probe; jit-macos result.

## Verdict
Mergeable (once jit-macos is green). Do not treat #105 as fully satisfied
without finding 1 resolved by a test or a recorded waiver.
