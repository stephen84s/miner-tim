# TEST-03 — The native loop is compared against the interpreter for ISUB_R imm32 = 0x80000000 (#78)

**Status:** Completed

Issue #78, a follow-up to TEST-02. The native-loop differential tests compared against the body JIT, which shares `emit_isub_r` with the native loop, so an emitter defect broke both sides alike and TEST-02's defect went unseen on the default mining path. The existing cases now compare against the interpreter, and a new case writes the #326 instruction into the program and compares the native loop with the interpreter for 1–3 iterations. One body-JIT comparison is kept to tell scaffolding defects from emitter defects. Test-only; no non-test line in `src/` changed. The gate asserts 95 tests, up from 94. Verified on Darwin arm64: the gate passed before the review fix, and after it only the `native_loop_diff_tests` filter ran. `jit-linux-arm` has not run. The break-tests ran before the review fix.

---

*Full record: the `TEST-03` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
