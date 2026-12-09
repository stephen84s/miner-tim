# REVIEW_NET12 — branch net-12-tls-scheme (issue #65), round 1

Reviewer: pr-reviewer, Opus tier. Diff `origin/main...HEAD` (4 commits, 462b782..b3f52e3).
Base: merge-base == origin/main tip e283e95 (fetched 2026-12-09) — up to date.
Scope: README.md, mining.conf.example, src/bin/minertim.rs (help text),
src/pool_connection.rs. Nothing for jit-reviewer or ci-reviewer.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness of the change | done — correct; F1, F2 nits |
| 2 | Silent failure | done — none in code; F3 is the unguarded silent-downgrade path |
| 3 | Safety switches / fail-safe direction | done — unknown scheme and pin+plaintext both fail closed |
| 4 | Tests (break-tests) | done — 4 of 6 mutations caught; F3, F4 |
| 5 | Resource use | done — nothing allocated |
| 6 | Docs / audit accuracy | done — F5–F8 |
| 7 | Concurrency | done — no new shared state |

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
`stratum+tcp://h:3333:4444`. The property that matters holds for all of them:
the mode is the stated scheme whatever the host string turns out to be (SNI
rejects `user@h`, `" h"`, `"[::1]"` with `InvalidDnsNameError`; DNS behaviour on
the odd hosts was not probed). No mode/connection disagreement, so not a silent
downgrade. A nested scheme or `@` could
be refused up front with a clearer message; optional.

F2 (nit, pre-existing) — `stratum+ssl://[::1]:443` (bracketed IPv6) resolves but
SNI `"[::1]"` is `InvalidDnsNameError`, so TLS to a bracketed IPv6 literal fails
loudly. Same as the bare form before this branch. Plaintext `[::1]` works.
`stratum+tcp:/h:1` (one slash) is treated as bare (port 1 → plaintext) and
fails at DNS — loud.


### Items 2, 3, 5, 7

- Silent failure: an unknown `scheme://` is an error, not a guess; a malformed
  host:port after a known scheme is an error; a pin on a resolved-plaintext
  connection is refused before the socket opens. A guessed mode is now announced
  in the connect log ("[from port heuristic; …]"). No new swallowed error.
- Fail-safe direction: both new decisions fail closed (refuse), which is right
  for a security setting. Bare unparsable port → TLS is pre-existing.
- Resource use / concurrency: no allocation beyond two `String`s per connect, no
  new shared state; `self.address` write is unchanged in position.

### Item 4 — tests and break-tests

Suite on this branch: lib 218 passed / 3 ignored, bin 22 passed; clippy
`--all-targets` clean. Break-tests (each applied to src/pool_connection.rs,
run as `rtk proxy cargo test --lib pool_connection::` — 76 tests — then restored
from a copy; `git diff --quiet src/` confirmed after every run):

| Mutation | Result |
|---|---|
| A: `*addr = address.to_string()` → `*addr = endpoint.clone()` (store the scheme-less endpoint) | **survives** — 76/76 pass |
| B: `if tls {` → `if tls \|\| is_tls_port(&endpoint) {` (scheme ignored for listed ports) | **survives** — 76/76 pass |
| M3: SNI host taken from `address` instead of `endpoint` (scheme leaks into SNI) | caught — `an_explicit_ssl_scheme_on_an_unlisted_port_is_tls` |
| M4: `TcpStream::connect(address)` (scheme leaks into DNS) | caught — ssl and tcp listener tests |
| M5: case-sensitive prefix match | caught — `resolve_endpoint_honours_an_explicit_scheme` |
| M6: pin guard `!is_tls_port(&endpoint)` instead of `!tls` | caught — pin test, 3333 case |

F3 (minor, test gap; top recommendation) — mutation A survives. The code is
correct today (original string stored; `reconnect`/`relogin_as` re-resolve), but
nothing guards it: the existing reconnect tests set `conn.address` by hand to
bare addresses. What a regression would expose, stated no wider than it is:
- Pinned pool: a reconnect that lost the scheme on an unlisted port hits the
  pin guard and is refused loudly. Not exposed.
- Self-signed pool unpinned (e.g. gulf:20128, `CN=mining.proxy`): never connects
  over TLS in the first place. Not exposed.
