#!/usr/bin/env python3
"""Compare `tools/gate` static checks between an unsplit (`--before`) and split (`--after`) checkout."""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys


SKIP_SLOW_OR_CARGO = {
    "fuzz_asan.py",
    "fuzz_smoke.py",
    "panic_audit.py",
    "pins.py",
    "stress_tests.py",
}


def discover_jobs(before_root: Path) -> list[tuple[str, list[str]]]:
    src = (before_root / "tools/gate_steps.py").read_text(encoding="utf-8")
    names = sorted(
        set(re.findall(r'python\(\s*"([\w./-]+\.py)"((?:,\s*"[^"]*")*)', src))
        | set(re.findall(r'"([\w-]+\.py)"((?:,\s*"[^"]*")*)', src))
    )
    jobs: list[tuple[str, list[str]]] = []
    for name, arg_str in names:
        base = name.split("/")[-1]
        args = re.findall(r'"([^"]*)"', arg_str)
        if base in SKIP_SLOW_OR_CARGO:
            continue
        if base == "test_groups.py" and "--no-build" not in args:
            continue
        jobs.append((base, args))
    jobs.append(("tools/ignored_audit.sh", []))
    return jobs


def run_job(root: Path, job: tuple[str, list[str]]) -> tuple[int | str, str] | None:
    name, args = job
    cmd = (["python3", f"tools/{name}"] if name.endswith(".py") else ["bash", name]) + args
    if not (root / cmd[1]).exists():
        return None
    try:
        proc = subprocess.run(cmd, cwd=root, capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return ("timeout", "")
    lines = (proc.stdout + proc.stderr).strip().splitlines()
    tail = lines[-1][:170] if lines else ""
    return (proc.returncode, tail)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True, help="Unsplit checkout root")
    parser.add_argument("--after", type=Path, required=True, help="Split checkout root")
    args = parser.parse_args(argv)
    before_root = args.before.resolve()
    after_root = args.after.resolve()

    jobs = discover_jobs(before_root)
    with ThreadPoolExecutor(max_workers=6) as pool:
        before_res = list(pool.map(lambda j: run_job(before_root, j), jobs))
        after_res = list(pool.map(lambda j: run_job(after_root, j), jobs))

    for job, b, a in zip(jobs, before_res, after_res):
        if b is None or a is None:
            continue
        mark = "BREAKS" if b[0] == 0 and a[0] != 0 else ("same" if b[0] == a[0] else "other")
        detail = a[1] if mark != "same" else ""
        print(f"{mark:7} {job[0]} {' '.join(job[1])} | {b[0]} -> {a[0]} | {detail}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
