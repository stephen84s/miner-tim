# MinerTim — a Monero miner for Apple Silicon Macs

A CPU miner for Monero (XMR), written entirely in Rust, tuned for M-series Macs.

> **This is a translation of [XMRig](https://github.com/xmrig/xmrig) into Rust,
> written with AI assistance.** It is not an independent design. If you mine
> seriously, use XMRig — it is mature, tested by many people, and runs
> everywhere. See [Acknowledgements](#acknowledgements).

## What you need

- A Mac with Apple Silicon (M1/M2/M3)
- [Rust](https://rustup.rs) 1.97 or newer, only if you build it yourself
- About 3 GB of free memory while mining

## Running a downloaded release

Releases are on the [releases page](https://github.com/stephen84s/miner-tim/releases).
Download the `.tar.gz` and `SHA256SUMS` into one folder, then:

```bash
shasum -a 256 -c SHA256SUMS
tar -xzf minertim-*.tar.gz
cd minertim-*/
./minertim <pool:port> <your_wallet_address>
```

Replace both placeholders. `mining.conf` and `make` are for building from source;
the downloaded program takes its settings on the command line, and
`./minertim --help` lists them. A pool with a self-signed certificate, which
includes `pool.supportxmr.com`, also needs `--tls-fingerprint` (see below). The
v0.1.3 release and earlier cannot log in to supportxmr at all; use 0.1.4 or later.

The program is not notarised by Apple. If macOS refuses to run it or it seems to
hang, and the checksum above matched, remove the download mark with
`xattr -d com.apple.quarantine minertim`.

A release can be older than this page; check `./minertim --help` for what yours
accepts.

## Getting started from source

```bash
cp mining.conf.example mining.conf   # then put your wallet address in it
make run
```

That is the whole setup. The first run spends about 40 seconds building a 2 GB
table in memory before it starts hashing — that is normal and happens once per
run.

## Configuration

`mining.conf` holds the settings:

```ini
POOL=pool.supportxmr.com:443
WALLET=4...your_monero_address
THREADS=                 # blank = one fewer than your core count (recommended)
DONATE_LEVEL=5
NATIVE_LOOP=             # blank = on
VERIFY_SHARES=           # blank = on
TLS_FINGERPRINT=         # blank = verify the pool's certificate normally
PASS=                    # blank = "x"; many pools read it as the worker name
RIG_ID=                  # blank = not sent
BACKUP_POOLS=            # blank = no failover
```

`PASS` and `RIG_ID` (or `--pass` / `--rig-id`) let you tell several machines
apart on a pool's dashboard; which of the two a pool reads is up to the pool.
Neither is sent while mining donation time. In `mining.conf`, write the value
with nothing after it on the line, and see `mining.conf.example` for `#`.
For a real password, prefer the `MINERTIM_PASS` environment variable to `--pass`:
command-line arguments are visible to other users in `ps`.

A note on that first line: `pool.supportxmr.com` presents self-signed
certificates (three different ones, as of December 2026), so it needs
`TLS_FINGERPRINT` set to all of them — see
[Connecting securely to a pool](#connecting-securely-to-a-pool). The pins get
you through TLS; logging in also needs a MinerTim that sends `algo` as a list,
which supportxmr's new pool software insists on (fixed in #77; earlier builds
are refused at login). A pool with an ordinary certificate needs nothing extra.

You can override any of them on the command line:

```bash
make run POOL=pool.hashvault.pro:443 WALLET=4...addr THREADS=12
```

Or run the built binary directly:

```bash
./target/release/minertim pool.supportxmr.com:443 <wallet> 12
```

### Backup pools

If your pool goes down, the miner can move to another one. List them in
`mining.conf`, comma-separated, or repeat `--backup-pool` on the command line
(flags replace `MINERTIM_BACKUP_POOLS`):

```ini
BACKUP_POOLS=stratum+ssl://pool.hashvault.pro:443,stratum+tcp://127.0.0.1:3333
```

After 3 failed reconnects in a row the miner moves to the next pool in the list,
and from the last back to the first. It stays on a backup until that one fails;
it does not go back to check on the primary. At startup each pool is tried once.
A pool that accepts the login and then keeps dropping the connection does not
count as failing.

The wallet, `PASS`, `RIG_ID` and `TLS_FINGERPRINT` are the same for every pool.
With a pin set, the list of fingerprints has to cover every pool's certificate,
and every pool has to use TLS.

### Connecting securely to a pool

If the pool's port uses TLS, MinerTim checks its certificate the way a browser
does — that it was issued by a recognised authority, that it belongs to the host
you typed, and that it has not expired. You do not have to configure anything for
this. If the check fails, the connection fails, because a certificate that cannot
be verified means you have no way of knowing whether you are talking to the pool
or to someone sitting in the middle of the connection.

Whether a port uses TLS is guessed from its number unless you say so with a
scheme: `stratum+tcp://host:port` for plaintext, `stratum+ssl://host:port` for
TLS. Port 3333 is guessed as TLS, but `pool.supportxmr.com:3333` (checked
2026-12-09) serves plaintext there, and P2Pool's stratum port accepts plaintext
on 3333 too (its docs: TLS is autodetected on that port since v4.1), so write `stratum+tcp://pool.supportxmr.com:3333` or
`stratum+tcp://127.0.0.1:3333`. `gulf.moneroocean.stream:20128` is TLS on a port
the guess does not know, so write `stratum+ssl://gulf.moneroocean.stream:20128`
(with a pin — its certificate is self-signed, `CN=mining.proxy`; see below).

Some pools cannot pass that check. A number of Monero pools have never replaced
the certificate that came with their pool software: it is self-signed, and it is
named `mining.proxy` (or similar) rather than the pool's actual address.
`gulf.moneroocean.stream` is like this as of December 2026, with a certificate
issued for about a century.

`pool.supportxmr.com:443` is self-signed too, and harder: as of December 2026 the
name spreads connections over three servers, each with a *different* certificate,
valid for one year (to November 2027). The name also resolves by region, so you
may see other servers than these:

| Server | SHA-256 fingerprint |
|---|---|
| 15.235.234.220 | `AC:10:BF:64:B8:28:5B:1D:07:E1:B9:0C:5C:2A:9B:50:41:19:AC:AF:20:65:41:39:D0:0B:42:03:D3:0F:B4:A3` |
| 15.235.234.128 | `D7:DB:F9:20:42:C9:74:73:D8:F2:21:5D:B7:4B:A5:72:97:E5:55:34:CB:6A:B9:6C:E5:46:1A:FB:61:B9:D7:FA` |
| 15.235.234.199 | `7A:E7:CA:C0:19:91:08:82:E5:1F:7D:88:FA:0D:CD:8B:0B:60:E8:CF:7F:09:21:E9:DB:69:4F:12:32:EA:97:F7` |

For those, you pin the certificate instead. You record the exact certificate you
expect once, and from then on MinerTim accepts that one and nothing else. For a
pool with several servers, list every server's fingerprint, comma-separated with
no spaces; a certificate matching any of them is accepted:

```ini
POOL=pool.supportxmr.com:443
TLS_FINGERPRINT=<fingerprint 1>,<fingerprint 2>,<fingerprint 3>
```

That long string is a fingerprint — a short ID calculated from the certificate
itself. Change anything about the certificate and the fingerprint changes
completely, so it works as a unique name for one specific certificate.

Read a pool's fingerprint with this:

```bash
openssl s_client -connect pool.supportxmr.com:443 -servername pool.supportxmr.com \
  </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256
```

For a pool behind several servers, that reaches only whichever one the name
picked. Look up the addresses and read each one:

```bash
dig +short pool.supportxmr.com
openssl s_client -connect <ip>:443 -servername pool.supportxmr.com \
  </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256
```

It prints a line like `SHA256 Fingerprint=A1:B2:C3:...`. Copy **only the hex
after the `=`** — the colons can stay, but the `SHA256 Fingerprint=` label is not
part of the value.

Read it yourself, for the pool and servers you actually connect to. A
fingerprint names **one specific certificate**. The supportxmr values above were
correct on 2026-12-09, but they are only a cross-check: your region's DNS may
send you to other servers, and the certificates expire in November 2027. A value
that doesn't match is pinning working, not a bug.

This is genuinely safer than turning checking off, which is what miners usually
do here. Pinning still catches an impostor: whoever they are, their certificate
is a different one, so it will not match and the connection stops.

Two things worth knowing:

**You are trusting the first look.** Pinning assumes the certificate you read was
really the pool's. If you read it over a connection someone was already
interfering with, you have just pinned *their* certificate. Read it from a
network you trust, and if you can, check it gives the same answer from somewhere
else.

**A pin breaks when the pool changes its certificate.** Mining stops until you
update the line, which is the system working — but it means you should expect it.
Pools using free automated certificates renew every three months or so.
Self-signed ones vary: moneroocean's is issued for about a century, while
supportxmr's current certificates expire in November 2027.

If a pool has a proper certificate, do not pin it. Leave `TLS_FINGERPRINT` blank
and let the normal check do its job; that way a renewal is invisible to you.

### The two switches

Both are on by default and both exist as safety valves. You should not normally
need to touch them.

- **`NATIVE_LOOP`** — turns on the faster version of the mining inner loop
  (about 7% more hashes). If a future change ever breaks it, turning this off
  falls back to the slower version that has been in use much longer.
- **`VERIFY_SHARES`** — before sending a winning share to the pool, the miner
  recomputes it a second way and compares. If the two disagree, the share is
  thrown away rather than sent. This costs about 0.005% of mining time and
  protects against a bug silently producing wrong results.

These two are linked: verification works by comparing the fast path against the
slower one, so if you turn `NATIVE_LOOP` off there is nothing left to compare
against and verification switches off too. The miner tells you at startup which
are actually running, not just what you asked for.

If you set either to something the miner does not understand, it says so at
startup and picks the safe option rather than guessing.

### Keeping the Mac awake

A Mac that sleeps stops mining. Start with `--keep-awake`, or set
`MINERTIM_KEEP_AWAKE=on`, to stop it from sleeping on idle while the miner runs.
It is off by default.

`mining.conf` has no key for this. With `make run`, export the variable instead:

```bash
export MINERTIM_KEEP_AWAKE=on
make run
```

It runs macOS's own `caffeinate`, which lets go when the miner exits, even if it
is killed. The display may still sleep. It does not cover closing the lid, and
do not rely on it while running on battery. You can check it with
`pmset -g assertions`.

## Commands

| Command | What it does |
|---|---|
| `make run` | Build and start mining, reading `mining.conf` |
| `make build` | Build the release binary only |
| `make test` | Run the test suite |
| `make verify-jit` | Run the machine-code tests on this Mac |
| `make verify-jit-linux` | Run the same tests under Linux on ARM (needs colima) |
| `make check` | Fast type-check, no binary |
| `make clean` | Delete build output |

## How fast is it

Measured on a **MacBook Pro (Mac14,5): Apple M2 Max, 8 performance + 4
efficiency cores, 32 GB RAM**, plugged in, with Low Power Mode off:

| | |
|---|---|
| Peak hashrate, live mining | ~5,470 H/s |
| Sustained over 8 hours, live mining | ~5,280 H/s |
| Benchmark, 11 threads, quiet machine | ~5,370 H/s |
| Startup delay | ~38 seconds to build the 2 GB table |
| On battery, Low Power Mode on | ~3,800 H/s (about 20% slower) |

The benchmark and startup figures are from 27 December 2026 (version 0.1.4,
macOS 26.7.3, Rust 1.97.1). The benchmark has no pool or network, so live mining
will not match it exactly. The other rows are from earlier runs. The benchmark,
startup and live-mining figures all come from builds tuned to this chip, not the
downloadable release.

Three things matter more than they look:

**Leave one core free.** Using every core does not mine faster — 11 threads
measured 4,925 H/s and all 12 measured 4,960 H/s — but it starves the thread that talks
to the pool, so roughly 15% of your shares arrive too late and are rejected. At
11 threads, none were rejected over a full hour. That is about 18% more shares
you actually get paid for, which is why one-fewer-than-your-cores is the
default.

**Stay plugged in.** On battery with Low Power Mode on, macOS slows the CPU and
you lose about 20%.

**The first minute reads low.** The hashrate shown is an average that includes
the startup table build, so it climbs for a minute or two before settling. Nothing
is warming up — the average is just catching up.

## Which platforms are tested

| Platform | What runs | Tested by |
|---|---|---|
| macOS on Apple Silicon | Machine-code (JIT) path — this is the target | Automatically, on every change |
| Linux on ARM | Same machine-code path, tests only | Automatically, on every change |
| Linux/macOS on Intel | Slower fallback path only | Automatically, on every change |

The miner writes ARM64 machine code at runtime and jumps into it — that is where
the speed comes from, and it is also the riskiest part of the project. A mistake
there does not crash; it quietly produces wrong answers, and the pool rejects
your shares. So that code is tested on real Apple Silicon and real ARM Linux
every time anything changes, in two build modes, and a failure blocks the change.

The Intel tests are still useful — they cover the pool connection, the mining
loop and the dependency security audit — but they cannot say anything about the
machine-code path, because it is not even compiled on Intel.

You can run the same checks yourself with `make verify-jit`.

## Donations

Like [XMRig](https://xmrig.com/docs/miner/donate), MinerTim mines for its authors
a small part of the time. This is on by default and printed at startup every run.

- **Default 5%** of mining time, split evenly: 2.5% to the MinerTim author and
  2.5% to XMRig, since this project is a translation of theirs.
- You can lower it to **1%**:

  ```bash
  ./target/release/minertim <pool> <wallet> --donate-level 1
  # or in mining.conf:  DONATE_LEVEL=1
  ```

- Going below 1% is deliberately not possible without editing
  [`src/donate.rs`](src/donate.rs) and rebuilding.

It works by briefly logging into the pool with a different wallet address on a
rolling 100-minute cycle — the same approach XMRig uses.

## How it works

```
CLI (src/bin/minertim.rs)
  └── Miner (src/miner.rs)
        ├── Pool connection (src/pool_connection.rs) — Stratum over TCP/TLS
        └── Worker threads × N
              └── RandomX engine (src/randomx/)
                    ├── 2 GB dataset, built once and shared by all workers
                    ├── JIT compiler (Apple Silicon / ARM Linux)
                    └── Interpreter fallback (everything else)
```

Mining is a loop: the pool sends a job, each worker tries different nonces, and
anything that beats the target gets sent back as a share.

**The JIT.** RandomX generates a fresh random program for every hash. Rather than
interpreting those instructions one at a time, MinerTim translates them into
ARM64 machine code and runs them directly. It goes further and emits the whole
2048-iteration loop as machine code, instead of returning to Rust between
iterations — worth about 7% (measured over paired A/B runs; the same work, in the
same process, alternating between the two versions).

**Pipelining.** While finishing the current hash, the miner is already preparing
memory for the next one, so waiting on memory overlaps with useful work.

**Talking to the pool.** Standard Stratum: newline-separated JSON-RPC over TCP,
optionally wrapped in TLS. Login, receive jobs, submit shares, ping every 60
seconds to stay connected.

## Layout

```
src/
├── bin/minertim.rs      Command line, startup, statistics
├── bin/keep_awake/      The --keep-awake option
├── miner.rs             Worker threads, hashrate, share submission and checking
├── pool_connection.rs   Stratum protocol, TCP/TLS
├── hex.rs               Hex encoding helpers
└── randomx/             The RandomX algorithm, in pure Rust
    ├── vm.rs            Runs the generated programs; picks JIT or interpreter
    ├── dataset.rs       Builds and reads the 2 GB dataset
    ├── argon2d.rs       Builds the 256 MB cache the dataset comes from
    ├── superscalar.rs   Generates the programs used to build the dataset
    ├── aes_hash.rs      AES-based memory filling and hashing
    ├── soft_aes.rs      AES without hardware instructions
    ├── blake2b.rs       Blake2b hashing
    ├── blake2gen.rs     Derives programs and keys from a seed
    ├── tests.rs         Known-answer tests and JIT-vs-interpreter comparisons
    └── jit/             Writes ARM64 machine code at runtime
        ├── compiler.rs  Turns RandomX instructions into ARM64
        ├── aarch64.rs   Encodes individual ARM64 instructions
        └── memory.rs    Gets executable memory (differs on macOS and Linux)

benches/                 Performance comparisons
scripts/verify-jit.sh    The machine-code test gate
.github/workflows/       Automated testing
```

`AUDIT.md` is a running log of every change and why it was made. `CLAUDE.md` is
the reference for AI coding sessions.

## Building a copy to share

```bash
make dist
```

This builds a version that runs on any M-series Mac, rather than tuning to the
one that built it, and produces a `.tar.gz` with checksums. See
[RELEASING.md](RELEASING.md).

To avoid a Gatekeeper warning on your own machine:

```bash
codesign -s - target/release/minertim
```

## Acknowledgements

**MinerTim is a direct, AI-assisted translation of
[XMRig](https://github.com/xmrig/xmrig) into Rust.** The RandomX engine — the
cache and dataset construction, the AES and Blake2 routines, the way the virtual
machine executes programs, and the ARM64 JIT including its register allocation
and memory handling — follows XMRig's C++ closely. The Rust here is a
re-expression of that work, not an independent implementation.

- **[XMRig](https://github.com/xmrig/xmrig)** — the miner this is translated
  from. GPL-3.0. All the hard design work is theirs.
- **[tevador/RandomX](https://github.com/tevador/RandomX)** — the RandomX
  algorithm and reference implementation XMRig itself builds on. BSD 3-Clause.

Because this is a translation of GPL-3.0 code, it is a derivative work and
carries the same licence.

## License

[GNU General Public License v3.0](LICENSE)
