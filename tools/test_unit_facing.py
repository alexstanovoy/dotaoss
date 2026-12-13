"""Facing regeneration must be reproducible without touching the checked-in file."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
CORE = ROOT / "crates/dotaoss_core"
COMMAND = [sys.executable, ROOT / "tools/generate_unit_facing.py", "--check", CORE / "data/unit_facing.tsv"]


class UnitFacing(unittest.TestCase):
    def test_committed_facing_rows_match_the_evidence(self):
        subprocess.run([*COMMAND, CORE / "src/facing_policy_data.rs"], check=True)

    def test_stale_output_is_reported_and_left_intact(self):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "rows.rs"
            target.write_text("old")
            result = subprocess.run([*COMMAND, target], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("out of date", result.stderr)
            self.assertEqual(target.read_text(), "old")
