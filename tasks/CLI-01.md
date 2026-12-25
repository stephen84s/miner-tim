# CLI-01 — Reject mistyped options and values, and add --version (#103)

**Status:** Completed

Once pool and wallet are given, unknown options, extra positionals and unparseable thread counts or donate levels stop the miner with exit 2; `--version` added. After `--pass` or `--rig-id` an unknown option is taken as the value. An unparseable switch value still only warns; that warning and the `--tls-fingerprint` error can echo a value.

---

*Full record: the `CLI-01` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
