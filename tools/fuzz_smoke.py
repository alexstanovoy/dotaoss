#!/usr/bin/env python3
"""Replay checked-in seeds and run bounded, sancov-instrumented libFuzzer smoke jobs.

Seed replay (`-runs=0` semantics) is deterministic for every target. Mutated smoke
campaigns pass `-seed=1` to fix libFuzzer's PRNG seed, though targets with ASLR-sensitive
`trace-compares` TORC feedback or OS RNG (e.g. rejoin-key minting) can still vary in
explored edge counts across processes; crash artifacts always reproduce.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import tomllib

# Must match `sancov_flags` in `fuzz/fuzz.sh` (verified by `tools/test_fuzz_smoke.py`).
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
# Hang guards: a target ends in seconds on an idle machine, and a busy one must not fail it.
INPUT_SECONDS = 300
TARGET_SECONDS = 900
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
    """Return the bounded smoke run count for `target_name`."""
    override = os.environ.get("FUZZ_SMOKE_RUNS")
    if override is not None:
        parsed = int(override)
        if parsed <= 0:
            raise ValueError(f"FUZZ_SMOKE_RUNS must be positive, got {parsed}")
        return parsed
    return DEFAULT_RUNS


def exercise(
    target: Path,
    root: Path,
    runs: int | None = None,
    timeout: int = TARGET_SECONDS,
) -> tuple[int, int]:
    """Replay committed seeds and run a bounded, sancov-instrumented smoke campaign."""
    budget = runs_for(target.name) if runs is None else runs
    artifacts = root / "artifacts" / target.name
    artifacts.mkdir(parents=True, exist_ok=True)
    command = [
        str(target),
        "-seed=1",
        f"-timeout={INPUT_SECONDS}",
        "-rss_limit_mb=2048",
        f"-artifact_prefix={artifacts}/",
    ]
    seeds = sorted(p for p in (root / "seeds" / target.name).glob("*") if p.is_file())
    if seeds:
        subprocess.run(
            [*command, *(str(seed) for seed in seeds)],
            cwd=root,
            timeout=timeout,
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
            timeout=timeout,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
    return parse_coverage(completed.stdout, target.name)


def rustflags_config(
    triple: str, flags: list[str], env: dict[str, str]
) -> tuple[list[str], dict[str, str]]:
    """Pass `flags` via Cargo `--config` when neither RUSTFLAGS nor CARGO_ENCODED_RUSTFLAGS is
    set so host target rustflags (e.g. linker or target-cpu from `.cargo/config.toml`) are
    preserved instead of overwritten. Blank RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS are dropped so
    Cargo never treats an exported empty variable as shadowing `--config`."""
    updated = env.copy()
    encoded = updated.get("CARGO_ENCODED_RUSTFLAGS", "")
    if encoded:
        sep = "\x1f"
        existing_parts = [part for part in encoded.split(sep) if part]
        updated["CARGO_ENCODED_RUSTFLAGS"] = sep.join(existing_parts + flags)
        return [], updated
    updated.pop("CARGO_ENCODED_RUSTFLAGS", None)
    existing = updated.get("RUSTFLAGS", "").strip()
    if existing:
        updated["RUSTFLAGS"] = f"{existing} {' '.join(flags)}"
        return [], updated
    updated.pop("RUSTFLAGS", None)
    return ["--config", f"target.{triple}.rustflags={json.dumps(flags)}"], updated


def workspace_root_of(manifest: Path) -> Path:
    """Resolve the Cargo workspace root containing `manifest`."""
    raw = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--manifest-path",
            str(manifest),
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ],
        text=True,
    )
    return Path(json.loads(raw)["workspace_root"]).resolve()


def build_instrumented(
    manifests: Path | list[Path],
    targets: set[str],
    profile: str = "fuzz-smoke",
    apart: bool = False,
) -> dict[str, Path]:
    """Build the bins of every fuzz package, and type-check its examples.

    The packages of a workspace share one Cargo call and so one build of what they have in common. `apart` builds each
    package alone, with exactly the features it asks for: a feature it gets only from its neighbour is missed otherwise.
    """
    manifest_list = [manifests] if isinstance(manifests, Path) else list(manifests)
    triple = host_triple()
    extra_args, env = rustflags_config(triple, SANCOV_FLAGS.split(), os.environ.copy())
    profile_args = ["--release"] if profile == "release" else ["--profile", profile]

    batches: dict[tuple[Path, Path | None], list[Path]] = {}
    for manifest in manifest_list:
        batches.setdefault((workspace_root_of(manifest), manifest if apart else None), []).append(manifest)
    executables: dict[str, Path] = {}
    for (ws_root, _), members in batches.items():
        packages = [
            argument
            for manifest in members
            for argument in ("-p", tomllib.loads(manifest.read_text())["package"]["name"])
        ]
        result = subprocess.run(
            [
                "cargo",
                "build",
                "--manifest-path",
                str(ws_root / "Cargo.toml"),
                "--locked",
                *profile_args,
                *packages,
                "--bins",
                "--target",
                triple,
                "--message-format=json-render-diagnostics",
                *extra_args,
            ],
            check=True,
            text=True,
            stdout=subprocess.PIPE,
            env=env,
        )
        # An example (`seeds`) is only type-checked, so that it cannot rot: without libFuzzer's runtime an instrumented
        # one does not link.
        with_examples = [manifest for manifest in members if (manifest.parent / "examples").is_dir()]
        for manifest in with_examples:
            package = tomllib.loads(manifest.read_text())["package"]["name"]
            subprocess.run(
                ["cargo", "check", "--manifest-path", str(ws_root / "Cargo.toml"), "--locked", "-p", package, "--examples"],
                check=True,
                env=os.environ,
            )
        for row in result.stdout.splitlines():
            if not row.startswith("{"):
                continue
            message = json.loads(row)
            if (
                message["reason"] == "compiler-artifact"
                and message["executable"]
                and "bin" in message["target"]["kind"]
            ):
                name = message["target"]["name"]
                if name in targets:
                    executables[name] = Path(message["executable"])
    return executables


def worker_count(target_count: int) -> int:
    override = os.environ.get("FUZZ_SMOKE_JOBS")
    if override is not None:
        return max(1, min(target_count, int(override)))
    return max(1, min(target_count, os.cpu_count() or 1, MAX_WORKERS))


def run_targets(
    ordered: list[tuple[str, Path]],
    root: Path | dict[str, Path],
    jobs: int,
    timeout: int = TARGET_SECONDS,
) -> list[tuple[str, int, int, float]]:
    """Run all smoke targets in parallel, cancelling queued futures on first failure."""
    stop = threading.Event()

    def run_one(name: str, executable: Path) -> tuple[str, int, int, float] | None:
        if stop.is_set():
            return None
        target_root = root[name] if isinstance(root, dict) else root
        t0 = time.monotonic()
        try:
            counters, cov = exercise(executable, target_root, timeout=timeout)
        except Exception:
            stop.set()
            raise
        return name, counters, cov, time.monotonic() - t0

    results: list[tuple[str, int, int, float]] = []
    pool = ThreadPoolExecutor(max_workers=jobs)
    failure: str | None = None
    try:
        futures = {pool.submit(run_one, name, exe): name for name, exe in ordered}
        for future in as_completed(futures):
            name = futures[future]
            try:
                outcome = future.result()
                if outcome is not None:
                    results.append(outcome)
            except subprocess.CalledProcessError as error:
                stop.set()
                tail = (error.stdout or "")[-4000:]
                failure = f"fuzz_smoke: {name} failed (exit {error.returncode}):\n{tail}"
                break
            except subprocess.TimeoutExpired as error:
                stop.set()
                failure = f"fuzz_smoke: {name} timed out after {error.timeout}s"
                break
            except CoverageError as error:
                stop.set()
                failure = f"fuzz_smoke: {error}"
                break
    finally:
        pool.shutdown(wait=True, cancel_futures=failure is not None)

    if failure is not None:
        sys.exit(failure)
    return results


def smoke(manifests: Path | list[Path], apart: bool = False) -> None:
    manifest_list = [manifests] if isinstance(manifests, Path) else list(manifests)
    if not manifest_list:
        sys.exit("fuzz_smoke: expected at least one fuzz Cargo.toml manifest")

    target_roots: dict[str, Path] = {}
    for manifest in manifest_list:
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
            sys.exit(
                f"{manifest}: fuzz targets missing committed seeds under seeds/: {missing_seeds}"
            )
        for name in targets:
            if name in target_roots:
                sys.exit(f"{manifest}: duplicate fuzz target name {name!r}")
            target_roots[name] = root

    profile = os.environ.get("FUZZ_SMOKE_PROFILE", "fuzz-smoke")
    executables = build_instrumented(manifest_list, set(target_roots), profile=profile, apart=apart)
    missing_bins = sorted(set(target_roots) - executables.keys())
    if missing_bins:
        sys.exit(f"fuzz_smoke: missing fuzz executables: {missing_bins}")

    ordered = sorted(executables.items())
    jobs = worker_count(len(ordered))
    started = time.monotonic()
    results = run_targets(ordered, target_roots, jobs)

    for name, counters, cov, elapsed in sorted(results):
        print(
            f"fuzz_smoke: {name}: ok (counters={counters}, cov={cov}, runs={runs_for(name)}, {elapsed:.2f}s)"
        )
    print(
        f"fuzz_smoke: {len(results)}/{len(ordered)} targets passed in {time.monotonic() - started:.2f}s (jobs={jobs})"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--apart", action="store_true", help="build each package alone, with only the features it asks for")
    parser.add_argument("manifests", nargs="+", type=Path)
    options = parser.parse_args()
    smoke([path.resolve() for path in options.manifests], apart=options.apart)
