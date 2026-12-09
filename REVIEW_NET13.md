# REVIEW NET-13 (issue #66), round 1, Sonnet (pr-reviewer)

Base: origin/main 0307f78 == merge-base (not stale). One commit 30d73a9, src/ only.

## Coverage
1. Correctness: OK. write_nonce_le masks to low 24 bits in nicehash; submit sends blob[39..43].
2. Silent failure: none new. Fail direction (nicehash off = clobbers byte 42) is the loud one (pool rejects).
3. Switches: none added.
4. Tests: GAP F1 below. Login-order mutant (store ext after parse) fails nicehash_extension_flag_resets_on_a_new_login: caught.
5. Resources: none.
6. Docs: F2, F3.
7. Concurrency: login() holds the stream lock through reply read; receiver cannot parse before the store. OK.

## Findings
F1 (minor, test gap, reproduced): no test that a job pushed by notification (handle_pool_message) inherits the extension. Mutant: handle_pool_message's install site calls parse_job(.., false). Full lib suite: 232 passed, 0 failed. Mutant survives. Reverted.
F2 (minor, doc orphan): pool_connection.rs ~1200: parse_job_here and log_nicehash_once were spliced between reconnect()'s doc comment ("Tear down the current stream and retry connect + login...") and reconnect(). reconnect now has no doc; parse_job_here carries a reconnect doc above its own.
F3 (minor, audit): commit touches only src/. No AUDIT.md entry, no tasks/NET-13.md, no pre-review predictions. Needs writing before merge. The AUDIT.md #66 entry (line ~8390) still describes the defect as open.
Observations (not defects):
- 24-bit wrap, 11 threads: simulated. Union of threads covers all 2^24 values; first cross-thread duplicate occurs only after the space is covered once (k=1525201 = 2^24/11). 8 threads: none (2^24 % 8 == 0). Inherent exhaustion of a 24-bit space for one blob, not a defect.
- Stray non-zero nonce on a non-nicehash pool switches to 24-bit mode: matches xmrig; harmless (still valid, smaller space).
- Pipelined next blob: both blobs are rebuilt from the same Arc<Job> on is_new_job, and the flag is read from that same job each iteration. Consistent.
- log_nicehash_once unasserted (info log only), as the implementer said; once-per-login logic reads correctly.
- Tier: nothing here is the silent-wrong-hash class; Sonnet was right.

Verdict: MERGEABLE after fixing F2 and writing F3; F1 recommended (one small test).
