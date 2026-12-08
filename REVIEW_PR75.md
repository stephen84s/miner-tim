# REVIEW_PR75 — CI-04 (macos-14 → macos-15; rustls/webpki/serde_json bump), round 1

Reviewer: ci-reviewer (cold). Base `origin/main` 88f0804; head 39c6352.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Can the gate still go red? | pending |
| 2 | Commands exist / mean what is claimed | pending |
| 3 | Required-check names match | DONE — match |
| 4 | Path filters / conditional execution | pending |
| 5 | Live config vs description | DONE (partial) |
| 6 | Platform assumptions (apple-m1 override on macos-15) | pending — needs run |
| 7 | Resource limits (cores/RAM on macos-15) | pending — needs run |
| 8 | Coverage given up | pending |
| e | Dep bump semver + rustls changelog vs PinnedCertVerifier | pending |
| d | Stale macos-14 refs describing current state | DONE — see F1 |

## Findings

### Item 3 / 5 — required contexts (no finding)
`gh api .../branches/main/protection/required_status_checks`: strict=true, five
contexts, app_id 15368 each; `enforce_admins.enabled=true`. Job `name:` strings
are untouched by the diff (only `runs-on` and comments). PR #75 check-run names
from `gh pr checks 75` match all five contexts byte-for-byte.

PR #74 evidence reproduced: check-run 147788594330 `cancelled`,
20:27:59Z→20:28:01Z, annotation "The configuration 'macos-14-arm64-us-default'
is not supported". Last successful jit-macos on macos-14: run 41796057066,
2026-11-04 — so the label died somewhere between 2026-11-04 and 2026-12-08.

### F1 (minor) — stale macos-14 references that describe current state
Not touched by the diff:
- `RELEASING.md:18` "CI runners can build it — `macos-14` is Apple Silicon".
- `RELEASING.md:168-170` "add a `macos-14` job to `release.yml` ... `macos-14`
  is free for public repositories" — an instruction that would now fail with
  the exact error this PR fixes.
- `DESIGN_JIT_NATIVE_LOOP.md:9` — the "historical record" banner's *current*-
  state sentence: "jit.yml runs the differential tests on `macos-14` and
  `ubuntu-24.04-arm`".
- `src/pool_connection.rs:2234` test comment "On the 7 GB `macos-14` runner".
AUDIT.md / tasks/*.md hits are dated history — correct to leave.

### F2 (nit) — "Was macos-14 until 2026-12-09" (jit.yml:82)
The failure the comment quotes happened 2026-12-08T20:27Z (UTC), and the last
success was 2026-11-04. The date is when it was noticed, not when GitHub
stopped accepting the label.

### F3 (nit) — PR #63 (dependabot rustls 0.23.45→0.23.46) superseded
Still open; this PR takes rustls to 0.23.48. Close it after merge, or it will
rebase into a no-op/conflict.
