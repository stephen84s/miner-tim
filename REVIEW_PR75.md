# REVIEW_PR75 — CI-04 (macos-14 → macos-15; rustls/webpki/serde_json bump), round 1

Reviewer: ci-reviewer (cold). Base `origin/main` 88f0804; head 39c6352.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Can the gate still go red? | DONE — audit red on old lock; JIT host guard + exact count |
| 2 | Commands exist / mean what is claimed | DONE |
| 3 | Required-check names match | DONE — match |
| 4 | Path filters / conditional execution | DONE — no paths/if on required jobs |
| 5 | Live config vs description | DONE |
| 6 | Platform assumptions (apple-m1 override on macos-15) | DONE — build OK with apple-m1; F6 |
| 7 | Resource limits (cores/RAM on macos-15) | DONE — M1 (Virtual), 3 cores, 7168 MiB |
| 8 | Coverage given up | DONE — see item 8 |
| e | Dep bump semver + rustls changelog vs PinnedCertVerifier | DONE — F4, F5 |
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

### Item 1 (dep half) — audit gate can go red (no finding)
`cargo audit -n -f <origin/main Cargo.lock>` in scratch: **exit 1, "9
vulnerabilities found"** — RUSTSEC-2026-0346/0347/0348/0349 (rustls, patched
>=0.23.46), -0382 (rustls-webpki, >=0.103.16), -0650/-0649 (serde_json,
>=1.0.157), -0659 (serde_json, >=1.0.156), -0381 (webpki-roots, >=1.0.10).
Branch lock: exit 0. The "9 advisories" claim reproduces exactly, and every
new version clears its advisory's patched range. The serde_json floor of
1.0.157 in Cargo.toml is exactly the highest patched bound — right.

### Item e — rustls 0.23.45→0.23.48 vs PinnedCertVerifier (no blocking finding)
Semver: all four are patch bumps within the same minor/major — compatible.
Release notes (`gh release view v/0.23.46..48 -R rustls/rustls`): .46 is the
four GHSAs plus hardening; .47 is early-data/QUIC; .48 changes defaults and
deprecates `crypto::ring::default_provider()`. Nothing names
`ServerCertVerifier`. Source diff in the cargo registry: `src/verify.rs` (the
trait) **byte-identical** 0.23.45 vs 0.23.48 — no new defaulted method can
silently bypass the custom verifier; `src/webpki/verify.rs` differs only in a
test; `client/tls12.rs` unchanged and `client/tls13.rs` has no changed
verify-related lines.

Break-test, under the new lock: `PinnedCertVerifier::verify_server_cert`
mutated to `if true || actual == expected` (accept any cert — the defect the
pin tests exist for). `rtk proxy cargo test --release --lib
pool_connection::tls_tests::` → **2 failed** (`a_wrong_pin_fails_a_real_handshake`,
`a_pinned_verifier_rejects_a_certificate_that_is_not_the_pinned_one`), 59
passed. Restored from a copy; `git status` clean. Unmutated: 61 passed, 1 ignored
(real handshakes against a self-signed cert complete with 0.23.48).

### F4 (minor, behaviour change, informational) — rustls 0.23.48 key-exchange order
0.23.48 makes **P-384 the first classical key share** with the *ring* provider
(was X25519). This crate uses `ClientConfig::builder()` with ring only, so every
pool ClientHello changes. A pool TLS stack without P-384 answers with
HelloRetryRequest (one extra RTT); one that mishandles HRR would fail to
connect. No CI job connects to a real pool, so this is unobserved. Low risk;
worth a sentence in the PR description, not a block.

### F5 (minor) — webpki-roots 1.0.6→1.0.12 removes 27 trust anchors
Diff of `Issuer:` lines: removed include **DigiCert Global Root CA**, DigiCert
High Assurance EV Root CA, DigiCert Assured ID Root CA, DigiCert Trusted Root G4,
**COMODO Certification Authority**, GTS Root R2, QuoVadis 1G3/2/3/3G3,
Trustwave x3, Buypass x2, Certigna x2, emSign x3, SecureTrust x2, SwissSign Gold
G2, Atos, certSIGN, FIRMAPROFESIONAL, SecureSign CA12, TeliaSonera v1; added
SECOM TLS x2, Telia TLS v3 x2. (Mozilla's age-based distrust; ISRG X1/X2,
DigiCert G2, GTS R1, USERTrust RSA all remain.)
Effect: a WebPKI-verified (non-pinned) pool whose chain ends at a removed root,
e.g. DigiCert Global Root CA (G1), now **fails to connect** after this bump.
That is a runtime break no CI job can see. It also follows the advisory and
Mozilla's policy, so it is correct to take. I could not check the hosts in the
usage text (`pool.hashvault.pro:443`): outbound `openssl s_client` produced no
output from this sandbox. **Unverified**; the PR description should say so.

