# REVIEW_NET17 — net-17-failover, round 1

Reviewer: pr-reviewer (Opus tier). Branch `net-17-failover`, commits 9c25cb6, 1e9c887.
Base: merge-base == origin/main == fcfc772 (fetched 2026-12-11) — up to date. No PR, so no CI has run.
Scope: Makefile hunk handed to ci-reviewer (concurrent). No JIT/bench/workflow files touched.

## Predictions (written before testing)

- P1: no cross-pool share leak — `generation` check under the stream lock already covers it.
- P2: a pin + a CA-signed backup is accepted at startup and only fails during the outage.
- P3: `reconnect()` captures `wallet` once, so a long failover mid-donation logs into the backup with the donation wallet (self-corrects on the next rotation; pre-existing).
- P4: no task file / AUDIT entry / pre-review predictions on the branch.
- P5: tests of counter semantics can be passed by an off-by-one mutant (`<=`).

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness vs claim | done — matches claim |
| 2 | Silent failure | done — F1, F3 |
| 3 | Switches / fail-safe / composition | done — no finding |
| 4 | Tests (break-tests) | done — 10/10 mutants killed, F4 |
| 5 | Resource use | done — no finding |
| 6 | Docs / audit | done — F2, F5 |
| 7 | Concurrency | done — no finding |

## Findings

### Settled from the code (no finding)

