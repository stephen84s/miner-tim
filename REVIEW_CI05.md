# REVIEW_CI05 — round 1, branch ci-05-make-env (faf4bbb vs origin/main a14ef61)

Scope: Makefile only. Harness: old and new Makefile copied to scratchpad with a
stub `cargo` on PATH and a stub `target/release/minertim` that prints argv/env;
/usr/bin/make (GNU 3.81). The real binary is never invoked.

## Coverage ledger
| # | Item | State |
|---|---|---|
| 1 | Can the gate still go red (env POOL/WALLET actually ignored) | done: load-bearing (G-0) |
| 2 | Commands/flags mean what the change says | done: F1-F4 (comment claims -e coverage; it has none) |
| 3 | Required-check names | n/a (no workflow change) |
| 4 | Path filters / conditionals | n/a |
| 5 | Live config | n/a (no PR, no protection change) |
| 6 | Platform assumptions | GNU make 3.81 only; no gmake 4.x on this machine, not verified there |
| 7 | Resource limits | n/a |
| 8 | Coverage given up / behaviour changes | done: F1, F2, F5; other targets lose inherited keys in their env (no consumer found in scripts/, src, benches, tests, .github; run12h.sh reads mining.conf directly) |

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

Precondition for the silent cases: the numeric keys are quoted but POOL and WALLET are not; if
POOL or WALLET is quoted too, the run fails loudly at connect/login (inferred from code, not run).
The same applies to command-line `make run 'DONATE_LEVEL="1"'`, a rarer form.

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
- `make run "WALLET=4it's"`: main failed with a shell syntax error; branch passes `[4it's]`.
- PASS still hides the command line (`make run PASS=secret` echoes only `cargo build`).
- MINERTIM_PASS / MINERTIM_BACKUP_POOLS from the shell still reach the binary when the keys are unset.

### F8 (nit) Stale comments and docs
- src/bin/minertim.rs:646-648 still cites `$(if $(NATIVE_LOOP),...)`; the Makefile now uses `opt`.
  The behaviour it describes (blank conf key suppresses the flag) still holds.
- mining.conf.example / README: the "quotes become part of the value" warning is written for
  PASS/RIG_ID only. On the branch it is true of every key (F1). With the proposed patch it
  stays true of PASS/RIG_ID only, so no doc change is needed for F1.
- Blank POOL (`make run POOL=`) now passes an empty first argument `[]` instead of shifting the
  wallet into the pool slot. An improvement; a `$(error)` would be clearer (not patched).

## Proposed patch (tested in scratch copy, not applied)
/private/tmp/claude-501/s/898787134428/scratchpad/ci05-review.patch (diff branch -> patched Makefile):
1. Reset value written literally (`$(if $(filter POOL,$(k)),pool.supportxmr.com:443)`), no
   `$(k)_DEFAULT` lookup (F3).
2. Non-free-text keys read with `$($(1))` (make-expanded, as on main), stripped, one surrounding
   `"..."` or `'...'` removed, then single-quoted (F1, F2). PASS/RIG_ID unchanged.
3. Guard variables and helpers declared `override`, so `make -e` cannot replace them;
   `CONF_BY_E` (origin exactly "environment override") makes `run` stop with an error naming
   the keys -e took from mining.conf (F4). `make -e test` is unaffected.
4. `CONF_FROM_ENV` (inherited, non-empty) printed by `run` as a `$(warning)` (F5).

Patched results (scratchpad all.sh, 30 cases, old/new/patched outputs in scratchpad all.out
and patched.out): quoted, reference and comment confs give main's argv; env POOL ignored with
a warning; WALLET_DEFAULT / POOL_DEFAULT no longer substitute; `-e` with POOL in env and conf
stops with "make -e replaced POOL from mining.conf with the environment; run without -e"
(also under `--no-print-directory -e`, `MAKEFLAGS=e`, and env `run-checks= CONF_KEYS= CONF_BY_E=`);
`-e` with no conf key in env runs normally; PASS `a$b c` and RIG_ID `it's` unchanged; command-line
`CONF_KEYS=` cannot disable the guard. Can-it-go-red evidence for pieces 1, 2 and 4 is the
branch itself, which lacks them and gives the bad output in the matching case. For piece 3,
a copy with `override` removed from CONF_KEYS, CONF_BY_E and run-checks, run with
`env POOL=evil:1 run-checks= CONF_KEYS= CONF_BY_E= make -e run`, gives `[evil:1]` with POOL
exported to cargo; the patched copy stops. So `override` is load-bearing.
PASS hiding re-checked on the patched copy without -s: only `cargo build --release` is echoed;
the empty `$(run-checks)` line prints nothing.
Note: the patch changes BACKUP_POOLS from main too: main read it with `$(value)` and did not
strip quotes; patched expands it and strips one surrounding pair (a `$` in a pool list is not
meaningful). Like the branch's `ifndef WALLET`, the run-checks errors fire after the `build`
prerequisite has run cargo (recipe-time expansion); not patched.

