# PERF-04 — The native loop reads the dataset with LDNP and PLDL1STRM, now the default (#70)

**Status:** Completed

xmrig PR #3820 changed its ARM64 dataset read to LDNP with PLDL1STRM. The native loop now does the same: four LDNP pairs and a PLDL1STRM prefetch, selected by `nt` in `emit_iteration_post`, and `JitCompiler::new()` makes it the default. `nt=false` keeps the old eight-LDR read so the bench can compare. On this host the gain is +0.90% (per-thread mean, 127 quiet runs, 95% CI +0.82..+0.98), far below xmrig's reported figures. Hashes are bit-identical between the arms. Not established: any chip other than this host, a live pool run, CI (the branch is not pushed), and the mutation run and review on the final HEAD, which are still pending.

---

*Full record: the `PERF-04` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
