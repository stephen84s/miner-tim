# REVIEW_NET17_CI — Makefile hunk of NET-17 (backup-pool failover), round 1

Scope: `git diff origin/main...HEAD -- Makefile` on `net-17-failover` at `1e9c887`.
The Rust is reviewed separately. Tested with `/usr/bin/make` (GNU Make 3.81) on a
scratch copy of the Makefile whose `build` recipe is replaced by `@:` and whose
`./target/release/minertim` is a shell stub printing argv, `MINERTIM_BACKUP_POOLS`,
`MINERTIM_PASS` and any `BACKUP_POOLS` leaked into its environment.
Harness: `/private/tmp/claude-501/s/898787134428/scratchpad/mk/`.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Can the gate still go red? | N/A as a gate: no CI job runs `make run`. This hunk has **no automated check at all**; the scratch harness below is the only verification. |
| 2 | Commands/flags exist and mean what is claimed | Done. `MINERTIM_BACKUP_POOLS` is read at `src/bin/minertim.rs:123`; `$(value)` + `shell-quote` delivers it literally (tested). |
| 3 | Required-check names | N/A: no workflow change. |
| 4 | Path filters / conditionals | N/A: no workflow change. The only conditional is `$(if $(value BACKUP_POOLS),…)`, tested both ways. |
| 5 | Live config vs description | N/A: no branch-protection or workflow change. |
| 6 | Platform assumptions | Only GNU Make 3.81 (`/usr/bin/make`) tested; no `gmake` installed, 4.x not verified. |
| 7 | Resource limits | N/A. |
| 8 | Coverage given up | Nothing removed. Note: `make run` stays untested by CI. |

## Test matrix (before any patch)

| Case | MINERTIM_BACKUP_POOLS seen by binary | Notes |
|---|---|---|
| unset | unset | ok |
| cmdline `BACKUP_POOLS=a:1,b:2` | `a:1,b:2` | ok, but `BACKUP_POOLS` also leaks into the child env |
| cmdline with spaces, `'` and `"` | exact | ok |
| cmdline `a$HOME:1` | `a$HOME:1` literal | ok; the leaked `BACKUP_POOLS` copy is make-expanded to `aOME:1` |
| cmdline `$(shell echo PWNED >&2; …)` | literal | **`PWNED` printed**: make expanded it while building the recipe env. Same payload in `PASS`: not expanded (unexported). Also fires on `make help`. |
| env `BACKUP_POOLS=env:1` | `env:1` | **inherited value honoured** |
| env + `make -e` | `env:1` | honoured |
| env + `MAKEFLAGS=e` | `env:1` | honoured |
| env `$(shell …)` (plain, `-e`, `MAKEFLAGS=e`) | literal | not expanded (environment origin) |
| `mining.conf` `c:1,d$$x:2` | `c:1,d$$x:2` | literal, consistent with `PASS` (NET-16 F7) |
| `mining.conf` + env, no `-e` | conf value | conf wins |
| `mining.conf` + env, `-e` | `env:1` | **env beats the user's mining.conf** |
| `mining.conf` with `$(shell echo CONF-SHELL …)` + env `BACKUP_POOLS` exported | literal | **`CONF-SHELL` printed** — exactly NET-16 CI F2 (rated Medium there) |
| exported `MINERTIM_BACKUP_POOLS`, `BACKUP_POOLS` unset | `inh:1` | passed through, as the Makefile comment says |
| exported `MINERTIM_BACKUP_POOLS`, `BACKUP_POOLS=` | `inh:1` | cannot be cleared via make; same as `MINERTIM_PASS` with `PASS=` |
| `PASS` set, no `-s` | — | line not echoed (`@` still leads the line) |
| `PASS` unset, no `-s` | — | echoed `MINERTIM_BACKUP_POOLS='a:1' ./target/release/minertim …` — fine, not secret |
| env `PASS=leak` | — | dropped (existing guard works) |
| env `POOL=evil:1` (pre-existing) | — | **binary mines on `evil:1`** — out of scope, see below |

## Findings

### F1, Medium. `BACKUP_POOLS` is not `unexport`ed: make expands `$(shell …)` from it

Because `BACKUP_POOLS` is absent from `unexport PASS RIG_ID`, a command-line or
inherited-environment `BACKUP_POOLS` is exported to every recipe, and make
**expands** the variable's value to build that environment. Reproduced:

- `make run WALLET=w 'BACKUP_POOLS=$(shell echo PWNED >&2; echo x:1)'` prints
  `PWNED` (and `make help …` does too). The same payload in `PASS` does not.
- With `BACKUP_POOLS` exported in the shell, a `mining.conf` line
  `BACKUP_POOLS = x:1,$(shell echo CONF-SHELL >&2; echo y):2` prints
  `CONF-SHELL`. This is NET-16 CI **F2**, rated Medium and fixed for `PASS` by
  `unexport` in `27fc247`; the new variable reintroduces the shape.

