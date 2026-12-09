# NET-12 — Choose TLS by scheme (`stratum+ssl://`, `stratum+tcp://`) instead of only by port (#65)

**Status:** Completed

TLS was inferred from the port alone, and that guess is wrong for two pools: `pool.supportxmr.com:3333` is plaintext, and `gulf.moneroocean.stream:20128` is TLS on a port the guess does not know. The operator can now state the mode in the address: `stratum+ssl://host:port` forces TLS, `stratum+tcp://host:port` forces plaintext. A bare `host:port` keeps the port guess unchanged. A pin on a plaintext connection is refused before any socket opens, and the chosen mode survives reconnects and donation rotations. Help, README and `mining.conf.example` document the forms. Live check: `stratum+tcp://pool.supportxmr.com:3333` connected in plaintext and reached the pool; its login then failed on the string-algo bug (#77, fixed in NET-11). Not established: TLS through the pinned verifier on an unlisted port was read, not run; P2Pool's behaviour on 3333 is from its docs only; CI has not run.

---

*Full record: the `NET-12` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
