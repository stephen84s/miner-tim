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
| 1 | Correctness vs claim | done — pin list works live on all 3 servers; F1 (out of diff) |
| 2 | Silent failure | done — no path found from a configured list to "no pin" or accept-extra |
| 3 | Switches / composition | done — env/argv/empty/Makefile commas checked on the binary |
| 4 | Tests (break-tested) | done — 12 hand mutations + mutants.sh rerun; F3 |
| 5 | Resource use | done — nothing (one Vec clone at construction) |
| 6 | Docs / audit accuracy | done — F2, F4, F5, F6 |
| 7 | Concurrency | done — verifier immutable, shared via Arc in ClientConfig; nothing new |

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

### F1 — MAJOR (pre-existing, out of diff, non-blocking for this branch): with all three pins, MinerTim still cannot mine on supportxmr:443 — the pool rejects its login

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

Pre-existing confirmed: `git show origin/main:src/pool_connection.rs | grep '"algo"'`
→ line 604, same string form. So `main`'s default `POOL=` is equally broken; this
branch neither causes nor fixes it. It does not block the pin code. It does block
saying #64's user-visible goal ("mine on supportxmr:443") is met, and the README /
mining.conf.example wording added here ("needs TLS_FINGERPRINT set to all of them")
reads as sufficient when it is not. Recommend: new issue (login `algo` must be an
array, as XMRig sends), and either a one-line doc caveat here or land that fix
first. Donation rotations are affected too: `relogin_as` (pool_connection.rs
~1161-1188) reconnects to the same address and calls the same `login`, so they hit
the same rejection. The in-diff part of F1 is only the doc implication (minor
accuracy). Unverified beyond login: go-crypto-pool's job/submit/keepalive dialect —
I could not get MinerTim past login, so nothing downstream was exercised.

### F2 — MINOR: the mismatch error's remediation recipe defeats a pin list

`PinnedCertVerifier::verify_server_cert` error (pool_connection.rs ~201-207) still
says "does not match the pinned fingerprint" (singular) and tells the operator to
re-read with `openssl s_client -connect <host>:<port>` and "update
--tls-fingerprint". On a round-robin pool that reaches one server, so an operator
following it after a renewal replaces a 3-pin list with 1 and then fails 2 in 3
connections. The README/mining.conf now give the per-IP `dig` recipe; the error,
which is where the operator actually is when it breaks, does not. Suggest: mention
"each server behind the name" / point at the README section, and pluralise.

### F3 — MINOR (test gap): a truncated-digest comparison survives the whole suite

Mutation PC6: `e[..] == actual.as_ref()[..]` → `e[..4] == actual.as_ref()[..4]`
— all 69 tls_tests + 22 bin tests stay green. Every "wrong" pin in the suite
(SAMPLE, `other_sample` which changes the FIRST hex digit) differs from the real
digest in its first bytes, so nothing checks that a near-miss pin is rejected.
The comparison line is new in this diff (main compared `actual.as_ref() ==
self.expected`, whole-array). One test with the real cert's digest altered in its
LAST byte would kill it. Low likelihood, but it is exactly "a verifier that
accepts too much passes every functional test".

### F4 — MINOR (doc): premise-changed paragraph patched, not rewritten

pool_connection.rs:154-159, `PinnedCertVerifier` doc: still asserts "Surveyed
2026-09-13: pool.supportxmr.com:443 and gulf… subject is the stock … CN=mining.pool
/ CN=mining.proxy … valid for a century so they never rotate", then appends
"(supportxmr has since changed: see the pin-list paragraph below.)". The shared
context's rule: when a premise changes, rewrite the section. Also
`parse_tls_fingerprint`'s doc (bin, line 314) still reads "Parse
`--tls-fingerprint <hex>`" — nit.

### F5 — MINOR (doc, not in diff — hand-off): stale supportxmr/mining.pool claims elsewhere

- `Makefile:19`: "several Monero pools ship a self-signed cert named CN=mining.pool"
  — no live pool surveyed now serves CN=mining.pool (moneroocean = mining.proxy,
  supportxmr = CN=:4444). Makefile is ci-reviewer scope; flagging only.
- Help text example (`src/bin/minertim.rs` usage, "Examples"):
  `pool.supportxmr.com:443 4...address --tls-fingerprint a1b2...  # self-signed pool`
  shows a single pin for exactly the pool that needs three. In the diff's file.
- Help text (7ba84ed) "supportxmr's renew yearly": one observed 1-year cert does
  not establish a renewal cadence; "currently valid one year" is what was measured. Nit.
- README:56 quick-start `minertim pool.supportxmr.com:443 <wallet> 12` with no pin
  — pre-existing, and moot until F1.

