"""Unit tests for tools/vscript_oracle.py (zero external Dota binary needed)."""
from __future__ import annotations

import contextlib
import io
import json
import os
import select
import signal
import socket
import subprocess
import sys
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
                console.wait("READY", timeout=600)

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
                console.wait("ready", timeout=600)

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
                        boot_timeout=600, case_timeout=600, map_name="dota", shift=(0, -616),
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

    def test_detect_dota_build_reads_steam_inf(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            game_dir = Path(td)
            self.assertEqual(oracle.detect_dota_build(game_dir), "build unknown")
            (game_dir / "dota").mkdir()
            (game_dir / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\nServerVersion=7029\n", encoding="utf-8"
            )
            self.assertEqual(oracle.detect_dota_build(game_dir), "build 7029")
            (game_dir / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\nPatchVersion=7.42a\n", encoding="utf-8"
            )
            self.assertEqual(oracle.detect_dota_build(game_dir), "7.42a (build 7029)")

    def test_validate_export_files_catches_truncated_lua_and_json(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            good = root / "good.lua"
            good.write_text(
                "-- Auto-generated Dota 7.42a VScript oracle scenario\n"
                "if _G.ORACLE_BATCH_MODE then\n  return {}\nend\n-- ORACLE_EOF\n",
                encoding="utf-8",
            )
            self.assertIsNone(oracle.validate_export_files(good))

            trunc_lua = root / "trunc.lua"
            trunc_lua.write_text(
                "-- Auto-generated Dota 7.42a VScript oracle scenario\nlocal x = 1\n",
                encoding="utf-8",
            )
            self.assertIn("missing footer", oracle.validate_export_files(trunc_lua) or "")

            trunc_json = root / "panicked.lua"
            trunc_json.write_text(good.read_text(encoding="utf-8"), encoding="utf-8")
            (root / "panicked.scenario.json").write_text(
                json.dumps({"name": "panicked", "truncated": True}), encoding="utf-8"
            )
            self.assertIn("panicked", oracle.validate_export_files(trunc_json) or "")
            self.assertIsNone(oracle.validate_export_files(trunc_json, allow_truncated=True))

    def test_stability_runs_and_summary_report_value_ranges(self) -> None:
        # Phase coverage: delays hit all three 10 Hz clock phases mod 3 for N >= 3.
        delays = oracle.stability_delays(6)
        self.assertEqual(len(delays), 6)
        ticks = [int(round(d * 30.0)) for d in delays]
        self.assertEqual([t % 3 for t in ticks], [0, 1, 2, 0, 1, 2])
        self.assertEqual(set(t % 3 for t in ticks[:3]), {0, 1, 2})

        lines = [
            'ORACLE_RUN_START {"scenario":"dot","run":1,"game_time":10.0}',
            'ORACLE_JSON {"type":"assert","scenario":"dot","checkpoint":"cp_0","id":"a_0","actor":"dire_1","property":"damage_taken","passed":true,"outcome":"pass","expected":"[39, 40]","actual":"39","tick":300}',
            'ORACLE_CASE_RESULT {"scenario":"dot","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":300}',
            'ORACLE_RUN_START {"scenario":"dot","run":2,"game_time":10.0333}',
            'ORACLE_JSON {"type":"assert","scenario":"dot","checkpoint":"cp_0","id":"a_0","actor":"dire_1","property":"damage_taken","passed":true,"outcome":"pass","expected":"[39, 40]","actual":"40","tick":300}',
            'ORACLE_CASE_RESULT {"scenario":"dot","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":300}',
        ]
        runs = oracle.parse_oracle_output_runs(lines)
        self.assertEqual(len(runs), 2)
        summary = oracle.summarize_stability(runs, expected_runs=2)
        self.assertEqual(summary["runs"], 2)
        self.assertFalse(summary["stable"])
        self.assertEqual(summary["varying_assertions"], ["cp_0/a_0:dire_1.damage_taken"])
        self.assertEqual(summary["assertions"][0]["min"], 39.0)
        self.assertEqual(summary["assertions"][0]["max"], 40.0)

        # Float noise within 1e-4 must not falsely trigger varies; missing runs (< N) must report stable=False.
        noisy_lines = [
            'ORACLE_RUN_START {"scenario":"ff","run":1,"game_time":10.0}',
            'ORACLE_JSON {"type":"assert","scenario":"ff","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"item_cd","passed":true,"outcome":"pass","expected":"4.8","actual":"4.7099981","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"ff","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":10}',
            'ORACLE_RUN_START {"scenario":"ff","run":2,"game_time":10.0333}',
            'ORACLE_JSON {"type":"assert","scenario":"ff","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"item_cd","passed":true,"outcome":"pass","expected":"4.8","actual":"4.7100019","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"ff","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":10}',
        ]
        noisy_runs = oracle.parse_oracle_output_runs(noisy_lines)
        s_ok = oracle.summarize_stability(noisy_runs, expected_runs=2)
        self.assertTrue(s_ok["stable"])
        self.assertEqual(s_ok["varying_assertions"], [])
        self.assertFalse(s_ok["assertions"][0]["varies"])
        s_short = oracle.summarize_stability(noisy_runs, expected_runs=5)
        self.assertFalse(s_short["stable"])

        # Deterministic identical failures report stable=True with consistent_status == "mismatch",
        # distinct from genuine run-to-run flake (stable=False, consistent_status=None).
        det_fail_lines = [
            'ORACLE_RUN_START {"scenario":"df","run":1,"game_time":10.0}',
            'ORACLE_JSON {"type":"assert","scenario":"df","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"pos","passed":false,"outcome":"fail","expected":"0","actual":"150","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"df","passed":false,"assertions_total":1,"assertions_passed":0,"assertions_failed":1,"ticks":10}',
            'ORACLE_RUN_START {"scenario":"df","run":2,"game_time":10.0333}',
            'ORACLE_JSON {"type":"assert","scenario":"df","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"pos","passed":false,"outcome":"fail","expected":"0","actual":"150","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"df","passed":false,"assertions_total":1,"assertions_passed":0,"assertions_failed":1,"ticks":10}',
        ]
        s_det_fail = oracle.summarize_stability(oracle.parse_oracle_output_runs(det_fail_lines), expected_runs=2)
        self.assertTrue(s_det_fail["stable"])
        self.assertFalse(s_det_fail["all_passed"])
        self.assertEqual(s_det_fail["consistent_status"], "mismatch")
        self.assertEqual(s_det_fail["varying_assertions"], [])

        flaky_lines = [
            'ORACLE_RUN_START {"scenario":"fl","run":1,"game_time":10.0}',
            'ORACLE_JSON {"type":"assert","scenario":"fl","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"pos","passed":true,"outcome":"pass","expected":"[0, 25]","actual":"21","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"fl","passed":true,"assertions_total":1,"assertions_passed":1,"assertions_failed":0,"ticks":10}',
            'ORACLE_RUN_START {"scenario":"fl","run":2,"game_time":10.0333}',
            'ORACLE_JSON {"type":"assert","scenario":"fl","checkpoint":"cp_0","id":"a_0","actor":"rad_0","property":"pos","passed":false,"outcome":"fail","expected":"[0, 25]","actual":"35","tick":10}',
            'ORACLE_CASE_RESULT {"scenario":"fl","passed":false,"assertions_total":1,"assertions_passed":0,"assertions_failed":1,"ticks":10}',
        ]
        s_flaky = oracle.summarize_stability(oracle.parse_oracle_output_runs(flaky_lines), expected_runs=2)
        self.assertFalse(s_flaky["stable"])
        self.assertFalse(s_flaky["all_passed"])
        self.assertIsNone(s_flaky["consistent_status"])
        self.assertEqual(s_flaky["varying_assertions"], ["cp_0/a_0:rad_0.pos"])

    def test_errored_batch_case_retries_once_at_batch_size_1(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mirror_bin = root / "work" / "mirror" / "game" / "bin" / "linuxsteamrt64"
            mirror_bin.mkdir(parents=True)
            (mirror_bin / "dota2").write_text("", encoding="utf-8")
            (root / "work" / "mirror" / "game" / "dota").mkdir(parents=True)
            (root / "work" / "mirror" / "game" / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\n", encoding="utf-8"
            )
            sc_dir = root / "sc"
            sc_dir.mkdir()
            for nm in ("case_a", "case_b"):
                (sc_dir / f"{nm}.lua").write_text(
                    f"-- Auto-generated Dota 7.42a VScript oracle scenario\n-- Scenario: {nm}\n"
                    "if _G.ORACLE_BATCH_MODE then\n  return {}\nend\n-- ORACLE_EOF\n",
                    encoding="utf-8",
                )

            calls: list[list[str]] = []

            def fake_run(_m, _h, _r, _idx, cases, **_kw):
                names = [c[0] for c in cases]
                calls.append(names)
                if len(names) == 2:
                    return (
                        {"case_a": {"scenario": "case_a", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0, "ticks": 5}},
                        {"case_a": [{"id": "a_0", "passed": True, "outcome": "pass", "actual": "10"}]},
                        {},
                        0.1,
                    )
                return (
                    {"case_b": {"scenario": "case_b", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0, "ticks": 5}},
                    {"case_b": [{"id": "a_0", "passed": True, "outcome": "pass", "actual": "20"}]},
                    {},
                    0.1,
                )

            out_json = root / "out.json"
            with patch.object(oracle, "run_dota_batch", side_effect=fake_run):
                rc = oracle.main([
                    "--work-dir", str(root / "work"),
                    "--scenarios", str(sc_dir),
                    "--out-json", str(out_json),
                    "--batch-size", "2",
                    "--no-calibrate",
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(calls, [["case_a", "case_b"], ["case_b"]])
            report = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(report["dota_build"], "build 7029")
            self.assertEqual(report["counts"]["pass"], 2)
            self.assertEqual(report["retried"], 1)
            by_name = {c["scenario"]: c for c in report["cases"]}
            self.assertTrue(by_name["case_b"].get("retried"))
            self.assertIn("missing ORACLE_CASE_RESULT", by_name["case_b"].get("first_error") or "")
            self.assertEqual(len(by_name["case_a"]["assertions"]), 1)

    def test_no_hardcoded_local_paths_in_script(self) -> None:
        src = Path(oracle.__file__).read_text(encoding="utf-8")
        for prefix in ("/" + "home/", "/" + "Users/", "C:\\" + "Users"):
            self.assertNotIn(prefix, src)

    @unittest.skipUnless(sys.platform == "linux", "PR_SET_PDEATHSIG is Linux-only")
    def test_pdeathsig_kills_grandchild_when_parent_is_sigkilled(self) -> None:
        helper_code = (
            "import signal, subprocess, sys\n"
            "import vscript_oracle as oracle\n"
            "grandchild = subprocess.Popen(\n"
            "    [sys.executable, '-c', 'import os, signal; print(os.getpid(), flush=True); signal.pause()'],\n"
            "    stdin=subprocess.DEVNULL,\n"
            "    stdout=subprocess.PIPE,\n"
            "    stderr=subprocess.DEVNULL,\n"
            "    text=True,\n"
            "    preexec_fn=oracle.make_pdeathsig_preexec(),\n"
            ")\n"
            "pid_line = grandchild.stdout.readline().strip()\n"
            "if not pid_line:\n"
            "    sys.exit(1)\n"
            "print(pid_line, flush=True)\n"
            "signal.pause()\n"
        )
        env = os.environ | {"PYTHONPATH": str(Path(oracle.__file__).resolve().parent)}
        parent = subprocess.Popen(
            [sys.executable, "-c", helper_code],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        grandchild_pid: int | None = None
        try:
            assert parent.stdout is not None and parent.stderr is not None
            pid_text = parent.stdout.readline().strip()
            if not pid_text:
                parent.kill()
                parent.wait(timeout=600)
                self.fail(f"helper exited early: {parent.stderr.read()}")
            grandchild_pid = int(pid_text)
            grandchild_fd = os.pidfd_open(grandchild_pid)
            self.addCleanup(os.close, grandchild_fd)
            self.assertEqual(select.select([grandchild_fd], [], [], 0)[0], [], "grandchild died before parent was killed")

            parent.kill()
            parent.wait(timeout=600)

            ready, _, _ = select.select([grandchild_fd], [], [], 600)
            self.assertEqual(ready, [grandchild_fd], "grandchild outlived its SIGKILLed parent")
        finally:
            if parent.poll() is None:
                parent.kill()
                parent.wait(timeout=600)
            if parent.stdout is not None:
                parent.stdout.close()
            if parent.stderr is not None:
                parent.stderr.close()
            if grandchild_pid is not None:
                with contextlib.suppress(ProcessLookupError):
                    os.kill(grandchild_pid, signal.SIGKILL)

    def test_pdeathsig_preexec_guards_parent_exit_race_and_non_linux(self) -> None:
        fake_libc = Mock()
        with patch.object(oracle.sys, "platform", "linux"), patch.object(oracle.ctypes, "CDLL", return_value=fake_libc):
            preexec = oracle.make_pdeathsig_preexec()
        self.assertIsNotNone(preexec)
        assert preexec is not None

        with patch.object(oracle.os, "getppid", return_value=os.getpid()), patch.object(oracle.os, "_exit") as mock_exit:
            preexec()
        fake_libc.prctl.assert_called_once_with(oracle.PR_SET_PDEATHSIG, int(signal.SIGKILL), 0, 0, 0)
        mock_exit.assert_not_called()

        with patch.object(oracle.os, "getppid", return_value=os.getpid() + 1), patch.object(oracle.os, "_exit") as mock_exit:
            preexec()
        mock_exit.assert_called_once_with(1)

        with patch.object(oracle.sys, "platform", "darwin"):
            self.assertIsNone(oracle.make_pdeathsig_preexec())

    def test_run_dota_batch_sets_pdeathsig_preexec_and_closes_console(self) -> None:
        console = Mock()
        console.wait.return_value = True
        console.connect.return_value = True
        console.net_lines.return_value = []
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with patch.object(oracle, "NetConsole", return_value=console), patch("subprocess.Popen") as mock_popen:
                oracle.run_dota_batch(
                    root, root, root, 1, [], game_port=1, netcon_port=2, timescale=4,
                    boot_timeout=600, case_timeout=600, map_name="dota",
                )
        preexec = mock_popen.call_args.kwargs["preexec_fn"]
        if sys.platform == "linux":
            self.assertTrue(callable(preexec))
        else:
            self.assertIsNone(preexec)
        console.send.assert_any_call("dota_all_vision 0")
        self.assertNotIn("dota_all_vision 1", [c.args[0] for c in console.send.call_args_list])
        console.send.assert_any_call("quit")
        console.close.assert_called_once_with()

    def test_compare_captures_checks_position_attack_damage_and_damage_total(self) -> None:
        base = [{
            "label": "cp",
            "actors": [{
                "actor": "rad_0", "alive": True, "hp": 600, "max_hp": 600,
                "mana": 200.0, "max_mana": 200.0, "armor": 3.0, "magic_resist": 0.25,
                "move_speed": 300.0, "pos": {"x": 1000.0, "y": 2000.0},
                "attack_damage_min": 50, "attack_damage_max": 56, "damage_taken_total": 100,
                "hp_loss_taken": 150,
                "damage_taken_by_kind": {"physical": 40, "magical": 30, "pure": 30},
                "statuses": [],
            }],
        }]
        diverged = [{
            "checkpoint": "cp",
            "actors": [{
                "actor": "rad_0", "alive": True, "hp": 600, "max_hp": 600,
                "mana": 200.0, "max_mana": 200.0, "armor": 3.0, "magic_resist": 0.25,
                "move_speed": 300.0, "pos": {"x": 1025.0, "y": 2000.0},
                "attack_damage_min": 60, "attack_damage_max": 66, "damage_taken_total": 120,
                "hp_loss_taken": 0,
                "damage_taken_by_kind": {"physical": 40, "magical": 50, "pure": 30},
                "statuses": [],
            }],
        }]
        props = {d["property"] for d in oracle.compare_captures(base, diverged)}
        self.assertEqual(
            props,
            {
                "pos",
                "attack_damage_min",
                "attack_damage_max",
                "damage_taken_total",
                "hp_loss_taken",
                "damage_taken_by_kind.magical",
            },
        )

    def test_batch_driver_isolates_case_errors_and_continues_batch(self) -> None:
        lua = oracle.build_batch_driver_lua("b02", [("s1", "b02/c1"), ("s2", "b02/c2")], 45.0)
        self.assertIn("emergency_cleanup", lua)
        cleanup_block = lua.split("local function emergency_cleanup()", 1)[1].split("local function emit_err", 1)[0]
        self.assertIn("__oracle_active_listeners", cleanup_block)
        self.assertIn("StopListeningToGameEvent", cleanup_block)
        self.assertIn("__oracle_active_fow_viewers", cleanup_block)
        self.assertIn("RemoveFOWViewer", cleanup_block)
        self.assertIn("__oracle_active_stock", cleanup_block)
        self.assertIn("SetItemStockCount", cleanup_block)
        abort_block = lua.split("local function abort(msg)", 1)[1].split("local function cleaned()", 1)[0]
        self.assertIn("emergency_cleanup", abort_block)
        self.assertIn("next_case", abort_block)
        self.assertNotIn("finish()", abort_block)

    def test_xpass_and_xfail_are_not_masked_by_raw_reads(self) -> None:
        bug = {"id": "valve-bug", "reason": "expected failure"}
        st_xpass = oracle.classify_case_outcome(
            {"expected_dota_bug": bug},
            [{"id": "a_0", "passed": True, "expected_dota_bug": bug}],
            [],
            ["raw read"],
        )[0]
        self.assertEqual(st_xpass, "xpass")
        st_xfail = oracle.classify_case_outcome(
            {"expected_dota_bug": bug},
            [{"id": "a_0", "passed": False, "expected_dota_bug": bug}],
            [],
            ["raw read"],
        )[0]
        self.assertEqual(st_xfail, "xfail")

    def test_timescale_gt_1_discrepancy_re_verifies_at_timescale_1(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mirror_bin = root / "work" / "mirror" / "game" / "bin" / "linuxsteamrt64"
            mirror_bin.mkdir(parents=True)
            (mirror_bin / "dota2").write_text("", encoding="utf-8")
            (root / "work" / "mirror" / "game" / "dota").mkdir(parents=True)
            (root / "work" / "mirror" / "game" / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\n", encoding="utf-8"
            )
            sc_dir = root / "sc"
            sc_dir.mkdir()
            (sc_dir / "fast_flake.lua").write_text(
                "-- Auto-generated Dota 7.42a VScript oracle scenario\n-- Scenario: fast_flake\n"
                "if _G.ORACLE_BATCH_MODE then\n  return {}\nend\n-- ORACLE_EOF\n",
                encoding="utf-8",
            )
            seen_timescales: list[float] = []

            def fake_run(_m, _h, _r, _idx, _cases, **kw):
                ts = float(kw["timescale"])
                seen_timescales.append(ts)
                if ts > 1.0:
                    return (
                        {"fast_flake": {"scenario": "fast_flake", "passed": False, "assertions_total": 1, "assertions_passed": 0, "assertions_failed": 1, "ticks": 10}},
                        {"fast_flake": [{"id": "a_0", "passed": False, "outcome": "fail", "actual": "1"}]},
                        {},
                        0.1,
                    )
                return (
                    {"fast_flake": {"scenario": "fast_flake", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0, "ticks": 10}},
                    {"fast_flake": [{"id": "a_0", "passed": True, "outcome": "pass", "actual": "2"}]},
                    {},
                    0.1,
                )

            out_json = root / "out.json"
            with patch.object(oracle, "run_dota_batch", side_effect=fake_run):
                rc = oracle.main([
                    "--work-dir", str(root / "work"),
                    "--scenarios", str(sc_dir),
                    "--out-json", str(out_json),
                    "--timescale", "10",
                    "--no-calibrate",
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(seen_timescales, [10.0, 1.0])
            report = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(report["counts"]["pass"], 1)
            self.assertEqual(report["timescale_reverified"], 1)
            self.assertTrue(report["cases"][0]["timescale_reverified"])
            self.assertEqual(report["cases"][0]["initial_timescale_status"], "mismatch")

    def test_calibration_preflight_blocks_batch_on_failure_and_passes_on_green(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mirror_bin = root / "work" / "mirror" / "game" / "bin" / "linuxsteamrt64"
            mirror_bin.mkdir(parents=True)
            (mirror_bin / "dota2").write_text("", encoding="utf-8")
            (root / "work" / "mirror" / "game" / "dota").mkdir(parents=True)
            (root / "work" / "mirror" / "game" / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\n", encoding="utf-8"
            )
            cal_dir = root / "cal"
            cal_dir.mkdir()
            (cal_dir / "c1.lua").write_text("-- Scenario: cal_1\n", encoding="utf-8")
            sc_dir = root / "sc"
            sc_dir.mkdir()
            (sc_dir / "user_case.lua").write_text(
                "-- Auto-generated Dota 7.42a VScript oracle scenario\n-- Scenario: user_case\n"
                "if _G.ORACLE_BATCH_MODE then\n  return {}\nend\n-- ORACLE_EOF\n",
                encoding="utf-8",
            )

            # Failing calibration aborts with exit code 1 before running user scenarios.
            calls: list[list[str]] = []

            def fail_cal(_m, _h, _r, _idx, cases, **kw):
                calls.append([c[0] for c in cases])
                self.assertEqual(kw["timescale"], 1.0)
                return (
                    {"cal_1": {"scenario": "cal_1", "passed": False, "assertions_total": 1, "assertions_passed": 0, "assertions_failed": 1}},
                    {"cal_1": [{"id": "a_0", "passed": False, "outcome": "fail"}]},
                    {},
                    0.1,
                )

            with patch.object(oracle, "run_dota_batch", side_effect=fail_cal):
                rc = oracle.main([
                    "--work-dir", str(root / "work"),
                    "--scenarios", str(sc_dir),
                    "--out-json", str(root / "out_fail.json"),
                    "--calibration-dir", str(cal_dir),
                ])
            self.assertEqual(rc, 1)
            self.assertEqual(calls, [["cal_1"]])

            # Passing --calibrate exits 0 cleanly.
            def pass_cal(_m, _h, _r, _idx, cases, **kw):
                return (
                    {"cal_1": {"scenario": "cal_1", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0}},
                    {"cal_1": [{"id": "a_0", "passed": True, "outcome": "pass"}]},
                    {},
                    0.1,
                )

            with patch.object(oracle, "run_dota_batch", side_effect=pass_cal):
                rc_ok = oracle.main([
                    "--work-dir", str(root / "work"),
                    "--calibrate",
                    "--calibration-dir", str(cal_dir),
                ])
            self.assertEqual(rc_ok, 0)

    def test_missing_or_empty_explicit_calibration_dir_fails_loudly(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            mirror_bin = root / "work" / "mirror" / "game" / "bin" / "linuxsteamrt64"
            mirror_bin.mkdir(parents=True)
            (mirror_bin / "dota2").write_text("", encoding="utf-8")
            (root / "work" / "mirror" / "game" / "dota").mkdir(parents=True)
            (root / "work" / "mirror" / "game" / "dota" / "steam.inf").write_text(
                "ClientVersion=7029\n", encoding="utf-8"
            )
            sc_dir = root / "sc"
            sc_dir.mkdir()
            (sc_dir / "user_case.lua").write_text(
                "-- Auto-generated Dota 7.42a VScript oracle scenario\n-- Scenario: user_case\n"
                "if _G.ORACLE_BATCH_MODE then\n  return {}\nend\n-- ORACLE_EOF\n",
                encoding="utf-8",
            )
            empty_cal = root / "empty_cal"
            empty_cal.mkdir()
            missing_cal = root / "does_not_exist"

            for bad_dir in (empty_cal, missing_cal):
                stderr_buf = io.StringIO()
                with contextlib.redirect_stderr(stderr_buf), patch.object(oracle, "run_dota_batch") as mock_run:
                    rc = oracle.main([
                        "--work-dir", str(root / "work"),
                        "--scenarios", str(sc_dir),
                        "--out-json", str(root / "out.json"),
                        "--calibration-dir", str(bad_dir),
                    ])
                self.assertNotEqual(rc, 0)
                self.assertIn("missing or contains no calibration cases", stderr_buf.getvalue())
                mock_run.assert_not_called()

    def test_calibration_requires_compiler_checks_negative_guard_and_batch_isolation(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            # Without a Cargo workspace or --compiler-bin, compiling .scenario.json MUST fail.
            with self.assertRaisesRegex(ValueError, "no Cargo workspace"):
                oracle.resolve_compiler_bin("", repo_root=root)

            # Even when a pre-existing compiler binary is present on disk, resolve_compiler_bin
            # unconditionally runs `cargo build` so edits in dotaoss_core/observe/fuzz bin cannot go stale.
            ws = root / "ws"
            prebuilt = ws / "target" / "test-release" / "dotaoss_vscript_fuzz"
            prebuilt.parent.mkdir(parents=True)
            prebuilt.write_text("stale-bin", encoding="utf-8")
            (ws / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            with patch("subprocess.run", return_value=SimpleNamespace(returncode=0, stdout="", stderr="")) as mock_cargo:
                got = oracle.resolve_compiler_bin("", repo_root=ws)
            self.assertEqual(got, prebuilt)
            mock_cargo.assert_called_once()
            self.assertEqual(
                mock_cargo.call_args.args[0],
                ["cargo", "build", "--locked", "--profile", "test-release", "--bin", "dotaoss_vscript_fuzz"],
            )

            # Negative guard must fail calibration if the interrupted-cast case wrongly passes,
            # and batch-vs-alone check must fail if standalone actuals diverge from batched actuals.
            cal_dir = root / "cal"
            cal_dir.mkdir()
            p1 = root / "c1.lua"
            p2 = root / "c2.lua"
            pn = root / "neg.lua"
            for p in (p1, p2, pn):
                p.write_text("-- stub\n", encoding="utf-8")

            fake_prep = ([("c1", p1), ("c2", p2)], [("neg", pn, "cast cancelled/interrupted")])

            def bad_guard_run(_m, _h, _r, _idx, cases, **_kw):
                names = [c[0] for c in cases]
                res = {n: {"scenario": n, "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0} for n in names}
                asserts = {n: [{"id": "a_0", "checkpoint": "cp", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "actual": "100"}] for n in names}
                return res, asserts, {}, 0.1

            with patch.object(oracle, "prepare_calibration_cases", return_value=fake_prep), \
                 patch.object(oracle, "run_dota_batch", side_effect=bad_guard_run):
                ok_bad, rep_bad, _ = oracle.run_calibration_preflight(
                    cal_dir, root, root, root, batch_idx=0, game_port=0, netcon_port=0,
                    boot_timeout=600.0, case_timeout=600.0, map_name="dota", check_isolation=False,
                )
            self.assertFalse(ok_bad)
            self.assertEqual(rep_bad["negative_guards"][0]["status"], "fail")

            calls = []

            def iso_drift_run(_m, _h, _r, _idx, cases, **_kw):
                names = [c[0] for c in cases]
                calls.append(names)
                if len(names) > 1:
                    res = {
                        "c1": {"scenario": "c1", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0},
                        "c2": {"scenario": "c2", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0},
                        "neg": {"scenario": "neg", "passed": False, "error": "tick 7 wait check: cast cancelled/interrupted: lina_dragon_slave", "assertions_total": 0, "assertions_passed": 0, "assertions_failed": 0},
                    }
                    asserts = {
                        "c1": [{"id": "a_0", "checkpoint": "cp", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "actual": "100"}],
                        "c2": [{"id": "a_0", "checkpoint": "cp", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "actual": "200"}],
                        "neg": [],
                    }
                    return res, asserts, {}, 0.1
                # Standalone run returns a different value -> isolation failure!
                return (
                    {"c2": {"scenario": "c2", "passed": True, "assertions_total": 1, "assertions_passed": 1, "assertions_failed": 0}},
                    {"c2": [{"id": "a_0", "checkpoint": "cp", "actor": "rad_0", "property": "hp", "passed": True, "outcome": "pass", "actual": "205"}]},
                    {},
                    0.1,
                )

            with patch.object(oracle, "prepare_calibration_cases", return_value=fake_prep), \
                 patch.object(oracle, "run_dota_batch", side_effect=iso_drift_run):
                ok_iso, rep_iso, _ = oracle.run_calibration_preflight(
                    cal_dir, root, root, root, batch_idx=0, game_port=0, netcon_port=0,
                    boot_timeout=600.0, case_timeout=600.0, map_name="dota", check_isolation=True,
                )
            self.assertFalse(ok_iso)
            self.assertEqual(calls, [["c1", "c2", "neg"], ["c2"]])
            self.assertFalse(rep_iso["batch_vs_alone"]["matches_batch"])

    def test_committed_calibration_suite_has_12_scenario_ir_cases_and_zero_hand_lua(self) -> None:
        cal_dir = oracle.DEFAULT_CALIBRATION_DIR
        self.assertTrue(cal_dir.is_dir(), f"missing calibration dir: {cal_dir}")
        self.assertEqual(
            list(cal_dir.glob("*.lua")),
            [],
            "calibration suite must be compiled from ScenarioIr JSON, not hand-written Lua",
        )
        sc_files = sorted(cal_dir.glob("*.scenario.json"))
        pos_names: list[str] = []
        neg_names: list[str] = []
        for path in sc_files:
            obj = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(obj.get("schema_version"), 2)
            self.assertTrue(obj.get("setup", {}).get("heroes"))
            self.assertTrue(obj.get("steps"))
            if str(obj.get("source") or "").startswith("expect_error:"):
                neg_names.append(str(obj["name"]))
            else:
                pos_names.append(str(obj["name"]))
        self.assertEqual(len(pos_names), 12)
        self.assertEqual(len(set(pos_names)), 12)
        self.assertGreaterEqual(len(neg_names), 2)
        self.assertIn("MODIFIER_EVENT_ON_DAMAGE_HPLOSS", oracle.ORACLE_DAMAGE_LISTENER_LUA)
        self.assertIn("MODIFIER_EVENT_ON_DAMAGE_HP_LOSS_SELF", oracle.ORACLE_DAMAGE_LISTENER_LUA)


if __name__ == "__main__":
    unittest.main()
