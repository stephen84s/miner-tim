# Review: NET-11 (#77, #67), round 1

Reviewer tier: Sonnet 5.5 (pr-reviewer). Branch `net-11-algo`, head 06ae2ce,
base 43548e9 = `origin/main` tip after `git fetch` (rebased, up to date).
Diff: `src/pool_connection.rs` only (+200/-1). No JIT, vm.rs, benches, workflows,
Makefile, scripts or cargo config touched — nothing to hand off.
No PR exists, so CI has not run; nothing here rests on CI.

## Coverage ledger

| # | Item | Status |
|---|------|--------|
| 1 | Correctness of change | done — F1, F2, F8 |
| 2 | Silent failure | done — refusals are loud (error!/Err); F1 is the behavioural gap |
| 3 | Safety switches | n/a — no switch touched; the refusal fails closed (no job/no login), the correct direction |
| 4 | Tests (break-tests) | done — F4; mutants + 2 manual mutations; full suite + clippy green |
| 5 | Resource use | done — nothing allocated |
| 6 | Docs / audit | done — F3, F5, F6, F7 |
| 7 | Concurrency | done — no new shared state; refused job does not touch generation or current_job |

## Verification performed

- `rtk proxy cargo test --lib -- tls_tests`: 64 passed, 1 ignored (includes all 3 new tests;
  the ignored one is the #44 diagnostic `control_a_chatty_receiver_lets_a_submit_through`, not a
  live login test).
- Full `rtk proxy cargo test` (debug): lib 206 passed / 0 failed / 3 ignored; bin 20 passed —
  matches the implementer's "206+20".
- CI lint command `cargo clippy --all-targets --locked -- -D warnings`: clean (aarch64 macOS;
  CI runs it on x86_64 Linux, not reproduced here). `cargo fmt --check` is not a gate and the
  whole tree is already drifted, so not assessed.
- Live probe (one raw login per form, no mining), pool.supportxmr.com:3333 plain:
  string `algo` -> `invalid login params: json: cannot unmarshal string into Go struct
  field LoginRequest.algo of type []string`; array `["rx/0"]` -> job with `algo:"rx/0"`.
  Confirms #77. (MoneroOcean :10128 and xmrpool.eu:3333 probes timed out with my
  placeholder wallet; not evidence either way. The lead's probes stand for those.)
- `./scripts/mutants.sh 'job_algo_unsupported|parse_job|PoolConnection::login|handle_pool_message' 'tls_tests::'`:
  24 mutants, 13 caught, 10 unviable (all let-chain `&&`->`||`), 1 missed — the missed one is
  `handle_pool_message:1255 == -> !=` on the pre-existing KEEPALIVED debug/warn branch, not this diff.
- Manual: `eq_ignore_ascii_case` -> `==` fails `job_algo_is_checked_and_aliases_accepted`
  (panics at 1737, "RX/0"). Deleting the login algo check fails
  `a_login_offering_a_non_rx0_job_fails` (panic at 4018, "must fail"). Restored from a copy; tree clean.
- Upstream job `algo` spellings for Monero (sources fetched 2026-12-09):
  P2Pool `stratum_server.cpp` L350/L954 `"algo":"rx/0"`; MoneroOcean nodejs-pool
  `coins/xmr.js` L9 `algo: "rx/0"` is a coin config value, not the job builder — the live job
  `algo` "rx/0" rests on the lead's MoneroOcean probe; xmrig-proxy `Miner.cpp` L131/L183
  `job.algorithm().name()` (= "rx/0") or a forwarded string; Snipa nodejs-pool (`pool.js`
  `getJob` L478-542, which builds the job object; `coins/xmr.js` has no `algo` either) and
  jtgrassie/monero-pool (`pool.c`, no `algo` string at all) send no `algo` (accepted as absent); dvandal cryptonote-nodejs-pool L531-532 sends operator-configured
  `config.includeAlgo` verbatim (free-form — but xmrig would refuse a non-alias too, see F2).
  No real rx/0 job spelling found that the new check refuses.

## Findings

