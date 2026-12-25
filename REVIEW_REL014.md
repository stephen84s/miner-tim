# Review: RELEASE-03 (PR #116) and the draft 0.1.4 release notes

Head `e092457`, base `origin/main` `733b191` (confirmed against GitHub's main).
Notes reviewed: the scratchpad draft `release-notes-0.1.4.md`.

## Coverage

1. Correctness (diff, notes vs code and `git log v0.1.3..HEAD`): done.
2. Silent failure: diff is version and docs only; done for the notes' claims.
3. Safety switches: done (read for the "values are refused" claim).
4. Tests: no new tests. Counts checked by listing: lib 305 (4 ignored), bin 55,
   CLI 14, matching the entry. Clippy clean locally. Tests not executed here.
5. Resource use: nothing changed by this PR.
6. Documentation and audit accuracy: done.
7. Concurrency: nothing changed by this PR.

Handed off: nothing. The diff touches no JIT, workflow, Makefile or script path.

## Findings (all in the release notes unless stated)

- **F1 (major). "the dataset build is faster" has no measurement.** PERF-03 in
  `AUDIT.md` lists "Any reduction in end-to-end dataset build time" under Not
  Established and leaves #68 open; the prefetch had no measured effect. The
  only figure is 2.9% fewer instructions per item. PERF-04 later says #68's
  timing acceptance is still unmet. Delete the clause.
- **F2 (minor; was major, corrected). A change for source builds is missing.**
  `make run` now ignores its ten `mining.conf` keys when they come from the
  shell environment, and refuses `make -e` when it replaces one (CI-05). This
  changes behaviour only for a key that `mining.conf` does not assign, or with
  no `mining.conf`: an assigned key already beat the environment in v0.1.3
  (`-include` then `?=`). In that case `WALLET=addr make run` used to work and
  now fails with "WALLET is required", and an exported `POOL` is ignored with a
  warning. Keys on the make command line and the binary's own `MINERTIM_*`
  variables are unaffected.
- **F3 (minor). "Mistyped options and values are now refused" overstates.**
  A mistyped `--native-loop` or `--verify-shares` value (including from
  `mining.conf`) still only warns and takes the safe direction;
  `--donate-level 200` is still clamped. A missing value is refused only when
  another option follows (for `--pass`/`--rig-id`, only a known option). A
  value option at the end of the command is not refused by `check_args`.
  What is refused: unknown options, extra positionals, a non-numeric thread
  count or donate level, and that missing-value case.
- **F4 (nit). "a 10 s limit on each connection attempt".** The bound is on the
  TCP connect, per resolved address (`connect_any`); TLS and login are not
  covered by it.

## To do before merge (process, not a defect)

Add `**Review (Sonnet, pr-reviewer, round 1): ...**` to the RELEASE-03 entry
with this ledger's sha. I saw no expectation for this review in the entry or
`tasks/RELEASE-03.md`; one may have been recorded elsewhere.

## Checked and true

- v0.1.0 to v0.1.3 all send `"algo": "rx/0"` as a string.
- Array login, algorithm refusal, comma-separated pins, both schemes,
  `--backup-pool`, `--pass`, `--rig-id`, NiceHash nonces, `--version`,
  `--keep-awake`, placeholder refusal and warning, the status-line wording and
  `Pool:`, LDNP default, old dataset freed first (measured, MEM-04 follow-up).
- v0.1.3 ignored a non-numeric `THREADS`/`DONATE_LEVEL`; both now stop.
- AUDIT entry: file list matches the diff; agent string uses
  `env!("CARGO_PKG_VERSION")`; gate count 101 matches `verify-jit.sh`.

## Not verified

- `make verify-jit`, `make test` execution and `make audit` were not rerun.
- PR #116 CI was still running (only `lint` had passed) when checked.
- No live pool session with a 0.1.4 build (the entry says so). The last recorded
  live MinerTim login to supportxmr is NET-12's, plaintext :3333, 2026-12-09.
  The notes' headline implies 0.1.4 logs in; a short live run on :443 with pins
  before publishing would establish it.

## Verdict

PR #116: no defect in its diff; mergeable once CI is green and the review
paragraph is added. Release notes: fix F1 before publishing; F2 and F3
advised; F4 optional.
