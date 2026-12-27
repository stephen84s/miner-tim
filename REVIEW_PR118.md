# REVIEW PR #118 (BENCH-03), head 3308d91, base 0664fe9

Docs only: README.md, AUDIT.md, CLAUDE.md, tasks/. No source, bench or script file changes.
Recomputed from results.jsonl and the raw logs with separate code (exact Student t / Welch df), not analyse.py.

## Coverage
| Item | Result |
|---|---|
| 1-5 emitted code, bounds, preconditions, ABI, FPCR | N/A: no source change |
| 6 arm identity | OK. `main` and `aa` worktrees at 0664fe9, `src/` identical; only diff in `aa` is arm A `dataset_nt: true`. before68 = 0812837 = c799f83^, after68 = c799f83. bin/ hashes match the build outputs. Bench asserts and prints arm identity |
| 7 make verify-jit | Not run: no code change |
| Counts, quiet flags | OK: 240 units, 65 quiet, 0 non-zero rc, flags re-derive, first quiet unit 14:09 |
| #68 table | OK, all cells |
| 2.3 s build-to-build gap | OK: 38.1-38.9 vs 35.9-36.4, medians 38.4 / 36.1 |
| #70 table, A/B minus A/A | OK; exact-t intervals differ by at most 0.02 (AUDIT slightly wider) |
| Hashrates | OK: quiet LDNP 11T median 5,372.7 (5,341.9-5,392.9), 1T 594.15 |
| #69 table | Bytes, share counts, load counts OK. End-block percentage wrong (F1) |
| Startup | OK: 12 builds in six `main` runs, 37.3-38.2 s |
| Machine | OK: Mac14,5, M2 Max 8+4, 32 GB, 26.7.3, rustc 1.97.1; lowpowermode 0 on AC now |

## Findings
- F1 minor: "43.9% in both blocks". End block is 1 - 2,782,562,680/4,965,224,336 = 43.96%, i.e. 44.0%. Mid is 43.89%.
- F2 minor: AUDIT says the host was busy "early on" and lists Time Machine there. Backups recurred until 19:00: of 133 timed units from 14:05, 68 were not quiet, and 55 of those had a backup running.
- F3 minor: README does not say the ~5,470 / ~5,280 rows are live-pool figures, so a benchmark row below the peak is unexplained. "The other rows are from earlier runs" does not say it.
- F4 nit: README does not say the benchmark used a local `target-cpu=native` build, not the downloadable apple-m1 build.
- F5 nit: Low Power Mode off was not sampled by the driver (only AC, thermal, backup, CPU were). It is a setting check, not a per-unit one.
- F6 nit, pre-existing: "~3,800 (about 20% slower)" is 28% below the ~5,280 row; the 20% came from an older ~4,743 baseline.

## Not verified
- That RULES.txt predates reading any timing: its mtime is 14:04 (later notes appended). The same rule is in run.py, mtime 09:47, before the sweep.
- Busy-host details (simulators, who quit what) beyond process names in the samples and the RULES.txt notes.
- jit-macos and jit-linux-arm CI had no conclusion when checked.

## Verdict
Mergeable after F1; no blocker, no major. F2 and F3 recommended.
