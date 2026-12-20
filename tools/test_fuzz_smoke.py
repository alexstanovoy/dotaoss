"""Tests for the instrumented `tools/fuzz_smoke.py` runner and `fuzz/fuzz.sh asan`."""

from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest

import fuzz_smoke

REPO_ROOT = Path(__file__).resolve().parents[1]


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

    def test_sancov_flags_and_committed_seeds_cover_every_fuzz_target(self):
        for flag in (
            "-Cpasses=sancov-module",
            "-Cllvm-args=-sanitizer-coverage-level=4",
            "-Cllvm-args=-sanitizer-coverage-inline-8bit-counters",
            "-Cllvm-args=-sanitizer-coverage-pc-table",
            "-Cllvm-args=-sanitizer-coverage-trace-compares",
            "--cfg fuzzing",
            "-Cdebug-assertions",
            "-Coverflow-checks",
        ):
            self.assertIn(flag, fuzz_smoke.SANCOV_FLAGS)

        manifest = REPO_ROOT / "fuzz/Cargo.toml"
        targets = sorted(entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"])
        self.assertEqual(len(targets), 8)
        for name in targets:
            seed_dir = REPO_ROOT / "fuzz/seeds" / name
            seeds = sorted(p for p in seed_dir.glob("*") if p.is_file())
            self.assertTrue(
                1 <= len(seeds) <= 64,
                f"fuzz/seeds/{name} must hold 1..=64 seeds, found {len(seeds)}",
            )
            if name != "session_ingest":
                for seed in seeds:
                    self.assertLessEqual(
                        seed.stat().st_size,
                        4096,
                        f"seed {seed} exceeds 4 KiB ({seed.stat().st_size} bytes)",
                    )

    def test_fuzz_sh_asan_reports_missing_nightly_toolchain_cleanly(self):
        result = subprocess.run(
            ["bash", str(REPO_ROOT / "fuzz/fuzz.sh"), "asan", "proto_decode"],
            env={"PATH": "/usr/bin:/bin", "NIGHTLY_TOOLCHAIN": "nonexistent-nightly-test"},
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("not installed", result.stderr)
        self.assertIn("NIGHTLY_TOOLCHAIN", result.stderr)


if __name__ == "__main__":
    unittest.main()
