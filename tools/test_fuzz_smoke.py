"""Tests for the instrumented `tools/fuzz_smoke.py` runner and `fuzz/fuzz.sh asan`."""

from __future__ import annotations

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import fuzz_asan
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
            slow.write_text("#!/bin/sh\nexec sleep 600\n")
            slow.chmod(0o755)
            queued.write_text(f'#!/bin/sh\ntouch "{marker}"\n')
            queued.chmod(0o755)
            with self.assertRaises(SystemExit) as raised:
                fuzz_smoke.run_targets(
                    [("a_slow", slow), ("b_queued", queued)],
                    root,
                    jobs=1,
                    timeout=0,
                )
            self.assertIn("a_slow timed out after 0s", str(raised.exception))
            self.assertFalse(marker.exists(), "queued target should be cancelled after timeout")

    def test_rustflags_config_preserves_host_config_when_env_unset_and_appends_when_set(self):
        flags = ["-Cpasses=sancov-module", "--cfg", "fuzzing"]
        expected_config = [
            "--config",
            'target.x86_64-unknown-linux-gnu.rustflags=["-Cpasses=sancov-module", "--cfg", "fuzzing"]',
        ]
        args, env = fuzz_smoke.rustflags_config("x86_64-unknown-linux-gnu", flags, {"PATH": "/usr/bin"})
        self.assertEqual(args, expected_config)
        self.assertNotIn("RUSTFLAGS", env)
        self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", env)

        # Exported empty RUSTFLAGS or CARGO_ENCODED_RUSTFLAGS must be dropped so they never shadow `--config`.
        for blank_env in (
            {"RUSTFLAGS": ""},
            {"RUSTFLAGS": "   "},
            {"CARGO_ENCODED_RUSTFLAGS": ""},
            {"RUSTFLAGS": "", "CARGO_ENCODED_RUSTFLAGS": ""},
        ):
            with self.subTest(blank_env=blank_env):
                b_args, b_env = fuzz_smoke.rustflags_config("x86_64-unknown-linux-gnu", flags, blank_env)
                self.assertEqual(b_args, expected_config)
                self.assertNotIn("RUSTFLAGS", b_env)
                self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", b_env)

        args2, env2 = fuzz_smoke.rustflags_config(
            "x86_64-unknown-linux-gnu",
            flags,
            {"RUSTFLAGS": "-C target-cpu=native", "CARGO_ENCODED_RUSTFLAGS": ""},
        )
        self.assertEqual(args2, [])
        self.assertEqual(env2["RUSTFLAGS"], "-C target-cpu=native -Cpasses=sancov-module --cfg fuzzing")
        self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", env2)

        args3, env3 = fuzz_smoke.rustflags_config(
            "x86_64-unknown-linux-gnu",
            flags,
            {"CARGO_ENCODED_RUSTFLAGS": "-C\x1ftarget-cpu=native", "RUSTFLAGS": "-C opt-level=0"},
        )
        self.assertEqual(args3, [])
        self.assertEqual(
            env3["CARGO_ENCODED_RUSTFLAGS"],
            "-C\x1ftarget-cpu=native\x1f-Cpasses=sancov-module\x1f--cfg\x1ffuzzing",
        )

    def test_fuzz_sh_drops_blank_rustflags_and_preserves_encoded_rustflags(self):
        script = REPO_ROOT / "fuzz/fuzz.sh"
        with tempfile.TemporaryDirectory() as tmp:
            fake_bin = Path(tmp) / "bin"
            fake_bin.mkdir()
            capture = Path(tmp) / "capture.txt"
            (fake_bin / "cargo").write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                f"open({str(capture)!r}, 'w').write(json.dumps({{\n"
                "  'argv': sys.argv[1:],\n"
                "  'RUSTFLAGS': os.environ.get('RUSTFLAGS'),\n"
                "  'CARGO_ENCODED_RUSTFLAGS': os.environ.get('CARGO_ENCODED_RUSTFLAGS'),\n"
                "}))\n"
            )
            (fake_bin / "cargo").chmod(0o755)
            base_env = os.environ | {"PATH": f"{fake_bin}{os.pathsep}{os.environ['PATH']}"}

            # Blank RUSTFLAGS="" and CARGO_ENCODED_RUSTFLAGS="" must be unset when `--config` is passed.
            res = subprocess.run(
                ["bash", str(script), "check"],
                env=base_env | {"RUSTFLAGS": "", "CARGO_ENCODED_RUSTFLAGS": ""},
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(res.returncode, 0)
            import json
            got = json.loads(capture.read_text())
            self.assertIsNone(got["RUSTFLAGS"])
            self.assertIsNone(got["CARGO_ENCODED_RUSTFLAGS"])
            self.assertIn("--config", got["argv"])

            # Non-empty CARGO_ENCODED_RUSTFLAGS must have required flags appended via `\x1f`.
            subprocess.run(
                ["bash", str(script), "check"],
                env=base_env | {"CARGO_ENCODED_RUSTFLAGS": "-C\x1ftarget-cpu=native"},
                capture_output=True,
                text=True,
                check=True,
            )
            got_enc = json.loads(capture.read_text())
            self.assertEqual(got_enc["CARGO_ENCODED_RUSTFLAGS"], "-C\x1ftarget-cpu=native\x1f--cfg\x1ffuzzing")
            self.assertNotIn("--config", got_enc["argv"])

    def fuzz_builds(self, **options):
        """The packages of each `cargo build` of both fuzz crates, and the executables found."""
        calls: list[list[str]] = []

        def fake_run(command, **_):
            calls.append(list(command))
            built = {"dotaoss_fuzz": "proto_decode", "dotaoss_lua_fuzz": "lua_binding"}
            rows = [
                json.dumps({"reason": "compiler-artifact", "executable": f"/fake/{name}", "target": {"kind": ["bin"], "name": name}})
                for package, name in built.items()
                if command[1] == "build" and package in command
            ]
            return subprocess.CompletedProcess(command, 0, stdout="\n".join(rows), stderr="")

        manifests = [REPO_ROOT / "fuzz/Cargo.toml", REPO_ROOT / "crates/dotaoss_lua/fuzz/Cargo.toml"]
        with (
            patch.object(fuzz_smoke, "host_triple", return_value="x86_64-unknown-linux-gnu"),
            patch.object(fuzz_smoke, "workspace_root_of", return_value=REPO_ROOT / "fuzz"),
            patch.object(fuzz_smoke.subprocess, "run", side_effect=fake_run),
        ):
            executables = fuzz_smoke.build_instrumented(manifests, {"proto_decode", "lua_binding"}, **options)
        self.assertEqual(set(executables), {"proto_decode", "lua_binding"})
        self.assertEqual([call[1:2] + call[-1:] for call in calls if call[1] == "check"], [["check", "--examples"]])
        return [[call[at + 1] for at, word in enumerate(call) if word == "-p"] for call in calls if call[1] == "build"]

    def test_the_sanitizer_runs_cover_both_profiles_and_refuse_a_build_without_instrumentation(self):
        printed = "INFO: Loaded 1 modules   (128 inline 8-bit counters): 128 [0x1, 0x2),\n#1\tDONE   cov: 12 ft: 20 corp: 1/4b\n"
        calls: list[tuple[str, list[str]]] = []

        def fake_run(command, env, **_):
            calls.append((env["FUZZ_ASAN_PROFILE"], command[command.index(str(REPO_ROOT / "fuzz/fuzz.sh")) + 1:]))
            self.assertEqual(env["NIGHTLY_TOOLCHAIN"], "nightly-fake")
            return subprocess.CompletedProcess(command, 0, stdout=printed, stderr="")

        with patch.object(fuzz_asan, "nightly_toolchain", return_value="nightly-fake"), patch.object(fuzz_asan.subprocess, "run", side_effect=fake_run):
            with redirect_stdout(io.StringIO()):
                fuzz_asan.main()
            self.assertEqual(calls, [
                ("dev", ["asan-build", "preamble_decode", "server_session"]), ("dev", ["asan", "preamble_decode", "-runs=1"]),
                ("dev", ["asan", "server_session", "-runs=1"]), ("release", ["asan-build", "preamble_decode"]),
                ("release", ["asan", "preamble_decode", "-runs=1"]),
            ])
            printed = printed.replace("128 inline", "0 inline")
            with self.assertRaises(SystemExit) as refused:
                fuzz_asan.main()
            self.assertIn("preamble_decode", str(refused.exception))
        with patch.object(fuzz_asan, "nightly_toolchain", return_value=None), self.assertRaisesRegex(SystemExit, "no nightly toolchain is installed"):
            fuzz_asan.main()

    def test_the_fuzz_packages_share_one_instrumented_build(self):
        self.assertEqual(self.fuzz_builds(), [["dotaoss_fuzz", "dotaoss_lua_fuzz"]])

    def test_each_fuzz_package_can_be_built_with_its_own_features_alone(self):
        self.assertEqual(self.fuzz_builds(apart=True), [["dotaoss_fuzz"], ["dotaoss_lua_fuzz"]])

    def test_sancov_flags_match_fuzz_sh_and_committed_seeds_cover_every_fuzz_target(self):
        sh_flags = parse_fuzz_sh_sancov_flags(REPO_ROOT / "fuzz/fuzz.sh")
        self.assertEqual(fuzz_smoke.SANCOV_FLAGS.split(), sh_flags)

        for manifest_rel in ("fuzz/Cargo.toml", "crates/dotaoss_lua/fuzz/Cargo.toml"):
            manifest = REPO_ROOT / manifest_rel
            root = manifest.parent
            declared = sorted(entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"])
            sources = sorted(path.stem for path in (root / "fuzz_targets").glob("*.rs"))
            self.assertEqual(declared, sources, manifest_rel)
            self.assertGreater(len(sources), 0, manifest_rel)

            for name in sources:
                seed_dir = root / "seeds" / name
                seeds = sorted(p for p in seed_dir.glob("*") if p.is_file())
                self.assertTrue(
                    1 <= len(seeds) <= 64,
                    f"{seed_dir} must hold 1..=64 seeds, found {len(seeds)}",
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


if __name__ == "__main__":
    unittest.main()
