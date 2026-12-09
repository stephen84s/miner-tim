# Review: branch perf-01-dataset (issue #68), round 1

Reviewer tier: **Opus** (claude-opus-5-5), spawned cold. Scope: `src/randomx/superscalar.rs`,
`src/randomx/dataset.rs`, `src/randomx/tests.rs`. No `src/randomx/jit/`, `vm.rs`, `benches/`,
workflow, Makefile or scripts changes, so nothing is handed off — except that the issue
says any speed-up claim belongs to `jit-reviewer`; none is claimed (see item 6).

Base: `git fetch origin`; `origin/main` = 0307f78 = merge-base. Branch is up to date.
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
| 2 | Silent failure (debug_assert vs release) | pending |
| 3 | Safety switches | n/a (none touched) |
| 4 | Tests + break-tests | pending |
| 5 | Resource use | pending |
| 6 | Docs / AUDIT / measurement | pending |
| 7 | Concurrency | pending |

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
