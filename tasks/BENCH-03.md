# BENCH-03 — Nine-hour sweep for the pending benchmark figures (#68, #69, #70)

**Status:** Completed (issues left for the user to close)

On an M2 Max, the #68 change cut the dataset build from about 41.5 s to 37.1 s on
quiet pairs (all 60 pairs favoured it; a 2.3 s build-to-build effect limits the
precision). LDNP measured +1.04% over its A/A control at 11 threads. Peak memory
across a seed change is about 44% below the pre-#91 build. README figures updated.

---

*Full record: the `BENCH-03` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
