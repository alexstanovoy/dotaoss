#!/usr/bin/env python3
"""Replay checked-in regressions and run deterministic, instrumented libFuzzer smoke jobs."""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

# Must match `fuzz/fuzz.sh` so smoke runs exercise real coverage-guided feedback.
SANCOV_FLAGS = (
    "-Cpasses=sancov-module"
    " -Cllvm-args=-sanitizer-coverage-level=4"
    " -Cllvm-args=-sanitizer-coverage-inline-8bit-counters"
    " -Cllvm-args=-sanitizer-coverage-pc-table"
    " -Cllvm-args=-sanitizer-coverage-trace-compares"
    " --cfg fuzzing"
    " -Cdebug-assertions"
    " -Coverflow-checks"
)

DEFAULT_RUNS = 2000
MAX_WORKERS = 4

INLINE_COUNTERS_RE = re.compile(r"Loaded \d+ modules\s+\((\d+) inline 8-bit counters\)")
COV_RE = re.compile(r"\bcov:\s*(\d+)")
UNINSTRUMENTED_MARKER = "Is the code instrumented for coverage?"


class CoverageError(RuntimeError):
    """Raised when a fuzz smoke binary lacks working sancov coverage instrumentation."""


def host_triple() -> str:
    """Return rustc's host target triple (keeps RUSTFLAGS off build scripts/proc macros)."""
    output = subprocess.check_output(["rustc", "-vV"], text=True)
    for line in output.splitlines():
        if line.startswith("host: "):
            return line.removeprefix("host: ").strip()
    raise RuntimeError("could not determine rustc host triple from `rustc -vV`")


def parse_coverage(output: str, target_name: str) -> tuple[int, int]:
    """Verify libFuzzer output reports non-zero sancov counters and non-zero coverage."""
    if UNINSTRUMENTED_MARKER in output:
        raise CoverageError(
            f"{target_name}: libFuzzer reported uninstrumented binary ({UNINSTRUMENTED_MARKER})"
        )
    counters = [int(match.group(1)) for match in INLINE_COUNTERS_RE.finditer(output)]
    max_counters = max(counters, default=0)
    if max_counters <= 0:
        raise CoverageError(
            f"{target_name}: expected > 0 sancov inline 8-bit counters in libFuzzer output"
        )
    cov_values = [int(match.group(1)) for match in COV_RE.finditer(output)]
    max_cov = max(cov_values, default=0)
    if max_cov <= 0:
        raise CoverageError(
            f"{target_name}: expected > 0 covered edges (`cov: N`) in libFuzzer output"
        )
    return max_counters, max_cov


def runs_for(target_name: str) -> int:
    """Return the deterministic bounded run count for `target_name`."""
    override = os.environ.get("FUZZ_SMOKE_RUNS")
    if override is not None:
        parsed = int(override)
        if parsed <= 0:
            raise ValueError(f"FUZZ_SMOKE_RUNS must be positive, got {parsed}")
        return parsed
    return DEFAULT_RUNS


def exercise(target: Path, root: Path, runs: int | None = None) -> tuple[int, int]:
    """Replay committed seeds and run a deterministic, instrumented bounded smoke campaign."""
    budget = runs_for(target.name) if runs is None else runs
    artifacts = root / "artifacts" / target.name
    artifacts.mkdir(parents=True, exist_ok=True)
    command = [
        str(target),
        "-seed=1",
        "-timeout=30",
        "-rss_limit_mb=2048",
        f"-artifact_prefix={artifacts}/",
    ]
    seeds = sorted(p for p in (root / "seeds" / target.name).glob("*") if p.is_file())
    if seeds:
        subprocess.run(
            [*command, *(str(seed) for seed in seeds)],
            cwd=root,
            timeout=120,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
    # Seed a disposable scratch corpus so libFuzzer starts from committed seeds without ever
    # mutating `seeds/` or a developer's persistent `corpus/`.
    with tempfile.TemporaryDirectory(prefix=f"fuzz-smoke-{target.name}-") as scratch:
        scratch_dir = Path(scratch)
        for seed in seeds:
            shutil.copy2(seed, scratch_dir / seed.name)
        completed = subprocess.run(
            [*command, f"-runs={budget}", str(scratch_dir)],
            cwd=root,
            timeout=120,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
    return parse_coverage(completed.stdout, target.name)


def build_instrumented(manifest: Path, targets: set[str]) -> dict[str, Path]:
    """Build all fuzz bins in `manifest` with sancov coverage instrumentation."""
    triple = host_triple()
    env = os.environ.copy()
    existing = env.get("RUSTFLAGS", "").strip()
    env["RUSTFLAGS"] = f"{existing} {SANCOV_FLAGS}".strip() if existing else SANCOV_FLAGS
    result = subprocess.run(
        [
            "cargo",
            "build",
            "--manifest-path",
            str(manifest),
            "--locked",
            "--release",
            "--bins",
            "--target",
            triple,
            "--message-format=json-render-diagnostics",
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        env=env,
    )
    executables: dict[str, Path] = {}
    for row in result.stdout.splitlines():
        message = json.loads(row)
        if message["reason"] == "compiler-artifact" and message["executable"]:
            name = message["target"]["name"]
            if name in targets:
                executables[name] = Path(message["executable"])
    return executables


def worker_count(target_count: int) -> int:
    override = os.environ.get("FUZZ_SMOKE_JOBS")
    if override is not None:
        return max(1, min(target_count, int(override)))
    return max(1, min(target_count, os.cpu_count() or 1, MAX_WORKERS))


def smoke(manifest: Path) -> None:
    root = manifest.parent
    targets = {entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"]}
    files = {path.stem for path in (root / "fuzz_targets").glob("*.rs")}
    if not targets or targets != files:
        sys.exit(
            f"{manifest}: fuzz target declarations differ from sources: {sorted(files ^ targets)}"
        )
    missing_seeds = sorted(
        name
        for name in targets
        if not any(p.is_file() for p in (root / "seeds" / name).glob("*"))
    )
    if missing_seeds:
        sys.exit(f"{manifest}: fuzz targets missing committed seeds under seeds/: {missing_seeds}")

    executables = build_instrumented(manifest, targets)
    missing_bins = sorted(targets - executables.keys())
    if missing_bins:
        sys.exit(f"{manifest}: missing fuzz executables: {missing_bins}")

    ordered = sorted(executables.items())
    jobs = worker_count(len(ordered))
    started = time.monotonic()

    def run_one(name: str, executable: Path) -> tuple[str, int, int, float]:
        t0 = time.monotonic()
        counters, cov = exercise(executable, root)
        return name, counters, cov, time.monotonic() - t0

    results: list[tuple[str, int, int, float]] = []
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        futures = {pool.submit(run_one, name, exe): name for name, exe in ordered}
        for future in as_completed(futures):
            name = futures[future]
            try:
                results.append(future.result())
            except subprocess.CalledProcessError as error:
                tail = (error.stdout or "")[-4000:]
                sys.exit(f"fuzz_smoke: {name} failed (exit {error.returncode}):\n{tail}")
            except CoverageError as error:
                sys.exit(f"fuzz_smoke: {error}")

    for name, counters, cov, elapsed in sorted(results):
        print(
            f"fuzz_smoke: {name}: ok (counters={counters}, cov={cov}, runs={runs_for(name)}, {elapsed:.2f}s)"
        )
    print(
        f"fuzz_smoke: {len(results)}/{len(ordered)} targets passed in {time.monotonic() - started:.2f}s (jobs={jobs})"
    )


if __name__ == "__main__":
    smoke(Path(sys.argv[1]).resolve())
