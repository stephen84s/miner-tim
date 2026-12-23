# REVIEW MEM-04, round 1 (ci-reviewer): `scripts/measure-seed-rss.py` and its records

Reviewed: `origin/main` (2c423c5) .. f5e0b7f. Linux x86_64, 4 vCPU. No PR exists. Nothing was run on a Mac.

## Coverage ledger

| # | Item | State |
|---|---|---|
| 1 | Can it go red | done with a stub miner: F1 |
| 2 | Commands and flags | Linux done; macOS by reading only |
| 3-5 | Required checks, path filters, live config | not applicable: no workflow or Makefile change |
| 6 | Platform assumptions | by reading: F2, F3 |
| 7 | Resource limits | done by reading: two datasets, about 4.6 GB for the old arm |
| 8 | Coverage given up | none removed; the script is not in CI |
| - | Reproduce the numbers | done, reproduced |

## Findings

**F1 (major): the hash check exits 0 for a build whose every hash is wrong.**
Only hashes that meet the target (1 in 16) are ever submitted, and only nonces
submitted by two runs are compared. A wrong hash usually misses the target, so
its share disappears and is not compared. Same-build repeats still raise
`compared`, so the `not compared` guard does not fire.
Break-test: unmodified script, a fake `cargo` that installs a stub miner, 4 threads,
3 reps, arm b returning a different hash for every nonce. With 12 different
wrong-hash functions, 8 runs exited 0 with "mismatched: 0" and 63 to 79 "compared".
Fix direction: make the comparison cover the nonces a run must have found, i.e.
fail when one arm submits a nonce that another arm scanned and did not submit;
count cross-arm comparisons separately, per seed, and require some for seed B.

The recorded run is not affected. Re-deriving from its nine logs, no arm pair
has a share, in the range both scanned, that only one side found (0 of 412),
and none of the 132 repeated shares differs.

**F2 (minor): on a Mac a wrong native-loop hash is invisible.** Share
verification defaults to on there; a mismatch withholds the share, so the pool
never sees it. The script does not look for that in the log, and does not pin
`MINERTIM_NATIVE_LOOP` / `MINERTIM_VERIFY_SHARES`, which it inherits from the shell.
By reading; not run.

**F3 (minor): the miner outlives a killed script.** SIGTERM to the script
mid-run left the stub miner running (observed). The real miner retries the pool,
so it would go on using all threads and, on a Mac, `caffeinate -w` would
keep the machine awake with it. `child_of` failing also leaves the child, since it is
called before the `try`.

**F4 (minor): no overall deadline.** The 900 s limit is per read, and each 60 s
keepalive resets it. A worker that never submits hangs the run forever. By reading.

**F5 (minor): the measured commits are not printed.** The default arm
`main:origin/main` moves, and the output names only the label. Print the resolved sha.

**F6 (minor, records): "128 hash comparisons" are not all across builds.**
`tasks/MEM-04.md` says it shows whether hashes agree "across builds". In the logs,
32 of 132 repeats are the same build against itself.

**F7 (minor, records): macOS "Not established: any figure" omits MEM-02's pair.**
MEM-02 has one macOS pair under heavy load (4,644,195,952 and 2,730,576,152 bytes).
The entry should cite it, and the existing ignored Rust harness
`peak_rss_across_a_real_seed_change`, and say why neither suffices.

**F8 (nit):** a crash at startup reports `TimeoutError` after 60 s without the log
path; duplicate arm names collapse silently; the median of an even count is the
upper value; the `AUDIT.md` heading is `##` with no date where its neighbours use `### ID (date): title`.

## What holds

- Seed A holders: a submit with nonce residue r can only come from worker r
  (`nonce` starts at the thread id and steps by the thread count), and a worker
  that hashes holds its VM and verifier `Arc`. One share per worker before the
  change is therefore sufficient. The run ends only after one seed B share per
  worker, which is after the rebuild; `VmHWM` is a lifetime peak.
- Sizes add up: 2 x 2,181,038,080 (dataset) + 268,435,456 (cache) is 4,630,511,616,
  and one dataset plus the cache is 2,449,473,536. Both sit just under the recorded peaks.
- Missing or zero peak, and no comparison at all, exit non-zero (one arm, one rep: exit 1).
- Worktrees were removed after normal, crash and bad-ref runs.
- "No real pool is contacted": donation rotates the wallet on the same pool, and only after 5,700 s.

## Reproduction

- Script at f5e0b7f, 4 threads, 1 rep, with a release test run competing for part of it:
  before #91 4,643,528,704 bytes; `main` 2,462,162,944; 16 comparisons, 0 mismatched. Within
  about 200 KB of the recorded ranges. The `after-91` arm was not re-run.
- `cargo test --release --locked` at f5e0b7f: 191 passed and 4 ignored, 30, 2. Matches the entry.
- The nine logs agree with 3 reps x 3 arms. The printed peaks and "128" were not saved; the logs
  show 132 repeats, and the last shares before the kill may not have reached the pool.

**F9 (minor, records): the first-attempt cause is not supported by what is left.** The only
retained failed run (`seed-rss-ywk9ffzw`) has a 17-line log that ends in its first second, with
no 180 s silence message. The cause is plausible (builds took 171 to 198 s, the limit is 180 s).

## Not checked

- Anything on macOS: `time -l` output after SIGKILL, `pgrep`, `caffeinate`, the native-loop path.
- The Mac sandbox refusal described in `AUDIT.md`.
- F2 and F4 were found by reading, not by running.

## Verdict

**Not mergeable yet.** F1 needs a fix, because #69's acceptance includes "no change to any hash" and
this check would be cited for it. The memory measurement itself is sound on Linux. F2 and F3 should be
fixed before the Mac run; the rest are small.
