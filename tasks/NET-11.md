# NET-11 — Login sends `algo` as an array (#77); jobs for another algorithm refused (#67)

**Status:** Completed

supportxmr's new backend rejects every login whose `algo` is a string, so the README's default pool could not be mined on from `main` (#77, filed from SEC-04's review). The login now sends `"algo": ["rx/0"]`, as xmrig does. A job whose `algo` is not one of xmrig's rx/0 aliases is refused (#67): `parse_job` declines it, a login that returns one fails, and a mid-session one withdraws the current job so workers idle rather than grind a template the pool has abandoned. Reviewed in two rounds (Sonnet, then Opus); both mergeable. **Still open:** the fixed binary has not been shown logging in to supportxmr, receiving a job, and getting a share accepted, so supportxmr is not yet shown to be minable. Not established: CI has not run on the branch; a live mid-session algorithm switch was not observed; the absent-`algo`-as-rx/0 wrong-hash path after the v2 fork is filed as #80.

---

*Full record: the `NET-11` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
