#!/usr/bin/env python3
"""Measure desktop rebuilds in a disposable copy of the working tree."""

import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]


def snapshot(destination):
    # Include dirty and new workspace members without copying ignored local state.
    names = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=ROOT
    )
    for name in names.split(b"\0"):
        if not name:
            continue
        relative = Path(os.fsdecode(name))
        source = ROOT / relative
        if {".git", "target"}.intersection(relative.parts) or source.is_symlink() or not source.is_file():
            continue
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)


def build(work, label, expected=None):
    command = ["cargo", "build", "--locked", "--bin", "cosmos-desktop", "--timings",
               "--target-dir", str(work.parent / "target"), "--message-format=json-render-diagnostics"]
    print(f"\n{label}", flush=True)
    started = time.perf_counter()
    result = subprocess.run(command, cwd=work, stdout=subprocess.PIPE, check=True)
    elapsed = time.perf_counter() - started
    local = set()
    count = 0
    host_id = None
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if message.get("reason") == "build-script-executed":
            host_id = dict(message["env"]).get("COSMOS_BUILD_ID", host_id)
        if message.get("reason") == "compiler-artifact" and not message["fresh"]:
            count += 1
            target = message["target"]
            if work in Path(target["src_path"]).parents:
                local.add(f"{target['name']} ({','.join(target['kind'])})")
    print(f"{elapsed:.2f}s; {count} non-fresh Cargo artifacts; local targets: "
          f"{', '.join(sorted(local)) or 'none'}", flush=True)
    if not host_id:
        sys.exit("Cargo did not report COSMOS_BUILD_ID")
    if expected is not None and host_id != expected:
        sys.exit(f"{label} unexpectedly changed the Host build ID")
    if label.startswith("UI") and "cosmos_agent (lib)" in local:
        sys.exit("A UI-only edit rebuilt the shared library")
    return elapsed, host_id


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=3,
                        help="builds per edit scenario (default: 3)")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")

    with tempfile.TemporaryDirectory(prefix="cosmos-bench-") as temp:
        work = Path(temp).resolve() / "workspace"
        snapshot(work)
        ui = work / "src/desktop/main.rs"
        original = ui.read_bytes()
        title = b'concat!("Cosmos ", env!("CARGO_PKG_VERSION"))'
        if original.count(title) != 1:
            sys.exit("Update the benchmark to match the Desktop window title")
        warmup, initial = build(work, "Warmup")
        noop, _ = build(work, "No-op", initial)
        times = {"Warmup": [warmup], "No-op": [noop], "UI edit": [], "Shared edit": []}
        for i in range(1, args.repeats + 1):
            ui.write_bytes(original.replace(title, f'"Benchmark {i}"'.encode()))
            elapsed, _ = build(work, f"UI edit {i}", initial)
            times["UI edit"].append(elapsed)
        previous = initial
        for i in range(1, args.repeats + 1):
            with (work / "src/lib.rs").open("ab") as source:
                source.write(f"\n// Shared source edit {i}\n".encode())
            elapsed, current = build(work, f"Shared edit {i}")
            if current == previous:
                sys.exit("Shared source edit did not change the Host build ID")
            previous = current
            times["Shared edit"].append(elapsed)
    print("\nWall time summary (seconds)")
    for label, samples in times.items():
        print(f"{label:12} {', '.join(f'{s:.2f}' for s in samples)}"
              f"  (median {statistics.median(samples):.2f})")


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.CalledProcessError) as exc:
        sys.exit(str(exc))
