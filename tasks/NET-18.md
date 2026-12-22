# NET-18 — Refuse an algo-less job whose blob major version is above 16 (#80, partial)

**Status:** Completed

A job with no `algo` field, whose blob major version is above 16, is refused rather than mined as rx/0. That stops a post-fork RandomX v2 job from producing silently wrong hashes on pools that never send `algo`. An explicit rx/0 `algo` overrides the check. Refusing a job on the withdraw path also clears the current job. #80 stays open: dispatching rx/2 is still RX2-01's fork-day work, and no activation height is confirmed. Not established: a live pool run, CI, which has not run on this branch, and the HF17 blob version of 17, which is assumed and not confirmed against a primary source.

---

*Full record: the `NET-18` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