### F1 — Low/Medium: a refused mid-session job leaves the miner grinding a job the pool has abandoned; xmrig closes the connection instead
`handle_pool_message` logs error! and keeps `current_job`. No wrong-algorithm hash results
(the kept job is a genuine rx/0 job and its generation is unchanged, so shares are correct for
it), so this is not a wrong-hash bug. But the realistic trigger is the RandomX v2 fork
(xmrig v6.27.0 already has `rx/2`, Algorithm.cpp L80/L258-259; see PLAN_RANDOMX_V2.md): the pool
switches to rx/2, and MinerTim keeps hashing and submitting shares against a superseded
template indefinitely — rejected shares at full power draw, and on pools with invalid-share
banning (nodejs-pool, dvandal `checkBan`) a ban risk. xmrig's `Client::parseNotification`
(Client.cpp L808-815) calls `close()` when `parseJob` fails, which reconnects and, if the pool
still offers only the other algo, ends in the login refusal this PR adds. Suggest: on a refused
algo job, clear `current_job` (workers idle on `get_work() == None`), or route to `reconnect()`
like xmrig. The error text "the previous job, if any, stays in force" accurately describes
the current behaviour, so this is a design question, not a mislabel.

### F2 — Low: the alias list omits two rx/0 aliases from the very xmrig lines it cites; non-string handling diverges from xmrig
`job_algo_unsupported`'s doc says "Aliases follow xmrig's Algorithm.cpp" and the brief cites
L253-257. Those lines are: `rx/0` (auto), `randomx/0`, `randomx/test`, `rx/test`, `randomx`, `rx`.
`randomx/test` and `rx/test` map to RX_0 in xmrig and are refused here. No mainnet pool is known
to send them, so impact is a spurious refusal on a test pool at most (fails closed, logged).
Either add them or change the comment to say the list is a deliberate subset.
Separately: xmrig reads `algo` with `Json::getString`, which returns nullptr for a non-string,
so xmrig treats `"algo": ["rx/0"]` or `0` in a *job* as absent and falls back to the pool/coin
algo; this code refuses them. Fail-closed and no pool is known to do it — Info, but the test
comment ("is not a valid job algo") states a policy, not an upstream fact.

