# REVIEW_TEST04 - net-14-flaky (TEST-04, #76), round 1, Sonnet tier

Base: origin/main 0307f78 == merge-base (not moved). Branch c0a7ead. Test-only diff in src/pool_connection.rs.

## Ledger
1. Correctness: helper does what the diff says. OK.
2. Silent failure: none; 10s guard panics. OK.
3. Safety switches: n/a.
4. Tests: mutations below. OK.
5. Resources: n/a.
6. Docs: no AUDIT/doc change in diff (task file/AUDIT entry not reviewed here).
7. Concurrency: see findings.

## Evidence (all run, release, `rtk proxy cargo test --release --lib pool_connection::tls_tests::a_share_`)
- Baseline: 5 passed; each of the two tests finishes in 0.00s, so drop(conn) does terminate everything (channel disconnects at once; 10s guard not hit).
- Injection A (100 ms sleep before forwarding conn-0 login): fixed tests pass.
- Injection B (150 ms sleep before every conn-1 forward): fixed tests pass.
- Mutation C (mock re-sends each submit as a (0, submit) line AFTER the real forward, i.e. a late non-login line from a different connection): both fixed tests FAIL at the new drain assert ("nothing else may reach the pool: [(0, ... submit ...)]"). So the drain assert is proven able to fail, and a late line from another connection is caught.
- Other 200 ms window pattern in the file: none. recv_timeout(100ms) at ~2197 is a keepalive pacing loop; 1984 is a 3 s teardown-signal wait. Neither is the same pattern.

## Findings
- LOW: helper's disconnect-as-event guarantee depends on generation_test_pool's accept loop (`take(max_conns)`) finishing: the listener thread owns the original `tx` and drops it only after max_conns accepts. Both callers use max_conns=2 and make exactly 2 connects, so it holds. If a future test passes max_conns larger than connects made, the drain waits 10 s and panics with a misleading "did not see the connection close". Suggest a sentence in the helper doc ("requires the pool to have accepted max_conns connections").
- INFO: 10 s guard is generous for a loopback EOF; fine on a loaded runner. Panic (not hang) on expiry is right.
- INFO: assertion is not weakened. Old: no line in 200 ms (could pass on a late line arriving after). New: no non-login line before disconnect, any connection. Strictly stronger except that login lines are now ignored (intended; a stale *login* is not a share).
- INFO: the implementer's break-test of the production guard (`if false && ...`) fails at earlier assertions, as stated; the drain assert is now proven separately by mutation C (mock-level, not production-level: a real stale write after the current share needs production code that does not exist).
- INFO: flake not reproduced naturally; cause evidenced only by injection (implementer's claim; I reproduced that the fixed tests tolerate both A and B but did not re-run the old test under injection).

## Verdict
Approve. No blockers; one LOW doc nit.
