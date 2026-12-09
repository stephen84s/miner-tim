# REVIEW_NET12 — branch net-12-tls-scheme (issue #65), round 1

Reviewer: pr-reviewer, Opus tier. Diff `origin/main...HEAD` (4 commits, 462b782..b3f52e3).
Base: merge-base == origin/main tip e283e95 (fetched 2026-12-09) — up to date.
Scope: README.md, mining.conf.example, src/bin/minertim.rs (help text),
src/pool_connection.rs. Nothing for jit-reviewer or ci-reviewer.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness of the change | in progress |
| 2 | Silent failure | pending |
| 3 | Safety switches / fail-safe direction | pending |
| 4 | Tests (break-tests) | pending |
| 5 | Resource use | pending |
| 6 | Docs / audit accuracy | pending |
| 7 | Concurrency | pending |

## Findings

### Item 1 — correctness (read + probe)

Read `resolve_endpoint`, `connect`, `reconnect`, `relogin_as`. Probed 20 inputs
with a temporary test (reverted; file restored from copy):

- Mode and endpoint agree for every probe. Upper/mixed-case scheme honoured;
  `stratum+tcp://h:443` → plaintext; bare input returns `(address, is_tls_port(address))`
  unchanged, so a bare address takes the same TLS decision, the same
  `TcpStream::connect` string and the same SNI host as before. Only differences
  for a bare address: the log suffix "[from port heuristic…]" and the pin-guard
  error text. A bare string containing `://` is now an error (was a DNS failure).
- SNI and DNS both come from `endpoint`; the scheme prefix cannot reach either.
  `self.address` stores the ORIGINAL string (line ~667), and `reconnect`/
  `relogin_as` (the donation rotation path) call `self.connect(&address)` on it,
  so they re-resolve and keep the mode. Correct by reading; untested (see F3).
- Pin + `stratum+ssl://` on an unlisted port: guard passes (`tls` true) and the
  stream uses `self.tls_config`, built in `with_tls_pins` from
  `server_verifier(pins)` independent of port — so the pinned verifier is used.
  Verified by reading only; no test drives a handshake through it.
- `has_prefix` uses `str::get`, so a non-ASCII first byte cannot panic (probed `é`).

F1 (nit) — validation after the scheme is loose. Accepted and passed on:
`stratum+ssl://stratum+tcp://h:1` → endpoint `stratum+tcp://h:1`, TLS;
`stratum+tcp://user@h:3333`; `stratum+tcp:// h:1` (leading space);
`stratum+tcp://h:3333:4444`. Every one fails loudly later (DNS lookup of the odd
host, or `InvalidDnsNameError` for SNI), so none yields a connection in a mode
other than the one stated — not a silent failure. A nested scheme or `@` could
be refused up front with a clearer message; optional.

F2 (nit, pre-existing) — `stratum+ssl://[::1]:443` (bracketed IPv6) resolves but
SNI `"[::1]"` is `InvalidDnsNameError`, so TLS to a bracketed IPv6 literal fails
loudly. Same as the bare form before this branch. Plaintext `[::1]` works.
`stratum+tcp:/h:1` (one slash) is treated as bare (port 1 → plaintext) and
fails at DNS — loud.

