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

---

# Round 2 (ci-reviewer, cold): 74ad810

Linux x86_64, 4 vCPU. Stub miner in place of the build; the real miner was not re-run (its retained logs were re-read).
The macOS code path was run on Linux with `MAC` forced on and a stand-in for `/usr/bin/time`. Nothing was run on a Mac.

## Round 1 findings

| Finding | State |
|---|---|
| F1 every hash wrong passes | fixed: 4 of 4 runs exit 1, every compared hash mismatched; the first version still exits 0 on the same stub. Two narrower gaps remain: F10, F11 |
| F2 withheld share invisible | fixed: exit 1, names the withheld share, also on the simulated macOS path. The log text exists at all three default commits. Both switches are pinned |
| F3 miner outlives the script | fixed: TERM 143, HUP 129, INT 130, no survivor; TERM also on the simulated macOS path |
| F4 no deadline | fixed: a hang exits 1 at `--timeout` |
| F5 commits not printed | fixed |
| F6 to F9, records and nits | fixed; the re-derived figures are below |

## New findings

**F10 (minor): a missing hash at the seed change is not detected.** `last` is keyed by job and
worker, and the first seed B nonce is accepted whatever it is (lines 137-138). A stub that silently
drops every worker's first seed B hash exits 0, 3 of 3 runs. `AUDIT.md` says the script fails "on a gap
in a worker's nonces", which is not true there. The miner does not reset the nonce on a new job, and the
three retained real logs have no gap across the change, so `last` can be keyed by worker alone. Tried on a copy:
correct arms exit 0 (5 of 5), the dropping stub exits 1.

**F11 (minor): the coverage guard is per seed, not per worker.** One shared nonce on a seed satisfies it.
A contrived stub, with worker 0 far ahead on seed A and wrong for all of seed B, exits 0 with 0 mismatched, 3 of 3 runs,
because no other arm computed worker 0's seed B nonces. The recorded run is not affected: all 128 were shared.
A Mac with unequal cores makes uneven workers more likely; whether enough to matter is not known.
Counting shared nonces by `nonce % threads` would close it.

**F12 (nit): on macOS a miner that dies at once may give a bare `PermissionError`.** `child_of` fails, then
`killpg` hits a group holding only a zombie, which I believe is EPERM on macOS; only `ProcessLookupError`
is caught. Simulated: exit 1, but the final error does not name the log. Still red, nothing left running.

**F13 (nit):** `--timeout 0` turns the deadline off (`alarm(0)`). By reading.

## False failures considered

Correct arms: exit 0 in 4 of 4 runs, and on the simulated macOS path. Verification being active changes only
timing: each worker submits in order under the stream lock, so no false gap. The miner's 180 s silence limit is
covered by the keepalive reply. Arms with no overlap on a seed exit 1 although correct; that is loud and documented.

## Records

Re-derived from the logs: 132 repeats, 100 against another build and 32 against the same one, none differing; 18 dataset
builds, 171 to 198 s; second run 328 repeats, 0 differing; the kept failed log has 17 lines, ending in its first
second. The MEM-02 figures and the description of the ignored test match their sources. Only the F10 sentence is overstated.

## Not checked

Anything on a real Mac, including `time -l` after SIGKILL and the EPERM behaviour in F12; a repeat of the real run; the test-suite
counts; the Mac sandbox refusal; the "10 further runs" counts (4 of each here).

## Verdict

**Nothing blocks merge.** No blocker or major. F10 is a small fix worth making before the Mac run, or else
correct the `AUDIT.md` sentence. Before merge the lead must still delete this ledger (the lint job fails while
it is tracked) and record its sha in `AUDIT.md`.

---

# Round 3 (ci-reviewer, cold): 2e84a00, the fixes for F10 to F13 only

Linux x86_64, stub miner, script as committed. The real miner was not re-run; its kept logs were re-read. Nothing was run on a Mac.

| Finding | State |
|---|---|
| F10 gap at the seed change | fixed: the dropping stub exits 1 in 2 of 2 runs; `74ad810` exits 0 |
| F11 overlap per worker | fixed: the wrong-worker stub exits 1 in 2 of 2 runs; `74ad810` exits 0 |
| F12 `PermissionError` | fixed on the simulated macOS path: exit 1 naming the log, 3 of 3 runs; with only that fix reverted, the bare `PermissionError` returns |
| F13 `--timeout` | fixed: 0 and -1 exit 2 |

**Against the real miner.** At all three default commits the nonce starts at the thread id, steps by the thread
count once per hash and is never reset on a job or seed change; the refused-rotation `continue` comes before the step. So keying
`last` by worker is right. In the three logs of the author's re-run every worker's nonces are contiguous across the change.
Swallowing `PermissionError` does not hide a live miner: `proc.wait(30)` and the second kill still follow.

**Other cases.** Correct arms exit 0 (3 of 3 at 4 threads, 1 at 11 threads, 1 on the simulated macOS path). Wrong-hash,
withheld, gap, crash, hang and single-arm cases exit 1, each for its own reason.

**F14 (nit): correct arms can fail the per-worker guard if worker speeds differ a lot between runs.** One correct
4-thread stub run had a worker with only 1 shared seed B nonce. In a simulation (300 trials per case) the default 3 arms x 3 reps
never failed with workers up to 4x apart and reshuffled each run, and failed in 11% of trials at 6x; 1 rep at 6x nearly always failed.
Mac core ratios were not measured. It fails loudly, after the peaks are printed, with `fewest for one worker: 0`. No change
needed before merge; if it happens on the Mac, use more reps or raise `NEED["job2"]`.

**Records.** The new `AUDIT.md` and `tasks/MEM-04.md` text is supported: the real-run figures match the kept output (328 compared,
0 mismatched, fewest 9 and 32, three peaks), and the stub outcomes reproduce. Only one output of the "3 of 3" macOS simulation was kept;
it reproduced 3 of 3 here.

**Not checked:** anything on a real Mac (including whether `killpg` on a zombie-only group gives EPERM); a fresh real-miner run; signal handling, unchanged since round 2.

## Verdict

**Nothing blocks merge.** One nit (F14). Still to do before merge: delete this ledger and record its sha in `AUDIT.md`.