### Note (not caused by this PR, as far as I can tell) — flaky test
First baseline run of `pool_connection::tls_tests::` on this branch:
`a_share_from_a_replaced_connection_is_refused_not_sent` FAILED at
src/pool_connection.rs:4064 ("nothing else may reach the pool" — a second
message arrived within the 200 ms window). 0/3 failures in isolation, 0/4 on
re-runs of the module: a 1-in-5 flake in a plaintext mock-pool test. I did not
run it against the origin/main lock, so the cause is not proven.
Not a finding against CI-04; worth an issue.

### Items 6/7 — macos-15 run on PR #75 (job 147803404225), from the job log
- Runner Image `macos-15-arm64`, version 20261130.0572.1; label `macos-15`.
- Host facts: `Darwin arm64`, `Apple M1 (Virtual)`, `cores: 3`, `ram: 7168 MiB`.
  The new comment's "M1, 3 cores, 7 GB" claim, and the RUST_TEST_THREADS=3 /
  ~2.9 GB-headroom reasoning, hold on macos-15 as on macos-14.
- `RUSTFLAGS: -C target-cpu=apple-m1` in the step env. The cold build (no cache
  for either key) succeeded: debug `Finished` 18.75 s, release 42.83 s. So the
  override is **sufficient** on macos-15.
- debug: `92 passed; 0 failed; 1 ignored` (474.81 s), release `92 passed`
  (153.94 s), `GATE PASSED on Darwin arm64 — 92 tests, debug + release`.
- Job wall clock 20:55:01→21:06:49 = 11.8 min, plus ~5 min queued.

### F6 (minor) — "on macos-14 and macos-15 `native` resolves to..." (jit.yml:111)
The macos-15 half is asserted, not observed. With the override in place, no
run has ever built with `native` on macos-15. It is plausible (same
`Apple M1 (Virtual)` model), but the comment states it as fact. Either say
"observed on macos-14; assumed on macos-15", or leave it. The override is
harmless either way.

### Item 1 (runner half) — can jit-macos still go red?
If `macos-15` ever resolved to an x86 image, `scripts/verify-jit.sh`'s host
guard exits 1 on non-arm64, and the exact count (92) catches a filter that
matches nothing. A dead label goes red as before; that is how this PR
started. Not mutated on CI: pushing a red branch would cancel the run under
review, and the guard is unchanged code.

### Item 4 — conditionals (no finding)
`jit.yml` and `ci.yml` have no `paths:` filters. The only `continue-on-error`
is the advisory mutation job (ci.yml:299), which is not a required context. No
job-level `if:` on the five required jobs.

### Item 8 — coverage given up
No CI runs the Darwin JIT on macOS 14 any more, so Sonoma users rely on local
`make verify-jit`. This is unavoidable and informational. The new `target/`
cache key (`v1-target-jit-macos-<rust>-…`) does not include the OS image. No
jit-macos cache existed for this run (cold), so there is no stale-SDK reuse
today. At the next image move (macos-26, predicted in the comment) the
restore-key prefix would restore artefacts built on the older SDK. Nit; bump
CACHE_EPOCH then, or add `runner.os`/image to the key.

### F7 (nit) — the wait between label death and the fix
The last success was 2026-11-04 and the first failure 2026-12-08. There is no
scheduled run, so a retired label is only noticed when a PR happens to open.
That is the CI-03 trade-off again, and it is acceptable; mentioned for the
AUDIT entry.

## Final check status (PR #75, head 39c6352, from the check-runs API)
| context | conclusion | duration |
|---|---|---|
| lint (clippy, x86_64 linux) | success | 0.6 min |
| audit (cargo-audit / RustSec) | success | 2.6 min |
| test (cargo test --release, x86_64 linux) | success | 5.2 min |
| jit-macos (aarch64 darwin, make verify-jit) | success | 11.8 min |
| jit-linux-arm (aarch64 linux, scripts/verify-jit.sh) | success | 12.5 min |
(+ advisory mutation testing: success.) All five names equal the protection
contexts.

## Verdict
**Mergeable.** No blocker or major findings. Minor: F1 (stale macos-14 refs in
RELEASING.md x3, DESIGN_JIT_NATIVE_LOOP.md:9, pool_connection.rs:2234), F4
(rustls 0.23.48 now offers P-384 first), F5 (webpki-roots drops 27 anchors
including DigiCert Global Root CA — WebPKI pools chaining to them will stop
connecting; unverified against real pools), F6 (unobserved macos-15 `native`
claim). Nits: F2, F3 (close #63), F7, cache key.
Not verified: live pool TLS after the bump (no outbound TLS from the sandbox);
whether the tls_tests flake predates the bump; `native` failing on macos-15.
