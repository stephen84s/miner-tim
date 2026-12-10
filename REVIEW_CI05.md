# REVIEW_CI05 — round 1, branch ci-05-make-env (faf4bbb vs origin/main a14ef61)

Scope: Makefile only. Harness: old and new Makefile copied to scratchpad with a
stub `cargo` on PATH and a stub `target/release/minertim` that prints argv/env;
/usr/bin/make (GNU 3.81). The real binary is never invoked.

## Coverage ledger
| # | Item | State |
|---|---|---|
| 1 | Can the gate still go red (env POOL/WALLET actually ignored) | in progress |
| 2 | Commands/flags mean what the change says | pending |
| 3 | Required-check names | n/a (no workflow change) |
| 4 | Path filters / conditionals | n/a |
| 5 | Live config | n/a (no PR, no protection change) |
| 6 | Platform assumptions | pending |
| 7 | Resource limits | n/a |
| 8 | Coverage given up / behaviour changes | pending |

## Findings
(as found)
