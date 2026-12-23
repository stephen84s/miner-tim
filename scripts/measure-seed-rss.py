#!/usr/bin/env python3
"""Peak memory of the miner across a seed change (issue #69).

Builds the release binary at each commit in a temporary worktree, points it at a
fake plaintext pool on 127.0.0.1, sends a job on seed A and then one on seed B,
and records the process's peak memory. The share target lets every hash through,
so each hash the miner computes comes back as a share, and hashes for the same
job and nonce are compared across every run. The script exits non-zero if any
differ, if a run fails, or if on either seed some worker of some arm has no
nonce in common with the other arms (so a single arm always fails). Arms that are
all wrong in the same way still agree. No real pool is contacted.

    python3 scripts/measure-seed-rss.py [--threads N] [--reps N] [--timeout S] [name:commit ...]

macOS reports "peak memory footprint" from `/usr/bin/time -l`; Linux reports
VmHWM. Run on an idle machine: each run builds two 2 GiB datasets.
"""

import argparse
import json
import os
import re
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time

MAC = sys.platform == "darwin"
DEFAULT_ARMS = ["before-91:5284014", "after-91:9f88a81", "main:origin/main"]
# Shares wanted from every worker before the seed changes, and before the run
# ends. Where a worker starts on seed B depends on timing, so the second is
# larger to make the runs' nonce ranges overlap.
NEED = {"job1": 8, "job2": 32}


def job(n, seed):
    blob = bytearray(76)
    blob[0] = 16
    blob[1] = n
    return {"blob": blob.hex(), "target": "ffffffff", "job_id": f"job{n}",
            "seed_hash": seed * 32, "algo": "rx/0", "height": n}


def child_of(pid):
    for _ in range(100):
        out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
        if out:
            return int(out[0])
        time.sleep(0.05)
    raise RuntimeError("the miner did not start under /usr/bin/time")


def stop(signum, frame):
    # Exit through the `finally` blocks, so the miner does not outlive us.
    signal.signal(signum, signal.SIG_IGN)
    sys.exit(128 + signum)


def deadline(signum, frame):
    raise RuntimeError("the run passed its deadline (--timeout)")


