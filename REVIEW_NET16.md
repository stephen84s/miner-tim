# REVIEW_NET16 — branch net-16-pass-rigid (NET-16, issue #73), round 1

Reviewer tier: Opus (claude-opus-5-5), pr-reviewer role. Commits a931b07, f5c365a; the review covers tip 27fc247
(landed mid-review, Makefile only: `git diff f5c365a 27fc247 -- src README.md mining.conf.example` is empty,
so every finding and the F3 repro apply to the current tip). Base re-checked at end: merge-base == origin/main c799f83.
Base: origin/main c799f83 == merge-base (rebased, current as of `git fetch` at review start).
No PR exists, so no CI has run; nothing here is CI evidence.

Handed off: Makefile hunk -> ci-reviewer (running concurrently). No jit/bench/workflow files touched.

## Predictions (written before reading code beyond the diff)
- P1: the password escapes somewhere other than write_request's debug line: an error string
  (login/submit failure that formats the request or the pool reply), or a pool error reply that
  echoes params.
- P2: the user_wallet == wallet check misbehaves for a user wallet equal to a donation address,
  or for a relogin/reconnect where user_wallet is not yet set.
- P3: loggable_request redacts `pass` but not rigid (by design?) and could panic/misbehave on a
  non-object params.
- P4: the call-site redaction is untested (implementer already admits).
- P5: argument parser: `--pass` consumes the next flag as its value (e.g. `--pass --rig-id x`),
  or the positional parser treats the password as threads/wallet.
- P6: audit/task trail missing (no AUDIT.md entry, no task file yet).

## Coverage ledger
| # | Item | Status |
|---|------|--------|
| 1 | Correctness | done: identity bound to the wallet string sent, in the same call; defaults unchanged ("x", no rigid) |
| 2 | Silent failure / leak paths | done: F1-F4; poisoned lock fails to anonymous |
| 3 | Switch fail-safe / composition | done: empty/missing value warns (name only), keeps earlier setting; flag beats env; last non-empty wins |
| 4 | Tests (break-tests) | done, see Break-tests |
| 5 | Resource use | done: nothing new beyond a cloned String pair; clean |
| 6 | Docs / audit | done: F6 |
| 7 | Concurrency | done: identity immutable after Arc; no TOCTOU (see Checked and clean) |

## Findings

### F1 (Low; decision needed) — rig id is written to the debug log, and a test pins that
`loggable_request` replaces only `params.pass`; `rigid` goes out verbatim in
`Pool send:` at debug, and `the_logged_login_request_does_not_contain_the_password`
asserts `logged["params"]["rigid"] == USER_RIG`, i.e. pins the rig id *into* the log.
Issue #73 does not require rig-id redaction, but the lead's brief for this review
states the rig id "must never reach ... any log". One of the two is wrong; record the
decision (a rig id is a dashboard label, so logging it is defensible) or redact it
too and flip the assertion.
**Recommendation:** redact `rigid` in `loggable_request` the same way as `pass`, and flip the
assertion to `"<redacted>"`. That meets the brief as written. The lead may waive it on the
grounds that a rig id is a dashboard label; if so, record the waiver in AUDIT.md. Not a blocker.

### F2 (Low) — the redacted debug line is not the line that was sent, and hides "x"
`loggable_request` rebuilds the line by hand: it drops `"jsonrpc":"2.0"`, prints
`method` with Rust `{:?}` (not JSON escaping; identical for "login"), and replaces
`pass` with `<redacted>` even when it is the anonymous `"x"`. Consequences:
(a) the `Pool send:` line for a login is no longer the bytes on the wire, which is
what that line exists to show when diagnosing a pool rejecting a login (the #77 algo
diagnosis relied on exactly that kind of line);
(b) an operator cannot use the debug log to confirm that a donation login sent "x"
rather than their password — the one property NET-16 adds is unobservable in the log.
Suggest: keep `"x"` visible (redact only a non-default value), and redact by
mutating `request.params` then `serde_json::to_string(&request)` so the rest stays
byte-identical.

