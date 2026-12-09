# TEST-02 — ISUB_R with imm32 = 0x80000000 (upstream RandomX#326) is pinned on both arms and in the gate

**Status:** Completed

Issue #71. Upstream fixed an ARM64 JIT bug where `ISUB_R` with src == dst and imm32 = 0x80000000 was computed by negating the immediate, which overflows in 32 bits. MinerTim was not affected, but no test pinned it: the existing `test_jit_isub_r_imm` uses imm = 30. Added a known-answer test (upstream `test_f`) on the interpreter and the body JIT, and a JIT unit test. The gate now asserts 94 tests, up from 92. Test-only; no non-test line in `src/` changed. A break-test that reintroduces the defect fails both new tests and nothing else in the gate. Verified on Darwin arm64 only; `jit-linux-arm` has not run on this branch. The native loop's execution of this edge case is not yet tested (#78).

---

*Full record: the `TEST-02` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