```diff
@@ -31,20 +31,28 @@
 # Every key above is read from mining.conf or the make command line only. One
 # inherited from the shell is ignored: an unrelated exported PASS would be sent
 # as the login password, and an exported POOL or WALLET would redirect mining.
-# "environment%" also matches "environment override" (make -e). unexport stops
-# make expanding these values while building a recipe's environment.
-CONF_KEYS := POOL WALLET THREADS DONATE_LEVEL NATIVE_LOOP VERIFY_SHARES \
-             TLS_FINGERPRINT PASS RIG_ID BACKUP_POOLS
-POOL_DEFAULT := pool.supportxmr.com:443
-$(foreach k,$(CONF_KEYS),$(if $(filter environment%,$(origin $(k))),$(eval override $(k) := $$($(k)_DEFAULT))))
+# The reset value is written literally, never looked up: a $(k)_DEFAULT read
+# from the environment must not stand in for the key it replaces. Everything
+# here is `override` so that make -e, under which the environment beats every
+# plain assignment, cannot replace the guard itself; `run` refuses to start if
+# -e did replace a key. unexport stops make expanding these values while
+# building a recipe's environment.
+override CONF_KEYS := POOL WALLET THREADS DONATE_LEVEL NATIVE_LOOP VERIFY_SHARES \
+                      TLS_FINGERPRINT PASS RIG_ID BACKUP_POOLS
+override CONF_FROM_ENV := $(strip $(foreach k,$(CONF_KEYS),$(if $(filter environment%,$(origin $(k))),$(if $(strip $(value $(k))),$(k)))))
+override CONF_BY_E := $(strip $(foreach k,$(CONF_KEYS),$(if $(findstring environment override,$(origin $(k))),$(k))))
+$(foreach k,$(CONF_KEYS),$(if $(filter environment%,$(origin $(k))),$(eval override $(k) := $(if $(filter POOL,$(k)),pool.supportxmr.com:443))))
 unexport $(CONF_KEYS)
-# `run` single-quotes every value for the shell and reads it with $(value), so
-# neither the shell nor make interprets it. PASS and RIG_ID are passed exactly
-# as written; `conf-word` also strips surrounding blanks, for the other keys.
-shell-quote = '$(subst ','\'',$(value $(1)))'
-conf-word = '$(subst ','\'',$(strip $(value $(1))))'
-set = $(strip $(value $(1)))
-opt = $(if $(call set,$(1)),$(2) $(call conf-word,$(1)),)
+# `run` single-quotes every value for the shell. PASS and RIG_ID are free text,
+# read with $(value) and passed exactly as written. The other keys are expanded
+# by make as before (so `POOL = $(HOST):443` keeps working), stripped, and lose
+# one surrounding pair of quotes, which the shell used to remove.
+override shell-quote = '$(subst ','\'',$(value $(1)))'
+override conf-val = $(patsubst "%",%,$(patsubst '%',%,$(strip $($(1)))))
+override conf-word = '$(subst ','\'',$(call conf-val,$(1)))'
+override set = $(call conf-val,$(1))
+override opt = $(if $(call set,$(1)),$(2) $(call conf-word,$(1)),)
+override run-checks = $(if $(CONF_BY_E),$(error make -e replaced $(CONF_BY_E) from mining.conf with the environment; run without -e))$(if $(CONF_FROM_ENV),$(warning ignoring $(CONF_FROM_ENV) from the environment: set them in mining.conf or on the make command line))
 
 VERSION   := $(shell grep '^version' Cargo.toml | head -1 | sed 's/.*"\(.*\)".*/\1/')
 DIST_NAME := minertim-$(VERSION)-macos-arm64
@@ -73,6 +81,7 @@
 
 # The PASS prefix must stay first in the recipe line: its "@" hides the line.
 run: build
+	$(run-checks)
 ifndef WALLET
 	$(error WALLET is required. Usage: make run POOL=host:port WALLET=your_address THREADS=N)
 endif
```
A first draft of the -e check read MAKEFLAGS' first word and missed `--no-print-directory -e`
(3.81 puts long options first); the origin-based check replaced it.
Residue: `WALLET=$$(cmd)` shell substitution is still not run (passed as `$(cmd)`, fails
loudly); `THREADS="4` (unbalanced) passes `"4` and auto-detects silently (on main an unbalanced
quote was a shell syntax error).

## Verdict
Not mergeable as is. G-0 holds: the plain-env hole is closed. But F1 and F2 break mining.conf
forms that worked on main, two of them silently (DONATE_LEVEL falls to 5%, THREADS to auto),
against issue #93's explicit requirement, and F3 is a new hole introduced by the change. With
the patch above or an equivalent, mergeable.
Not verified: GNU make 4.x (not installed); the real binary's response to quoted POOL/WALLET
(inferred from code); anything against a live pool.
