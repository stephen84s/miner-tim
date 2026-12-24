# REVIEW_MEM-04e: PR #100, round 4 (pr-reviewer, Sonnet 5.6)

Head reviewed: `bae431b`. Base: merge-base = `origin/main` = `52a071d` (fetched).
Docs only; nothing to hand to jit-reviewer or ci-reviewer.

Lead's expectation, stated in the brief before this review: no findings. Not met.

## Coverage

1. Correctness of claims: done (diff, round 3 fix diff, PR body, issue #69, raw output, logs)
2. Silent failure: n/a (no code)
3. Safety switches: n/a
4. Tests: none changed; counts checked against `mem-tests.txt`; no break-test
5. Resource use: n/a
6. Docs/audit accuracy: done, one finding
7. Concurrency: n/a

## Checked and holding

- Footprint table, 40.9%, 1,901,102,424 gap, 16 MB spread, smoke figures.
- All nine maximum resident set size values, re-grepped from the logs; 28.2%, 358,170,624 gap.
- 4,449 / 0, minimums 9 and 34, load, swap in MiB, test counts 276/4, 30, 2, 10/1, 19/1.
- H2 and H3 fixes: correct (the script reads `VmHWM` on Linux).
- PR body figures and statements. `**Files:**` line matches the diff.

## Finding (no blocker, no major)

- J1 (minor, audit accuracy; the H1 fix and the round 3 paragraph's sibling line): the "Missed"
  records in the round 1 and round 2 paragraphs of the `MEM-04 follow-up` entry are wrong.
  - Round 2: "Missed: the stale 'no misses' line above". At `92627a8`, which round 2 reviewed,
    "Misses known so far: none" was not yet stale. Round 2's own G4 made it so, and the fix
    commit `243e0f9` failed to update it. It is a defect in that fix, not a round 2 miss.
  - Not recorded: H3 (footprint compared with `VmHWM`). The 0.31 GB sentence is in `7d15174`
    and `92627a8` with no measure caveat, so rounds 1 and 2 both reviewed it and missed it.
  - Fix: round 1 missed the swap units and the `VmHWM` caveat; round 2 missed the `VmHWM`
    caveat; drop the stale-line item from round 2. The entry is not on `main`, so edit in place.
  - Does not affect the measurement or the PR's conclusion.

## Not verified

- That a Swift build was running; that the run was outside the sandbox.
- That the round 1 expectation was written before spawning.
- Measurement and tests not re-run.
- CI: see the handback; not all jobs had finished at first check.

## Verdict

No blocker or major. Mergeable once CI is green; J1 is a two-sentence fix worth making first
and does not by itself need another round.
