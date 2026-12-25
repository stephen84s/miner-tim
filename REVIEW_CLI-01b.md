# Review of PR #111 (CLI-01, #103), round 2

No expected findings were stated in the round 2 brief.

Reviewer tier: Sonnet (claude-sonnet-5-6). Head reviewed: `363b8f6`. Base:
`154c720`, equal to `main` on GitHub.

## Verdict

No blocker or major. `4b05f73` fixes the round 1 findings, with one new refusal
that breaks a `make run` command (finding 1). Fix 1 and the false statements
(2, 3) before merge. The rest are nits. Not mergeable yet in any case: three CI
jobs were pending at the last check.

## Findings

1. **minor (fix before merge) - `RIG_ID` beginning `--` now breaks `make run`.
   New in `4b05f73`.** `make -n run ... RIG_ID=--x` gives `--rig-id '--x'`;
   running it: `Usage error: --rig-id is missing its value`, exit 2. Same for
   `--my rig--`. At `197dc18` only known option names were refused (`-h=1` was
   already refused there).
   #103: "Every command `make run` generates is still accepted". The AUDIT entry
   says such a `RIG_ID` "now needs `--rig-id=`", which `mining.conf` cannot
   express: the Makefile hardcodes the space form. What does work is a blank
   `RIG_ID` with `MINERTIM_RIG_ID` exported (binary run directly with it: no
   usage error). Possible fix: the Makefile emits `--rig-id=<value>` (that
   change is for `ci-reviewer`). `PASS` goes by environment and is unaffected.
2. **minor - `tasks/CLI-01.md` overstates.** "Mistyped options and values now
   stop the miner with exit 2". Mistyped switch values do not: `--native-loop
   ofg --verify-shares of` warns and goes on to connect (intended behaviour).
3. **minor - AUDIT "Not established" understates the echo.** It limits it to `=`
   form or a leading single dash. Any unrecognised value prints:
   `--native-loop s3cret`, `--verify-shares s3cret` and `--tls-fingerprint
   s3cret` all print `s3cret` (run). Older behaviour, not a new leak. "Read in
   code, not run" is also stale: `--native-loop=--pass=s3cret` prints it (run).
4. **nit - comments on `parse_switch`, `parse_switch_with`, `check_args`** say a
   following `-h` is refused. An exact `-h` prints usage and exits 0 before
   `check_args` runs (`--native-loop -h`, run). Only `-h=...` is refused.
   Likewise the AUDIT entry's "anything starting `--`" exits 2: an exact
   `--help` there prints usage and exits 0 (run).
5. **nit** - the Review paragraph lists four of round 1's six findings; the two
   nits (unnamed option with one positional, `--version=1`) are not mentioned.

## Round 1 findings, rechecked by running

1 fused secret: position only. 2 swallowed typo: `--` forms refused. 3: AUDIT
now says "once pool and wallet are given". 4: `--version=1` reports position.
5 whitespace thread and donate: tolerated. 6 comments: rewritten (see 4).
No new echo from `check_args`. A single-dash value (`--native-loop -x`) is still
consumed, deliberately and tested.

## Checklist

1. Correctness: done. Finding 1.
2. Silent failure: done. Nothing new.
3. Switch directions: done. Unparseable values give native loop off and verify
   on (the startup line shows verification "off" when native loop is off, by
   design). `off` then `""` stays off. Parsers' code unchanged.
4. Tests: done. Mutations: refusal narrowed to known options, `-h` clause
   dropped, thread `trim` removed, donate `trim` removed, argument put back in
   the unknown-option message. Each failed one bin test. Source restored.
5. Resources: nothing allocated.
6. Docs: findings 2-5. Binary 40 and CLI 7 reproduced, clippy clean.
7. Concurrency: not touched.

## `make run`

Generated and run: all keys set (arguments accepted; then refused for the
intended pin with a plaintext backup pool, before any connection), all blank, dash-leading `PASS`, `RIG_ID` as `-x` and with
spaces: accepted. `--x`: finding 1. `RIG_ID=-h` prints usage, as before.
Pool was 127.0.0.1:1 throughout. "Accepted" means the arguments passed: the
connection then failed with the sandbox's `Operation not permitted`.

## Not verified

- Lib tests (276/4) not rerun: they need localhost bind, and no library source
  changes in this PR.
- CI `test`, `jit-macos`, `jit-linux-arm` pending; `lint`, `audit` and mutation
  passed.
- `git fetch` failed in the sandbox; `main` was checked through the GitHub API.
- No `src/randomx/jit/`, `vm.rs`, bench or CI files in the diff.
