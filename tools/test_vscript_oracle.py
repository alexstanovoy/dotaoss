"""Unit tests for tools/vscript_oracle.py (zero external Dota binary needed)."""
from __future__ import annotations

import io
import json
import socket
from types import SimpleNamespace
from unittest.mock import Mock, patch
import tempfile
import unittest
from pathlib import Path

import vscript_oracle as oracle


class VscriptOracleTests(unittest.TestCase):
    def console(self, data=b""):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        process = SimpleNamespace(stdout=io.BytesIO(data), poll=lambda: None)
        console = oracle.NetConsole(process, Path(folder.name) / "server.log", 0)
        self.addCleanup(console.close)
        return console

    def test_stdout_budget_error_wakes_ready_waiter(self):
        with patch.object(oracle, "MAX_LINE_BYTES", 8):
            console = self.console(b"012345678")
            with self.assertRaisesRegex(ValueError, "out line exceeds 8 bytes"):
                console.wait("READY", timeout=2)

    def test_fragmented_netcon_line_cannot_reset_the_budget(self):
        console = self.console()
        reader, writer = socket.socketpair()
        with reader, writer, patch.object(oracle, "MAX_LINE_BYTES", 8):
            console.sock = reader
            writer.sendall(b"hello\n12345")
            writer.sendall(b"6789")
            writer.shutdown(socket.SHUT_WR)
            console._pump_net()
            with self.assertRaisesRegex(ValueError, "net line exceeds 8 bytes"):
                console.net_lines()

    def test_console_charges_all_complete_lines_to_one_budget(self):
        with patch.object(oracle, "MAX_CONSOLE_BYTES", 8):
            console = self.console(b"ok\nready\n")
            with self.assertRaisesRegex(ValueError, "console exceeds 8 bytes"):
                console.wait("ready", timeout=2)

    def test_net_wait_ignores_command_echoes_and_sees_already_buffered_output(self):
        console = self.console()
        console.record("send", "ready")
        self.assertFalse(console.wait("ready", timeout=0, source="net"))
        console.record("net", "ready")
        self.assertTrue(console.wait("ready", timeout=0, source="net"))

    def test_oversized_scenario_cannot_hide_raw_reads(self):
        with tempfile.TemporaryDirectory() as directory:
            lua = Path(directory) / "one.lua"
            lua.with_suffix(".scenario.json").write_bytes(b"{} ")
            with patch.object(oracle, "MAX_SCENARIO_BYTES", 2):
                with self.assertRaisesRegex(ValueError, "one.scenario.json exceeds 2 bytes"):
                    oracle.scenario_raw_reads(lua)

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

    def test_compare_captures_accepts_rounding_only(self) -> None:
        dotaoss_caps = [{
            "label": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 468, "max_hp": 700,
                "mana": 200.0, "max_mana": 300.0, "armor": 2.1667, "move_speed": 280.0,
                "statuses": ["stunned"],
            }],
        }]
        rounded_dota = [{
            "checkpoint": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 467, "max_hp": 700,
                "mana": 200.6, "max_mana": 300.0, "armor": 2.16666, "move_speed": 280.0,
                "statuses": ["stunned"],
            }],
        }]
        self.assertEqual(oracle.compare_captures(dotaoss_caps, rounded_dota), [])
        three_hp_off = json.loads(json.dumps(rounded_dota))
        three_hp_off[0]["actors"][0]["hp"] = 465
        self.assertEqual(
            [d["property"] for d in oracle.compare_captures(dotaoss_caps, three_hp_off)], ["hp"]
        )

        diverged_dota = [{
            "checkpoint": "after",
            "actors": [{
                "actor": "dire_1", "alive": True, "hp": 600, "max_hp": 740,
                "mana": 200.0, "max_mana": 300.0, "armor": 2.1667, "magic_resist": 0.40, "move_speed": 280.0,
                "statuses": [],
            }],
        }]
        dotaoss_caps[0]["actors"][0]["magic_resist"] = 0.25
        diffs = oracle.compare_captures(dotaoss_caps, diverged_dota)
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

    def test_unsupported_export_prevents_a_stale_script_from_running(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            lua = Path(td) / "case.lua"
            lua.write_text("-- Scenario: case")
            lua.with_suffix(".unsupported.json").write_text('{"name":"case","unsupported":"fog"}')
            for path in (td, str(lua)):
                cases, unsupported = oracle.discover_inputs([path])
                self.assertFalse(cases)
                self.assertEqual([r["scenario"] for r in unsupported], ["case"])

    def test_second_result_cannot_replace_a_watchdog_error_with_success(self) -> None:
        results, _, _ = oracle.parse_oracle_output([
            'ORACLE_CASE_RESULT {"scenario":"s","error":"watchdog timeout","passed":false}',
            'ORACLE_CASE_RESULT {"scenario":"s","assertions_total":1,"passed":true}',
        ])
        self.assertTrue(results["s"].get("error"))

    def test_expected_bug_on_one_assertion_does_not_cover_other_differences(self) -> None:
        known = {"id": "a", "expected_dota_bug": {"id": "known"}, "passed": False}
        status = oracle.classify_case_outcome({}, [known], [{"property": "mana"}])[0]
        self.assertEqual(status, "mismatch")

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

    def test_case_with_unchecked_reads_or_no_checks_is_partial_not_pass(self) -> None:
        passed = [{"id": "a_0", "passed": True}]
        self.assertEqual(oracle.classify_case_outcome({}, passed, [], [])[0], "pass")
        self.assertEqual(
            oracle.classify_case_outcome({}, passed, [], ["view of seat 0"])[0], "partial"
        )
        self.assertEqual(oracle.classify_case_outcome({}, [], [], [])[0], "partial")
        failed = [{"id": "a_0", "passed": False}]
        self.assertEqual(
            oracle.classify_case_outcome({}, failed, [], ["view of seat 0"])[0], "mismatch"
        )

    def test_case_cannot_pass_with_a_missing_assertion_record(self) -> None:
        passed = [{"id": "a_0", "passed": True}]
        for summary in [
            {"passed": False, "assertions_total": 2, "assertions_failed": 1},
            {"passed": True, "assertions_total": 2, "assertions_failed": 0},
            {"passed": False, "assertions_total": 1, "assertions_failed": 1},
        ]:
            self.assertEqual(oracle.classify_case_outcome(summary, passed, [])[0], "error")

    def test_bad_think_order_or_unchecked_reads_preclude_pass(self) -> None:
        passed = [{"id": "a_0", "passed": True}]
        for summary in [{"think_order_ok": False}, {"raw_read_count": 1}]:
            self.assertEqual(oracle.classify_case_outcome(summary, passed, [])[0], "partial")

    def test_missing_capture_or_actor_is_a_difference(self) -> None:
        expected = [{"label": "start", "actors": [{"actor": "sven"}]}]
        for captures in [[], [{"checkpoint": "start", "actors": []}]]:
            self.assertTrue(oracle.compare_captures(expected, captures))

    def test_raw_reads_come_from_the_exported_scenario(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            lua = Path(td) / "wd__walk.lua"
            lua.write_text("-- Scenario: wd::walk\n", encoding="utf-8")
            self.assertEqual(oracle.scenario_raw_reads(lua), [])
            (Path(td) / "wd__walk.scenario.json").write_text(
                json.dumps({"name": "wd::walk", "raw_reads": ["player state of seat 0"]}),
                encoding="utf-8",
            )
            self.assertEqual(oracle.scenario_raw_reads(lua), ["player state of seat 0"])

    def test_driver_launch_requires_game_in_progress_and_timescale_ack(self):
        for failed in ("GAME_IN_PROGRESS", "ORACLE_READY"):
            console = Mock()
            console.net_lines.return_value = []
            console.wait.side_effect = lambda pattern, *args, **kw: failed not in pattern
            with tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                with patch.object(oracle, "NetConsole", return_value=console), patch("subprocess.Popen"):
                    results, _, _, _ = oracle.run_dota_batch(
                        root, root, root, 1, [], game_port=1, netcon_port=2, timescale=4,
                        boot_timeout=1, case_timeout=1, map_name="dota", shift=(0, -616),
                    )
                self.assertEqual(results, {})
                commands = [call.args[0] for call in console.send.call_args_list]
                self.assertFalse(any(c.startswith("script_reload_code") for c in commands))
                self.assertEqual(commands[-1], "quit")
                driver = root / "dota/scripts/vscripts/oracle_driver_001.lua"
                self.assertIn("_G.ORACLE_SHIFT = { x = 0.0, y = -616.0 }", driver.read_text())

    def test_batch_driver_reports_done_after_a_last_case_that_ends_in_setup(self):
        lua = oracle.build_batch_driver_lua("b01", [("s1", "b01/case_0001")], 45.0)
        self.assertIn("ORACLE_BATCH_DONE", lua)
        self.assertNotIn("if idx > total and not running then", lua)
        self.assertIn("if launch_next() then", lua)

    def test_no_hardcoded_local_paths_in_script(self) -> None:
        src = Path(oracle.__file__).read_text(encoding="utf-8")
        for prefix in ("/" + "home/", "/" + "Users/", "C:\\" + "Users"):
            self.assertNotIn(prefix, src)


if __name__ == "__main__":
    unittest.main()