- **Single writer.** Every `reconnect()` call is inside `receiver_loop` (keepalive is inline on that thread; there is no separate keepalive thread). `connect_first` runs before `start_receiver`. So `pool_index`/`failed_attempts` have one writer; `current_pool()` is also read by `Miner::initialize` before the receiver starts.
- **No new lock order.** `note_failed_attempt` touches atomics only; `current_pool()` locks `address` only when `pools` is empty, a case `note_failed_attempt` returns from first. Nothing new is taken under `stream`.
- **Shares/jobs across pools (P1 confirmed).** `connect()` installs the stream and bumps `generation` in one `stream` critical section; `write_and_register` checks generation under the same lock (#41, untouched). `reconnect()` clears `current_job`, drains pending, and `login()` resets `nicehash_ext`/`nicehash_logged` and replaces `session_id`. Workers detect a new job by `Arc::ptr_eq` (miner.rs:632), not `job_id`, so a backup reusing A's job id is still a new job. A share hashed on A is refused `Stale job`, counted unsent.
- **Pins/plaintext.** Every connect (startup, reconnect, failover, `relogin_as`) goes through `connect()` → `check_pool()`. `connect_first` additionally checks all pools up front. No unpinned/plaintext path with a pin configured.
- **relogin_as uses `self.address`, not `current_pool()`.** Equal at every point `relogin_as` can run: `address` is set by the last successful `connect()`, and both `connect_first` and `reconnect()` only return success after connect+login on `pools[pool_index]`. Claim "relogin_as uses the current pool" is true in effect.
- **Makefile/binary contract** (read only, ci-reviewer owns the hunk): `run` passes `MINERTIM_BACKUP_POOLS=<quoted>`, which the binary splits on commas. Consistent with README/conf.
- **stop().** `Miner::stop` joins workers only; the receiver was never joined. A failover loop does not change shutdown (workers see `get_work() == None` and check `mining_active`).

### F1 (minor, silent failure / item 2) — the backup list is never logged, and backups are never validated past the first working pool

Nothing in the diff logs the configured backup list. `Miner initialized: pool=<in use>` names one pool. An operator whose `BACKUP_POOLS` did not reach the binary (key misspelt in `mining.conf`, `MINERTIM_BACKUP_POOLS` not exported, flags replacing the env list) sees a log identical to a correctly configured one, and finds out there is no failover only during the outage. Related (P2 confirmed by reading): `connect_first` stops at the first pool that accepts, and `check_pool` checks only scheme and pin-vs-plaintext, so a backup that can never work — pin list not covering its certificate (`PinnedCertVerifier` accepts only pinned certs), wrong host, port heuristic picking the wrong mode — is also discovered only when the primary is already down. README documents the pin requirement; nothing enforces or surfaces it. Fix: one `info` line at startup listing the pools in failover order (addresses only; they are not secret). Not a blocker.

### F2 (nit, docs / item 6) — `pools` field doc comment is backwards

pool_connection.rs, field `pools`: "Empty unless `set_pools` was called, in which case `address` is the only pool." The antecedent of "in which case" reads as "`set_pools` was called"; the truth is the reverse — when `pools` is *empty*, `address` (the last `connect()` target) is the only pool, which is what `current_pool()`'s fallback implements.

### F3 (minor, pre-existing behaviour newly reachable / donation interplay) — a pool that rejects the donation wallet causes a permanent failover away from a healthy primary

`relogin_as(donation)` failure → receiver falls into `reconnect()` with `self.wallet` = donation address (captured once, before the loop). If the primary rejects that login (a private/whitelisting pool or proxy that accepts only the operator's wallet), three failures move to a backup, which accepts it; the slice then ends and `relogin_as(user)` runs on the backup. With no probing back, the user now mines on the backup for good although the primary never failed for the user's wallet. Before this PR the same case looped on the primary forever with the donation wallet (strictly worse), so this is not a regression. If *every* pool rejects the donation address, `reconnect()` cycles the whole list forever with the donation wallet and the user's wallet never mines again — pre-existing for a single pool, not made worse by failover, but it is a case where the donation wallet does persist. Either way, it is a misattributed failover with no log line saying the donation login was the cause. Separately (P3, nit, pre-existing): during a long outage `reconnect()` keeps the wallet it captured at entry, so the first successful login after a slice boundary can be the donation wallet; the next loop iteration rotates back (`rotation_settled` is bounded by `rotation_settle_ms`), so it does not persist. The donation wallet never receives the user's pass/rig-id: `login()` derives `own_wallet` per call.

### Break-tests (item 4) — source copied to scratchpad first, restored by `cp`, `cmp` confirmed identical after

Filtered set: the 10 #72 tests plus 2 existing pin tests matched by `a_pin_with`; baseline `12 passed; 252 filtered out`.

| Mutation | Killed by |
|---|---|
| M1 `failures < FAILOVER_AFTER` → `<=` | mid_session, no_job_or_share, failover_wraps |
| M2 drop reset in `login()` | a_successful_login_resets |
| M3 drop reset in `note_failed_attempt` | failover_wraps |
| M4 `relogin_as` connects to `pools[0]` | no_job_or_share |
| M5 delete up-front `check_pool` loop in `connect_first` | a_backup_with_a_bad_scheme, a_pin_with_a_plaintext_backup (30 s TLS read) |
| M6 `reconnect()` uses `self.address` (failover unwired) | mid_session, failover_wraps — **and `no_job_or_share…` hung; killed by pid** |
| M7 no wrap (`.min(len-1)`) | failover_wraps |

All seven killed. `scripts/mutants.sh` not run (see F4: a reconnect mutant can hang a test until the 300 s timeout, and the debug lib suite is ~530 s here).

Counts reproduced: lib 260 passed / 4 ignored, bin 30 passed (debug, `rtk proxy cargo test --lib --bins`, 530.9 s).

### F4 (minor, test quality) — two tests break the file's own "never call reconnect() on the test thread" rule

The helper `reconnect_within` exists because "`reconnect()` has no retry bound, so a test of it must not call it on its own thread: a broken failover would hang instead of failing." Yet `no_job_or_share_from_one_pool_reaches_the_next` and `a_single_pool_that_keeps_failing_is_retried_and_never_logs_a_switch` call `conn.reconnect()` directly inside `capture_log`. Observed under M6: `no_job_or_share…` hung indefinitely instead of failing (the run was stuck until I killed the test binary). In CI that is a job-level timeout, not a red test with a message. **Do not** fix it by routing them through `reconnect_within`: `capture_log` is thread-local (`CAPTURED_LOG.with`, pool_connection.rs:5175), so moving `reconnect()` onto a spawned thread would empty the captured lines and make the `Switching from pool` count / never-logs-a-switch assertions pass vacuously — presumably why they call it inline. The fix is a deadline *around* an inline capture: run the whole test body (capture + reconnect) on a spawned thread and `recv_timeout` its result in the test thread.

Parser break-tests (`src/bin/minertim.rs`, `--bin minertim -- backup_pool`, 5 tests): B1 env always wins over flags → 2 failed; B2 empty flag pushed instead of warned → `an_empty_backup_pool_flag_does_not_erase_the_env_list` failed; B3 option-looking value accepted → `an_option_after_backup_pool…` failed. Restored, `cmp` identical.

Miner-level test: deleting `pools.extend(self.backup_pools…)` in `Miner::initialize` → `initialize_fails_over_to_a_backup_when_the_primary_is_down` FAILED; restored, `cmp` identical. (11 mutations in total, all killed.)

Integration + lint: `cli.rs` 2 passed; `cargo clippy --all-targets` clean. Implementer's 260 / 30 / 2 reproduced.

### Item 3 — switches and composition: no finding

No safety switch touched. `--backup-pool` composition: an empty flag warns and does not erase `MINERTIM_BACKUP_POOLS` (tested, B2); flags replace env (documented, tested); a value starting with `-` is refused without echo; an empty env entry is a hard error (exit 2), i.e. fails loud. Env entries are not checked for a leading `-` (nit: a mistaken env value is then logged as a pool address; the env is operator-set, so low risk).

### Item 5 — resources: no finding (a `Vec<String>` and three atomics).

### Item 7 — concurrency: no finding (see "Settled"). Known and accepted by the brief: `TcpStream::connect` has no timeout, so a blackholed pool costs ~3 × (OS connect timeout + 5 s) before failover.

### F5 (minor, audit / item 6) — no task file, no AUDIT entry, no in-repo prediction

There is no `tasks/NET-17.md` and no `AUDIT.md` entry on the branch, so there is nowhere for the `**Review (Opus, round 1): …**` paragraph or the pre-review expected findings to land. A file `expect-net17.md` exists in the lead's scratch area dated before this review started; I did not read it (so as not to be graded against what I had seen). It should be copied into the task file/AUDIT entry so the prediction is on record. Not a blocker while there is no PR.

README / help / `mining.conf.example` claims checked against code: 3 failures, wrap, no probe-back, startup once each, accept-then-drop never fails over, shared wallet/pass/rig-id/pins, pin requires TLS on every pool — all accurate. No orphaned doc comments (the new functions were inserted above `connect()`, which had none). `#72` is the GitHub issue.

## Verdict (round 1)

**Mergeable once a PR exists and CI is green. None of the findings blocks.** No blocker, no major. F4 and F1 should be fixed before merge; F2, F3 and F5 can ride with it. Nothing crosses pools: shares/jobs are fenced by the #41 generation check, workers compare jobs by `Arc` identity, every connect path goes through the pin/plaintext guard, the donation wallet never gets the user's pass/rig-id, and — when a pool accepts the donation login — does not persist past one receiver iteration (the all-pools-reject case in F3 is pre-existing and does persist). Recommended before merge: F4 (hanging tests) and F1 (log the pool list); F2 a one-line fix; F3 at least a README sentence; F5 at PR time.

Predictions vs result: P1 confirmed, P2 confirmed (folded into F1), P3 confirmed as nit, P4 confirmed (F5), P5 wrong — the `<=` mutant is killed by three tests.

Not verified: no live pool session; no real TLS failover with a pin (only the plaintext-backup refusal and the scheme check); blackholed-host timing; `scripts/mutants.sh` not run; ARM64/JIT not relevant and not touched. Makefile hunk left to ci-reviewer.