### F6 — NIT (test): env half of `a_comma_separated_flag_yields_every_pin` checks only length

`assert_eq!(got.map(|p| p.len()), Some(2))` — a parser returning `[A, A]` from the
env path would pass. The argv half checks content; the env path shares the same
closure so the risk is small.

### Nit — env-sourced errors are labelled `--tls-fingerprint:`

`MINERTIM_TLS_FINGERPRINT="<pin>,"` → "--tls-fingerprint: fingerprint entry 2 is
empty…" — names the flag the operator did not use. Pre-existing label, more
reachable now.

## Attack (1)/(2): can a configured list accept extra, or become "no pin"? — no

Ran on the debug binary of HEAD:
- Env list + `--tls-fingerprint ""` → warns, keeps "pinned to 2 certificate(s)"
  (live, rejected .199's cert correctly since neither pin was .199's).
- `--tls-fingerprint "<P>," "<P2>"` (what `make run` produces from `A, B` in
  mining.conf, since `$(TLS_FINGERPRINT)` is unquoted) → exit 2, "entry 2 is empty".
  Loud, not truncated.
- `MINERTIM_TLS_FINGERPRINT="<P>,"` → exit 2. `--tls-fingerprint ","` → exit 2.
- `make -n run WALLET=x TLS_FINGERPRINT=A,B,C` → `--tls-fingerprint A,B,C`: GNU
  make splits `$(if …)` args before expansion, so commas survive.
- Refusal: `gulf.moneroocean.stream:20128 … --tls-fingerprint "<P>,<P2>"` →
  "a TLS certificate is pinned, but port 20128 is not treated as a TLS port …
  Refusing". Still fires.
- Live negative: .220 pinned only to .128's cert → rejected with expected/presented.
- Repeated flags replace rather than accumulate (`--tls-fingerprint A
  --tls-fingerprint B` → [B]). Documented "last flag wins"; fails closed. No finding.
- The `#[ignore]`d tls_test is `control_a_chatty_receiver_lets_a_submit_through`
  (#44 diagnostic), unrelated; the refusal test runs by default.

## Break-testing (all reverted; sources sha-checked against scratchpad copies)

| Mutation | Result |
|---|---|
| M0 verifier `if true \|\| any(..)` (accept-all) | killed: 4 tests |
| PC1 `let pinned = None` (refusal off, verifier still pinned) | killed: `a_pin_and_a_plaintext_port_is_refused…` |
| PC2 `server_verifier(None)` | killed: 2 handshake tests |
| PC3 `expected.is_empty() \|\| any` (empty fails open) | killed: `an_empty_pin_list_rejects_everything` |
| PC4 `.take(1).any` (first pin only) | killed: 2 |
| PC5 `any`→`all` | killed: 3 |
| PC6 compare first 4 bytes only | **SURVIVED** → F3 |
| B1 drop `.or(resolved)` | killed: `an_empty_value_never_erases_a_pin` |
| B2 parse error → `Ok(None)` (malformed = no pin) | killed: 3 |
| P4 parser `.take(1)` | killed: 3 lib + 2 bin |
| P5 parser skips empty entries | killed: `an_empty_entry_in_a_pin_list_is_an_error` |

`./scripts/mutants.sh 'parse_cert_fingerprints|verify_server_cert|with_tls_pins|server_verifier' 'pool_connection::tls_tests::'`
reproduced 5 mutants, 3 caught / 2 unviable. Note what it does NOT cover: the
verifier's accept-all mutant (`Ok(Default::default())`) is one of the two
*unviable* ones, so cargo-mutants never tested accept-all — only hand M0 did; and
`parse_tls_fingerprint_with` (the argv/env composition) is outside its regex.
The implementer's "0 missed" is accurate but thin. (`mutants.out/` removed after the run.)

## Verdict

**MERGEABLE — no blocker, no in-diff major.** The pin-list code is correct and
fail-closed: no path found by which a configured list accepts a certificate
outside it or silently degrades to "no pin"; the plaintext-port refusal still
fires; fingerprints are exact (live re-read).

Recommended before merge: F2 (error recipe/pluralisation), F3 (one near-miss-pin
test), and a one-line doc caveat for F1. Optional: F4, F6, nits. Hand-off, not a
condition: Makefile:19 (ci-reviewer scope). F1 must be filed as its own issue and
#64 must not be recorded as delivering "mine on supportxmr:443".

Not verified: geo-DNS claim (only one vantage point; all three resolvers returned
the HK CNAME); anything past login on go-crypto-pool; x86_64/Linux CI (no PR
exists, so no CI has run on this branch). Commits lack a `Claude-Session:`
trailer — no session URL was provided.
