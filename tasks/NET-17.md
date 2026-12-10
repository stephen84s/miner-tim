# NET-17 — Fail over to backup pools after repeated reconnect failures (#72)

**Status:** Completed

Backup pools come from `--backup-pool`, `MINERTIM_BACKUP_POOLS` or `BACKUP_POOLS` in `mining.conf`. After 3 consecutive failed reconnects the miner moves to the next pool, wrapping; a success resets the count. It does not probe back to the primary. Startup tries each pool once. Wallet, pass, rig id and pins are shared, and a pin with any plaintext pool is refused at startup. Not established: a live pool failover, a pinned-TLS failover, failover speed (no connect timeout), CI, which has not run on this branch, and `make run` in CI.

---

*Full record: the `NET-17` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
