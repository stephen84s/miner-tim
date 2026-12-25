# NET-19 — Bound each pool TCP connect attempt to 10 s (#105)

**Status:** Completed

Each address a pool name resolves to is tried with a 10 s limit. A test shows startup giving up on a hanging pool and reaching the backup. DNS resolution stays unbounded.

---

*Full record: the `NET-19` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
