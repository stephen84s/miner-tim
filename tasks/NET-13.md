# NET-13 — Keep the pool's nonce byte 42 in NiceHash mode (#66)

**Status:** Completed

`write_nonce_le` overwrote all four nonce bytes, so behind xmrig-proxy's default nicehash mode, which reserves byte 42 per miner, the proxy would reject nearly every share. A job is now treated as NiceHash when a nonce byte is already non-zero or the login offers the `nicehash` extension. In that mode the nonce write leaves `blob[42]` to the pool and writes only the low 24 bits (xmrig's `nonceMask`). Non-NiceHash mode writes all four bytes, as before. The flag resets at each login. Not established: no NiceHash or xmrig-proxy pool was probed live, the once-per-login log line is unasserted, and CI has not run.

---

*Full record: the `NET-13` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
