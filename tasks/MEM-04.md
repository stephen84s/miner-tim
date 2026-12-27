# MEM-04 — A script to measure peak memory across a seed change (#69)

**Status:** Completed (#69 closed 2026-12-28)

`scripts/measure-seed-rss.py` runs the miner against a fake local pool that changes the seed, reports peak memory, and compares every hash computed for the same job and nonce. With its first version, on a Linux x86_64 container (4 threads, n=3), the median peak was 4,643,471,360 bytes before #91 and 2,462,343,168 after. That version's hash check could pass a build with wrong hashes and has been replaced. The replacement was run once per arm on the same container: similar peaks, 328 repeat hashes compared, 0 mismatched. The script was tightened after a second review and re-run once against the miner: 0 mismatched. On macOS (M2 Max, 12 threads, n=3, host under heavy load) the median peak was 4,698,427,064 bytes before #91 and 2,775,861,624 on `main`, with 4,449 repeat hashes and 0 mismatched; see the `MEM-04 follow-up` entry. Maximum resident set size fell less, by a median 28.2%. Not established: an idle-host figure, the bar MEM-02 set. *Later (2026-12-28): #69 was closed, after the `BENCH-03` measurements.*

---

*Full record: the `MEM-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
