# NET-19 — Bound each pool TCP connect attempt to 10 s (#105)

**Status:** Completed

Each address a pool name resolves to is tried with a 10 s limit. DNS resolution stays unbounded, and no test covers the call site itself.

---

*Full record: the `NET-19` entry in [`AUDIT.md`](../AUDIT.md), which is authoritative. This file is the summary.*
