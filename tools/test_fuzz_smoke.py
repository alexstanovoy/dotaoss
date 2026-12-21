"""Tests for the instrumented `tools/fuzz_smoke.py` runner and `fuzz/fuzz.sh asan`."""

from __future__ import annotations

import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import unittest

import fuzz_smoke

REPO_ROOT = Path(__file__).resolve().parents[1]


def parse_fuzz_sh_sancov_flags(script_path: Path) -> list[str]:
    """Extract `sancov_flags` tokens directly from `fuzz/fuzz.sh` so drift is caught."""
    text = script_path.read_text(encoding="utf-8")
    match = re.search(r'^sancov_flags="((?:[^"\\]|\\[\s\S])*)"', text, re.MULTILINE)
    if match is None:
        raise AssertionError(f"could not locate sancov_flags assignment in {script_path}")
    joined = match.group(1).replace("\\\n", " ")
    return joined.split()


def resolve_asan_nightly_toolchain() -> str | None:
    """Resolve an installed nightly toolchain for `fuzz/fuzz.sh asan` testing."""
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


class FuzzSmoke(unittest.TestCase):
    def test_replays_the_committed_seed_and_runs_a_bounded_instrumented_campaign(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "sample"
            seed = root / "seeds/sample/regression"
            seed.parent.mkdir(parents=True)
            seed.write_text("reproducer")
            target.write_text(
                '#!/bin/sh\n'
                'printf "%s\\n" "$*" >> log\n'
                'echo "INFO: Loaded 1 modules   (128 inline 8-bit counters): 128 [0x1, 0x2)," >&2\n'
                'echo "#2000\tDONE   cov: 42 ft: 99 corp: 3/12b" >&2\n'
            )
            target.chmod(0o755)
            counters, cov = fuzz_smoke.exercise(target, root)
            self.assertEqual(counters, 128)
            self.assertEqual(cov, 42)
            replay, campaign = (root / "log").read_text().splitlines()
            self.assertIn(str(seed), replay)
            self.assertIn("-seed=1", campaign)
            self.assertIn(f"-artifact_prefix={root}/artifacts/sample/", campaign)
            self.assertTrue((root / "artifacts/sample").is_dir())
            self.assertRegex(campaign, r"-runs=[1-9][0-9]*")
            # Committed seed directory is never modified or polluted.
            self.assertEqual(list(seed.parent.iterdir()), [seed])

            target.write_text("#!/bin/sh\nexit 1\n")
            with self.assertRaises(subprocess.CalledProcessError):
                fuzz_smoke.exercise(target, root)

    def test_rejects_uninstrumented_or_zero_coverage_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "uninstrumented"
            target.write_text(
                '#!/bin/sh\n'
                'echo "ERROR: no interesting inputs were found so far. Is the code instrumented for coverage?" >&2\n'
            )
            target.chmod(0o755)
            with self.assertRaises(fuzz_smoke.CoverageError):
                fuzz_smoke.exercise(target, root)

            target.write_text(
                '#!/bin/sh\n'
                'echo "INFO: Loaded 1 modules   (0 inline 8-bit counters): 0 [0x0, 0x0)," >&2\n'
                'echo "#32\tDONE   cov: 0 ft: 0" >&2\n'
            )
            with self.assertRaises(fuzz_smoke.CoverageError):
                fuzz_smoke.exercise(target, root)

            target.write_text(
                '#!/bin/sh\n'
                'echo "INFO: Loaded 1 modules   (64 inline 8-bit counters): 64 [0x1, 0x2)," >&2\n'
                'echo "#32\tDONE   cov: 0 ft: 0" >&2\n'
            )
            with self.assertRaises(fuzz_smoke.CoverageError):
                fuzz_smoke.exercise(target, root)

    def test_timeout_exits_cleanly_and_cancels_queued_targets(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            slow = root / "a_slow"
            queued = root / "b_queued"
            marker = root / "b_ran"
            slow.write_text("#!/bin/sh\nsleep 5\n")
            slow.chmod(0o755)
            queued.write_text(f'#!/bin/sh\ntouch "{marker}"\n')
            queued.chmod(0o755)
            with self.assertRaises(SystemExit) as raised:
                fuzz_smoke.run_targets(
                    [("a_slow", slow), ("b_queued", queued)],
                    root,
                    jobs=1,
                    timeout=1,
                )
            self.assertIn("a_slow timed out after 1s", str(raised.exception))
            self.assertFalse(marker.exists(), "queued target should be cancelled after timeout")

    def test_sancov_flags_match_fuzz_sh_and_committed_seeds_cover_every_fuzz_target(self):
        sh_flags = parse_fuzz_sh_sancov_flags(REPO_ROOT / "fuzz/fuzz.sh")
        self.assertEqual(fuzz_smoke.SANCOV_FLAGS.split(), sh_flags)

        manifest = REPO_ROOT / "fuzz/Cargo.toml"
        declared = sorted(entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"])
        sources = sorted(path.stem for path in (REPO_ROOT / "fuzz/fuzz_targets").glob("*.rs"))
        self.assertEqual(declared, sources)
        self.assertGreater(len(sources), 0)

        for name in sources:
            seed_dir = REPO_ROOT / "fuzz/seeds" / name
            seeds = sorted(p for p in seed_dir.glob("*") if p.is_file())
            self.assertTrue(
                1 <= len(seeds) <= 64,
                f"fuzz/seeds/{name} must hold 1..=64 seeds, found {len(seeds)}",
            )
            # Pre-existing `session_ingest` regression seeds (2 x 10697 B) capture full
            # match-start snapshots and are intentionally exempt from the 4 KiB cap for new seeds.
            if name != "session_ingest":
                for seed in seeds:
                    self.assertLessEqual(
                        seed.stat().st_size,
                        4096,
                        f"seed {seed} exceeds 4 KiB ({seed.stat().st_size} bytes)",
                    )

    def test_fuzz_sh_asan_reports_missing_nightly_toolchain_cleanly(self):
        env = os.environ.copy()
        env["NIGHTLY_TOOLCHAIN"] = "nonexistent-nightly-test"
        result = subprocess.run(
            ["bash", str(REPO_ROOT / "fuzz/fuzz.sh"), "asan", "proto_decode"],
            env=env,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("not installed", result.stderr)
        self.assertIn("NIGHTLY_TOOLCHAIN", result.stderr)

    def test_fuzz_sh_asan_runs_preamble_decode_and_server_session_when_nightly_resolves(self):
        toolchain = resolve_asan_nightly_toolchain()
        if toolchain is None:
            requested = os.environ.get("NIGHTLY_TOOLCHAIN", "nightly")
            self.skipTest(
                f"nightly toolchain {requested!r} is not installed (set NIGHTLY_TOOLCHAIN)"
            )
        targets = ("preamble_decode", "server_session")
        with tempfile.TemporaryDirectory(prefix="asan-smoke-") as tmp:
            tmp_dir = Path(tmp)
            env = os.environ.copy()
            env["NIGHTLY_TOOLCHAIN"] = toolchain
            # Build both targets first under a generous compile timeout (guards both pure-Rust
            # and C-linking `zstd-sys`/`ring` sanitizer linking), then exercise each under a
            # tight runtime timeout.
            build = subprocess.run(
                [
                    "bash",
                    str(REPO_ROOT / "fuzz/fuzz.sh"),
                    "asan-build",
                    *targets,
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=600,
            )
            self.assertEqual(
                build.returncode,
                0,
                f"fuzz.sh asan-build failed (toolchain={toolchain}):\n"
                f"{(build.stdout + build.stderr)[-4000:]}",
            )
            for target in targets:
                with self.subTest(target=target):
                    run_env = env.copy()
                    run_env["FUZZ_CORPUS_DIR"] = str(tmp_dir / f"corpus-{target}")
                    run_env["FUZZ_ARTIFACTS_DIR"] = str(tmp_dir / f"artifacts-{target}")
                    result = subprocess.run(
                        [
                            "bash",
                            str(REPO_ROOT / "fuzz/fuzz.sh"),
                            "asan",
                            target,
                            "-runs=1",
                        ],
                        env=run_env,
                        capture_output=True,
                        text=True,
                        timeout=60,
                    )
                    combined = f"{result.stdout}\n{result.stderr}"
                    self.assertEqual(
                        result.returncode,
                        0,
                        f"fuzz.sh asan {target} failed (toolchain={toolchain}):\n"
                        f"{combined[-4000:]}",
                    )
                    counters, cov = fuzz_smoke.parse_coverage(combined, target)
                    self.assertGreater(counters, 0)
                    self.assertGreater(cov, 0)


if __name__ == "__main__":
    unittest.main()
