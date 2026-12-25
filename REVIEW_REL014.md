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
- **F2 (major). A breaking change for source builds is missing.** `make run`
  now ignores `POOL`, `WALLET`, `THREADS`, `DONATE_LEVEL`, `NATIVE_LOOP`,
  `VERIFY_SHARES`, `TLS_FINGERPRINT`, `PASS`, `RIG_ID` and `BACKUP_POOLS`
  inherited from the shell, and refuses `make -e` when it replaces one (CI-05,
  `Makefile`). In v0.1.3 `WALLET=addr make run` worked; it now fails with
  "WALLET is required". An exported `POOL` is ignored (with a warning) and
  mining goes to `mining.conf`'s pool or the default. `make run WALLET=addr`
  still works.
- **F3 (minor). "Mistyped options and values are now refused" overstates.**
  A mistyped `--native-loop` or `--verify-shares` value (including
  `NATIVE_LOOP`/`VERIFY_SHARES` in `mining.conf`) still only warns and takes the
  safe direction (`parse_switch_with`); `--donate-level 200` is still clamped.
  What is refused: unknown options, extra positionals, a missing option value,
  a non-numeric thread count or donate level.
- **F4 (nit). "a 10 s limit on each connection attempt".** The bound is on the
  TCP connect, per resolved address (`connect_any`); TLS and login are not
  covered by it.
- **F5 (minor, AUDIT.md). RELEASE-03 has no `Review` paragraph** and records no
  expectation stated before this review. Add both before merge.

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

PR #116: mergeable once CI is green and F5 is done. No finding in its code or
docs diff. Release notes: fix F1 and F2 before publishing; F3 and F4 advised.
