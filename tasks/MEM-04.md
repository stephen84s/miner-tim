# MEM-04 — A script to measure peak memory across a seed change (#69); #69 stays open

**Status:** Blocked on a macOS measurement

`scripts/measure-seed-rss.py` runs the miner against a fake local pool that changes the seed, reports peak memory, and compares every hash computed for the same job and nonce. With its first version, on a Linux x86_64 container (4 threads, n=3), the median peak was 4,643,471,360 bytes before #91 and 2,462,343,168 after. That version's hash check could pass a build with wrong hashes and has been replaced. The replacement was run once per arm on the same container: similar peaks, 328 repeat hashes compared, 0 mismatched. The script was tightened after a second review and re-run once against the miner: 0 mismatched. Not established: an acceptance-grade macOS figure (MEM-02's one pair was taken under heavy load; the script's macOS path has never run), and CI. #69's acceptance is not met on the shipping platform.

---

*Full record: the `MEM-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
