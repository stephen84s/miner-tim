# Review of PR #111 (CLI-01, #103), round 1

Reviewer tier: Sonnet (claude-sonnet-5-6). Head reviewed: `197dc18`. Base:
`154c720`, equal to `main` on GitHub.

Expectation, given in the brief before the review ran: "mergeable after minors,
with echo or parser-disagreement edge cases the most likely finds."

## Verdict

Mergeable after minors. No blocker or major. Finding 1 should be fixed, or the
claim and the criterion narrowed, before merge.

## Findings

1. **minor (fix before merge) - a secret attached to a mistyped long option is
   echoed.** Run: `--passs3cret`, `--pass:s3cret`, `--rig-ids3cret` each print
   `Usage error: unknown option --passs3cret. See --help.` (and likewise).
   `check_args` cuts the name only at `=` or whitespace. Issue #103 says
   "Messages never echo a value"; `AUDIT.md` CLI-01 says "The new messages do
   not echo values". Both are false for this case. No test covers it. Possible
   fix: name the argument by position, as for short options.
2. **minor - an unknown option after a value option is accepted, not refused.**
   Run: `--native-loop --paswd=s3cret` (warns, echoes, native loop off, goes on
   to connect), `--verify-shares --natve-loop=off` (warns, native loop stays on,
   connects), `--rig-id --verison` (no warning, connects). The criterion says
   unknown options exit 2. The "Not established" paragraph records only the
   echo (read, now confirmed by running, also for `--tls-fingerprint
   --paswd=s3cret` and `--native-loop=--pass=s3cret`), not that the typo is
   swallowed. Refusing would change switch fail-safe behaviour, so recording it
   is enough.
3. **nit - with fewer than two positionals an unknown option is not named.**
   `minertim --verison` and `minertim --bogus` print the full usage and exit 1.
   `AUDIT.md` says an unknown option exits 2.
4. **nit** - `--version=1` says `unknown option --version`.
5. **minor - whitespace-only values: checker and parsers disagree.** Run:
   `--donate-level ' '` and a third positional `' '` exit 2;
   `--native-loop ' '` and `--pass ' '` warn "empty value" and continue.
   `check_args` uses `is_empty()`, the parsers `trim().is_empty()`. Issue #103
   lists tolerance of empty values as unchanged. Trim, or say whitespace is not
   empty.
6. **minor - stale doc comments on `parse_switch`/`parse_switch_with`.** They
   still say a bad value never stops the miner booting, and that an unquoted
   unset `$NL` hits the warned bare-flag arm. That holds only at the end of
   argv: `--native-loop --pass p` now exits 2 (run).

## Checklist

1. Correctness: done. Findings 1-5.
2. Silent failure: done. Finding 2.
3. Switch fail-safe directions: done. `parse_switch_with`, `parse_native_loop`,
   `parse_verify_shares` unchanged in the diff; native loop off and verify on
   seen at run time for unparseable values. New: a known option after a switch
   now exits 2 instead of taking the fail-safe.
4. Tests: done. Ten mutations of `minertim.rs`, all caught: known-value check,
   donate check, unknown long, unknown short, extra positional, thread count
   dropped, empty-thread warning, `version_requested` value skip, `--help`
   precedence, and `main` reading `args.get(3)` (only the CLI test
   `a_thread_count_after_an_option_is_used` catches it, as recorded). Source
   restored; `git status` clean.
5. Resources: nothing allocated.
6. Docs/audit: release lib 276 passed 4 ignored, bin 40, CLI 7: reproduced.
   Clippy `-D warnings` clean. `mutants.sh` passes `--lib`, so it cannot reach
   `src/bin/`: confirmed. `tasks/CLI-01.md` matches. Finding 6. The entry needs
   the Review paragraph.
7. Concurrency: not touched.

## `make run`

`make -n` with generated `mining.conf` files: blank keys, `""`, CRLF endings,
dash-leading PASS and RIG_ID. One config with every key non-blank
(`NATIVE_LOOP=off`, a 64-hex pin, `stratum+ssl://127.0.0.1:1`, PASS and RIG_ID
with spaces) was generated and its command run: accepted, reached the
connection failure. Order is pool, wallet, threads, then `--flag value`.
Only refused shapes found: malformed THREADS or DONATE_LEVEL (intended), or a
value that is itself a known option (`RIG_ID=--help` already printed usage
before).

## Not verified

- `jit-macos` CI was still pending; the other five checks passed.
- The implementer's by-hand break history.
- No `src/randomx/jit/`, `vm.rs`, bench or CI files in the diff; nothing to
  hand off.
- Lib tests were run outside the sandbox (localhost bind is denied inside it).
