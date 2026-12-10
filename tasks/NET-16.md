# NET-16 — Configurable login pass and rig id (#73)

**Status:** Completed

The login now carries a configurable `pass` (default `"x"`) and an optional `rigid`, set by `--pass` / `--rig-id`, `MINERTIM_PASS` / `MINERTIM_RIG_ID`, or `PASS` / `RIG_ID` in `mining.conf` through `make run`. Only logins to the user's own wallet send them; donation logins send `"x"` and no rig id. A `-`-prefixed token in the pool or wallet position is now a usage error, because `--pass=…` in that position was logged at INFO and sent as the login. The send log redacts the rig id. The Makefile drops an inherited `PASS` even under `make -e`, and passes the password to the binary as `MINERTIM_PASS`, not on argv. Not established: a live pool using `pass` or `rigid`, Linux, and CI, which has not run because no pull request exists yet.

---

*Full record: the `NET-16` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
