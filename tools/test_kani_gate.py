"""Unit tests for tools/kani.sh and its gate/extended_gate integration."""

from __future__ import annotations

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent


def parse_proof_sources() -> dict[tuple[str, str], bool]:
    """Return {(crate, 'proofs::<fn>'): uses_stubbing} for every #[kani::proof] under crates/."""
    found: dict[tuple[str, str], bool] = {}
    crates_dir = REPO / "crates"
    for path in sorted(crates_dir.rglob("*.rs")):
        rel = path.relative_to(crates_dir)
        crate = rel.parts[0]
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        for i, line in enumerate(lines):
            if line.strip() != "#[kani::proof]":
                continue
            uses_stub = False
            j = i + 1
            while j < len(lines) and not lines[j].lstrip().startswith("fn "):
                if "kani::stub" in lines[j]:
                    uses_stub = True
                j += 1
            match = re.match(r"fn\s+([A-Za-z0-9_]+)", lines[j].strip())
            if not match:
                raise AssertionError(f"missing fn after #[kani::proof] at {path}:{i + 1}")
            key = (crate, f"proofs::{match.group(1)}")
            if key in found:
                raise AssertionError(f"duplicate harness {key}")
            found[key] = uses_stub
    return found


def list_kani(*args: str) -> list[tuple[str, str, str, str, str]]:
    proc = subprocess.run(
        ["bash", str(TOOLS / "kani.sh"), *args],
        cwd=REPO,
        capture_output=True,
        text=True,
        check=True,
    )
    rows = []
    for line in proc.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) != 5:
            raise AssertionError(f"unexpected --list row: {line!r}")
        rows.append((parts[0], parts[1], parts[2], parts[3], parts[4]))
    return rows


class KaniManifestTest(unittest.TestCase):
    def test_manifest_is_bijection_with_proof_sources(self) -> None:
        source_harnesses = parse_proof_sources()
        listed = list_kani("--list")
        self.assertEqual(listed, list_kani("--lane", "list"))

        ids = [row[0] for row in listed]
        self.assertEqual(len(ids), len(set(ids)), "duplicate harness IDs in tools/kani.sh")

        listed_map: dict[tuple[str, str], tuple[str, str, str]] = {}
        for hid, lane, crate, harness, flags in listed:
            self.assertIn(lane, {"gate", "ext", "night"})
            key = (crate, harness)
            self.assertNotIn(key, listed_map, f"duplicate harness entry {key}")
            listed_map[key] = (hid, lane, flags)

        self.assertEqual(set(listed_map.keys()), set(source_harnesses.keys()))

        for (crate, harness), uses_stub in source_harnesses.items():
            _, _, flags = listed_map[(crate, harness)]
            if uses_stub:
                self.assertIn("-Z stubbing", flags, f"{crate} {harness} requires -Z stubbing")
            if crate == "dotaoss_wire":
                self.assertIn("--features server", flags, f"{crate} {harness} requires --features server")

    def test_lane_selection_and_filters(self) -> None:
        gate_rows = list_kani("--lane", "gate", "--list")
        ext_rows = list_kani("--lane", "ext", "--list")
        night_rows = list_kani("--lane", "night", "--list")
        all_rows = list_kani("--lane", "all", "--list")

        self.assertTrue(all(row[1] == "gate" for row in gate_rows))
        self.assertEqual({row[2] for row in gate_rows}, {"dotaoss_proto", "dotaoss_wire", "dotaoss_core"})
        self.assertTrue(all(row[1] in {"gate", "ext"} for row in ext_rows))
        self.assertTrue(all(row[1] == "night" for row in night_rows))
        self.assertGreater(len(gate_rows), 0)
        self.assertGreater(len(ext_rows), len(gate_rows))
        self.assertEqual(len(ext_rows) + len(night_rows), len(all_rows))

        # Every expected ID family appears in the ext lane.
        ext_ids = {row[0] for row in ext_rows}
        for prefix in (
            "P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9", "P10",
            "P11", "P12", "P13", "P14", "P15", "P16", "P17",
            "W1", "W2", "W3", "W4", "W5", "W6", "W7", "W8", "W9", "W12", "W13",
            "C1", "C2", "C3", "C4", "C5", "C10",
        ):
            self.assertTrue(
                any(hid == prefix or (hid.startswith(prefix) and hid[len(prefix):].isalpha()) for hid in ext_ids),
                f"ext lane missing proof family {prefix}",
            )

        core_rows = list_kani("--lane", "gate", "--crate", "dotaoss_core", "--list")
        self.assertTrue(core_rows and all(row[2] == "dotaoss_core" for row in core_rows))

        single = list_kani("--lane", "all", "--harness", "P11", "--list")
        self.assertEqual(len(single), 1)
        self.assertEqual(single[0][3], "proofs::slot_domains")

    def test_unknown_lane_and_invalid_limits_fail_closed(self) -> None:
        bad_lane = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "bogus"],
            cwd=REPO,
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_lane.returncode, 2)

        bad_mem = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
            cwd=REPO,
            env=os.environ | {"KANI_MEM_LIMIT_KB": "0"},
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_mem.returncode, 2)

        bad_timeout = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
            cwd=REPO,
            env=os.environ | {"KANI_HARNESS_TIMEOUT": "abc"},
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_timeout.returncode, 2)


class KaniRunnerBehaviorTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.bin_dir = self.root / "bin"
        self.bin_dir.mkdir()
        self.trace = self.root / "trace.log"
        self.trace.touch()

        # Fake `cargo` + `cargo-kani` for hermetic runner testing.
        fake_cargo = self.bin_dir / "cargo"
        fake_cargo.write_text(
            """#!/usr/bin/env bash
set -euo pipefail
if [ "$*" = "kani --version" ]; then
  echo "Kani Rust Verifier ${FAKE_VERSION-0.68.0} (cargo plugin)"
  exit 0
fi
ulim=$(ulimit -v)
printf '%s\t%s\n' "$ulim" "$*" >> "$FAKE_TRACE"
case "${FAKE_MODE:-ok}" in
  ok)
    echo " ** 0 of 12 failed"
    echo " ** 3 of 3 cover properties satisfied"
    echo "VERIFICATION:- SUCCESSFUL"
    echo "Verification Time: 0.42s"
    exit 0
    ;;
  no-sentinel)
    echo "nothing verified"
    exit 0
    ;;
  cover-fail)
    echo " ** 0 of 12 failed"
    echo " ** 1 of 3 cover properties satisfied"
    echo "VERIFICATION:- SUCCESSFUL"
    exit 0
    ;;
  cover-missing)
    echo " ** 0 of 12 failed"
    echo "VERIFICATION:- SUCCESSFUL"
    exit 0
    ;;
  timeout)
    sleep 5
    exit 0
    ;;
  fail)
    echo "VERIFICATION:- FAILED"
    exit 1
    ;;
esac
""",
            encoding="utf-8",
        )
        fake_cargo.chmod(0o755)
        fake_kani = self.bin_dir / "cargo-kani"
        fake_kani.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        fake_kani.chmod(0o755)

        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("KANI_", "FAKE_"))
        } | {
            "PATH": f"{self.bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "FAKE_TRACE": str(self.trace),
        }

    def run_kani(self, *args: str, **extra_env: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), *args],
            cwd=REPO,
            env=self.env | extra_env,
            capture_output=True,
            text=True,
        )

    def test_missing_cargo_kani_fails_closed(self) -> None:
        (self.bin_dir / "cargo-kani").unlink()
        proc = self.run_kani("--lane", "gate", "--harness", "P11")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=cargo-kani-missing", proc.stderr)

    def test_any_version_but_the_pinned_one_fails_closed_before_a_harness_runs(self) -> None:
        for version, installed in (("0.67.0", "0.67.0"), ("0.68.0-dev", "0.68.0-dev"), ("0.68.01", "0.68.01"), ("", "unknown")):
            with self.subTest(version=version):
                proc = self.run_kani("--lane", "gate", "--harness", "P11", FAKE_VERSION=version)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(f"reason=kani-version-mismatch installed={installed} pinned=0.68.0", proc.stderr)
                self.assertNotIn("KANI-OK", proc.stdout)
        self.assertEqual(self.trace.read_text(encoding="utf-8"), "")

    def test_zero_matched_harnesses_fails_closed(self) -> None:
        proc = self.run_kani("--lane", "gate", "--harness", "does_not_exist")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=no-harnesses-matched", proc.stderr)

    def test_passes_with_ulimit_and_prints_summary(self) -> None:
        proc = self.run_kani(
            "--lane",
            "gate",
            "--crate",
            "dotaoss_wire",
            KANI_MEM_LIMIT_KB="4194304",
            KANI_HARNESS_TIMEOUT="30",
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("KANI-OK lane=gate passed=5 total=5", proc.stdout)
        lines = self.trace.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(lines), 5)
        for line in lines:
            ulim, argv = line.split("\t", 1)
            self.assertEqual(ulim, "4194304")
            self.assertIn("--features server", argv)

    def test_fails_closed_on_missing_sentinel_cover_fail_rc_and_timeout(self) -> None:
        for mode, harness, expected_status in (
            ("no-sentinel", "P11", "status=NO-SENTINEL"),
            ("cover-fail", "P11", "status=COVER-FAIL"),
            ("cover-missing", "P1", "status=COVER-MISSING"),
            ("fail", "P11", "status=RC"),
            ("timeout", "P11", "status=TIMEOUT"),
        ):
            with self.subTest(mode=mode):
                extra = {"FAKE_MODE": mode}
                if mode == "timeout":
                    extra["KANI_HARNESS_TIMEOUT"] = "1"
                proc = self.run_kani("--lane", "gate", "--harness", harness, **extra)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(expected_status, proc.stderr)

    def test_night_lane_uses_extended_default_timeout(self) -> None:
        proc = self.run_kani("--lane", "night", "--harness", "P2a1")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("timeout_s=1800", proc.stdout)


class ExtendedGateKaniWiringTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        (self.repo / "tools").mkdir(parents=True)
        (self.repo / "tools/extended_gate.sh").write_text(
            (TOOLS / "extended_gate.sh").read_text(encoding="utf-8"),
            encoding="utf-8",
        )
        (self.repo / "tools/extended_gate.sh").chmod(0o755)
        (self.repo / "tools/workshop_determinism_pin.json").write_text("{}", encoding="utf-8")

        self.trace = self.root / "trace.log"
        self.trace.touch()
        kani_stub = self.repo / "tools/kani.sh"
        kani_stub.write_text(
            """#!/bin/sh
echo "kani.sh $*" >> "$EXT_TRACE"
[ -z "${EXT_KANI_FAILS:-}" ]
""",
            encoding="utf-8",
        )
        kani_stub.chmod(0o755)

        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        cargo_stub = bin_dir / "cargo"
        cargo_stub.write_text('#!/bin/sh\necho "cargo $*" >> "$EXT_TRACE"\nexit 0\n', encoding="utf-8")
        cargo_stub.chmod(0o755)

        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("EXTENDED_", "SKIP_", "RECORD", "DOTAOSS_WORKSHOP_", "DOTAOSS_TEST_DEM_", "EXT_"))
        } | {
            "PATH": f"{bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "EXT_TRACE": str(self.trace),
            # The steps whose tools this fixture does not stub.
            "SKIP_FUZZ_ASAN": "1",
            "SKIP_COVERAGE": "1",
        }

    def run_ext(self, **extra: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", "tools/extended_gate.sh"],
            cwd=self.repo,
            env=self.env | extra,
            capture_output=True,
            text=True,
        )

    def test_extended_gate_runs_kani_ext_and_qualifies_skips(self) -> None:
        proc = self.run_ext(EXTENDED_ONLY="1", SKIP_WORKSHOP="1")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("kani.sh --lane ext", self.trace.read_text(encoding="utf-8").splitlines())
        self.assertIn("EXTENDED-GATE-OK (skipped: fuzz-asan, coverage, workshop)", proc.stdout)

        self.trace.write_text("", encoding="utf-8")
        proc_skip = self.run_ext(EXTENDED_ONLY="1", SKIP_KANI="1", SKIP_WORKSHOP="1")
        self.assertEqual(proc_skip.returncode, 0, proc_skip.stdout + proc_skip.stderr)
        self.assertNotIn("kani.sh --lane ext", self.trace.read_text(encoding="utf-8"))
        self.assertIn("EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage, workshop)", proc_skip.stdout)
        self.assertNotIn("\nEXTENDED-GATE-OK\n", proc_skip.stdout)

        proc_fail = self.run_ext(EXTENDED_ONLY="1", SKIP_WORKSHOP="1", EXT_KANI_FAILS="1")
        self.assertEqual(proc_fail.returncode, 1)
        self.assertIn("EXTENDED-GATE-FAIL kani-ext", proc_fail.stderr)

    def test_extended_gate_preserves_custom_pin_qualifier_with_skip_kani(self) -> None:
        custom_pin = self.root / "custom_pin.json"
        custom_pin.write_text("{}", encoding="utf-8")
        (self.repo / "tools/bisect_workshop_determinism.py").write_text(
            "import sys\nprint('/tmp/rad')\nprint('/tmp/dire')\n",
            encoding="utf-8",
        )
        bin_dir = self.root / "bin_ws"
        bin_dir.mkdir()
        cargo_ws = bin_dir / "cargo"
        cargo_ws.write_text(
            '#!/bin/sh\necho "WORKSHOP-PIN-VERIFIED 0x0123456789abcdef"\nexit 0\n',
            encoding="utf-8",
        )
        cargo_ws.chmod(0o755)

        # The Workshop step ran against the custom pin: the skip is listed beside it, not instead.
        proc = self.run_ext(
            EXTENDED_ONLY="1",
            SKIP_KANI="1",
            DOTAOSS_WORKSHOP_PIN_FILE=str(custom_pin),
            PATH=f"{bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(
            proc.stdout.strip().splitlines()[-1],
            "EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage; custom pin)",
        )

        # The pinned step itself is skipped: the custom pin took no part, and the skip qualifies.
        proc_skip = self.run_ext(
            EXTENDED_ONLY="1",
            SKIP_KANI="1",
            SKIP_WORKSHOP="1",
            DOTAOSS_WORKSHOP_PIN_FILE=str(custom_pin),
        )
        self.assertEqual(proc_skip.returncode, 0, proc_skip.stdout + proc_skip.stderr)
        self.assertEqual(
            proc_skip.stdout.strip().splitlines()[-1],
            "EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage, workshop)",
        )


if __name__ == "__main__":
    unittest.main()
