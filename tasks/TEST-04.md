# TEST-04 — The #41 stale-share tests drain the pool to disconnect instead of waiting 200 ms (#76)

**Status:** Completed

Issue #76. `a_share_from_a_replaced_connection_is_refused_not_sent` failed intermittently. The cause is a test race, not a production race: the mock pool forwards a login line after writing its reply, so under CPU starvation that line could land inside the test's 200 ms "nothing else may reach the pool" window. Replaced the time-boxed check in that test and in `a_share_in_the_connect_to_login_window_is_refused` with a helper that waits for the channel to disconnect, so the check is an event rather than a timer. Test-only; no non-test line in `src/` changed. The race was shown by injecting a delay, not by a natural failure, which did not reproduce in 150 single-test runs under load. CI has not run.

---

*Full record: the `TEST-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
