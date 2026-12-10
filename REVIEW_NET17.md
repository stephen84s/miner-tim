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
| 1 | Correctness vs claim | in progress |
| 2 | Silent failure | pending |
| 3 | Switches / fail-safe / composition | pending |
| 4 | Tests (break-tests) | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency | pending |

## Findings

### Settled from the code (no finding)

- **Single writer.** Every `reconnect()` call is inside `receiver_loop` (keepalive is inline on that thread; there is no separate keepalive thread). `connect_first` runs before `start_receiver`. So `pool_index`/`failed_attempts` have one writer; `current_pool()` is also read by `Miner::initialize` before the receiver starts.
- **No new lock order.** `note_failed_attempt` touches atomics only; `current_pool()` locks `address` only when `pools` is empty, a case `note_failed_attempt` returns from first. Nothing new is taken under `stream`.
- **Shares/jobs across pools (P1 confirmed).** `connect()` installs the stream and bumps `generation` in one `stream` critical section; `write_and_register` checks generation under the same lock (#41, untouched). `reconnect()` clears `current_job`, drains pending, and `login()` resets `nicehash_ext`/`nicehash_logged` and replaces `session_id`. Workers detect a new job by `Arc::ptr_eq` (miner.rs:632), not `job_id`, so a backup reusing A's job id is still a new job. A share hashed on A is refused `Stale job`, counted unsent.
- **Pins/plaintext.** Every connect (startup, reconnect, failover, `relogin_as`) goes through `connect()` → `check_pool()`. `connect_first` additionally checks all pools up front. No unpinned/plaintext path with a pin configured.
- **relogin_as uses `self.address`, not `current_pool()`.** Equal at every point `relogin_as` can run: `address` is set by the last successful `connect()`, and both `connect_first` and `reconnect()` only return success after connect+login on `pools[pool_index]`. Claim "relogin_as uses the current pool" is true in effect.
- **Makefile/binary contract** (read only, ci-reviewer owns the hunk): `run` passes `MINERTIM_BACKUP_POOLS=<quoted>`, which the binary splits on commas. Consistent with README/conf.
- **stop().** `Miner::stop` joins workers only; the receiver was never joined. A failover loop does not change shutdown (workers see `get_work() == None` and check `mining_active`).
