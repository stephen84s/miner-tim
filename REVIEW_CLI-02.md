# Review ledger: PR #112 (CLI-02, #104), round 1, Sonnet, pr-reviewer

Head 74d8fe1, base b992a92 = main (checked with gh api). Up to date.
Scope: no jit/, vm.rs, benches, workflows, Makefile or scripts in the diff. No handoff.
Lead's expectation (stated before review): mergeable, nits or a minor about an unhandled suffix format.

## Coverage
1 correctness: done, matches #104 and the PR claim
2 silent failure: done, none (refusal exits 2; unrecognised logs at warn)
3 switches/composition: done; check runs before the option parsers, after check_args
4 tests: done, 9 mutations all killed
5 resources: n/a
6 docs/audit: done, one wrong number
7 concurrency: n/a (runs in main before any thread)

## Findings
Blocker / major: none.

1. minor. AUDIT.md CLI-02 "Verification" says "lib 276 passed and 4 ignored". On 74d8fe1
   `cargo test --release` gives lib 283 passed, 4 ignored (--list: 287). The diff touches no lib
   source and the NET-19 entry above already says 283. bin 46 and CLI 10 reproduce. Entry is
   unmerged, so edit in place.
2. nit. Only '.' and '+' end the address. Other decorations (`addr/rig`, `addr=1000`, `solo:addr`)
   on a real address draw the warning, and the placeholder so decorated warns instead of exiting 2.
   No legitimate login is refused. `/` warning is asserted by a test, so it is deliberate. No
   source checked for which pools use these.
3. Reminder, not a finding: add the review paragraph, with the expectation above, to the entry.

## Verified
- Empty wallet: refused although #104 names only the placeholder. Considered, not a finding: the Makefile
  already requires WALLET and reconnect() already refuses an empty one. P2Pool with an empty login not tested.
- tasks/CLI-02.md: all three claims (exit 2, warn and continue, checksum not verified) hold.
- Release tests (outside sandbox, loopback bind): lib 283/4 ignored, bin 46, CLI 10. Clippy
  all-targets -D warnings clean.
- make run, POOL=127.0.0.1:1 BACKUP_POOLS=: placeholder (bare, double-quoted, quoted .rig), WALLET='""'
  and the example mining.conf exit 2 from the binary; mainnet shape (with and without +1000) connects
  with no warning; x, user@example.com, placeholder/rig warn and connect. Temporary mining.conf removed.
- New messages are fixed strings; neither takes the wallet. (make echoing the recipe line is old.)
- Break tests, all failed a test, file restored: wallet interpolated in warning; Unrecognized refused;
  '8' dropped; '+' split dropped; placeholder constant changed; check moved after a parser; address
  trimmed; base58 test dropped; warning removed.
- AUDIT: mutants.sh passes `--lib`, so cannot test src/bin: true. Debug login log redacts pass/rigid
  only (loggable_request): true, by reading. Testnet/stagenet prefixes warn: true, by reading.

## Not verified
- "25 hand mutations": no list; I ran 9 of my own.
- Real P2Pool / proxy / pool login (only 127.0.0.1:1 and loopback test listeners).
- CI: lint, audit, test, mutation green; both JIT jobs still running when last read.

## Verdict
Code is mergeable as is. Correct 276 to 283 in the CLI-02 entry before merge, in the same edit that
adds the review paragraph; no round 2 needed for that. One nit.
