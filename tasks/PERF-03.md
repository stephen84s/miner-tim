# PERF-03 — Precompute the IMUL_RCP reciprocal and prefetch the mix block for dataset builds (#68)

**Status:** Completed

`execute_superscalar` recomputed `randomx_reciprocal` on every IMUL_RCP of every dataset item. The reciprocal is now computed once, in `SuperscalarInstruction::new`, and stored in a private field; the executor multiplies by it. The change also adds the `prfm pldl1strm` prefetch that upstream issues before each superscalar program. The prefetch has no measured effect and is kept for upstream parity only. Issue #68 stays open: its acceptance criterion (interleaved dataset build times, n >= 3, on a quiet machine) is not met. Bit-identity holds: a full-dataset digest matches main. Not established: any end-to-end build-time gain, a prefetch benefit, an idle-machine measurement, and CI, which has not run. *Later (2026-12-28): #68 was closed, after the `BENCH-03` measurements.*

---

*Full record: the `PERF-03` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
