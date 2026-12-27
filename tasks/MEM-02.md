# MEM-02 — Free the previous seed's dataset before building the next

**Status:** Completed

On a seed change the old 2 GiB dataset is now dropped before the new one is built, so the workers no longer hold both. Before the change, the old dataset had 13 strong references at the moment the new one was built; after it, 0. That is an ordering fact, not a memory measurement. One pair of runs under heavy load gave a peak memory footprint of 2,730,576,152 bytes against 4,644,195,952 before. #69's acceptance criterion (a measured peak-RSS reduction across a seed change) is not met, so #69 stays open. Not established: the reduction on an idle host, live seed rotation against a pool, x86_64, and CI. A stale job can still cause a second copy to be built (GitHub #90). *Later (2026-12-25): measured on macOS with three runs per build, host under load; see [MEM-04](MEM-04.md).* *Later (2026-12-28): #69 was closed, after the `BENCH-03` measurements.*

---

*Full record: the `MEM-02` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
