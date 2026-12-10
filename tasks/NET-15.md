# NET-15 — The #44 fairness test waits for a parked submitter instead of sleeping 100 ms (#84)

**Status:** Completed

Issue #84. `a_released_stream_lock_goes_to_the_parked_submitter_not_back_to_the_releaser` (the #44 fairness test) flaked under load. The cause is a test race, not a production fairness defect: the test slept 100 ms and assumed the submitter was parked on the `stream` lock by then. When it was not, nothing was queued for a fair unlock to hand off to. The test now counts threads parked on the lock through `parking_lot_core` and waits for exactly one. The register-before-write test waits for the park in the same way. Test-only, plus a dev-dependency on `parking_lot_core` (already locked). No non-test line in `src/` changed. Under a 200 ms injected delay the old test failed 3/3 and the new one passed 3/3. The break-test used a barging lock, which the handoff assertion caught. CI has not run, and no Linux run was done.

---

*Full record: the `NET-15` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
