# SEC-04 — Several TLS certificate pins accepted for supportxmr (#64).

**Status:** Completed

A single `--tls-fingerprint` pin could not serve `pool.supportxmr.com`. On 2026-12-09 that name was DNS round-robin over three addresses, each serving a different self-signed certificate, so one pin failed about two connections in three. `--tls-fingerprint` (and its env and config forms) now takes a comma-separated list. The verifier accepts a leaf matching any pin, and an empty list matches nothing. Empty or malformed entries are hard errors that name their position. The mismatch error lists every pin. README, `mining.conf.example` and `--help` document the three pins. **Still open:** supportxmr also refuses logins that send `algo` as a string (#77, fixed in NET-11), so this change does not make that pool minable. The break-tests found a prefix-compare gap (one pin differing only in its last byte was accepted by a mutant the suite had missed); a test now covers it. The accept-all mutant could not be run by cargo-mutants, so it was checked by hand. Not established: the geo-DNS reading rests on one vantage point, and CI has not run on the branch.

---

*Full record: the `SEC-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
