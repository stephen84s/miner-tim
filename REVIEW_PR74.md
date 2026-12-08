# REVIEW_PR74 — RESEARCH-03 upstream survey + `upstream-researcher` agent (round 1)

Reviewer: `pr-reviewer` (Sonnet), spawned cold. Branch `research-03` @ `1f7e7a8`.
Base check: `git fetch origin`; `merge-base HEAD origin/main` = `88f0804` = `origin/main` tip. Not stale.

## Scope check

Diff touches only `.claude/agents/upstream-researcher.md` (new), `AUDIT.md` (appended entry), `CLAUDE.md`
(Current task), `tasks/README.md`, `tasks/RESEARCH-03.md`. No `src/`, `benches/`, `.github/`, `Makefile`,
`scripts/`. Nothing to hand to `jit-reviewer` or `ci-reviewer`. (#70 proposes a JIT change; it is an issue,
not code, so not handed off. The entry quotes speed-up figures (+8%, +22%, 0.9%, 0.02%), all attributed to
upstream or inference; none is claimed for MinerTim, so the `jit-reviewer` speed-up trigger does not apply.)

## Coverage ledger

| # | Item | Status |
|---|---|---|
| 1 | Correctness of change (citations vs `origin/main` source) | done |
| 2 | Silent failure | n/a (no code); see F1 re CI |
| 3 | Safety switches | n/a (no code) |
| 4 | Tests | n/a (no tests added; none claimed) |
| 5 | Resource use | n/a |
| 6 | Docs / audit accuracy (issues #64-#73, upstream claims, house format, agent lists) | done |
| 7 | Concurrency | n/a (no code; #69 claim read against `miner.rs`) |
| B1 | Agent frontmatter vs other agents; rules vs `_shared-context.md` | done |
| B2 | Other files that must change when an agent is added | done |

## Verified correct (no finding)

MinerTim citations, all read at `origin/main`:
- `pool_connection.rs:294` is `const TLS_PORTS: &[u16] = &[443, 993, 995, 3333, 9999, 14433];` — correct.
- `miner.rs:969-974` is `fn write_nonce_le` through `blob[42] = nonce_bytes[3];` — correct.
- `pool_connection.rs:1556-1573` is `parse_job`, which reads blob/target/job_id/seed_hash only, no `algo` — correct.
- `superscalar.rs:699` is the `IMUL_RCP` arm calling `randomx_reciprocal(inst.imm32)`; consumed per item via `dataset.rs:61` `execute_superscalar` — correct.
- `miner.rs:650-653`: 651 `get_or_generate_dataset` precedes `existing_vm.reinit` at 654 — claim correct (range ends one line before the `reinit` it describes; nit).
- `compiler.rs:959-974`: 8x `ldr_imm` (962) and `prfm_reg` (974); `aarch64.rs:172` `prfm_reg` emits `0xF8A06800|…` = PRFM PLDL1KEEP (Rt=0) — correct.
- `pool_connection.rs:600-605`: `"pass": "x"` at 602 — correct.
- `memory.rs:87-90`: `enable_execute` → `pthread_jit_write_protect_np(1)` + `sys_icache_invalidate(p, code_len)` — correct.

Upstream claims re-checked with `gh`:
- xmrig v6.27.0 published 2026-11-23, tag commit `be97bc8f…` — correct.
- xmrig PR #3820 merged 2026-05-25; description: "~8% … M4 base over dev (7eadfdc9)", "~22% … M1 air over dev (7eadfdc9)" — correct. The PR's first commit included "early prefetch"; `9ac373fea5` dropped it before merge, and the PR thread records the author measuring it neutral (4430.4 vs 4431.9 H/s), so attributing the gain to `ldnp`+`pldl1strm` is supported by upstream's own thread.
- `jit_compiler_a64_static.S` @v6.27.0 L303-324: `prfm pldl1strm` + four `ldnp` — correct.
- tevador/RandomX #326 "ISUB_R fix for ARM/RISC-V JIT" merged; xmrig #3826 merged; RandomX master = `9d3e606`; monero master = `41d83c8`; `hardforks.cpp` at that commit tops out at v16 on all three nets — correct.
- xmrig #3845 "ARM64: reduce JIT cache invalidation", #3816 "ARM64 RandomX optimizations" — exist, merged. `emit_mem_addr` revert recorded at `AUDIT.md:847`.
- `emit_isub_r` (`compiler.rs:412-421`) is `mov_imm64` + 64-bit `sub`, no negation; native loop shares `emit_body` (`compiler.rs:810`) — "MinerTim not affected" holds by reading.

Issues #64-#73: all ten exist, all OPEN, titles match the AUDIT list. Agent-file references: GitHub #1 is the FMOV issue (CLOSED), `PERF-02` exists at `AUDIT.md:4762`, `RX2-01` and `RESEARCH-01` exist in `tasks/`.

Agent frontmatter: `name`, `description`, `tools`, `model: sonnet`, `omitClaudeMd: true` — same key set and order as the six existing agents. No Write/Edit tool, consistent with "reports candidates; does not file issues … or write code".

AUDIT house format: `### ID (date): title`, then **Request / Goal**, **Verification Performed**, **Files changed**, **Review**, **Not Established** — matches RESEARCH-02 / DOC-05. Appended at the end, not an in-place edit of a `main` entry.

## Findings

### F1 — merge-gate status (outside the severity ladder; not a defect in this diff)

Required checks (`gh api …/branches/main/protection/required_status_checks`) include `audit` and both JIT
jobs. On PR #74, re-queried at hand-back: `audit` = FAIL, `jit-macos` = FAIL/cancelled after 2 s,
`jit-linux-arm` = still pending. The `audit` log (run 48154068759): "9 vulnerabilities found!" —
`rustls` RUSTSEC-2026-0346/0347/0348/0349 (fix >=0.23.46), `rustls-webpki` RUSTSEC-2026-0382,
`serde_json` RUSTSEC-2026-0649/0650/0659, `webpki-roots` RUSTSEC-2026-0381.

This is **repo-wide, not caused by this diff**: no `Cargo.lock` change here; the last green `ci.yml` runs
are 2026-10-04 (#62 and earlier); CI does not run on push to `main`; and Dependabot PR **#63** (rustls
0.23.45 → 0.23.46, OPEN) also failed `ci.yml` on 2026-11-04. Every open PR is blocked until a dependency
bump lands. Separate task, not this PR's.

Suggestion only (not graded as a miss, since RustSec was outside the survey's stated scope):
`upstream-researcher.md`'s source list could include `cargo audit` / RustSec against `Cargo.lock`, since
`rustls` is the code behind #64/#65.

### F2 — minor (audit accuracy): AUDIT mischaracterises #66 as "no defect is claimed"

AUDIT: "**#66** … Filed as a question of how NiceHash-style pools expect the nonce placed; no defect is
claimed." Issue #66 is not a question: it has a "What's wrong" section asserting that behind
xmrig-proxy's default nicehash mode "about 255 of every 256 sessions get almost every share rejected",
cites `NonceStorage.cpp:37` / `Miner.cpp:258-261`, and specifies a fix with acceptance tests. Either the
issue overclaims (if unverified) or the AUDIT entry understates. AUDIT is authoritative, so it should
match the issue, and say whether the 255/256 claim was checked by the lead or is the subagent's inference.

### F3 — nit (agent file wording): "Both times the date was fabricated"

Echoes RESEARCH-02's own body (`AUDIT.md:8199`: "with a different fabricated date"), but RESEARCH-02's
Not Established (`AUDIT.md:8215`) leaves the cause unresolved. "Wrong" would be safer than "fabricated".
Wording only.

### F4 — minor (agent lists not updated): two enumerations of agents omit `upstream-researcher`

- `.claude/agents/_shared-context.md:3-6`: "every agent in this directory reads — the reviewers (…) and the
  implementers (…) alike." The new agent reads it but is in neither list.
- `CLAUDE.md:156-166`: "Reviewing has `jit-reviewer`, `ci-reviewer` and `pr-reviewer`; implementing has
  `rust-implementer`, `audit-writer` and `break-tester` … All of them read `_shared-context.md`."
  No research category.
The lead, who loads `CLAUDE.md` and not the agents directory listing, will not learn the agent exists from
the routing paragraph. `CLAUDE.md:254-256` (which agents carry which `model:`) is about reviewers only and
needs no change.

### F5 — minor (process record): use of general-purpose agents is recorded but not named as a deviation

`CLAUDE.md:156`: "**Use a specialised agent, never a general-purpose one.**" The AUDIT entry says three
general-purpose Sonnet subagents were used because the new agent did not register. That is disclosed in
Process and Not Established, which is good, but it is not called a deviation from the rule, and the agent
file has therefore never actually run as itself. Its frontmatter (`tools`, `model`) is untested. Suggest
one sentence naming it as a deviation and stating the agent is unexercised until a future run.

### F6 — minor (audit accuracy): #71 "not affected" omits that the vector was run in light mode only

AUDIT: "MinerTim is not affected: the lead reproduced the vector." Issue #71 says the run was light mode
(body JIT). The native loop, which mines, is full-mode only and was not run against the vector. Because
`emit_isub_r` is shared via `emit_body`, the conclusion holds **by reading**, not by the run. The entry
should say which path the run covered and that the native-loop half rests on code reading.

### F8 — minor (audit accuracy): numbers in the rejected list have no source or evidence class

- "Group-E BIF: about 0.9% upstream on M1 Pro" — no PR, commit or link.
- "`next_seed_hash` prefetch: about 0.02% gain" — not said whether measured or reasoned.
- "4-byte target rounding: excess of at most 2.4e-4" — looks derived (arithmetic); should say so.
Cite each or mark it *inferred*, using the agent file's own evidence classes.

### F7 — note (process): no prior prediction of review findings

`CLAUDE.md:244-246` requires expected findings written down before the review is spawned. Neither the
AUDIT entry nor `tasks/RESEARCH-03.md` contains one. Not a blocker; the lead should record whether one
exists elsewhere when filling the Review paragraph.

### Nits

- N1: "**Files changed**" — RESEARCH-02/DOC-05 use "Files Changed"; the file uses both (14 vs 24), so not a format break.
- N2: "`.claude/agents/upstream-researcher.md` (new, untracked until committed)" — stale once committed; say "(new)".
- N3: `miner.rs:650-653` stops one line short of the `reinit` (654) it describes.
- N4: `model: sonnet` carries no rationale comment; `jit-reviewer`/`ci-reviewer`/`pr-reviewer` do. `CLAUDE.md:184` says agents default to Haiku, so a non-Haiku default merits the one-line reason.
- N5: The agent says only `_shared-context.md`'s "verification rules apply"; its working rules (write-as-you-go ledger) are thereby excluded, so a researcher killed mid-run returns nothing. Deliberate or not, worth a sentence.

## Not verified

- Live supportxmr checks (3 A records, three certs and fingerprints, `nc` keepalived on :3333): not re-run.
- The `ISUB_R` vector reproduction: not re-run.
- Subagent token counts: no source available.
- The issue bodies' own upstream line citations (p2pool, xmrig-proxy, nodejs-pool, monero `rx-slow-hash.c`) beyond those the AUDIT entry itself repeats.
- The 0.9% (Group-E BIF) and 0.02% (`next_seed_hash` prefetch) figures: no source found to check.
- Whether `jit-linux-arm` passes (in progress at review time) and why `jit-macos` cancelled.

## Verdict

**Diff: mergeable once F2, F4, F6 and F8 are fixed in the record** (F5 recommended). Nothing in the diff is
above minor.

**Merge: currently blocked by required checks** — `audit` red on `main`'s lockfile (repo-wide, see #63),
`jit-macos` cancelled, `jit-linux-arm` pending. Not caused by this diff; land a dependency bump, rebase,
re-run.
