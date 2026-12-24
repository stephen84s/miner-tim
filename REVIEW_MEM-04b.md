# REVIEW_MEM-04b: PR #100, round 1 (pr-reviewer, Sonnet 5.6)

Head reviewed: `7d15174`. Base: `origin/main` = merge-base = `52a071d` (fetched).
Docs only; no diff in `src`, `tests`, `scripts`, `benches`, `Cargo.*`. Nothing to hand off.

## Coverage

1. Correctness of claims: done
2. Silent failure: done (what the script establishes; run logs)
3. Safety switches: n/a (logs show native loop on and verification on, 12/12 workers, all 9 runs)
4. Tests: no tests changed, so no break-test; test claims checked against `mem-tests.txt`
5. Resource use: n/a
6. Docs/audit accuracy: done
7. Concurrency: n/a

## Verified against raw output and logs

- All nine peaks and shas; min/median/max; 1,922,565,440 bytes (40.9%); 1,901,102,424 gap; within 16 MB.
- 4,449 repeats, 0 mismatched; fewest shared nonces 9 (seed A), 34 (seed B); smoke figures.
- Each of the 9 logs: 2 dataset builds; the only WARN is the all-cores one; no WITHHELD or ERROR.
- 32 GiB, M2 Max, macOS 26.7.3, load 232 to 494, swap 5325M to 7311M (MiB, written as "GB").
- Test counts: lib 276/4 ignored, bin 30, CLI 2, rotation 10/1, full_hash 19/1.
- The ignored `test_full_mode_matches_light_mode` does not void "full-mode vectors passing":
  `test_vm_calculate_hash_jit` and both native-loop known answers use `new_full` and passed.

## Findings (no blocker, no major)

- F1 (minor, fix before merge): "acceptance met" does not address the project's own earlier bar.
  MEM-02 "Not Established" says #69 needs the reduction on an idle host, MEM-04 rejected MEM-02's
  pair partly for heavy load and swapping, and the script says to run idle. This run was heavily
  loaded. #69's text does not say idle, so "met" is defensible, but the entry should name the
  earlier bar and say why it no longer applies.
- F2 (minor, fix before merge): the issue asks for peak RSS; the logs hold `maximum resident set
  size` and the entry omits it. Before: 3,152,707,584 / 4,219,240,448 / 3,869,343,744. `main`:
  2,779,512,832 / 2,794,536,960 / 2,779,414,528. Median reduction 1,089,830,912 (28.2%), smallest
  gap 358,170,624. Direction holds; size is well below 40.9%. The logs are in temp directories.
- F3 (minor, fix before merge): `**Review:** recorded in the pull request.` is not the required
  `**Review (<tier>, round N): <verdict>**` with findings, misses, false positives and ledger sha.
  The PR had no comments or reviews, and neither body nor entry shows a prior expectation.
- F4 (minor): `tasks/README.md:73` (MEM-02 line) still says "acceptance not met"; `tasks/MEM-02.md`
  says the criterion "is not met". Both now read against the new entry.
- N1: the 0.31 GB macOS/Linux comparison omits that Linux ran 4 threads at `2c423c5`, macOS 12.
- N2: the 4,449 repeats include same-arm repeats across reps; not all cross-build.

## Not verified

- "A Swift build of another project was running": not in the raw files; a later `ps` showed only a
  long-lived `swift-plugin-server`.
- "Outside the Claude Code sandbox": not recorded in the output.
- CI: queued or in progress when checked. Not green yet.
- Measurement and tests not re-run (host load; instructed).

## Verdict

Mergeable once F1 to F3 are fixed (F4 in the same edit). The measurement is valid as reported.
