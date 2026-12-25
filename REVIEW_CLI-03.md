# Review CLI-03 / PR #113, round 1 (Sonnet 5.6 reviewer). Head 38b5acc, base 5e49b09 (current origin/main).

Lead's prediction (written before review): mergeable after minors; likely `-s` on battery and the unrun-in-CI tests.

## Scope
No jit/, vm.rs, benches/, workflows, Makefile or scripts changes: nothing to hand off.

## Coverage
1 correctness [x]  2 silent failure [x]  3 switches [x]  4 tests [x]  5 resources [x]  6 docs/audit [x]  7 concurrency [x]

## Findings

No blocker, no major.

### Minor 1: losing caffeinate after startup is silent (reproduced)
`src/bin/keep_awake/mod.rs` never looks at the child after the 500 ms grace. Killed the miner's own child
mid-run: nothing logged, child left a zombie, assertion gone, the last word in the log still "Keep-awake is on".
`killall caffeinate` would do this. The issue asks only about failure to acquire, so not blocking.
Fix: try_wait in the 10 s stats loop (which only runs once mining has started), or document it.

### Minor 2: `--keep-awake 0` / `--keep-awake 1` silently sets the thread count (reproduced; clamp read in code)
Both are accepted with keep-awake ON (run). That the value becomes [threads], and that miner.rs:205 clamps 0 to 1, is from reading check_args and miner.rs. So `0` (meant
"off") or `1` (meant "on") gives keep-awake on and ONE mining thread. `on`, `off`, `=off` are refused (exit 2),
with messages that do not say the flag takes no value. The other switches take on|off/1/0, which invites this.
Help does say "takes no value". Fix: refuse a 0/1 positional right after the flag, or accept a value.

### Nits
- `--help` says battery is "not covered". By the caffeinate man page only `-s` is AC-only; `-i` is not limited.
  The wording is cautious, not proven; README "do not rely on it" is fine. Battery not tested.
- `MINERTIM_KEEP_AWAKE=on` (or `KEEP_AWAKE=on`) written in mining.conf is ignored with no message: make does not
  export it (checked with a minimal makefile, not the real one). AUDIT says there is no mining.conf key; the README does not.
- The four macOS-only tests run in no CI job (disclosed in AUDIT and tasks file; verified, verify-jit is --lib).

## Verified
- Release suite, macOS: lib 283 passed / 4 ignored, bin 52, CLI 13. clippy -D warnings clean.
- Exit paths: SIGTERM, SIGINT, SIGKILL, SIGHUP, process-group SIGINT, during login only (not while mining): miner and child both gone.
  Failed initialize left no new caffeinate of mine.
- Refused assertion (sandbox-exec denying powerd and IOKit): caffeinate exits 1, miner warns once. Acquire
  failure does not go unnoticed in this case.
- `MINERTIM_KEEP_AWAKE=on make run POOL=127.0.0.1` turns it on (AUDIT lists this as not run; it now has been, re-run on the clean tree).
- Keep-awake tests 10/10 passes under 16 `yes` processes. Caffeinates left afterwards are `-i -t 300` or older,
  none with this PR's arguments.
- Break tests (each failed at least one test; sources restored, tree clean): -w replaced by -t 30, no -i, no -s,
  add -d, default on, warn demoted to debug, early-exit check removed, enable moved after initialize,
  flag removed from FLAG_OPTIONS.
- AUDIT CLI-03 entry, tasks/CLI-03.md, README: no false claim found. The "19 hand mutations" are the
  implementer's and were not reproduced.
- Resources/concurrency: one child, one bounded 500 ms block before any thread or dataset work.

## Not verified
Actual sleep over an idle period, battery, lid close, the non-macOS path by hand (Linux CI test job passed).
At last check jit-macos and jit-linux-arm were still pending; lint, test, audit, mutation passed.
The branch merge-base equals origin/main (5e49b09).

## Verdict
Mergeable. Neither minor blocks; fix or record them. Before merge: AUDIT needs the
`**Review (<tier>, round 1): <verdict>**` paragraph with the prediction, and this ledger removed.
Against the lead's prediction: verdict matches; battery is only a nit, CI gap already disclosed, and the two
minors were not predicted.
