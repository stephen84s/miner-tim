# REVIEW_NET16_CI — Makefile hunk of NET-16 (round 1)

Scope: only `git diff origin/main...HEAD -- Makefile` (HEAD f5c365a). The Rust
is reviewed separately. GNU Make 3.81 (`/usr/bin/make`), macOS. Every mutation
ran on copies in
`/private/tmp/claude-501/s/898787134428/scratchpad/ci-rev-net16/`, where
`./target/release/minertim` is replaced by `fake.sh` (prints one `[arg]` per
argv element) and `run: build` by `run:`. No tracked file was edited.

rtk is installed and rewrites bare `make`, `ls`, `grep` and `git status` in this
shell. It printed `make: ok`, `(empty)` and `ok` in place of real output. Every
result cited below was taken or re-taken with `/usr/bin/make`, `test -e` and
`/usr/bin/git`.

## Coverage ledger (the eight items)

1. **Can it go red?** Yes. I broke the guard's subject: `make -e`, and
   `MAKEFLAGS=e`, both send an exported PASS (F1). A make-syntax PASS
   (`x$(y`) aborts every target (F2). A newline makes `sh` fail (F4, fails
   closed). See the findings.
2. **Commands and flags.** `--pass` / `--rig-id` are only emitted when the
   values are non-empty. `shell-quote` uses `$(subst ','\'',…)` correctly.
   `, ) % ( ' " $ ; & # \` and spaces all reach argv intact from the command
   line (tested with fake.sh).
3. **Required-check names.** Not touched by this hunk. `jit-macos` runs
   `make verify-jit` on macos-14 (make 3.81). The new conditionals parse on
   3.81, and the `make -n` text of build, test, verify-jit, verify-jit-linux,
   release, dist, check, audit and clean is byte-identical with and without
   PASS/RIG_ID set in the environment or on the command line.
4. **Conditional execution.** The new conditionals are `ifeq origin` and
   `$(if $(value PASS),@,)`. The origin guard misses `environment override`
   (F1). The `@` is only on the first recipe line, but a newline in PASS
   fails before anything echoes, and the sh error does not print the value.
5. **Live config.** Not applicable: no workflow or branch-protection change.
6. **Platform.** 3.81 only. The CI Linux jobs never parse `run`. No make-4
   binary was available locally, and nothing used here is 4.x-specific.
7. **Resources.** Not applicable.
8. **Coverage given up.** None for CI. A user-facing behaviour change is in F6.

## Findings

### F1 — Medium. The guard is bypassed under `make -e` / `MAKEFLAGS=e`

With `-e`, `$(origin PASS)` is `environment override`, not `environment`, so
the `ifeq` does not match. The `PASS :=` would be ignored under `-e` anyway,
because the environment beats makefile assignments.

```
PASS=envsecret RIG_ID=envrig make -e run WALLET=W  -> --pass envsecret --rig-id envrig
PASS=envsecret MAKEFLAGS=e make run WALLET=W        -> --pass envsecret
printf 'PASS=conf\n' > mining.conf; PASS=envsecret make -e run WALLET=W -> --pass envsecret
```

This is exactly the leak the block exists to stop: an unrelated exported PASS
is sent to the pool. `MAKEFLAGS=e` in a shell profile, or a parent make invoked
with `-e`, triggers it silently.

### F2 — Medium. `$(value)` protects argv only. Exported PASS is still expanded by make

GNU make expands every exported variable when it builds a recipe's environment.
A variable is exported if it came from the command line or existed in the
environment at startup. `$(value)` on the recipe line does not prevent this.

- **Introduced by this branch.** Exported PASS plus a mining.conf PASS
  containing `$(`. The conf value is exported, because PASS existed in the
  environment, and is expanded at recipe time:
  - `PASS=c$(shell touch …/pwned2)` in mining.conf with `PASS=envsecret`
    exported: the file **was created**. argv itself was correct.
  - `PASS=c$(x` in mining.conf with `PASS=e` exported:
    `mining.conf:1: *** unterminated variable reference. Stop.` for **every
    target**, including `make verify-jit` and `make test`.

  The new mining.conf.example says "A "$" needs no escaping". Without the
  exported PASS (conf only), PASS is not exported and nothing runs.
- **Pre-existing, stock GNU make.** Command-line `PASS='$(shell touch …)'`
  runs the shell on main's Makefile too (verified: `pwned_main` created).
  Command-line `PASS='x$(y'` aborts with `unterminated variable reference` on
  main as well. The branch now *invites* PASS on the command line, and its
  comment ("reads them with $(value), which keeps a literal "$" from being
  expanded by make") is only half true.

Fix: `unexport PASS RIG_ID`. With it, neither case expands, both
`$(shell…)x$(y` from the command line and `conf$(x` from conf+env reach argv
literally, and no file is created. MAKEFLAGS still carries the command-line
value, but escaped (`$$`) and unexpanded.

### F3 — Low. A trailing `\` in mining.conf swallows the next line

`PASS=abc\` followed by `RIG_ID=rig1` gives `--pass 'abc RIG_ID=rig1'`, and
RIG_ID is lost. The example documents `#`, quotes and trailing spaces, but not
this. Suggest one line in mining.conf.example.

### F4 — Low. A newline in PASS/RIG_ID fails closed

From the command line, `sh: unexpected EOF while looking for matching '`, then
`make: *** [run] Error 2`. Nothing runs and the value is not echoed. That is
acceptable.

### F5 — Low/Info. The password is on argv

The `@` hides make's echo, but `--pass '<secret>'` is in the minertim process
argv, readable by any local user via `ps -ww`. The binary already reads
`MINERTIM_PASS`, so `MINERTIM_PASS=$(call shell-quote,PASS) ./target/…` on the
recipe line would keep it off argv. A command-line PASS is also in make's own
argv and in `MAKEFLAGS` in every child's environment (same user only). Whether
it matters depends on whether PASS is treated as a secret. The `@` says it is.

### F6 — Info. Child environment changed for every target

With PASS exported in the shell, main passed it through to cargo, scripts and so
on unchanged. The branch passes `PASS=` (empty) and `MAKEFLAGS=`. Nothing in
`src build.rs scripts tests` reads `PASS`/`RIG_ID` (grep for `var("PASS"` /
`$PASS`), so this is harmless, but it is not "identical". With `unexport`, PASS
is absent instead.

### F7 — Info. `make -n run` prints the password; `$$` is literal

Expected for `-n`. `PASS=a$$b` in conf gives `a$$b`, not `a$b`. This is
consistent with "$ needs no escaping", but it differs from every other key.

### Out of scope (noted)

POOL, WALLET, THREADS, DONATE_LEVEL, NATIVE_LOOP, VERIFY_SHARES and
TLS_FINGERPRINT are still interpolated unquoted into the recipe. A conf
`POOL=x;cmd` runs `cmd`. This predates the change.

## Recommended patch (tested on 3.81 in Fix.mk)

```make
ifneq ($(filter environment%,$(origin PASS)),)
override PASS :=
endif
ifneq ($(filter environment%,$(origin RIG_ID)),)
override RIG_ID :=
endif
unexport PASS RIG_ID
```

Results with the patch:

| Case | Result |
|---|---|
| env only, with and without `-e` | no `--pass` / `--rig-id` |
| `MAKEFLAGS=e` from the environment | dropped |
| env + conf `PASS=conf` | `conf` |
| env + conf under `-e` | dropped (fails closed: the conf value is lost, pass "x") |
| command-line `PASS=cli` under `-e` with env set | `cli` |
| RIG_ID only | still echoes, no `@` |
| `,)%(` characters | intact |
| F2 cases | no expansion, no file created |

## Verdict

**Changes requested.** CI is unaffected: the file parses on 3.81 and the
existing targets' recipes are unchanged. F1 and F2 both defeat the hunk's stated
purpose, though: dropping an inherited PASS, and "$ needs no escaping". Both are
fixed by the patch above.
