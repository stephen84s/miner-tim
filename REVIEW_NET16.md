# REVIEW_NET16 — branch net-16-pass-rigid (NET-16, issue #73), round 1

Reviewer tier: Opus (claude-opus-5-5), pr-reviewer role. Commits a931b07, f5c365a.
Base: origin/main c799f83 == merge-base (rebased, current as of `git fetch` at review start).
No PR exists, so no CI has run; nothing here is CI evidence.

Handed off: Makefile hunk -> ci-reviewer (running concurrently). No jit/bench/workflow files touched.

## Predictions (written before reading code beyond the diff)
- P1: the password escapes somewhere other than write_request's debug line: an error string
  (login/submit failure that formats the request or the pool reply), or a pool error reply that
  echoes params.
- P2: the user_wallet == wallet check misbehaves for a user wallet equal to a donation address,
  or for a relogin/reconnect where user_wallet is not yet set.
- P3: loggable_request redacts `pass` but not rigid (by design?) and could panic/misbehave on a
  non-object params.
- P4: the call-site redaction is untested (implementer already admits).
- P5: argument parser: `--pass` consumes the next flag as its value (e.g. `--pass --rig-id x`),
  or the positional parser treats the password as threads/wallet.
- P6: audit/task trail missing (no AUDIT.md entry, no task file yet).

## Coverage ledger
| # | Item | Status |
|---|------|--------|
| 1 | Correctness | pending |
| 2 | Silent failure / leak paths | pending |
| 3 | Switch fail-safe / composition | pending |
| 4 | Tests (break-tests) | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit | pending |
| 7 | Concurrency | pending |

## Findings
