"""Unit tests for tools/vscript_oracle.py (zero external Dota binary needed)."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

import vscript_oracle as oracle


class VscriptOracleTests(unittest.TestCase):
    def test_parse_oracle_output_collects_results_assertions_and_captures(self) -> None:
        lines = [
            'noise line',
            'ORACLE_JSON {"type":"capture","scenario":"s1","checkpoint":"cp0","tick":30,"actors":[{"actor":"rad_0","alive":true,"hp":680,"max_hp":680,"mana":250,"max_mana":300,"armor":3.0,"move_speed":325,"statuses":[]}]}',
            'ORACLE_JSON {"type":"assert","scenario":"s1","checkpoint":"cp0","id":"a0","actor":"rad_0","property":"hp","passed":true,"expected":"680","actual":"680","tick":30}',
            'ORACLE_CASE_RESULT {"scenario":"s1","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":32,"error":null}',
        ]
        results, asserts, caps = oracle.parse_oracle_output(lines)
        self.assertIn("s1", results)
        self.assertTrue(results["s1"]["passed"])
        self.assertEqual(len(asserts["s1"]), 1)
        self.assertEqual(len(caps["s1"]), 1)

    def test_compare_captures_detects_real_diffs_and_accepts_tolerance(self) -> None:
        bota_caps = [{
            "label": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 468, "max_hp": 700,
                "mana": 200.0, "max_mana": 300.0, "armor": 2.2, "move_speed": 280.0,
                "statuses": ["stunned"],
            }],
        }]
        close_dota = [{
            "checkpoint": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 465, "max_hp": 700,
                "mana": 198.0, "max_mana": 300.0, "armor": 2.17, "move_speed": 280.0,
                "statuses": ["stunned"],
            }],
        }]
        self.assertEqual(oracle.compare_captures(bota_caps, close_dota), [])

        diverged_dota = [{
            "checkpoint": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 600, "max_hp": 740,
                "mana": 198.0, "max_mana": 300.0, "armor": 2.17, "magic_resist": 0.40, "move_speed": 280.0,
                "statuses": [],
            }],
        }]
        bota_caps[0]["actors"][0]["magic_resist"] = 0.25
        diffs = oracle.compare_captures(bota_caps, diverged_dota)
        props = {d["property"] for d in diffs}
        self.assertEqual(props, {"hp", "max_hp", "magic_resist", "statuses"})

    def test_batch_driver_and_discovery(self) -> None:
        lua = oracle.build_batch_driver_lua("b01", [("s1", "b01/case_0001")], 45.0)
        self.assertIn("_G.ORACLE_BATCH_MODE = true", lua)
        self.assertIn("ORACLE_BATCH_DONE", lua)
        self.assertIn("b01/case_0001", lua)

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "a.lua").write_text("-- Scenario: my_test_a\nprint('hi')\n", encoding="utf-8")
            (root / "b.unsupported.json").write_text(
                json.dumps({"name": "my_test_b", "unsupported": {"reason": "replay_parity"}}),
                encoding="utf-8",
            )
            cases, unsup = oracle.discover_inputs([str(root)])
            self.assertEqual([c[0] for c in cases], ["my_test_a"])
            self.assertEqual(len(unsup), 1)
            self.assertEqual(unsup[0]["scenario"], "my_test_b")

    def test_classify_case_outcome_xfail_and_xpass(self) -> None:
        bug = {"id": "dota-742a-troll-battle-trance-phased", "reason": "Battle Trance phased"}
        # Expected Dota bug fails in Dota -> XFAIL (confirmed Valve bug, green)
        st, failed, xf, xp = oracle.classify_case_outcome(
            {"expected_dota_bug": bug},
            [{"id": "a_0", "passed": False, "expected_dota_bug": bug}],
            [],
        )
        self.assertEqual(st, "xfail")
        self.assertEqual(failed, [])
        self.assertEqual(len(xf), 1)
        self.assertEqual(xp, [])

        # Expected Dota bug unexpectedly passes in Dota -> XPASS alert
        st2, failed2, xf2, xp2 = oracle.classify_case_outcome(
            {"expected_dota_bug": bug},
            [{"id": "a_0", "passed": True, "expected_dota_bug": bug}],
            [],
        )
        self.assertEqual(st2, "xpass")
        self.assertEqual(failed2, [])
        self.assertEqual(xf2, [])
        self.assertEqual(len(xp2), 1)

        # Unmarked assertion failure alongside marked bug -> still mismatch
        st3, failed3, _, _ = oracle.classify_case_outcome(
            {},
            [
                {"id": "a_0", "passed": False},
                {"id": "a_1", "passed": False, "expected_dota_bug": bug},
            ],
            [],
        )
        self.assertEqual(st3, "mismatch")
        self.assertEqual(len(failed3), 1)

    def test_no_hardcoded_local_paths_in_script(self) -> None:
        src = Path(oracle.__file__).read_text(encoding="utf-8")
        for prefix in ("/" + "home/", "/" + "Users/", "C:\\" + "Users"):
            self.assertNotIn(prefix, src)


if __name__ == "__main__":
    unittest.main()