def run_once(binary, log_path, threads, timeout):
    srv = socket.socket()
    srv.bind(("127.0.0.1", 0))
    srv.listen(4)
    srv.settimeout(1)
    cmd = [binary, f"stratum+tcp://127.0.0.1:{srv.getsockname()[1]}", "4" * 95, str(threads)]
    # Nothing inherited from the shell may change what is measured, hide a log
    # line, or send the miner to a backup pool.
    env = {k: v for k, v in os.environ.items() if not k.startswith("MINERTIM_")}
    env.update(RUST_LOG="info", MINERTIM_NATIVE_LOOP="on", MINERTIM_VERIFY_SHARES="on")
    log = open(log_path, "w")
    proc = miner_pid = conn = failure = None
    hwm = [0]
    shares = {}
    count = {name: [0] * threads for name in NEED}
    last = {}
    rotated = done = False

    def sample():
        while proc.poll() is None:
            try:
                with open(f"/proc/{miner_pid}/status") as f:
                    status = dict(line.split(":", 1) for line in f)
                hwm[0] = max(hwm[0], int(status["VmHWM"].split()[0]) * 1024)
            except (OSError, KeyError):
                pass
            time.sleep(0.05)

    signal.alarm(timeout)
    try:
        # Its own process group, so that cleanup can reach the miner even when
        # its pid was never found.
        proc = subprocess.Popen((["/usr/bin/time", "-l"] if MAC else []) + cmd, env=env,
                                stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        miner_pid = child_of(proc.pid) if MAC else proc.pid
        if MAC:
            # Keep the Mac awake for as long as the miner lives.
            subprocess.Popen(["caffeinate", "-dimsu", "-w", str(miner_pid)])
        else:
            threading.Thread(target=sample, daemon=True).start()

        while conn is None:
            try:
                conn, _ = srv.accept()
            except socket.timeout:
                if proc.poll() is not None:
                    raise RuntimeError("the miner exited before connecting")
        conn.settimeout(None)

        def send(message):
            conn.sendall((json.dumps(message) + "\n").encode())

        for line in conn.makefile("r"):
            msg = json.loads(line)
            if msg["method"] == "login":
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"id": "s1", "status": "OK", "job": job(1, "aa")}})
            elif msg["method"] == "keepalived":
                # The miner drops a pool that is silent for 180 s, which a
                # slow dataset build would otherwise exceed.
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"status": "KEEPALIVED"}})
            elif msg["method"] == "submit":
                p = msg["params"]
                job_id = p["job_id"]
                nonce = int.from_bytes(bytes.fromhex(p["nonce"]), "little")
                worker = nonce % threads
                # Every hash is a share and the miner never resets its nonce, so
                # a worker's nonces start at its own number and have no gap,
                # including across the seed change.
                expected = last.get(worker, worker - threads) + threads
                if nonce != expected:
                    raise RuntimeError(f"{job_id} worker {worker}: expected nonce {expected}, "
                                       f"got {nonce}; a hash was not submitted")
                last[worker] = nonce
                count[job_id][worker] += 1
                shares[job_id, nonce] = p["result"]
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"status": "OK"}})
                # Every worker has mined seed A, so every holder of its
                # dataset exists before the seed changes.
                if not rotated and min(count["job1"]) >= NEED["job1"]:
                    rotated = True
                    send({"jsonrpc": "2.0", "method": "job", "params": job(2, "bb")})
                elif min(count["job2"]) >= NEED["job2"]:
                    done = True
                    break
    except (OSError, RuntimeError, ValueError, KeyError) as e:
        failure = repr(e)
    finally:
        signal.alarm(0)
        if proc:
            # Kill the miner, not /usr/bin/time, so that time prints its report.
            try:
                if miner_pid:
                    os.kill(miner_pid, signal.SIGKILL)
                else:
                    os.killpg(proc.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                # macOS may refuse to signal a group that holds only a zombie.
                pass
            try:
                proc.wait(30)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
        if conn:
            conn.close()
        log.close()
        srv.close()

    with open(log_path, errors="replace") as f:
        text = f.read()
    # A withheld share never reaches the pool, so only the log shows it.
    if "WITHHELD a share" in text:
        raise RuntimeError("the miner withheld a share: its native loop and reference path "
                           f"disagree; see {log_path}")
    if MAC:
        found = re.search(r"(\d+)\s+peak memory footprint", text)
        hwm[0] = int(found.group(1)) if found else 0
    if failure or not done or not hwm[0]:
        reason = failure or "the connection closed early, or no memory figure"
        raise RuntimeError(f"run did not complete ({reason}); see {log_path}")
    return hwm[0], shares


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--threads", type=int, default=os.cpu_count())
    parser.add_argument("--reps", type=int, default=3)
    parser.add_argument("--timeout", type=int, default=1800, help="seconds allowed for one run")
    parser.add_argument("arms", nargs="*", default=DEFAULT_ARMS, metavar="name:commit")
    args = parser.parse_args()
    if any(":" not in a for a in args.arms):
        parser.error("each arm is name:commit")
    arms = dict(a.split(":", 1) for a in args.arms)
    if len(arms) != len(args.arms):
        parser.error("arm names must differ")
    if args.timeout <= 0:
        parser.error("--timeout must be positive")

    for signum in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        if signal.getsignal(signum) != signal.SIG_IGN:
            signal.signal(signum, stop)
    signal.signal(signal.SIGALRM, deadline)

    repo = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True,
                          text=True, check=True).stdout.strip()
    shas = {}
    for name, commit in arms.items():
        shas[name] = subprocess.run(
            ["git", "-C", repo, "rev-parse", "--verify", f"{commit}^{{commit}}"],
            capture_output=True, text=True, check=True).stdout.strip()
        print(f"{name}: {commit} = {shas[name]}", flush=True)
    work = tempfile.mkdtemp(prefix="seed-rss-")
    print(f"logs and binaries: {work}", flush=True)
    binaries = {}
    for name, sha in shas.items():
        tree = os.path.join(work, f"tree-{name}")
        subprocess.run(["git", "-C", repo, "worktree", "add", "-q", "--detach", tree, sha], check=True)
        try:
            env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(work, "target"))
            subprocess.run(["cargo", "build", "--release", "-q"], cwd=tree, env=env, check=True)
            binaries[name] = shutil.copy(os.path.join(work, "target", "release", "minertim"),
                                         os.path.join(work, name))
        finally:
            subprocess.run(["git", "-C", repo, "worktree", "remove", "--force", tree], check=True)

    peaks = {name: [] for name in arms}
    scanned = {name: set() for name in arms}
    hashes = {}
    repeats = mismatched = 0
    # Arms are interleaved so that drift on the host falls on all of them.
    for rep in range(args.reps):
        for name, binary in binaries.items():
            peak, shares = run_once(binary, os.path.join(work, f"{name}-{rep}.log"),
                                    args.threads, args.timeout)
            peaks[name].append(peak)
            scanned[name].update(shares)
            for key, value in shares.items():
                if key in hashes:
                    repeats += 1
                    if hashes[key] != value:
                        if not mismatched:
                            print(f"first mismatch: {name}, {key[0]} nonce {key[1]}", flush=True)
                        mismatched += 1
                hashes.setdefault(key, value)
            print(f"rep {rep + 1} {name}: peak {peak:,} bytes, {len(shares)} shares", flush=True)

    print(f"\nthreads {args.threads}, {'peak memory footprint' if MAC else 'VmHWM'}, bytes")
    for name, values in peaks.items():
        print(f"  {name:12} {shas[name][:12]}  min {min(values):,}  "
              f"median {int(statistics.median(values)):,}  max {max(values):,}")
    unchecked = False
    for name in arms:
        others = set().union(*(keys for other, keys in scanned.items() if other != name))
        common = scanned[name] & others
        per_worker = [[sum(job_id == wanted and nonce % args.threads == worker
                           for job_id, nonce in common) for worker in range(args.threads)]
                      for wanted in NEED]
        print(f"  {name:12} nonces also computed by another arm: "
              f"seed A {sum(per_worker[0])}, seed B {sum(per_worker[1])} "
              f"(fewest for one worker: {min(per_worker[0])}, {min(per_worker[1])})")
        unchecked = unchecked or not all(map(all, per_worker))
    print(f"repeat hashes compared: {repeats}, mismatched: {mismatched}")
    sys.exit(1 if mismatched or unchecked else 0)


if __name__ == "__main__":
    main()
