#!/usr/bin/env python3
"""Run fuzz targets under AddressSanitizer: nightly builds that take minutes, so they are a step of `tools/gate extended`,
beside the smoke budget of tools/fuzz_smoke.py in every gate.
"""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

import fuzz_smoke

ROOT = Path(__file__).resolve().parents[1]
# The development build links the C code of the server's dependencies with the sanitizer too; the release one is what ships.
RUNS = {"dev": ("preamble_decode", "server_session"), "release": ("preamble_decode",)}
INPUT_CPU_SECONDS = 60  # which a busy machine does not change
HANG_SECONDS = 1800


def nightly_toolchain() -> str | None:
    """An installed nightly toolchain: the named one alone, or else the newest there is."""
    explicit = os.environ.get("NIGHTLY_TOOLCHAIN")
    candidates: list[str] = []
    if explicit:
        candidates.append(explicit)
    else:
        candidates.append("nightly")
        rustup = subprocess.run(
            ["rustup", "toolchain", "list"],
            capture_output=True,
            text=True,
        )
        if rustup.returncode == 0:
            nightlies = sorted(
                (
                    line.split()[0]
                    for line in rustup.stdout.splitlines()
                    if line.startswith("nightly-")
                ),
                reverse=True,
            )
            candidates.extend(nightlies)
    for toolchain in candidates:
        probe = subprocess.run(
            ["rustc", f"+{toolchain}", "-vV"],
            capture_output=True,
            text=True,
        )
        if probe.returncode == 0:
            return toolchain
    return None


def fuzz(command: list[str], environment: dict[str, str]) -> str:
    """Runs fuzz/fuzz.sh under a limit of CPU time; what it printed, or the end of the program with it."""
    limit = INPUT_CPU_SECONDS if command[0] == "asan" else HANG_SECONDS
    done = subprocess.run(
        ["bash", "-c", 'ulimit -t "$1" && shift && exec bash "$@"', "fuzz-asan", str(limit), str(ROOT / "fuzz/fuzz.sh"), *command],
        env=environment, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=HANG_SECONDS,
    )
    if done.returncode != 0:
        sys.exit(f"fuzz_asan: fuzz.sh {' '.join(command)} failed (exit status {done.returncode}):\n{done.stdout[-6000:]}")
    return done.stdout


def main() -> None:
    toolchain = nightly_toolchain()
    if toolchain is None:
        sys.exit("fuzz_asan: no nightly toolchain is installed (NIGHTLY_TOOLCHAIN names one)")
    for profile, targets in RUNS.items():
        with tempfile.TemporaryDirectory(prefix="fuzz-asan-") as scratch:
            environment = os.environ | {"NIGHTLY_TOOLCHAIN": toolchain, "FUZZ_ASAN_PROFILE": profile}
            fuzz(["asan-build", *targets], environment)
            for target in targets:
                places = {"FUZZ_CORPUS_DIR": f"{scratch}/corpus-{target}", "FUZZ_ARTIFACTS_DIR": f"{scratch}/artifacts-{target}"}
                printed = fuzz(["asan", target, "-runs=1"], environment | places)
                try:
                    counters, coverage = fuzz_smoke.parse_coverage(printed, target)
                except fuzz_smoke.CoverageError as error:
                    sys.exit(f"fuzz_asan: {error}")
                if counters == 0 or coverage == 0:
                    sys.exit(f"fuzz_asan: {target} ({profile}) ran without instrumentation: {counters} counters, coverage {coverage}")
                print(f"fuzz_asan: {target} ({profile}, {toolchain}): ok (counters={counters}, cov={coverage})", flush=True)


if __name__ == "__main__":
    main()
