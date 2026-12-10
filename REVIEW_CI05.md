# REVIEW_CI05 — round 1, branch ci-05-make-env (faf4bbb vs origin/main a14ef61)

Scope: Makefile only. Harness: old and new Makefile copied to scratchpad with a
stub `cargo` on PATH and a stub `target/release/minertim` that prints argv/env;
/usr/bin/make (GNU 3.81). The real binary is never invoked.

## Coverage ledger
| # | Item | State |
|---|---|---|
| 1 | Can the gate still go red (env POOL/WALLET actually ignored) | done: load-bearing (G-0) |
| 2 | Commands/flags mean what the change says | pending |
| 3 | Required-check names | n/a (no workflow change) |
| 4 | Path filters / conditionals | n/a |
| 5 | Live config | n/a (no PR, no protection change) |
| 6 | Platform assumptions | pending |
| 7 | Resource limits | n/a |
| 8 | Coverage given up / behaviour changes | pending |

## Findings
(as found)

### G-0 (pass) The guard is load-bearing
Copy `noguard/` = new Makefile minus the `$(foreach ...)` line. Conf `WALLET=4w`,
`env POOL=evil:1 make run`: old argv `[evil:1] [4w]`, noguard `[evil:1] [4w]`,
new `[pool.supportxmr.com:443] [4w]`. The plain-env case is fixed.

### F1 (major) Quoted values in mining.conf, previously dequoted by the shell, now reach the binary with the quotes
Conf `POOL="stratum+ssl://my.pool:443"`, `WALLET="4wallet"`, `THREADS="4"`, `DONATE_LEVEL="1"`,
`NATIVE_LOOP="off"`, `VERIFY_SHARES="on"`, `TLS_FINGERPRINT="AC:10:BF"`:
- old argv: `[stratum+ssl://my.pool:443] [4wallet] [4] [--donate-level] [1] [--native-loop] [off] ...`
- new argv: `["stratum+ssl://my.pool:443"] ["4wallet"] ["4"] [--donate-level] ["1"] [--native-loop] ["off"] ...`

Same with single quotes (`['4']`, `['1']`). Binary consequences (src/bin/minertim.rs):
- THREADS: `.parse().ok().unwrap_or_else(recommended_thread_count)` (l.106): silently auto.
- DONATE_LEVEL: `parse_donate_level` ignores an unparsable value (l.344-359): silently 5%
  (startup log prints the level, no warning). Costs the user 4 points of hashrate.
- NATIVE_LOOP / VERIFY_SHARES: warning, then fail-safe direction (off / on). Loud enough.
- TLS_FINGERPRINT: exit 2. POOL / WALLET: quoted host / wallet, fails at connect/login (not run).

Issue #93: "passing them on the command line or in mining.conf must keep working".
mining.conf.example warns about quotes for PASS/RIG_ID only. BACKUP_POOLS="..." was already
broken on main (shell-quoted since NET-17), not new.

### F2 (major) Make references inside values are no longer expanded
Conf `HOST=my.pool`, `POOL=$(HOST):443`, `THREADS=$(shell echo 3)`, `DONATE_LEVEL=$(MINDON)`, `MINDON=1`:
- old argv `[my.pool:443] [4wallet] [3] [--donate-level] [1]`
- new argv `[$(HOST):443] [4wallet] [$(shell echo 3)] [--donate-level] [$(MINDON)]`

THREADS and DONATE_LEVEL then fall back silently (as F1). `POOL:=$(HOST):443` still works
(simple variable). `WALLET=$$(echo 4fromshell)` (shell substitution): old `[4fromshell]`, new
`[$$(echo 4fromshell)]`. mining.conf is a makefile fragment make already executes, so
expanding these eight keys adds no trust exposure; the env path is closed by the reset,
not by `$(value)`.

### F3 (minor) `<KEY>_DEFAULT` is looked up as a variable: an environment WALLET_DEFAULT replaces an inherited WALLET
Only `POOL_DEFAULT` is defined; the other nine `$(k)_DEFAULT` names resolve from the environment.
No conf, `env WALLET=4mine WALLET_DEFAULT=4attacker make run`: old `[4mine]`, new
`[pool.supportxmr.com:443] [4attacker]`. Under `make -e`, `POOL_DEFAULT=evil:2 POOL=x:1`
gives new `[evil:2]`. Needs two exported variables, one with an odd name, hence minor; but
the change created it and it inverts the guard's purpose.

### F4 (minor) make -e: the comment says the guard covers it; it does not, and the fallback is silent
- Conf POOL=stratum+tcp://127.0.0.1:3333, NATIVE_LOOP=off; `env POOL= NATIVE_LOOP= make -e run`:
  old `[4w] [--donate-level] [1]` (args shifted, wallet read as pool: broken loudly);
  new `[pool.supportxmr.com:443] [4w] [--donate-level] [1]`: conf pool and NATIVE_LOOP=off both
  lost silently. User's own wallet, so not a fund redirect; supportxmr needs pins per
  mining.conf.example so it likely fails at TLS (not run against the real pool).
- `env CONF_KEYS= POOL=evil:1 make -e run`: new argv `[evil:1] ...` and cargo sees POOL exported.
  Under -e every makefile variable (CONF_KEYS, conf-word, POOL_DEFAULT) is env-overridable,
  so the guard is trivially disabled. Only refusing -e for `run` is sound.
- env WALLET + -e: new stops with "WALLET is required" although WALLET is set in conf and env.

### F5 (minor) Keys exported in the shell and absent from the conf are now dropped silently
`env NATIVE_LOOP=off DONATE_LEVEL=1 THREADS=4 make run`, conf `WALLET=4w`:
old `[pool.supportxmr.com:443] [4w] [4] [--donate-level] [1] [--native-loop] [off]`,
new `[pool.supportxmr.com:443] [4w]`. Intended, and a conf copied from the example assigns
every key (file beats env), so only partial/no-conf users are hit. Worst case: NATIVE_LOOP=off,
the emergency JIT switch, silently back on. A `$(warning)` naming dropped non-empty keys fixes
visibility. `env WALLET=4w make run` with no conf now errors "WALLET is required" (loud).

### F6 (nit, pre-existing pattern) `+=` in the conf on an inherited key keeps the env value
env `BACKUP_POOLS=evil:1`, conf `BACKUP_POOLS += c:3`: origin becomes `file`; old and new both
pass `MINERTIM_BACKUP_POOLS=evil:1 c:3`. Now applies to every key.

### F7 (nit, out of scope) MAKEFLAGS-borne definitions count as command line
`env MAKEFLAGS=POOL=evil:1 make run`: `[evil:1]` in old and new.

### Improvements observed (not findings)
- Inline comments / trailing blanks: identical argv; BACKUP_POOLS trailing blanks now stripped.
- `TLS_FINGERPRINT=AA:BB, CC:DD`: old split into `[AA:BB,] [CC:DD]` (stray positional), new one arg.
- `export POOL=...` in conf: argv identical, no longer leaks into cargo's env.
- `override THREADS=6`, `POOL:=...` unchanged.
