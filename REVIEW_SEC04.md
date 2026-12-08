# REVIEW_SEC04 — branch sec-04-multipin (#64), round 1

Reviewer: pr-reviewer (Opus tier). Diff: `git diff origin/main...HEAD` (3 commits,
ffb0c0f f3b8703 7ba84ed). Base = origin/main 88f0804 (fetched; merge-base equals
tip; predates PR #75 — known, not reported).

Scope: src/pool_connection.rs, src/bin/minertim.rs, src/miner.rs, README.md,
mining.conf.example. No jit/, benches/, workflows, Makefile, scripts/ touched —
nothing to hand off. (Makefile's `run` target is *consumed* unchanged; checked for
comma handling, see 3.)

## Coverage ledger

| # | Item | State |
|---|---|---|
| 1 | Correctness vs claim | in progress |
| 2 | Silent failure | pending |
| 3 | Switches / composition | pending |
| 4 | Tests (break-tested) | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit accuracy | in progress |
| 7 | Concurrency | pending |

## Evidence so far

- Live re-read 2026-12-09 of 15.235.234.{220,128,199}:443 (SNI pool.supportxmr.com):
  SHA-256s match the lead's three values byte-exact, and README.md table and
  mining.conf.example both diff clean against them (scripted `diff`, not eyeballed).
  Subject/issuer `O=go-crypto-pool leaf (self-signed, not for trust), CN=:4444`,
  notBefore Nov 7 2026, notAfter Nov 7 2027 (so "valid for one year" holds), key
  ECDSA P-256. `pool.supportxmr.com` CNAMEs to `pool-hk.supportxmr.com.` from the
  local resolver, 8.8.8.8 and 1.1.1.1 alike (all resolvers are anycast so this does
  not disprove or prove the geo-DNS claim).
- gulf.moneroocean.stream:20128: `CN=mining.proxy`, 2017-09-03 → 2117-08-10. Doc
  claim "about a century" holds.
- `rtk proxy cargo test --lib pool_connection::tls_tests::` → 69 passed, 1 ignored.
  Bin `tls_fingerprint` filter 3 passed; `pin` filter 3 passed (incl. the 2 new).

## Findings

(none yet)

### F1 — MAJOR: with all three pins, MinerTim still cannot mine on supportxmr:443 — the pool rejects its login

Live, 2026-12-09, debug build of this branch HEAD, `<ip>:443 <wallet> 1
--tls-fingerprint <all three>` against each of .220/.128/.199: every one logs
`Connected to pool (TLS)` then
`Login error: {"code":-1,"message":"invalid login params: json: cannot unmarshal
string into Go struct field LoginRequest.algo of type []string"}` and exits 1.

Root cause is outside the diff: `src/pool_connection.rs:650` sends
`"algo": "rx/0"` (a string). The new go-crypto-pool backend requires an array.
Raw probe over `openssl s_client` to .220 with the same wallet: `"algo":"rx/0"` →
the same error; `"algo":["rx/0"]` → a result with a `job`. So the pin list itself
works (TLS accepted on all three), but the PR's docs (README "needs
`TLS_FINGERPRINT` set to all of them"; mining.conf.example NOTE at line 5) present
pinning as what supportxmr needs, and the shipped default `POOL=` still cannot mine.
#64's motivation is not achieved by this branch. No open issue covers it (`gh issue
list` searched for "algo": only #67, unrelated). Not a fix request for this PR
necessarily — but it must be filed, and the docs must not imply the default pool
works until it does.
