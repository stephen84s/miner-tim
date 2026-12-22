#!/usr/bin/env python3
"""Peak memory of the miner across a seed change (issue #69).

Builds the release binary at each commit in a temporary worktree, points it at a
fake plaintext pool on 127.0.0.1, sends a job on seed A and then one on seed B,
and records the process's peak memory. Shares returned for the same job and
nonce are compared across every run, so the arms are also checked for identical
hashes. No real pool is contacted.

    python3 scripts/measure-seed-rss.py [--threads N] [--reps N] [name:commit ...]

macOS reports "peak memory footprint" from `/usr/bin/time -l`; Linux reports
VmHWM. Run on an idle machine: each run builds two 2 GiB datasets.
"""

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

MAC = sys.platform == "darwin"
DEFAULT_ARMS = ["before-91:5284014", "after-91:9f88a81", "main:origin/main"]


def job(n, seed, threads):
    blob = bytearray(76)
    blob[0] = 16
    blob[1] = n
    return {"blob": blob.hex(), "target": "ffffff0f", "job_id": f"job{n}",
            "seed_hash": seed * 32, "algo": "rx/0", "height": n}


def child_of(pid):
    for _ in range(100):
        out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
        if out:
            return int(out[0])
        time.sleep(0.05)
    raise RuntimeError("the miner did not start under /usr/bin/time")


def run_once(binary, log_path, threads):
    srv = socket.socket()
    srv.bind(("127.0.0.1", 0))
    srv.listen(4)
    srv.settimeout(60)
    cmd = [binary, f"stratum+tcp://127.0.0.1:{srv.getsockname()[1]}", "4" * 95, str(threads)]
    log = open(log_path, "w")
    proc = subprocess.Popen((["/usr/bin/time", "-l"] if MAC else []) + cmd,
                            stdout=log, stderr=subprocess.STDOUT)
    miner_pid = child_of(proc.pid) if MAC else proc.pid
    if MAC:
        # Keep the Mac awake for as long as the miner lives.
        subprocess.Popen(["caffeinate", "-dimsu", "-w", str(miner_pid)])

    hwm = [0]

    def sample():
        while proc.poll() is None:
            try:
                with open(f"/proc/{miner_pid}/status") as f:
                    status = dict(line.split(":", 1) for line in f)
                hwm[0] = max(hwm[0], int(status["VmHWM"].split()[0]) * 1024)
            except (OSError, KeyError):
                pass
            time.sleep(0.05)

    if not MAC:
        threading.Thread(target=sample, daemon=True).start()

    shares = {}
    residues = {"job1": set(), "job2": set()}
    rotated = done = False
    try:
        conn, _ = srv.accept()
        conn.settimeout(900)
        stream = conn.makefile("rw")

        def send(message):
            stream.write(json.dumps(message) + "\n")
            stream.flush()

        for line in stream:
            msg = json.loads(line)
            if msg["method"] == "login":
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"id": "s1", "status": "OK", "job": job(1, "aa", threads)}})
            elif msg["method"] == "keepalived":
                # The miner drops a pool that is silent for 180 s, which a
                # slow dataset build would otherwise exceed.
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"status": "KEEPALIVED"}})
            elif msg["method"] == "submit":
                p = msg["params"]
                shares[f"{p['job_id']}:{p['nonce']}"] = p["result"]
                nonce = int.from_bytes(bytes.fromhex(p["nonce"]), "little")
                residues[p["job_id"]].add(nonce % threads)
                send({"id": msg["id"], "jsonrpc": "2.0", "error": None,
                      "result": {"status": "OK"}})
                # Every worker has mined seed A, so every holder of its
                # dataset exists before the seed changes.
                if not rotated and len(residues["job1"]) == threads:
                    rotated = True
                    send({"jsonrpc": "2.0", "method": "job", "params": job(2, "bb", threads)})
                elif len(residues["job2"]) == threads:
                    done = True
                    break
    finally:
        # Kill the miner, not /usr/bin/time, so that time prints its report.
        try:
            os.kill(miner_pid, 9)
        except ProcessLookupError:
            pass
        proc.wait()
        log.close()
        srv.close()

    if MAC:
        with open(log_path) as f:
            found = re.search(r"(\d+)\s+peak memory footprint", f.read())
        hwm[0] = int(found.group(1)) if found else 0
    if not done or not hwm[0]:
        raise RuntimeError(f"run did not complete; see {log_path}")
    return hwm[0], shares


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--threads", type=int, default=os.cpu_count())
    parser.add_argument("--reps", type=int, default=3)
    parser.add_argument("arms", nargs="*", default=DEFAULT_ARMS, metavar="name:commit")
    args = parser.parse_args()

    repo = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True,
                          text=True, check=True).stdout.strip()
    work = tempfile.mkdtemp(prefix="seed-rss-")
    print(f"logs and binaries: {work}", flush=True)
    arms = dict(a.split(":", 1) for a in args.arms)
    binaries = {}
    for name, commit in arms.items():
        tree = os.path.join(work, f"tree-{name}")
        subprocess.run(["git", "-C", repo, "worktree", "add", "-q", "--detach", tree, commit], check=True)
        try:
            env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(work, "target"))
            subprocess.run(["cargo", "build", "--release", "-q"], cwd=tree, env=env, check=True)
            binaries[name] = shutil.copy(os.path.join(work, "target", "release", "minertim"),
                                         os.path.join(work, name))
        finally:
            subprocess.run(["git", "-C", repo, "worktree", "remove", "--force", tree], check=True)

    peaks = {name: [] for name in arms}
    hashes = {}
    compared = mismatched = 0
    # Arms are interleaved so that drift on the host falls on all of them.
    for rep in range(args.reps):
        for name, binary in binaries.items():
            peak, shares = run_once(binary, os.path.join(work, f"{name}-{rep}.log"), args.threads)
            peaks[name].append(peak)
            for key, value in shares.items():
                if key in hashes:
                    compared += 1
                    mismatched += hashes[key] != value
                hashes.setdefault(key, value)
            print(f"rep {rep + 1} {name}: peak {peak:,} bytes, {len(shares)} shares", flush=True)

    print(f"\nthreads {args.threads}, {'peak memory footprint' if MAC else 'VmHWM'}, bytes")
    for name, values in peaks.items():
        ordered = sorted(values)
        print(f"  {name:12} min {ordered[0]:,}  median {ordered[len(ordered) // 2]:,}  max {ordered[-1]:,}")
    print(f"hashes compared across runs: {compared}, mismatched: {mismatched}")
    sys.exit(1 if mismatched or not compared else 0)


if __name__ == "__main__":
    main()