- Exposed case: an unpinned pool with a valid certificate on a port not in
  TLS_PORTS, written `stratum+ssl://`. After a reconnect or the first donation
  `relogin_as`, the stored bare `host:port` is guessed plaintext. Most likely the
  TLS listener rejects the plaintext JSON and the miner loops loudly on
  "Reconnect failed" — but each attempt sends the login line, wallet included,
  in clear. It is fully silent only if the endpoint accepts both TLS and
  plaintext on one port.
Fix: a test that `connect`s `stratum+ssl://127.0.0.1:<ephemeral>`, triggers
`reconnect()` or `relogin_as()` (listener accepting twice), and asserts
`PoolStream::Tls` afterwards; at minimum assert
`*conn.address.lock() == "stratum+ssl://…"` after `connect`.

F4 (minor, test gap) — mutation B survives. The headline fix (plaintext forced
on a listed port, supportxmr:3333 / P2Pool) is covered only by the pure
`resolve_endpoint` unit case `stratum+tcp://h:443`; at `connect` level the tcp
test uses an ephemeral port, which is plaintext either way (the implementer said
so). A regression here fails loudly in production (TLS handshake to a plaintext
pool), hence minor. Fix: bind 127.0.0.1:3333 (or 9999/14433, unprivileged) and
assert `PoolStream::Plain` for `stratum+tcp://` — failing loudly, not skipping,
if the port is busy.

Implementer evidence: (c) (pin guard on the bare heuristic) reproduced in
substance by M6. (a) and (b) as the implementer wrote them were not run — M3/M4
are different mutations. "mutants.sh resolve_endpoint → 7/7" not re-run.
`scripts/mutants.sh` is scoped by a function regex (header: "Scope is
everything… Always pass both"), so a `resolve_endpoint` run cannot mutate
`connect`, where A and B live.

### Item 6 — docs and audit

Makefile: `make -n run POOL=stratum+tcp://127.0.0.1:3333 WALLET=x` and a copy of
the Makefile including a scratch mining.conf with `POOL=stratum+tcp://127.0.0.1:3333`
both produce `./target/release/minertim stratum+tcp://127.0.0.1:3333 x` — intact.
No mining.conf was created in the worktree.

F5 (nit) — `--help` `Usage:` line still reads `<pool:port>`; the Arguments block
was updated, the usage synopsis was not. The Makefile `help`/`$(error …)` text
also says `POOL=host:port` (not in diff; nit).

F6 (minor, sourcing) — README and mining.conf.example state P2Pool serves
plaintext on 3333. supportxmr:3333 is measured (AUDIT.md "#65" entry, `nc`
keepalived; lead's live run). No measurement or source for P2Pool is in the
branch. Probably true for P2Pool's default stratum, but cite a source (P2Pool
README/docs at a tag) or a run, per "every number/claim traces to a measurement".
Question, not an assertion that it is wrong.

F7 (minor, process) — no `tasks/NET-12.md` and no `AUDIT.md` entry on the
branch, so the review's expected findings were not written down before this
review ran. The AUDIT entry should, when written, carry
`**Review (Opus, round 1): …**` with these findings and the ledger sha.

F8 (nit) — commit d56e1a8's body describes a `stratum+tcp://pool.supportxmr.com:3333`
help example that b3f52e3 replaced with `monerohash.com:9999`; squash-merge
message / PR description must describe the final state. b3f52e3's subject says
"not plaintext supportxmr" but the example on main was supportxmr:443 (TLS,
self-signed); the message is about the intermediate commit, which is fine only
if the squash text is rewritten.

Not verified: a TLS handshake through the pinned verifier on a
`stratum+ssl://` unlisted port (read only); live pool behaviour (relied on the
lead's 2026-12-09 run); DNS resolution of the malformed hosts in F1; CI (no PR
exists, so no CI has run). This ledger's commits carry no `Claude-Session:`
trailer — no session URL was given.

## Verdict

No blocker, no major. The change is correct: mode and endpoint agree on every
probed input, the scheme cannot reach SNI or DNS, bare addresses behave as
before, and reconnect/relogin keep the mode by construction. **Mergeable.**
F3's test is strongly recommended before merge (a one-token regression there
would put the login line in clear on reconnect for an unpinned
`stratum+ssl://` pool on an unlisted port, and no test would notice); it is a
minor test gap in correct code, not a gate. F4 recommended; F5–F8 are
doc/process tidy-ups.
