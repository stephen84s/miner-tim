# Review: PR #117, RELEASE-04 record (e12bc77), Sonnet 5.6, round 1

Scope: AUDIT.md RELEASE-04 entry and the tasks/RELEASE-03.md change. No code, JIT,
CI or bench files in the diff; nothing to hand off. Release and tag not modified.

## Coverage
1. Claims vs. evidence: done.
2. Silent failure, 3. switches, 4. tests, 5. resources, 7. concurrency: n/a (docs only).
6. Audit accuracy: done. Branch base = origin/main = 0664fe9 (checked via API).

## Checked and confirmed
- Tag v0.1.4: annotated (object de2ee0c on GitHub), points at 0664fe9, message as `make release` writes it.
- `make release` does refuse an unclean tree; the main checkout's only untracked file is LIVE8H_20261005.log.
- Main checkout fast-forwarded to 0664fe9 at 20:40:06 +1100; tag 20:40:32; tarball files dated 20:40.
- release.yml run on tag v0.1.4 at 0664fe9 succeeded; release author github-actions[bot].
- Not draft; publishedAt 2026-12-25T09:40:50Z; assets are the tarball and SHA256SUMS.
- Downloaded assets: `shasum -a 256 -c` OK, hash 69555572...027 as recorded; one top folder;
  identical to the main checkout's dist/ tarball; arm64 binary containing `MinerTim/0.1.4`;
  README, LICENSE, mining.conf.example match the tag.
- tasks/RELEASE-03.md sentence is true.

## Not verified
- `--version` output and the closed-port run (I did not execute the downloaded binary).
- That `make dist` at 0664fe9 built the binary: timestamps, the agent string and the bundled docs
  are consistent with it, not proof.
- The lead's own download and check (not witnessed; checksum and unpack reproduced independently).
- Owner approval; that `git tag` rather than another command created the tag.
- PR CI was still queued or in progress at review time.

## Findings
- nit (process, optional; not a false statement): RELEASE-04 has no tasks/RELEASE-04.md or
  tasks/README.md line, and CLAUDE.md "Current task" names RELEASE-03. Step 4 says "add or
  update", and the PR did update RELEASE-03.md to point here, so this is arguable. Of all
  AUDIT.md `###` IDs, only DOC-01, PROC-02/03/04 (older) and RELEASE-04 lack a task file.

No inaccurate statement found.

## Note for the lead
- Issue #109 is open and PR #117 has no closing reference; close it by hand if the record completes it.
- No expected findings were written down before this review, as far as I was told.

- Before merge, add `**Review (Sonnet, pr-reviewer, round 1): ...**` to the RELEASE-04 entry
  (in place; it is not on main), with this ledger's sha.

## Verdict
Mergeable once CI is green. The nit does not block.