### F3 — Low: orphaned comment in `handle_pool_message`
The block comment at L1181-1185 ("A job that will not parse is declined ... Log it once per
occurrence") describes the could-not-be-parsed `warn!`, but the new algo `error!` block was
inserted directly beneath it, so the comment now heads the wrong block. Move the new block
above the comment or give it its own. (This repo's known "splice under an existing comment" shape.)

### F4 — Low: handler path untested (implementer-flagged, confirmed)
No test drives `handle_pool_message` with a non-rx/0 job. Install-refusal is structurally
covered because the handler installs only via `parse_job`, whose guard is tested (the
`parse_job -> None`/guard mutants are caught). Untested: the `error!` emission and the
warn-suppression `job_algo_unsupported(..).is_none() &&` (cargo-mutants marks the `&&`->`||`
mutants unviable in a let-chain, so they give no signal). Also, in
`a_login_offering_a_non_rx0_job_fails` the `get_work().is_none()` assertion cannot fail from the
algo logic alone: `relogin_as` clears `current_job` first and `parse_job` would refuse the job
anyway. The `Err` assertion is what carries the test (confirmed by mutation).
If F1 is adopted, a handler-level test of "refused job clears/keeps current_job" becomes the
load-bearing one and should be added.

### F5 — Medium (doc accuracy): CLAUDE.md and agent docs now state the old string form
`CLAUDE.md:660` documents the login as `"algo":"rx/0"` (and cites `pool_connection.rs:249` for
the agent string; it is now L607). `.claude/agents/pr-reviewer.md:115` repeats
`Login carries "algo":"rx/0"`, `AGENTS.md:159` likewise, and `RANDOMX_V2_SEMANTICS.md:607` says
"MinerTim currently hard-sends `"algo":"rx/0"`". These are the files later agents trust; after
this PR they describe exactly the form that #77 shows supportxmr rejects. Update CLAUDE.md:660
and pr-reviewer.md:115 at minimum (the brief's own copy of the CLAUDE.md facts also has it).

### F6 — Info: login refusal ordering and reconnect loop (implementer-flagged, confirmed harmless)
`session_id` is written before the algo check, so a refused login leaves the new id stored. Every
caller tears the stream down on `Err` (`relogin_as` L1156-1158, `reconnect` L1100,
`initialize` exits), and `current_job` is already `None`, so no submit or keepalive can use it.
A pool serving only non-rx/0 makes `reconnect()` loop with a `warn!` every RECONNECT_DELAY that
names the algo — loud, matches the pre-existing behaviour for any persistent login failure.
A donation relogin refused this way leaves the loop reconnecting under the donation wallet, the
same as any other failed donation relogin today. Moving the check above the `session_id` write
would be tidier; not required.

### F7 — Info (audit process): no NET-11 task file or AUDIT entry yet, no pre-registered review prediction
`tasks/` has no NET-11 file and `AUDIT.md` has no NET-11 entry (only the RESEARCH-03 issue
note at L8391, whose `pool_connection.rs:1556-1573` line cite is now stale but is a merged entry
— leave it). The entry should record this review round (tier, findings, false positives) and
the PR has no prior written prediction of expected review findings.

### F8 — Info (follow-up, not a defect in this diff): absent `algo` = rx/0 is the residual wrong-hash path after the RandomX v2 fork
`job_algo_unsupported` treats an absent `algo` as rx/0. Snipa nodejs-pool and monero-pool never
send `algo`; after the v2 fork such a pool would serve rx/2 blobs with no `algo`, and MinerTim
would mine them as rx/0 — every share wrong, and the share verifier cannot see it (both paths
are rx/0). #67's guard cannot close this. xmrig does: with no `algo` it derives the algorithm
from the coin and the blob's major version (Client.cpp L391-396). Track with PLAN_RANDOMX_V2
(e.g. refuse an absent-`algo` job whose blob major version is v17+). Pairs with F1: both are
fork-day behaviour.

## Attack questions from the brief — answers

- Real rx/0 job refused? None found across P2Pool, MoneroOcean/nodejs-pool, Snipa nodejs-pool,
  monero-pool, xmrig-proxy, supportxmr (live: "rx/0"). Only gaps: `rx/test`/`randomx/test` (F2).
- `algo` only in later jobs / only at login: per-job check, absence = rx/0, so a pool that sends
  it later is checked then; nothing reads an `algo` outside `job` (login `result`-level algo is
  ignored), consistent with xmrig.
- relogin_as / generation (#41): refused job never reaches `current_job` and does not bump
  `generation`; a refused donation relogin returns Err and follows the existing reconnect path (F6).
- Keeping the previous job on a mid-session switch: shares are correct rx/0 hashes for the old
  job, never wrong-algo hashes; cost is stale work (F1).

## Verdict

**Approve with changes.** No wrong-hash or memory-safety defect. Both fixes are correct and
confirmed (#77 live on supportxmr; #67 against five upstream implementations). Before merge:
F5 (doc that agents trust), F3 (orphaned comment), F2 (alias list vs. cited lines). F1 is a
design decision the lead should make explicitly and record; F4 follows from it.

---

# Review: NET-11, round 2

Reviewer tier: Opus 5.5 (pr-reviewer), cold. Branch `net-11-algo`, head 7691f50,
merge-base = `origin/main` tip e283e95 after `git fetch` (up to date). Scope: the round-1 fix
commit 7691f50 (F1 withdraw-on-foreign-algo, F2 aliases, F3 comment, F5 docs, new handler test).
Diff touches `src/pool_connection.rs` and four docs only — nothing to hand off to jit-/ci-reviewer.
No PR, so no CI evidence exists either way.

## Coverage ledger (round 2)

| # | Item | Status |
|---|------|--------|
| 1 | Correctness of change | done — R2-1, R2-2 |
| 2 | Silent failure | done — withdraw is logged at error! per foreign job; no swallowed error |
| 3 | Safety switches | n/a (none touched) |
| 4 | Tests / break-tests | done — R2-4 (3 mutations, all caught) |
| 5 | Resource use | done — nothing allocated; paused workers keep VM and one Arc<Job> (pre-existing reconnect behaviour) |
| 6 | Docs / audit | done — R2-3, R2-5, R2-6, R2-7; NET-11 AUDIT entry still absent (round-1 F7 stands) |
| 7 | Concurrency (current_job clear) | done — R2-1 |

## Findings (round 2)

### R2-1 — F1 fix (withdraw on foreign algo): correct; no defect found
Traced every reader and writer of `current_job` (`grep -n current_job src/pool_connection.rs`;
`get_work` callers across `src/`):
- **Writers** are `login()` (L707), `reconnect()` (L1120), `relogin_as()` (L1188) and
  `handle_pool_message()` (clear L1247, install L1280). All run on the receiver thread
  (`receiver_loop` L958 is the only caller of the last three; `login` runs from them or from
  `Miner::initialize`, which calls `connect`/`login`/`start_receiver` in that order at
  miner.rs:193-195). Single writer, so no lost update between the
  clear and a following install.
- **Reader** is only `get_work()`, called only by `miner.rs:630`. On `None` a worker sleeps 100 ms
  and re-polls (`miner.rs:630-635`); it keeps its cached `Arc<Job>` and VM. Nothing else
  (stats, rotation gate, keepalive, silence detector) reads `current_job`.
- **Silent-pool detector (NET-02)** keys on `last_recv` (bytes received, L970-1108), not on
  `current_job`; the foreign job itself refreshes `last_recv`. A withdrawn job cannot trigger a
  reconnect loop.
- **Re-pickup after the gap**: `parse_job` makes a fresh `Arc` per job and the worker's cached
  `Arc` keeps the old allocation alive, so `is_new_job`'s `Arc::ptr_eq` cannot alias (no ABA);
  a worker with no cache returns true. Pipeline state is reset by `is_new_job`. The new test's
  third step (j3) shows reinstall at the handler level.
- **In-flight work**: a worker that fetched j1 before the clear finishes at most one hash (plus
  the verifier's reference hash if it found a share), and `submit_share` checks only
  `generation`, which the withdraw does not bump. So such a share is still sent and, if the pool
  has abandoned j1, rejected. Same race as any ordinary job replacement; window is one hash.
  Strictly better than round 1's behaviour (continuous stale submissions). Info, no action.
- **Consistency with `login()`**: login with a foreign initial job returns `Err` → reconnect
  loop (loud `warn!` per attempt); mid-session it stays connected, idle, with an `error!` per
  foreign job. Different shapes, both fail closed and both loud. A donation rotation during a
  pause goes through `login()` and becomes the reconnect loop (round-1 F6, pre-existing).
- xmrig cite verified against v6.27.0 `Client.cpp` (fetched 2026-12-09): `parseNotification`
  L806-818 calls `close()` when `parseJob` fails; `parseJob` fails on `verifyAlgorithm`
  (L424-427, code 6). Accurate for an algo the miner will not mine. (Nuance: xmrig also closes on
  a *malformed* job, where MinerTim keeps the previous job — pre-existing, outside this diff.)

### R2-2 — F2 aliases: correct
`Algorithm.cpp` @v6.27.0 L79 `kRX_0 = "rx/0"`, L253-257 aliases `randomx/0`, `randomx/test`,
`rx/test`, `randomx`, `rx` — all RX_0; `rx/2`, `rx/v2`, `randomx/v2` map to RX_V2 (L258-259) and
are refused here, as they must be. xmrig compares with `strcasecmp` (L173), matching
`eq_ignore_ascii_case`. Non-string `algo`: xmrig `Json::getString` (Client.cpp L386) treats it as
absent; the doc comment states the divergence and its fail-safe direction correctly.

### R2-3 — F3 comment placement: fixed
New block has its own comment; the malformed-job comment now heads the malformed-job `warn!`
and its "previous one stays in force" is still true for that path.

### R2-4 — Tests: new test is load-bearing (break-tested)
Copy at scratchpad, restored by `cp` after each; `git status` clean afterwards.
- M1 delete the `*current = None` block → `a_mid_session_job_for_another_algo_withdraws_the_current_job`
  FAILS at L2927 (the withdraw assertion). Confirms the lead's break-test.
- M2 delete `parse_job`'s `job_algo_unsupported` guard → same test FAILS at L2927 (j2 installed
  after the clear). So the test also guards install-refusal at handler level, closing round-1 F4.
- M3 drop `"rx/test"` from the alias list → `job_algo_is_checked_and_aliases_accepted` FAILS at L1803.
Not covered (acceptable): the `error!` text; that `generation` is not bumped by the withdraw.
Still untested from round-1 F4, and now more consequential (minor): the warn-suppression term
`job_algo_unsupported(job_data).is_none() &&` in the malformed-job branch. Delete it and a
foreign job logs the `error!` *and* "could not be parsed; keeping the previous job" — the
second now false, because the job was just withdrawn. Asserting on logs is awkward here; a note
is enough.

### R2-8 — Nit: "keeping the previous job" can now be logged when there is none
After a withdraw, a following *malformed* job logs "could not be parsed; keeping the previous
job" while `current_job` is `None`. Same was already true after `reconnect()`/`relogin_as()`
clear it, so not new in kind; wording like "keeping the current job, if any" would be exact.

### R2-5 — Minor (doc accuracy): AGENTS.md L159 was edited but still says `"pass":"android"`
The line was rewritten to fix `agent` and `algo`, yet keeps `"pass":"android"`; `login()` sends
`"pass": "x"` (pool_connection.rs:655) and CLAUDE.md:661 says `"x"`. A line touched to be made
accurate should be accurate. (AGENTS.md is broadly Android-era stale — no Android code is in the
tree — so this is minor, not a blocker.)

### R2-6 — Info: PLAN_RANDOMX_V2.md L109/L232 still describe the pre-NET-11 world
L232 "send `"rx/0"` for now; pools should auto-detect from job major_version" is not
contradicted outright (the login still offers only rx/0), but after #67 a job tagged `rx/2` is
refused and withdraws work, and absent `algo` is treated as rx/0 regardless of blob version
(round-1 F8). Worth one line in the plan when F8 is tracked; not this PR's to fix.

### R2-7 — Info: pr-reviewer.md L115 now an over-long line
Pure formatting; the content is correct.

## Verification performed (round 2)
- `rtk proxy cargo test` (debug, aarch64 macOS): lib 216 passed / 0 failed / 3 ignored; bin 22
  passed; doctests 0 (none exist). Reconciled by counting `#[test]` in `src/`: 237 on
  `origin/main` e283e95 (SEC-04 #79 added tests since round 1's base 43548e9, which had 226),
  plus 4 on this branch (3 round-1 + 1 in 7691f50) = 241 = 216 + 3 ignored + 22.
- `cargo clippy --all-targets --locked -- -D warnings`: clean (aarch64 macOS only; CI's x86_64
  Linux lint not reproduced, and no PR exists so CI has not run).
- Break-tests M1-M3 as in R2-4; working tree clean afterwards.
- xmrig v6.27.0 `Algorithm.cpp` and `Client.cpp` fetched from raw.githubusercontent.com.

Not verified: behaviour against a live pool that switches algo mid-session (none exists to
probe); the x86_64 CI jobs.

## Verdict (round 2)
**Mergeable once the AUDIT.md entry exists.** No blocker or major. The F1 withdraw is
correct under concurrency: single writer, workers idle on `None`, the silence detector is
unaffected, re-pickup is sound, and the in-flight window is one hash. F2, F3 and F5 are fixed
and the F2 citation is accurate. The new handler test fails under both relevant mutations.
Before merge: fix R2-5 (one-word doc fix) if convenient, and write the NET-11 AUDIT entry with
both review rounds (round-1 F7). R2-6 and R2-7 are optional.

Process note: commit trailers carry `Co-Authored-By` only; no session URL was supplied for the
`Claude-Session:` trailer that `_shared-context.md` rule 7 asks for.
