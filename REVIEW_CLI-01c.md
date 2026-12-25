# Review of PR #111 (CLI-01, #103), round 3 (narrow)

No expected findings were stated in the round 3 brief.

Reviewer tier: Sonnet (claude-sonnet-5-6). Head reviewed: `bdcc6c3`, last commit
only.

## Verdict

No blocker, major or minor. Four nits; none needs to hold the merge. CI state
and rebase on `main` were not checked (outside the brief).

## Passwords and other values

No message can print a value it could not before. `--pass` and `--rig-id` now
accept an unknown `--` value; no other parser matches such a token. The login
send log redacts `rigid` and any non-default `pass` (`pool_connection.rs`,
read). Run with `RUST_LOG=trace` up to the connection failure:
`--rig-id --paswd=s3cret` and `--pass --paswd=s3cret` print no secret.

## `make run`

Generated and run, pool 127.0.0.1:1: `RIG_ID` of `--x`, `--my rig--`, `-x`,
`a b`, `--rig` are accepted. `-h=1` is refused (a known option, as the record
says).

## Nits

1. The comments on `parse_switch` and `parse_switch_with` in
   `src/bin/minertim.rs` still say `check_args` refuses a following `-h`. An
   exact `-h` prints usage first. Round 2 nit 4: AUDIT was corrected, these
   comments were not.
2. AUDIT "Not established": "still print whatever unrecognised value they are
   given" is slightly too wide. A space-form `--` value is refused and not
   printed (`--native-loop --s3cret`, run).
3. AUDIT "Behaviour": for the other options `-h=...` is also refused, though it
   does not start `--`.
4. `tasks/CLI-01.md`: "two older messages can echo it" (a switch value). Only
   the switch warning echoes switch values; the other message is the
   `--tls-fingerprint` error.

For information, recorded already as "taken as the value": `--rig-id
--paswd=s3cret` now sends that string to the pool as `rigid`, and in `--rig-id
--donate-levl 5` the `5` becomes the thread count (read in code).

## Checked

- Release tests: binary 40, CLI 7. Clippy `-D warnings` clean.
- Mutations, in a scratch copy: pass/rig-id special case removed, known value
  option allowed after them, help/version clause dropped. Each failed
  `an_option_where_a_value_belongs_is_refused`.
- AUDIT round 1 paragraph against `a16860c:REVIEW_CLI-01.md`: matches.
- Library tests not rerun (no library source in the diff).
