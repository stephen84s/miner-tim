# MEM-04 — A script to measure peak memory across a seed change (#69); #69 stays open

**Status:** Blocked on a macOS measurement

`scripts/measure-seed-rss.py` runs the miner against a fake local pool that changes the seed, and reports peak memory and whether hashes agree across builds. On a Linux x86_64 container (4 threads, n=3) the median peak was 4,643,471,360 bytes before #91 and 2,462,343,168 after, with 128 hash comparisons and no mismatch. Not established: any macOS figure (the script's macOS path has never run), and CI. #69's acceptance is not met on the shipping platform.

---

*Full record: the `MEM-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