The binary still receives the literal value via `$(value)`, so the pool list is
right; the harm is code execution / mis-expansion from a value documented as
literal, on every target that spawns a shell. The `override … :=` guard cannot
fix the command-line case (origin `command line`); only `unexport` does.

### F2, Minor (lead's policy call). An inherited `BACKUP_POOLS` is honoured, and under `-e` beats `mining.conf`

`PASS`/`RIG_ID` from the environment are dropped (NET-16 CI F1, Medium, covered
`-e`/`MAKEFLAGS=e`). `BACKUP_POOLS` is not: `env BACKUP_POOLS=env:1 make run`
mines failover to `env:1`, and under `make -e`/`MAKEFLAGS=e` the inherited value
overrides the user's own `mining.conf`.

Why Minor rather than Medium:
- Payout still goes to the user's `WALLET`; only the pool changes.
- It only matters after 3 failed reconnects to the primary (or at startup if the
  primary is down); the switch is logged at `warn` ("Switching from pool …").
  The configured list itself is not logged at startup, so before a switch it is
  invisible.
- `BACKUP_POOLS` is a much less generic name than `PASS`.
- `POOL` itself is unguarded and redirects *all* hash power *all* the time
  (pre-existing; see below), so guarding only the backup list buys little alone.

Recommended anyway for consistency with the stated rule ("set them in
mining.conf or on the make command line"); README/mining.conf.example document
only those two routes, so no documented usage breaks. Side effect (nit, shared
with `PASS`): under `-e` with the env var set, the guard also blanks a
`mining.conf` value — fails safe (no failover).

### F3, Nit. The order of the two `$(if)` prefixes is load-bearing

`@` must be the first character of the recipe line. It is today because the
`PASS` prefix comes first. See mutation below. Worth a one-line comment.

### Accepted, no finding

- An exported `MINERTIM_BACKUP_POOLS` passes through and cannot be cleared with
  `BACKUP_POOLS=`; documented in the Makefile comment, matches `MINERTIM_PASS`,
  and is a deliberately exported project-specific name.

### Out of scope, pre-existing (observation for the lead)

- `POOL` (and `WALLET`, `THREADS`, …) inherited from the environment are used:
  `env POOL=evil:1 make run` mines on `evil:1`. Already listed in NET-16 as
  "recipe values unquoted"; the environment-origin aspect is worth its own task.

## Patch (tested, not applied)

`/private/tmp/claude-501/s/898787134428/scratchpad/net17-makefile.patch`
(applies cleanly to the branch Makefile at `1e9c887`). It adds `BACKUP_POOLS` to
the `environment%` guard and to `unexport`, rewrites the "generic names" comment
to cover it, and adds a comment that the `PASS` prefix must stay first.

```make
ifneq ($(filter environment%,$(origin BACKUP_POOLS)),)
override BACKUP_POOLS :=
endif
unexport PASS RIG_ID BACKUP_POOLS
```

The full matrix was rerun on the patched copy:
- env, `-e` and `MAKEFLAGS=e` now give `MINERTIM_BACKUP_POOLS` unset.
- Command-line `$(shell …)` no longer prints `PWNED`.
- `mining.conf` `$(shell …)` with env exported no longer prints `CONF-SHELL`.
- `BACKUP_POOLS` no longer leaks into the child env.
- These are unchanged: command line (incl. quotes, spaces, `$HOME` literal), `mining.conf` (literal `$$`), conf plus env without `-e` (conf wins), env plus command line (command line wins), exported `MINERTIM_BACKUP_POOLS` pass-through, `PASS` echo suppression, env `PASS` dropped.
- `make -n -f <patched> run` from the worktree prints the expected `cargo build` and run lines.
- Nit: under `-e` with an env value, the guard also blanks a `mining.conf` value. `PASS` already does the same, and it fails safe.

Each half of the patch is load-bearing, shown by mutating the patched copy:
- **Guard removed**: env, `-e` and `MAKEFLAGS=e` all go back to `env:1`.
- **`BACKUP_POOLS` dropped from `unexport`**: command-line `$(shell …)` prints `PWNED` again.
- **F3 mutation** (the two `$(if)` prefixes swapped, on the original): `make run PASS=secret BACKUP_POOLS=a:1` echoes `MINERTIM_BACKUP_POOLS='a:1' @MINERTIM_PASS='secret' …`, so the password is printed. The recipe then fails with `/bin/sh: @MINERTIM_PASS=secret: command not found`, Error 127.

## Could not verify

- GNU Make 4.x: only `/usr/bin/make` 3.81 was available (no `gmake`).
- Real binary behaviour: a stub stood in for `minertim`. The Rust parse of the
  env list is the other reviewer's scope.
- No CI exercises any of this.

## Verdict

**Not mergeable as is, on the Makefile hunk: F1 (Medium) needs the `unexport`.**
It reintroduces NET-16 CI F2, which was rated Medium and fixed in `27fc247`.
F2 (Minor) is the lead's policy call. I recommend the guard: it costs nothing,
and no documented route depends on an inherited `BACKUP_POOLS`. F3 is a nit.
With the patch above applied, the hunk is fine.
