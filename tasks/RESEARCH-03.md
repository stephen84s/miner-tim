# RESEARCH-03 — Upstream survey: xmrig, RandomX/Monero reference and pool protocol

**Status:** Completed

Surveyed xmrig v6.27.0, `tevador/RandomX` and `monero-project/monero` master, and the Stratum pool references (`xmrig-proxy`, `p2pool`, `nodejs-pool`, `monero-pool`) against MinerTim, using primary sources only. Filed ten issues for what survived: #64–#73 (TLS pinning and scheme, NiceHash nonce, job-algo check, dataset-build and seed-change work, a JIT `ldnp`/`pldl1strm` A/B, an `ISUB_R` regression test, failover, configurable pass). No code changed; the issues are open and unworked. Monero mainnet is still on hard-fork version 16, so RandomX v2 remains blocked and RX2-01 stays dormant.

---

*Full record: the `RESEARCH-03` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