### F3 (Medium, should fix before merge) — a misordered `--pass=…` is printed at the DEFAULT log level
**Reproduced** (release binary at f5c365a code, nothing listening on :1):
```
$ RUST_LOG=info minertim --pass=s3cret 127.0.0.1:1 4w
[... INFO  minertim] Connecting to --pass=s3cret...
[... INFO  minertim::pool_connection] Connecting to pool: --pass=s3cret
```
Flags-first is a common habit; `args[1]` becomes the pool and both info lines print it.
No debug level and no pool cooperation needed. Variant below (flag in wallet position):
Positionals are fixed at `args[1]`/`args[2]`; nothing rejects a wallet beginning
with `-`. `minertim pool --pass=s3cret 4wallet` logs in with
`"login":"--pass=s3cret"` (and, because `parse_text_with` scans every arg, also
`"pass":"s3cret"`, which is redacted). The space form `--pass s3cret` makes the wallet
`--pass` and leaks nothing; only the `=` form does. The redaction covers only `params.pass`, so
the secret appears in `Pool send:` (debug), and a pool reply like
`{"error":{"message":"Invalid address --pass=s3cret"}}` reaches stderr at the default
level via `Failed to initialize: Login failed: Login error: {…}`. User error against
a documented order, pre-existing parser, but the new secret flag raises the stakes.
Cheap fix: refuse a pool/wallet positional starting with `-`.

### F4 (Info) — a pool reply echoing the pass is logged/printed verbatim
`send_request` logs `Pool recv:` (debug) unredacted; `login()` returns
`Login error: {error}` and `Login response carried no session id: {result}` verbatim,
which `main` prints at default level. If a pool echoes the pass (none known to), it
reaches the terminal. Redacting an arbitrary pool reply would need substring
replacement of the known secret; not recommended as a blocker, worth a sentence in
the audit entry so it is a known limit rather than an unexamined one.

### F5 (Info; Makefile half resolved by 27fc247) — `--pass` on argv is visible in `ps`
27fc247 (ci-reviewer fix, landed mid-review) makes `make run` pass the password as
`MINERTIM_PASS`, not `--pass`. A direct `--pass` invocation is still visible in `ps`,
same as xmrig `-p`. One README sentence ("prefer MINERTIM_PASS") would close it.

### Checked and clean (privacy surface)
- `WorkerIdentity` has no `Debug`; `PoolConnection`/`Miner` derive nothing; no
  startup line mentions pass/rig id; parse warnings print the flag/env name only
  (`{label}`), never the value; no unknown-flag echo exists in the binary.
- Submit/keepalive params never contain identity; their error strings carry
  io/serde errors only.
- Identity is decided from the *same* `wallet` string the login sends, inside the
  same call (`login()`), so donation relogin, failed donation relogin -> reconnect
  (self.wallet = donation addr -> anonymous), failed return relogin -> reconnect
  (self.wallet = user -> identified), reconnect mid-donation and a keepalive-thread
  reconnect racing rotation all resolve correctly: no TOCTOU between wallet choice
  and identity choice. Poisoned `user_wallet` -> anonymous (fails safe).
- User wallet equal to a donation address: donation slices then send the user's
  identity under that address, which *is* the user's own wallet on the same pool.
  Not a leak.
- `set_worker_identity` takes `&mut self` before `Arc::new`; identity is immutable
  once shared. No concurrency surface. (`Miner::set_worker_identity` after
  `initialize` is a silent no-op; doc says so. Info.)

### F6 (Low, process) — no task file, no AUDIT.md entry, no written predictions
`tasks/NET-16.md` does not exist; `AUDIT.md` has no NET-16 entry (the only #73 mentions are
RESEARCH-03 saying it is unworked). So the review's *expected* findings were not written down
by the lead before this review; this ledger's Predictions section is the reviewer's own.
The entry must also record the call-site-redaction gap (break-test M4) and this review
paragraph. README/help/mining.conf.example are otherwise accurate after 27fc247
("Equivalent to `--pass`" stays true; the recipe now uses MINERTIM_PASS). Issue refs are
bare `#73` (GitHub) — correct.

