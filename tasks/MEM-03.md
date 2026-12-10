# MEM-03 — A stale job no longer evicts the current dataset (#90)

**Status:** Completed

A worker holding a job from before the pool's seed changed used to evict the current dataset when it reached the cache, and then build a second copy of the current seed. A stale request now returns without evicting or building anything, and a cache hit is still served. The reviewer's probe went from 4 builds to 2 (the 2 is the lead's measurement on the changed code). Not established: the worker loop end to end, live seed rotation, x86_64, CI, and a duplicate copy after a flip-back during a refused rotation. A doc comment is orphaned by the lead's follow-up commit; the entry records it and it is not fixed there.

---

*Full record: the `MEM-03` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
