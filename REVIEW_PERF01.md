# Review: branch perf-01-dataset (issue #68), round 1

Reviewer tier: **Opus** (claude-opus-5-5), spawned cold. Scope: `src/randomx/superscalar.rs`,
`src/randomx/dataset.rs`, `src/randomx/tests.rs`. No `src/randomx/jit/`, `vm.rs`, `benches/`,
workflow, Makefile or scripts changes, so nothing is handed off — except that the issue
says any speed-up claim belongs to `jit-reviewer`; none is claimed (see item 6).

Base: reviewed 547bba3 on merge-base 0307f78 (origin/main at review start). **main moved during the
review** to 99f0ad9 (TEST-04 #85, NET-13 #86); `git diff --stat 0307f78 99f0ad9 -- src/randomx/` is
empty, so no textual conflict with this diff is expected, but the branch is now behind main.
No PR exists, so no CI has run; nothing here is evidenced by CI.

## Predictions (written before running anything)

1. Some construction path bypasses `new` (Default + field edit, `pub imm32` mutation) — expect
   *no current* site, but a latent hazard because fields are `pub` and `reciprocal` is not.
2. Bit-identity will hold (the digest log and design are simple); KATs pass in debug and release.
3. The prefetch has no established gain; commit message does not say so.
4. No `AUDIT.md` entry yet; issue #68's acceptance criterion "dataset build time measured
   before/after, interleaved, n>=3" is likely not met as written.
5. Task ID `PERF-01` may collide with an existing task.

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness / construction sites | done: F1 |
| 2 | Silent failure (debug_assert vs release) | done: F2 (note) |
| 3 | Safety switches | n/a (none touched) |
| 4 | Tests + break-tests | done: tests discriminate in release |
| 5 | Resource use | done: no finding (note) |
| 6 | Docs / AUDIT / measurement | done: F3-F6 |
| 7 | Concurrency | done: n/a |

## Findings

(as found)

### Item 1 — construction sites (done)

Exhaustive grep (`src`, `benches`, `tests/` = fixtures only) for `SuperscalarInstruction`,
struct literals, `Default::default`, `.imm32 =`, `.opcode =`, `instructions.push`:
- The only literal is inside `new`. The only producer is `WorkingInstruction::to_output` -> `new`,
  called from `generate_superscalar`. The `inst.imm32 =` writes at superscalar.rs:354-382 are on
  `WorkingInstruction`, before `to_output`. No serde, no `Default` use, no clone-with-edit.
- Every `SuperscalarProgram` in `vm.rs` (1507, 1567, 1730, 1763, 1790) comes from `generate_superscalar`.
  Nothing in `src/randomx/jit/` executes superscalar code. Light mode (`vm.rs:1351`) and the full
  build (`dataset.rs:168`) both use `init_dataset_item`.
- `SsType::IMUL_RCP = 13` (superscalar.rs:107), so `OPCODE_IMUL_RCP` matches the literal `13`
  in the reference arm and the tests.

**F1 (minor, latent): the invariant is enforced only by convention.** `opcode`, `imm32` are `pub`
and the struct derives `Default`, so `let mut i = SuperscalarInstruction::default(); i.opcode = 13;
i.imm32 = d;` (or any post-`new` edit of `imm32`) compiles and yields `reciprocal == 0` — every
IMUL_RCP then zeroes its register in release, silently. The field doc "Private so the only way
to set it is `new`" overstates it: privacy stops writes to `reciprocal`, not to the fields it is
derived from. No current site does this. Fix options: make the five fields private with getters,
or drop `Default`, or at minimum reword the doc to say the fields must not be mutated after `new`.

### Item 2 — independent bit-identity (done)

- Release: `rtk proxy cargo test --release --lib -- superscalar_tests dataset_tests reciprocal_tests
  full_hash_tests` -> **26 passed, 1 ignored**. This includes `test_native_loop_known_answer` etc.,
  which use `test_key_000_dataset()` — a full 2 GiB dataset *built by the new code in release* —
  and match the upstream vector 639183aa... So the upstream anchor covers the full-build path, not
  only light mode.
- Own digest, not the implementer's harness: `git archive` of origin/main and of 547bba3 into
  `/private/tmp/claude-501/s/898787134428/scratchpad/rev/{main,head}`, same example
  `rev_digest.rs` added to each: key **"test key 001"** (different from theirs), items 0..20000,
  every 31st item, last 20000 — 1,138,024 items, all 8 words, release. Both:
  `items 1138024 digest 36e44e5e7a2bc5d5`. Identical.

Debug run of the same light-weight set (`rtk proxy cargo test --lib -- superscalar_tests
dataset_tests reciprocal_tests test_full_hash_v1`): **15 passed**.

### Item 2 — silent failure / debug_assert (done)

**F2 (note, no change required).** `debug_assert_eq!(inst.reciprocal, randomx_reciprocal(imm32))`
is inert in release, which is what mines. In release nothing at runtime checks the precompute, and
(as the code comment correctly says) the share verifier cannot see a wrong dataset because both its
VMs share the `Arc<RandomXDataset>`. The guard is therefore the test suite alone; that is acceptable
because every reachable instruction goes through `new` (item 1), but it is why F1 matters.
Side effect: in debug, the assert recomputes the reciprocal, so the implementer's break-test A
("imm32+1 in `new`, fails all 7 dataset_tests"), if run in debug, may have been failing on the
debug_assert rather than on the differential assertions. I therefore re-did the break-tests so that
the debug_assert could not be what caught them (below).

### Item 4 — tests and break-tests (done)

Copy taken to `/private/tmp/claude-501/s/898787134428/scratchpad/rev/superscalar.rs.orig`, restored
from it after each mutation; `cmp` against 547bba3 confirms pristine, `git status` clean.

- **MA, release** (no debug_assert): in `new`, `randomx_reciprocal(imm32).wrapping_add((imm32 >
  0x8000_0000) as u64)` — wrong only for divisors above 2^31. Result: 12 failed, 3 passed. Failed:
  both new reciprocal tests, `dataset_items_match_pre_change_reference`, the 4 dataset KATs, the 5
  light-mode v1 hash vectors. Passed, and why: `test_randomx_reciprocal` calls the function directly, not `new`;
  `test_superscalar_program_generation` hashes the 5 public fields, not `reciprocal`;
  `test_superscalar_execution_basic` runs an **empty** program (tests.rs:275-282), so it can never
  see an executor bug — a pre-existing test-quality nit outside this diff, not new.
- **MB, debug**, a mutation the debug_assert cannot see because the field is untouched: in
  `execute_superscalar`, `wrapping_mul(inst.reciprocal & !1)`. Same 12 failed / 3 passed, and every
  panic site is a test assertion in `tests.rs` (lines 312-533), none at the debug_assert.
- Equivalent mutant noted: `r[dst]` -> `r[src]` in the IMUL_RCP arm is equivalent, since
  `to_output` sets `src = dst` when `src < 0`, as it is for IMUL_RCP. Not a gap.
- The new tests are genuinely different paths from their subject: the references read `imm32` and
  call `randomx_reciprocal`, never the field. Limitation: they share `randomx_reciprocal`, Argon2d
  and the generator with the subject, so a bug common to both is caught only by the upstream KATs
  (which did run, and include the full-dataset vectors — item 2).
- The "over many keys" test's `> 1000` IMUL_RCP guard is a real non-vacuity guard.

### Item 5 — resources (done, note)

`SuperscalarInstruction` grows from 8 to 16 bytes (u64 field + alignment). 8 programs of at most
512 instructions: worst case 32 KiB -> 64 KiB, read on every dataset item. Not a memory finding,
but it is a plausible reason the measured gain is small and noisy, and one more reason not to claim
a number without a quiet-machine build-time A/B. Upstream keeps the 8-byte instruction and a
separate `reciprocalCache`; a side table would avoid this if a later measurement cares.

### Item 6 — prefetch, docs, AUDIT, measurement (done)

**Prefetch address and cfg (no finding).** `mix_offset = (reg & CACHE_LINE_MASK) * 64 <= CACHE_SIZE
- 64`, so the address is in bounds whenever `cache_memory.len() == CACHE_SIZE`; `wrapping_add`
(not `add`) means a shorter slice forms no UB pointer, and `load64_native` would panic on it anyway
before any wrong value were used. `prfm pldl1strm` matches upstream `rx_prefetch_nta` on aarch64
(`intrin_portable.h:430-432`), placed exactly as `dataset.cpp:177-181`. `asm!` options
`nostack, readonly, preserves_flags` are correct for PRFM. Non-aarch64 arm is `let _ = addr`.
`rtk proxy cargo clippy --target x86_64-apple-darwin --all-targets -- -D warnings`: exit 0 (re-run
unpiped to capture clippy's own exit code). Cross-clippy for
`x86_64-unknown-linux-gnu` could not run locally (`ring` build script needs a cross C toolchain) —
**not verified**; the x86_64-apple-darwin run exercises the same `cfg(not(aarch64))` arm.

**F3 (minor): the prefetch commit has no measurement statement.** Its message says only what it
does. The implementer's own A/B (load ~400-490, which is also the load during this review — I did
not and could not re-measure) shows cycles 1.002, 5 of 10 rounds faster: no effect established.
Recommendation: **keep, unclaimed** — it is upstream parity and cannot change a result — but the
commit message (on squash) / PR body / AUDIT must say "no measured effect; kept for upstream
parity", so a later reader does not infer a gain.

**F4 (minor): issue #68's acceptance criterion is unmet as written.** It requires "dataset build
time measured before and after on the same machine, interleaved, n>=3 each". What exists: an
item-cycles A/B under load ~400 (cycles 0.971 median, range 0.910-1.042 — straddles 1.0), a
deterministic 2.9% retired-instruction reduction, and **one** full-build run per arm in
`full_digest.log` (main 126.9 s, rcp 124.8 s, both 113.2 s). Those single runs must not be quoted
as a speed-up anywhere. Either run the build-time A/B on a quiet machine or record in AUDIT that the
criterion is explicitly deferred. The only number fit to cite is "2.9% fewer retired instructions
per item (deterministic)"; no "N% faster" claim is supported. Currently no doc or AUDIT text makes
one (the diff touches no docs), so this is a gate on the write-up, not on the code.

**F5 (minor): task-ID collision.** `tasks/PERF-01.md` is an existing *completed* task ("Bench
harness + P-core threads", AUDIT.md:322 "Benchmark harness + P-core-aware thread defaulting"). Both
commits, the branch name and this ledger reuse `PERF-01`. The next free ID appears to be PERF-03.
Squash-merge title and AUDIT heading should use the new ID. There is also no task file for this
work, so no pre-review prediction of expected findings existed; the issue body's acceptance list is
the closest thing. Not a blocker.

**F6 (nit): op count.** Field doc says "two 64-bit divides"; commit says "two 64-bit divides and a
modulo"; `randomx_reciprocal` has `/`, `%`, `/` (the first two may fuse into one udiv+msub). Make
them agree.

**No AUDIT.md entry exists yet** (expected for an unmerged branch). When written it needs the
`**Review (Opus, round 1): ...**` paragraph with this ledger's commit sha.

### Item 7 — concurrency: n/a. No change to threading; `init_dataset_item` stays a pure function
of shared read-only inputs; the struct gains a plain `u64`, still `Send + Sync`.

## Predictions vs outcome

1 (latent bypass) — confirmed as F1. 2 (bit-identity holds) — confirmed. 3 (prefetch unclaimed,
message silent) — confirmed as F3. 4 (acceptance unmet) — confirmed as F4. 5 (ID collision) —
confirmed as F5. Unpredicted: F6, and the debug_assert masking point in F2.

## Not verified

- Any performance number (machine load 368-490 throughout; no measurement attempted).
- Cross-target clippy for Linux x86_64/aarch64 (ring cross-build fails locally); no CI (no PR).
- `make verify-jit` not run: the diff does not touch the JIT; the release full-dataset KATs did run.
- Full 34,078,720-item digest not re-run by me; my independent check is 1,138,024 items, key
  "test key 001", plus the full-dataset upstream KATs for "test key 000".

## Verdict

**Mergeable from a correctness standpoint: no blocker, no major.** Bit-identity re-derived
independently (release + debug KATs, full-dataset upstream vectors in release, own 1.14 M-item
digest on a different key). Tests discriminate in release and against a mutation the debug_assert
cannot see. Before merge: F3, F4 and F5 must be handled in the commit/PR/AUDIT text (no speed
claim; acceptance criterion met or explicitly deferred; non-colliding task ID). F1 is recommended
hardening (cheap: drop `derive(Default)` and reword the doc, or privatise the fields). F6 nit.
main has moved since this review (TEST-04 #85, NET-13 #86); re-run the suite after merging it in.

Primary checkout `/Users/stephen/code/github/miner-tim` checked: only an untracked `LIVE8H_20261005.log`,
not written by this review. Nothing of mine landed there.
