# CLI-01 — Reject mistyped options and values, and add --version (#103)

**Status:** Completed

Unknown options, extra positionals and unparseable thread counts or donate levels now stop the miner with exit 2; `--version` added. An unparseable switch value still only warns, and two older messages can echo it.

---

*Full record: the `CLI-01` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
