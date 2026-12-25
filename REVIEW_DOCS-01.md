# Review DOCS-01 (PR #114), round 1, head db3efd7

## Coverage

1. Gate can go red: N/A, no gate changed.
2. Commands exist and mean what is said: done (below).
3. Required-check names: N/A, no workflow changed.
4. Path filters / conditionals: N/A.
5. Live configuration: N/A; PR checks read once.
6. Platform assumptions: quarantine / Gatekeeper tested (below).
7. Resource limits: N/A.
8. Coverage given up: none.

## Findings (no blocker, no major)

**minor-1: the new section does not work for supportxmr on the only published release.**
It says supportxmr "also needs `--tls-fingerprint` (see below)". v0.1.3 (from
source at the tag) sends `algo` as a string (`pool_connection.rs:604`), so
supportxmr refuses the login whatever the pins (#77 fix 399ac87 is not in
v0.1.3), and it accepts only one fingerprint, not the comma list "below" shows.
README lines 75-81 mention the login refusal ("earlier builds"), but a release
user cannot tell from `--help` whether theirs is one. Suggest one sentence:
"The published v0.1.3 release cannot log in to supportxmr; use another pool."
(HEAD also says 0.1.3, so "published" matters.) The refusal is from the
v0.1.3 source plus the README's own statement; not tried against the pool. Resolves itself at the
next release; AUDIT already says the text is newer than v0.1.3.

**nit-1:** `mining.conf.example` ships in the tarball and its header still says
"Copy to mining.conf and fill in your values" with no "source builds only".
The README says it; the file that started the confusion does not.

**nit-2 (optional wording):** "If macOS refuses to run it": with a synthetic
quarantine attribute, **inside the sandbox** (Launch Services off),
`./minertim --help` hung over 3 minutes until killed, with no error. The same
build without the attribute ran. What a normal Terminal user sees (hang, dialog,
refusal) is not established. "refuses to run it, or seems to hang" is safe.

## Verified

- `make dist` at head; in a fresh directory `shasum -a 256 -c`, `tar -xzf`, one
  folder, `--help` (lists `--tls-fingerprint` list form and `--keep-awake`),
  `./minertim 127.0.0.1:1 wallet`: "Connection refused" (outside the sandbox),
  as AUDIT says. It also warns about the wallet, as expected for "wallet".
- Published v0.1.3 assets: `shasum -c` OK, one folder with binary, README,
  LICENSE, example. The published binary was not run.
- `tar` carries `com.apple.quarantine` from archive to binary; the documented
  `xattr -d` removes it and the binary then runs. Control: without the
  attribute on the archive, the binary gets none.
- THREADS comments match `recommended_thread_count` (cores - 1, min 1).
- Makefile: diff is one comment; `make -n run WALLET=x` identical to main's.
- AUDIT DOCS-01 entry matches the diff. Its "Gatekeeper advice not established"
  stays true for a real browser download.

## Not verified

A browser download, the Gatekeeper dialog, any real pool, `codesign`.
Last read of checks: lint, audit, test, mutation passed; both jit jobs pending.

## Verdict

Mergeable. minor-1 is a one-sentence fix, at the author's choice.