## Break-tests (isolated scratch worktree at HEAD, not this one; each reverted with git checkout)
- M1 `own_wallet` -> always true (identity sent on every login): RED —
  `donation_logins_carry_neither_and_the_user_values_come_back`,
  `a_reconnect_during_a_donation_slice_carries_neither`. This is the defect the tests claim.
- M2 `own_wallet` decided from `user_wallet` alone, ignoring the `wallet` argument
  (the mid-donation-reconnect leak shape): RED — same two tests.
- M3 `loggable_request` returns `msg` unchanged: RED — `the_logged_login_request_does_not_contain_the_password`.
- M4 call site reverted to `log::debug!("Pool send: {}", msg.trim())`: **GREEN, full lib
  suite 243 passed, 3 ignored.** Confirms the implementer's admission: the redaction that
  actually protects the log is untested; only the helper is.
  **F7 (Low; recommendation, not added):** test the call site. Either (a) install a
  capturing `log::Log` in a test (one-time `log::set_boxed_logger`, max level Debug, collect
  records into a `Mutex<Vec<String>>`), run an identified `login("4user")` against
  `generation_test_pool`, and assert no record contains `s3cret-pass` while the wire line
  does; or (b) have `write_request` return the string it logged and assert on it in the
  existing `donation_logins_...` test. (a) also catches any future new log line.
- `!user.is_empty()` in `own_wallet`: equivalent mutant — `login()` fills `user_wallet`
  before the check, so it is empty only when `wallet` is also empty. Not a gap.
- M5 `parse_text_with`: `value = usable(flag, v)` (drop `.or(value)` in the `=` branch, so an
  empty `--pass=` erases the earlier setting): RED — `an_empty_or_missing_pass_or_rig_id_keeps_the_earlier_setting`.
- M6 `Miner::initialize` no longer calls `connection.set_worker_identity`: RED —
  `initialize_logs_in_with_the_configured_pass_and_rig_id`.
- M7 `login_params` always sends `"pass":"x"`: RED — `pass_and_rig_id_are_each_optional`,
  `initialize_logs_in_...`, `donation_logins_...`.
Unmutated filtered runs: lib 7 passed, bin 3 passed (non-zero, filters matched).
Scratch worktree removed afterwards; this worktree was never mutated.

## Predictions graded
- P1 (escape via error string / pool reply): partly hit — F4 (pool reply verbatim) is real
  but needs a pool to echo; the actual default-level leak was F3, via argv misordering,
  which P5 gestured at but did not predict precisely.
- P2 (user_wallet == donation address / unset user_wallet): miss — clean.
- P3 (rigid unredacted; non-object params panic): rigid half hit (F1); panic half miss
  (`.get("pass")` on non-object returns None).
- P4 (call-site redaction untested): hit (M4 green, F7).
- P5 (argument parser swallowing): hit, as F3 (positionals) rather than flag-swallowing.
- P6 (no audit/task trail): hit (F6).

## Verdict
**Review (Opus, round 1): CHANGES REQUESTED — 0 High, 1 Medium (F3), 4 Low (F1, F2, F6, F7), 2 Info (F4, F5).**
The core property holds and is well defended. A donation login cannot carry the user's
pass or rig id on any path checked: first login, rotation, failed donation relogin, failed
return relogin, reconnect mid-donation, a concurrent keepalive reconnect, a user wallet equal
to a donation address, and a poisoned lock. M1, M2 and M7 show the tests catch exactly that
defect. The redaction at the `write_request` call site has no test (M4). F3 is the blocker. It
needs no debug level and no pool cooperation: the common flags-first habit,
`minertim --pass=SECRET pool wallet`, prints the password twice at the default info level.
It is a one-line fix: refuse a pool or wallet positional that starts with `-`, with a
usage error that does not echo the value. Fix it with a test, and decide F1 explicitly.
False positives raised: none known at time of writing.
