"""Unit tests for tools/oracle_diff.py."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import oracle_diff


class OracleDiffTests(unittest.TestCase):
    def test_diff_classifies_pass_drift_red_xfail_and_missing(self) -> None:
        oracle_report = {
            "dota_build": "7.42a (build 7029)",
            "cases": [
                {
                    "scenario": "demo_case",
                    "status": "mismatch",
                    "assertions": [
                        {"id": "a_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "expected": "500", "actual": "500"},
                        {"id": "a_1", "checkpoint": "cp_0", "actor": "rad_0", "property": "mana", "passed": True, "outcome": "pass", "expected": "[138, 145]", "actual": "141"},
                        {"id": "a_2", "checkpoint": "cp_1", "actor": "dire_1", "property": "damage_taken", "passed": True, "outcome": "pass", "expected": "80", "actual": "80"},
                        {"id": "a_3", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos_dist", "passed": False, "outcome": "xfail", "expected": "[0, 1]", "actual": "14.05"},
                    ],
                }
            ],
        }
        dotaoss_traces = {
            "demo_case": {
                "scenario": "demo_case",
                "passed": False,
                "assertions": [
                    {"id": "a_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "expected": "500", "actual": "500"},
                    {"id": "a_1", "checkpoint": "cp_0", "actor": "rad_0", "property": "mana", "passed": True, "expected": "[138, 145]", "actual": "140"},
                    {"id": "a_2", "checkpoint": "cp_1", "actor": "dire_1", "property": "damage_taken", "passed": False, "expected": "80", "actual": "75"},
                    {"id": "a_3", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos_dist", "passed": True, "expected": "[0, 1]", "actual": "0.0"},
                    {"id": "a_4", "checkpoint": "cp_2", "actor": "rad_0", "property": "alive", "passed": True, "expected": "true", "actual": "true"},
                ],
            }
        }
        diff = oracle_diff.diff_reports(oracle_report, dotaoss_traces)
        self.assertEqual(diff["dota_build"], "7.42a (build 7029)")
        self.assertEqual(diff["scenarios_compared"], 1)
        by_id = {r["id"]: r["diff_kind"] for r in diff["scenarios"][0]["assertions"]}
        self.assertEqual(
            by_id,
            {
                "a_0": "agree_pass",
                "a_1": "value_drift",
                "a_2": "dotaoss_only_fail",
                "a_3": "xfail",
                "a_4": "missing_in_dota",
            },
        )

    def test_cli_loads_trace_directory_and_respects_fail_on_diff(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            trace_dir = root / "traces"
            trace_dir.mkdir()
            (trace_dir / "one.dotaoss.json").write_text(
                json.dumps({
                    "scenario": "one",
                    "passed": True,
                    "assertions": [
                        {"id": "a_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "expected": "100", "actual": "100"}
                    ],
                }),
                encoding="utf-8",
            )
            oracle_path = root / "oracle.json"
            oracle_path.write_text(
                json.dumps({
                    "dota_build": "7.42a (build 7029)",
                    "cases": [{
                        "scenario": "one",
                        "status": "pass",
                        "assertions": [
                            {"id": "a_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "expected": "100", "actual": "100"}
                        ],
                    }],
                }),
                encoding="utf-8",
            )
            out_json = root / "diff.json"
            rc = oracle_diff.main([
                "--oracle", str(oracle_path),
                "--dotaoss", str(trace_dir),
                "--out-json", str(out_json),
                "--fail-on-diff",
            ])
            self.assertEqual(rc, 0)
            written = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(written["totals"], {"agree_pass": 1})

            # value_drift must trigger exit 1 under --fail-on-diff.
            oracle_path.write_text(
                json.dumps({
                    "dota_build": "build 7029",
                    "cases": [{
                        "scenario": "one",
                        "status": "pass",
                        "assertions": [
                            {"id": "a_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "expected": "[90, 110]", "actual": "102"}
                        ],
                    }],
                }),
                encoding="utf-8",
            )
            rc_drift = oracle_diff.main([
                "--oracle", str(oracle_path),
                "--dotaoss", str(trace_dir),
                "--fail-on-diff",
            ])
            self.assertEqual(rc_drift, 1)

    def test_fallback_matching_and_xfail_never_masks_dotaoss_failure(self) -> None:
        oracle_report = {
            "dota_build": "build 7029",
            "cases": [{
                "scenario": "quirk_regressed",
                "status": "xfail",
                "assertions": [
                    {"id": "oracle_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "expected": "100", "actual": "100"},
                    {"id": "a_1", "checkpoint": "cp_1", "actor": "dire_1", "property": "damage_taken", "passed": False, "outcome": "xfail", "expected": "26", "actual": "58"},
                    {"id": "a_2", "checkpoint": "cp_2", "actor": "dire_1", "property": "pos_dist", "passed": True, "outcome": "xpass", "expected": "0", "actual": "0"},
                ],
            }],
        }
        dotaoss_traces = {
            "quirk_regressed": {
                "scenario": "quirk_regressed",
                "passed": False,
                "assertions": [
                    {"id": "local_0", "checkpoint": "cp_0", "actor": "rad_0", "property": "hp", "passed": True, "expected": "100", "actual": "100"},
                    {"id": "a_1", "checkpoint": "cp_1", "actor": "dire_1", "property": "damage_taken", "passed": False, "expected": "26", "actual": "99"},
                    {"id": "a_2", "checkpoint": "cp_2", "actor": "dire_1", "property": "pos_dist", "passed": False, "expected": "0", "actual": "5"},
                ],
            }
        }
        diff = oracle_diff.diff_reports(oracle_report, dotaoss_traces)
        by_cp = {r["checkpoint"]: r["diff_kind"] for r in diff["scenarios"][0]["assertions"]}
        self.assertEqual(
            by_cp,
            {
                "cp_0": "agree_pass",
                "cp_1": "agree_fail",
                "cp_2": "dotaoss_only_fail",
            },
        )

    def test_mismatched_value_kinds_are_flagged_as_value_drift(self) -> None:
        # Mismatched value types (e.g. coord tuple vs bool/number, bool vs number) must NEVER
        # be silently treated as equal: they report value_drift alongside genuine same-kind drift.
        oracle_report = {
            "dota_build": "build 7029",
            "cases": [{
                "scenario": "positional_case",
                "status": "pass",
                "assertions": [
                    {"id": "a_0", "checkpoint": "cp_0", "actor": "dire_1", "property": "outside", "passed": True, "outcome": "pass", "expected": "true", "actual": "true"},
                    {"id": "a_1", "checkpoint": "cp_0", "actor": "dire_1", "property": "pos_dist", "passed": True, "outcome": "pass", "expected": "[0, 1]", "actual": "0"},
                    {"id": "a_2", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos", "passed": True, "outcome": "pass", "expected": "(100.00, 200.00)", "actual": "(100.00, 200.00)"},
                    {"id": "a_3", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos", "passed": True, "outcome": "pass", "expected": "(100.00, 200.00)", "actual": "(105.00, 200.00)"},
                    {"id": "a_4", "checkpoint": "cp_1", "actor": "dire_1", "property": "hp", "passed": True, "outcome": "pass", "expected": "500", "actual": "true"},
                ],
            }],
        }
        dotaoss_traces = {
            "positional_case": {
                "scenario": "positional_case",
                "passed": True,
                "assertions": [
                    {"id": "a_0", "checkpoint": "cp_0", "actor": "dire_1", "property": "outside", "passed": True, "expected": "outside(1199)", "actual": "(14088.00, 5000.00)"},
                    {"id": "a_1", "checkpoint": "cp_0", "actor": "dire_1", "property": "pos_dist", "passed": True, "expected": "within(1)", "actual": "(13728.00, 5000.00)"},
                    {"id": "a_2", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos", "passed": True, "expected": "(100.00, 200.00)", "actual": "(100.00, 200.00)"},
                    {"id": "a_3", "checkpoint": "cp_1", "actor": "dire_1", "property": "pos", "passed": True, "expected": "(100.00, 200.00)", "actual": "(100.00, 200.00)"},
                    {"id": "a_4", "checkpoint": "cp_1", "actor": "dire_1", "property": "hp", "passed": True, "expected": "500", "actual": "500"},
                ],
            }
        }
        diff = oracle_diff.diff_reports(oracle_report, dotaoss_traces)
        by_id = {r["id"]: r["diff_kind"] for r in diff["scenarios"][0]["assertions"]}
        self.assertEqual(
            by_id,
            {
                "a_0": "value_drift",
                "a_1": "value_drift",
                "a_2": "agree_pass",
                "a_3": "value_drift",
                "a_4": "value_drift",
            },
        )

    def test_capture_diffs_flag_hp_loss_and_damage_taken_by_kind(self) -> None:
        oracle_report = {
            "dota_build": "build 7029",
            "cases": [{
                "scenario": "dmg_kinds",
                "status": "pass",
                "assertions": [],
                "captures": [{
                    "checkpoint": "cp_0",
                    "actors": [{
                        "actor": "dire_1",
                        "hp_loss_taken": 170,
                        "damage_taken_by_kind": {"physical": 100, "magical": 150, "pure": 50},
                    }],
                }],
            }],
        }
        dotaoss_traces = {
            "dmg_kinds": {
                "scenario": "dmg_kinds",
                "passed": True,
                "assertions": [],
                "captures": [{
                    "label": "cp_0",
                    "actors": [{
                        "actor": "dire_1",
                        "hp_loss_taken": 0,
                        "damage_taken_by_kind": {"physical": 100, "magical": 200, "pure": 50},
                    }],
                }],
            }
        }
        diff = oracle_diff.diff_reports(oracle_report, dotaoss_traces)
        self.assertEqual(diff["totals"].get("capture_diff"), 2)
        props = {cd["property"] for cd in diff["scenarios"][0]["capture_diffs"]}
        self.assertEqual(props, {"hp_loss_taken", "damage_taken_by_kind.magical"})


if __name__ == "__main__":
    unittest.main()
