"""Offline, hermetic unit tests for tools/bisect_coverage_determinism.py and tools/extended_gate.sh coverage flow."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

_TOOLS_DIR = str(Path(__file__).resolve().parent)
if _TOOLS_DIR not in sys.path:
    sys.path.insert(0, _TOOLS_DIR)

import bisect_coverage_determinism as bcd
import bisect_workshop_determinism as bwd


def _hermetic_git_env() -> dict[str, str]:
    env = os.environ.copy()
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["GIT_AUTHOR_NAME"] = "Test Bot"
    env["GIT_AUTHOR_EMAIL"] = "test@example.invalid"
    env["GIT_COMMITTER_NAME"] = "Test Bot"
    env["GIT_COMMITTER_EMAIL"] = "test@example.invalid"
    return env


def _git(cwd: Path, *args: str) -> str:
    res = subprocess.run(
        ["git", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", *args],
        cwd=cwd,
        env=_hermetic_git_env(),
        capture_output=True,
        text=True,
        check=True,
    )
    return res.stdout.strip()


def _make_sample_manifest(pin_name: str, entries: list[tuple[int, int]], interval: int = 2) -> dict:
    checkpoints = []
    for tick in range(interval, len(entries), interval):
        w, o = entries[tick]
        checkpoints.append(
            {
                "tick": tick,
                "world_hash": bwd.fmt_hex(w),
                "orders_hash": bwd.fmt_hex(o),
            }
        )
    final_tick = len(entries) - 1
    fw, fo = entries[-1]
    return {
        "schema_version": 1,
        "checkpoint_interval": interval,
        "coverage": {},
        "pins": [
            {
                "name": pin_name,
                "seed": "0x0000000000000001",
                "heroes": ["npc_dota_hero_axe"],
                "max_ticks": final_tick,
                "final_tick": final_tick,
                "final_world_hash": bwd.fmt_hex(fw),
                "final_orders_hash": bwd.fmt_hex(fo),
                "total_orders": 10,
                "checkpoint_interval": interval,
                "checkpoints": checkpoints,
                "coverage": {},
            }
        ],
    }


class TestBisectCoverageDeterminism(unittest.TestCase):
    def setUp(self) -> None:
        patcher = mock.patch.dict(
            os.environ,
            {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"},
        )
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_diff_tape_reports_exact_t_minus_1_and_t_world_and_orders(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            ref_entries = [(10 + i, 100 + i) for i in range(6)]
            # World-only drift at T=3 while orders_hash remains identical.
            sim_drift = list(ref_entries)
            sim_drift[3] = (999, 103)
            sim_drift[4] = (998, 104)
            # Orders drift at T=2 causing world drift at T=3.
            ord_drift = list(ref_entries)
            ord_drift[2] = (12, 777)
            ord_drift[3] = (888, 778)

            ref_path = base / "ref.bin"
            sim_path = base / "sim.bin"
            ord_path = base / "ord.bin"
            bwd.write_tape(ref_path, ref_entries)
            bwd.write_tape(sim_path, sim_drift)
            bwd.write_tape(ord_path, ord_drift)

            # Identical
            out_eq = io.StringIO()
            with redirect_stdout(out_eq):
                rc_eq = bcd.main(["diff-tape", "--ref-tape", str(ref_path), "--cur-tape", str(ref_path)])
            self.assertEqual(rc_eq, 0)
            self.assertIn("IDENTICAL", out_eq.getvalue())

            # Simulation drift at T=3
            out_sim = io.StringIO()
            with redirect_stdout(out_sim):
                rc_sim = bcd.main(["diff-tape", "--ref-tape", str(ref_path), "--cur-tape", str(sim_path)])
            self.assertEqual(rc_sim, 1)
            txt = out_sim.getvalue()
            self.assertIn("EXACT FIRST DIVERGENT TICK: T = 3", txt)
            self.assertIn("tick T-1 (2):", txt)
            self.assertIn("tick T   (3):", txt)
            self.assertIn("SIMULATION DRIFT", txt)

            # Orders drift at T=2 before world drift at T=3 (JSON)
            out_ord = io.StringIO()
            with redirect_stdout(out_ord):
                rc_ord = bcd.main(
                    ["diff-tape", "--ref-tape", str(ref_path), "--cur-tape", str(ord_path), "--json"]
                )
            self.assertEqual(rc_ord, 1)
            payload = json.loads(out_ord.getvalue())
            self.assertFalse(payload["identical"])
            self.assertEqual(payload["first_divergent_tick"], 3)
            self.assertEqual(payload["first_orders_divergent_tick"], 2)
            self.assertEqual(payload["t_minus_1"]["tick"], 2)
            self.assertEqual(payload["t_minus_1"]["ref_orders_hash"], bwd.fmt_hex(102))
            self.assertEqual(payload["t_minus_1"]["cur_orders_hash"], bwd.fmt_hex(777))
            self.assertEqual(payload["t"]["tick"], 3)
            self.assertEqual(payload["t"]["ref_world_hash"], bwd.fmt_hex(13))
            self.assertEqual(payload["t"]["cur_world_hash"], bwd.fmt_hex(888))

            # Corrupted tape fails with rc=2
            raw = bytearray(sim_path.read_bytes())
            raw[-1] ^= 0xFF
            bad_path = base / "bad.bin"
            bad_path.write_bytes(bytes(raw))
            err = io.StringIO()
            with redirect_stderr(err):
                rc_bad = bcd.main(["diff-tape", "--ref-tape", str(ref_path), "--cur-tape", str(bad_path)])
            self.assertEqual(rc_bad, 2)
            self.assertIn("checksum", err.getvalue().lower())

    def test_diff_tape_dir_and_pin_filter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            ref_dir = base / "ref"
            cur_dir = base / "cur"
            ref_dir.mkdir()
            cur_dir.mkdir()
            e0 = [(1, 10), (2, 20), (3, 30)]
            e1_ref = [(10, 100), (20, 200), (30, 300)]
            e1_cur = [(10, 100), (25, 200), (35, 300)]
            bwd.write_tape(ref_dir / "heroes_00.bin", e0)
            bwd.write_tape(cur_dir / "heroes_00.bin", e0)
            bwd.write_tape(ref_dir / "heroes_01.bin", e1_ref)
            bwd.write_tape(cur_dir / "heroes_01.bin", e1_cur)

            # Filtering to heroes_00 returns 0
            out0 = io.StringIO()
            with redirect_stdout(out0):
                rc0 = bcd.main(
                    ["diff-tape-dir", "--ref-dir", str(ref_dir), "--cur-dir", str(cur_dir), "--pin", "heroes_00"]
                )
            self.assertEqual(rc0, 0)
            self.assertIn("[heroes_00] IDENTICAL", out0.getvalue())

            # Full directory diff returns 1 and identifies heroes_01 T=1
            out_all = io.StringIO()
            with redirect_stdout(out_all):
                rc_all = bcd.main(
                    ["diff-tape-dir", "--ref-dir", str(ref_dir), "--cur-dir", str(cur_dir), "--json"]
                )
            self.assertEqual(rc_all, 1)
            data = json.loads(out_all.getvalue())
            self.assertFalse(data["identical"])
            by_pin = {p["pin"]: p for p in data["pins"]}
            self.assertTrue(by_pin["heroes_00"]["identical"])
            self.assertEqual(by_pin["heroes_01"]["first_divergent_tick"], 1)

    def test_checkpoint_window_binary_search_and_ref_tape_refinement(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            ref_entries = [(100 + i, 1000 + i) for i in range(11)]
            cur_entries = list(ref_entries)
            # Diverge at tick 7 (between checkpoint 6 and checkpoint 8).
            for t in range(7, 11):
                cur_entries[t] = (9000 + t, 1000 + t)

            manifest_path = base / "pins.json"
            manifest_path.write_text(
                json.dumps(_make_sample_manifest("heroes_00", ref_entries, interval=2)),
                encoding="utf-8",
            )
            ref_tape = base / "ref.bin"
            cur_tape = base / "cur.bin"
            bwd.write_tape(ref_tape, ref_entries)
            bwd.write_tape(cur_tape, cur_entries)

            # Matching tape
            out_ok = io.StringIO()
            with redirect_stdout(out_ok):
                rc_ok = bcd.main(
                    [
                        "checkpoint-window",
                        "--pin",
                        "heroes_00",
                        "--pin-file",
                        str(manifest_path),
                        "--cur-tape",
                        str(ref_tape),
                        "--json",
                    ]
                )
            self.assertEqual(rc_ok, 0)
            self.assertTrue(json.loads(out_ok.getvalue())["identical_to_manifest"])

            # Drifted tape with --ref-tape narrows (6, 8] -> exact T = 7!
            out_bad = io.StringIO()
            with redirect_stdout(out_bad):
                rc_bad = bcd.main(
                    [
                        "checkpoint-window",
                        "--pin",
                        "heroes_00",
                        "--pin-file",
                        str(manifest_path),
                        "--cur-tape",
                        str(cur_tape),
                        "--ref-tape",
                        str(ref_tape),
                        "--json",
                    ]
                )
            self.assertEqual(rc_bad, 1)
            payload = json.loads(out_bad.getvalue())
            self.assertFalse(payload["identical_to_manifest"])
            self.assertEqual(payload["prev_good_checkpoint_tick"], 6)
            self.assertEqual(payload["first_bad_checkpoint_tick"], 8)
            self.assertEqual(payload["window_start_tick"], 7)
            self.assertEqual(payload["window_end_tick"], 8)
            self.assertTrue(payload["world_diverged_at_checkpoint"])
            self.assertFalse(payload["orders_diverged_at_checkpoint"])
            self.assertEqual(payload["exact_tape_diff"]["first_divergent_tick"], 7)
            self.assertIsNone(payload["exact_tape_diff"]["first_orders_divergent_tick"])

    def test_duplicate_json_keys_rejected_in_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "dup.json"
            p.write_text('{"schema_version":1,"schema_version":1,"pins":[]}', encoding="utf-8")
            with self.assertRaises(bcd.CoverageBisectError) as ctx:
                bcd.load_pin_manifest(p)
            self.assertIn("duplicate", str(ctx.exception).lower())

    def test_tick_bisect_and_git_commit_bisect_end_to_end_with_fake_runner(self) -> None:
        """End-to-end hermetic bisect over 5 first-parent commits (with merge + unbuildable skip) and tick-bisect."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            repo = base / "repo"
            repo.mkdir()
            _git(repo, "init")

            def commit_state(marker: str, msg: str) -> str:
                (repo / "state.txt").write_text(marker + "\n", encoding="utf-8")
                (repo / "history.txt").write_text(msg + "\n", encoding="utf-8")
                _git(repo, "add", "state.txt", "history.txt")
                _git(repo, "commit", "-m", msg)
                return _git(repo, "rev-parse", "HEAD")

            c0 = commit_state("good", "c0 baseline")
            c1 = commit_state("good", "c1 benign refactor")
            c2 = commit_state("unbuildable", "c2 broken compile (must skip)")

            # Side branch merged into first-parent chain introducing drift at T=4!
            _git(repo, "checkout", "-b", "side", c1)
            (repo / "side.txt").write_text("feature\n", encoding="utf-8")
            _git(repo, "add", "side.txt")
            _git(repo, "commit", "-m", "side branch")
            _git(repo, "checkout", "-")
            _git(repo, "merge", "--no-ff", "-m", "c3 merge introducing drift", "side")
            (repo / "state.txt").write_text("bad\n", encoding="utf-8")
            _git(repo, "add", "state.txt")
            _git(repo, "commit", "--amend", "-m", "c3 drift introduced")
            c3 = _git(repo, "rev-parse", "HEAD")
            c4 = commit_state("bad", "c4 later commit")

            good_entries = [(10 + i, 500 + i) for i in range(7)]
            bad_entries = [(10 + i, 500 + i) for i in range(4)] + [(900 + i, 500 + i) for i in range(4, 7)]

            pin_path = base / "coverage_pins.json"
            pin_path.write_text(
                json.dumps(_make_sample_manifest("heroes_00", good_entries, interval=2)),
                encoding="utf-8",
            )
            ref_tape = base / "heroes_00.bin"
            bwd.write_tape(ref_tape, good_entries)

            # Fake runner script intercepts `cargo test ...`, reads state.txt from cwd (worktree),
            # writes DWTAPE01 tape when DOTAOSS_COVERAGE_DUMP_TAPE_DIR is set, and emits COVERAGE_TICK_DUMP
            # when DOTAOSS_COVERAGE_DUMP_TICK is set.
            runner = base / "fake_runner.py"
            runner.write_text(
                f"""#!/usr/bin/env python3
import os, sys
from pathlib import Path
sys.path.insert(0, {str(Path(_TOOLS_DIR))!r})
import bisect_workshop_determinism as bwd

state = Path("state.txt").read_text(encoding="utf-8").strip()
if state == "unbuildable":
    sys.stderr.write("error[E0425]: simulated build failure\\n")
    sys.exit(101)

pin = os.environ["DOTAOSS_COVERAGE_PIN"]
entries = {good_entries!r} if state == "good" else {bad_entries!r}
dump_dir = os.environ.get("DOTAOSS_COVERAGE_DUMP_TAPE_DIR")
if dump_dir:
    out_dir = Path(dump_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    bwd.write_tape(out_dir / f"{{pin}}.bin", entries)

dump_tick = os.environ.get("DOTAOSS_COVERAGE_DUMP_TICK")
if dump_tick is not None:
    t = int(dump_tick)
    if t > 0:
        w0, o0 = entries[t - 1]
        print(f"COVERAGE_TICK_DUMP [{{pin}}:T-1] tick={{t-1}} world_hash={{bwd.fmt_hex(w0)}} orders_hash={{bwd.fmt_hex(o0)}} orders=1 events=0")
        print(f"  world units=10 loot=0 runes=2 projectiles=0 state={{state}}")
    w1, o1 = entries[t]
    print(f"COVERAGE_TICK_DUMP [{{pin}}:T] tick={{t}} world_hash={{bwd.fmt_hex(w1)}} orders_hash={{bwd.fmt_hex(o1)}} orders=1 events=1")
    print(f"  world units=10 loot=0 runes=2 projectiles=0 state={{state}}")
    print("  order seat=0 OutgoingOrder {{ seq: 1 }}")
    sys.exit(0)

sys.exit(0 if state == "good" else 101)
""",
                encoding="utf-8",
            )
            runner.chmod(0o755)

            # 1) tick-bisect on current repo HEAD (state = bad) against ref_tape
            tb_out = io.StringIO()
            with redirect_stdout(tb_out):
                rc_tb = bcd.main(
                    [
                        "tick-bisect",
                        "--repo",
                        str(repo),
                        "--pin",
                        "heroes_00",
                        "--pin-file",
                        str(pin_path),
                        "--ref-tape",
                        str(ref_tape),
                        "--runner",
                        f"{sys.executable} {runner}",
                    ]
                )
            self.assertEqual(rc_tb, 1)
            tb_text = tb_out.getvalue()
            self.assertIn("FIRST DIVERGENT CHECKPOINT WINDOW: ticks [3..=4]", tb_text)
            self.assertIn("EXACT FIRST DIVERGENT TICK: T = 4", tb_text)
            self.assertIn("COVERAGE_TICK_DUMP [heroes_00:T-1] tick=3", tb_text)
            self.assertIn("COVERAGE_TICK_DUMP [heroes_00:T] tick=4", tb_text)

            # 2) Full git worktree bisect over c0..c4
            keep_tapes = base / "kept_tapes"
            bisect_out = io.StringIO()
            with redirect_stdout(bisect_out):
                rc_b = bcd.main(
                    [
                        "bisect",
                        "--repo",
                        str(repo),
                        "--good-rev",
                        c0,
                        "--bad-rev",
                        c4,
                        "--pin",
                        "heroes_00",
                        "--pin-file",
                        str(pin_path),
                        "--runner",
                        f"{sys.executable} {runner}",
                        "--keep-tapes",
                        str(keep_tapes),
                    ]
                )
            self.assertEqual(rc_b, 0)
            b_text = bisect_out.getvalue()
            self.assertIn(f"FIRST BAD COMMIT: {c3}", b_text)
            self.assertIn(f"LAST GOOD COMMIT: {c1}", b_text)
            self.assertIn(f"SKIPPED UNBUILDABLE COMMITS BETWEEN THEM (1):", b_text)
            self.assertIn(c2, b_text)
            self.assertIn("EXACT FIRST DIVERGENT TICK: T = 4", b_text)
            self.assertIn("tick T-1 (3):", b_text)
            self.assertIn("tick T   (4):", b_text)
            self.assertIn(f"--- LAST_GOOD ({c1[:12]}) [heroes_00] tick dump around T=4 ---", b_text)
            self.assertIn(f"--- FIRST_BAD ({c3[:12]}) [heroes_00] tick dump around T=4 ---", b_text)
            self.assertIn("state=good", b_text)
            self.assertIn("state=bad", b_text)
            self.assertTrue((keep_tapes / c1 / "heroes_00.bin").is_file())
            self.assertTrue((keep_tapes / c3 / "heroes_00.bin").is_file())

            # Detached worktree must be cleanly removed after bisect
            wt_list = _git(repo, "worktree", "list", "--porcelain")
            self.assertEqual(wt_list.count("worktree "), 1)

    def test_p1_bisect_worktree_preserves_sibling_relative_path_deps(self) -> None:
        """P1-3 regression: coverage bisect worktree sits beside repo root so ../sibling path deps resolve."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            for dep in ("dotadem", "heatel", "radovid"):
                d = base / dep
                d.mkdir()
                (d / "Cargo.toml").write_text(f'[package]\nname = "{dep}"\n', encoding="utf-8")

            repo = base / "dotaoss"
            repo.mkdir()
            _git(repo, "init")
            (repo / "Cargo.toml").write_text(
                '[dependencies]\ndotadem = { path = "../dotadem" }\n', encoding="utf-8"
            )
            (repo / "state.txt").write_text("good\n", encoding="utf-8")
            _git(repo, "add", ".")
            _git(repo, "commit", "-m", "c0 good")
            c0 = _git(repo, "rev-parse", "HEAD")

            (repo / "state.txt").write_text("bad\n", encoding="utf-8")
            _git(repo, "add", "state.txt")
            _git(repo, "commit", "-m", "c1 drift")
            c1 = _git(repo, "rev-parse", "HEAD")

            good_entries = [(10 + i, 500 + i) for i in range(6)]
            bad_entries = [(10 + i, 500 + i) for i in range(3)] + [(999 + i, 500 + i) for i in range(3, 6)]
            pin_path = base / "pins.json"
            pin_path.write_text(
                json.dumps(_make_sample_manifest("objectives_all", good_entries, interval=2)),
                encoding="utf-8",
            )

            runner = base / "sibling_runner.py"
            runner.write_text(
                f"""#!/usr/bin/env python3
import os, sys
from pathlib import Path
sys.path.insert(0, {str(Path(_TOOLS_DIR))!r})
import bisect_workshop_determinism as bwd

for dep in ("dotadem", "heatel", "radovid"):
    manifest = (Path.cwd() / ".." / dep / "Cargo.toml").resolve()
    if not manifest.is_file():
        sys.stderr.write(f"failed to read {{manifest}}\\n")
        raise SystemExit(101)
state = Path("state.txt").read_text(encoding="utf-8").strip()
entries = {good_entries!r} if state == "good" else {bad_entries!r}
pin = os.environ["DOTAOSS_COVERAGE_PIN"]
dump_dir = os.environ.get("DOTAOSS_COVERAGE_DUMP_TAPE_DIR")
if dump_dir:
    Path(dump_dir).mkdir(parents=True, exist_ok=True)
    bwd.write_tape(Path(dump_dir) / f"{{pin}}.bin", entries)
if os.environ.get("DOTAOSS_COVERAGE_DUMP_TICK") is not None:
    t = int(os.environ["DOTAOSS_COVERAGE_DUMP_TICK"])
    print(f"COVERAGE_TICK_DUMP [{{pin}}:T] tick={{t}} state={{state}}")
    raise SystemExit(0)
raise SystemExit(0 if state == "good" else 101)
""",
                encoding="utf-8",
            )
            runner.chmod(0o755)

            out = io.StringIO()
            with redirect_stdout(out):
                rc = bcd.main(
                    [
                        "bisect",
                        "--repo",
                        str(repo),
                        "--good-rev",
                        c0,
                        "--bad-rev",
                        c1,
                        "--pin",
                        "objectives_all",
                        "--pin-file",
                        str(pin_path),
                        "--runner",
                        f"{sys.executable} {runner}",
                    ]
                )
            self.assertEqual(rc, 0, out.getvalue())
            self.assertIn(f"FIRST BAD COMMIT: {c1}", out.getvalue())
            self.assertIn("EXACT FIRST DIVERGENT TICK: T = 3", out.getvalue())
            leftovers = [p.name for p in base.iterdir() if p.name.startswith(".dotaoss-coverage-bisect-")]
            self.assertEqual(leftovers, [])
            self.assertEqual(_git(repo, "worktree", "list", "--porcelain").count("worktree "), 1)

    def test_p2_checkpoint_window_linear_scan_handles_non_monotonic_transient_divergence(self) -> None:
        """P2-3 regression: [good, BAD, good, BAD, BAD] must report the first bad checkpoint (tick 4), not tick 8."""
        ref_entries = [(100 + i, 1000 + i) for i in range(11)]
        cur_entries = list(ref_entries)
        # Transient divergence at tick 4 (checkpoint #2), reconverging at tick 6, diverging again at ticks 8 & 10.
        cur_entries[4] = (7777, 1004)
        cur_entries[8] = (8888, 1008)
        cur_entries[10] = (9999, 1010)
        manifest = _make_sample_manifest("heroes_00", ref_entries, interval=2)
        cur_tape = bwd.Tape(version=1, final_world_hash=cur_entries[-1][0], final_orders_hash=cur_entries[-1][1], entries=cur_entries)

        win = bcd.locate_checkpoint_window(manifest["pins"][0], cur_tape)
        self.assertFalse(win.identical_to_manifest)
        self.assertEqual(win.prev_good_checkpoint_tick, 2)
        self.assertEqual(win.first_bad_checkpoint_tick, 4)
        self.assertEqual(win.window_start_tick, 3)
        self.assertEqual(win.window_end_tick, 4)

    def test_committed_coverage_manifest_and_local_conformance_registration(self) -> None:
        repo_root = Path(_TOOLS_DIR).parent
        pin_path = repo_root / "tools" / "coverage_determinism_pins.json"
        doc = bcd.load_pin_manifest(pin_path)

        self.assertEqual(doc["schema_version"], 1)
        self.assertEqual(doc["checkpoint_interval"], 100)
        cov = doc["coverage"]
        self.assertEqual(cov["heroes_count"], 128)
        self.assertEqual(cov["heroes_cast_count"], 128)
        self.assertEqual(len(cov["heroes"]), 128)
        self.assertEqual(cov["items_bought_count"], 275)
        self.assertEqual(len(cov["items_bought"]), 275)
        self.assertGreaterEqual(cov["items_used_count"], 123)
        self.assertEqual(cov["neutral_artifacts_count"], 48)
        self.assertEqual(cov["neutral_enchantments_count"], 19)
        self.assertEqual(cov["objective_and_gameplay_items_count"], 17)
        self.assertEqual(cov["legacy_unbuyable_items_count"], 6)
        self.assertEqual(cov["retired_items_count"], 2)
        self.assertEqual(cov["objectives_count"], 28)

        names = [p["name"] for p in doc["pins"]]
        self.assertEqual(
            names,
            [*(f"heroes_{i:02d}" for i in range(16)), "heroes_overflow_00", "objectives_all"],
        )
        for entry in doc["pins"]:
            self.assertNotIn("coverage", entry, "redundant per-pin coverage block removed in R2")
            self.assertIsInstance(entry["seed"], int)
            self.assertGreater(entry["seed"], 0)
            bcd.parse_hex_u64(entry["final_world_hash"])
            bcd.parse_hex_u64(entry["final_orders_hash"])
            self.assertGreater(entry["final_tick"], 0)
            self.assertLessEqual(entry["final_tick"], entry["max_ticks"])
            self.assertGreater(entry["total_orders"], 0)
            prev_t = 0
            for cp in entry["checkpoints"]:
                self.assertGreater(cp["tick"], prev_t)
                prev_t = cp["tick"]
                bcd.parse_hex_u64(cp["world_hash"])
                bcd.parse_hex_u64(cp["orders_hash"])

        import test_groups  # noqa: PLC0415

        key = ("dotaoss_world", "test:coverage_determinism", "full_coverage_determinism_pins")
        self.assertNotIn(
            key,
            test_groups.LOCAL_CONFORMANCE,
            "full_coverage_determinism_pins runs in standard gate (game_determinism), not LOCAL_CONFORMANCE",
        )
        _, groups, _ = test_groups.load()
        det_group = next(g for g in groups if g.name == "game_determinism")
        cov_sel = next(s for s in det_group.selectors if s.target == "test:coverage_determinism")
        self.assertEqual(dict(cov_sel.env).get("DOTAOSS_COVERAGE_VERIFY"), "1")


class TestExtendedGateCoverageFlow(unittest.TestCase):
    """Test tools/extended_gate.sh coverage verification, env scrubbing, SKIP_COVERAGE, and RECORD_COVERAGE."""

    def setUp(self) -> None:
        tools_src = Path(_TOOLS_DIR)
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        root = Path(self._tmp.name)
        self.repo = root / "repo"
        (self.repo / "tools").mkdir(parents=True)
        (self.repo / "tools" / "extended_gate.sh").write_text(
            (tools_src / "extended_gate.sh").read_text(encoding="utf-8"),
            encoding="utf-8",
        )
        (self.repo / "tools" / "extended_gate.sh").chmod(0o755)
        (self.repo / "tools" / "coverage_determinism_pins.json").write_text(
            '{"schema_version":1,"pins":[]}\n',
            encoding="utf-8",
        )
        (self.repo / "tools" / "workshop_determinism_pin.json").write_text(
            '{"schema_version":1}\n',
            encoding="utf-8",
        )
        # Stub bisect_workshop_determinism.py fetch for testing SKIP_COVERAGE without SKIP_WORKSHOP
        (self.repo / "tools" / "bisect_workshop_determinism.py").write_text(
            "import sys\nprint('/tmp/fake-rad')\nprint('/tmp/fake-dire')\n",
            encoding="utf-8",
        )
        # Stub fuzz/fuzz.sh for testing release-profile ASan smoke without compiling nightly ASan
        (self.repo / "fuzz").mkdir(parents=True)
        (self.repo / "fuzz" / "fuzz.sh").write_text(
            """#!/usr/bin/env python3
import json, os, sys
with open(os.environ["EXT_TRACE"], "a", encoding="utf-8") as fh:
    fh.write(json.dumps({
        "tool": "fuzz.sh",
        "args": sys.argv[1:],
        "env": {
            "FUZZ_ASAN_PROFILE": os.environ.get("FUZZ_ASAN_PROFILE"),
            "NIGHTLY_TOOLCHAIN": os.environ.get("NIGHTLY_TOOLCHAIN"),
        },
    }) + "\\n")
print("INFO: Loaded 1 modules   (128 inline 8-bit counters): 128 [0x1, 0x2),")
print("#1\\tDONE   cov: 12 ft: 20 corp: 1/4b")
""",
            encoding="utf-8",
        )
        (self.repo / "fuzz" / "fuzz.sh").chmod(0o755)
        # Stub the Kani runner: its own flow is tested in test_kani_gate.py
        (self.repo / "tools" / "kani.sh").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        (self.repo / "tools" / "kani.sh").chmod(0o755)

        self.trace = root / "trace.jsonl"
        self.trace.touch()
        fake_bin = root / "bin"
        fake_bin.mkdir()
        fake_rustc = fake_bin / "rustc"
        fake_rustc.write_text("#!/bin/sh\necho 'rustc 1.99.0-nightly'\n", encoding="utf-8")
        fake_rustc.chmod(0o755)
        fake_cargo = fake_bin / "cargo"
        fake_cargo.write_text(
            """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

args = sys.argv[1:]
interesting = {
    k: v for k, v in os.environ.items()
    if k.startswith(("DOTAOSS_COVERAGE_", "DOTAOSS_WORKSHOP_"))
}
tok_path = os.environ.get("DOTAOSS_COVERAGE_RECORD_TOKEN")
tok_exists = bool(tok_path and Path(tok_path).is_file())
with open(os.environ["EXT_TRACE"], "a", encoding="utf-8") as fh:
    fh.write(json.dumps({"args": args, "env": interesting, "token_exists": tok_exists}) + "\\n")

if "coverage_determinism" in args:
    if os.environ.get("FAKE_COV_OMIT_SENTINEL") == "1":
        print("test full_coverage_determinism_pins ... ok")
        sys.exit(0)
    if os.environ.get("DOTAOSS_COVERAGE_RECORD_PIN") == "1":
        if not tok_exists:
            sys.exit(101)
        Path(tok_path).unlink()
        print("COVERAGE-PINS-RECORDED 0x1122334455667788")
        sys.exit(0)
    print("COVERAGE-PINS-VERIFIED 0x1122334455667788")
    sys.exit(0)
if "workshop_determinism" in args:
    print("WORKSHOP-PIN-VERIFIED 0x8877665544332211")
    sys.exit(0)
sys.exit(0)
""",
            encoding="utf-8",
        )
        fake_cargo.chmod(0o755)
        clean = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(
                (
                    "DOTAOSS_COVERAGE_",
                    "DOTAOSS_WORKSHOP_",
                    "DOTAOSS_TEST_DEM_DIR",
                    "SKIP_",
                    "RECORD",
                    "EXTENDED_",
                    "FAKE_COV_",
                )
            )
        }
        self.env = clean | {
            "PATH": f"{fake_bin}{os.pathsep}{os.environ['PATH']}",
            "EXT_TRACE": str(self.trace),
            "NIGHTLY_TOOLCHAIN": "nightly-fake",
        }

    def _run(self, **extra: str) -> subprocess.CompletedProcess[str]:
        self.trace.write_text("", encoding="utf-8")
        return subprocess.run(
            ["bash", "tools/extended_gate.sh"],
            cwd=self.repo,
            env=self.env | extra,
            capture_output=True,
            text=True,
            check=False,
        )

    def _trace_entries(self) -> list[dict]:
        return [json.loads(line) for line in self.trace.read_text(encoding="utf-8").splitlines() if line.strip()]

    def test_verify_scrubs_debug_and_record_env_vars_and_enforces_sentinel(self) -> None:
        res = self._run(
            EXTENDED_ONLY="1",
            SKIP_WORKSHOP="1",
            DOTAOSS_COVERAGE_RECORD_PIN="1",
            DOTAOSS_COVERAGE_RECORD_TOKEN="/tmp/leaked_tok",
            DOTAOSS_COVERAGE_PIN="heroes_00",
            DOTAOSS_COVERAGE_DUMP_TICK="10",
            DOTAOSS_COVERAGE_STOP_AFTER_DUMP="1",
            DOTAOSS_COVERAGE_DUMP_TAPE_DIR="/tmp/leaked_dump",
        )
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertIn("EXTENDED-GATE-OK (skipped: workshop)", res.stdout)
        self.assertNotIn("\nEXTENDED-GATE-OK\n", res.stdout)

        cov_calls = [e for e in self._trace_entries() if "coverage_determinism" in e["args"]]
        self.assertEqual(len(cov_calls), 1)
        self.assertNotIn("--ignored", cov_calls[0]["args"])
        cov_env = cov_calls[0]["env"]
        for forbidden in (
            "DOTAOSS_COVERAGE_RECORD_PIN",
            "DOTAOSS_COVERAGE_RECORD_TOKEN",
            "DOTAOSS_COVERAGE_PIN",
            "DOTAOSS_COVERAGE_DUMP_TICK",
            "DOTAOSS_COVERAGE_STOP_AFTER_DUMP",
            "DOTAOSS_COVERAGE_DUMP_TAPE_DIR",
            "DOTAOSS_COVERAGE_TAPE_DIR",
        ):
            self.assertNotIn(forbidden, cov_env)
        self.assertEqual(cov_env["DOTAOSS_COVERAGE_VERIFY"], "1")
        self.assertEqual(
            cov_env["DOTAOSS_COVERAGE_PIN_FILE"],
            str((self.repo / "tools" / "coverage_determinism_pins.json").resolve()),
        )

        # Missing COVERAGE-PINS-VERIFIED sentinel MUST fail even if cargo exits 0!
        res_no_sentinel = self._run(
            EXTENDED_ONLY="1",
            SKIP_WORKSHOP="1",
            FAKE_COV_OMIT_SENTINEL="1",
        )
        self.assertNotEqual(res_no_sentinel.returncode, 0)
        self.assertIn("EXTENDED-GATE-FAIL coverage-determinism", res_no_sentinel.stderr)

    def test_skip_coverage_qualifies_output_and_never_prints_plain_ok(self) -> None:
        # Skipping coverage only (workshop runs): qualified as (skipped: coverage)
        res_cov_only = self._run(EXTENDED_ONLY="1", SKIP_COVERAGE="1")
        self.assertEqual(res_cov_only.returncode, 0, res_cov_only.stdout + res_cov_only.stderr)
        self.assertEqual(res_cov_only.stdout.strip().splitlines()[-1], "EXTENDED-GATE-OK (skipped: coverage)")

        # Skipping both: qualified as (skipped: coverage, workshop)
        res_both = self._run(EXTENDED_ONLY="1", SKIP_COVERAGE="1", SKIP_WORKSHOP="1")
        self.assertEqual(res_both.returncode, 0, res_both.stdout + res_both.stderr)
        self.assertEqual(res_both.stdout.strip().splitlines()[-1], "EXTENDED-GATE-OK (skipped: coverage, workshop)")

        # Running both on default pins: plain EXTENDED-GATE-OK!
        res_full = self._run(EXTENDED_ONLY="1")
        self.assertEqual(res_full.returncode, 0, res_full.stdout + res_full.stderr)
        self.assertEqual(res_full.stdout.strip().splitlines()[-1], "EXTENDED-GATE-OK")

    def test_custom_coverage_pin_qualifies_output(self) -> None:
        custom_pin = self.repo / "custom_cov.json"
        custom_pin.write_text('{"schema_version":1,"pins":[]}\n', encoding="utf-8")
        res = self._run(
            EXTENDED_ONLY="1",
            DOTAOSS_COVERAGE_PIN_FILE=str(custom_pin),
        )
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual(res.stdout.strip().splitlines()[-1], "EXTENDED-GATE-OK (custom pin)")

    def test_record_coverage_prints_recorded_never_ok_and_rejects_dual_record(self) -> None:
        res_rec = self._run(
            RECORD_COVERAGE="1",
            DOTAOSS_COVERAGE_PIN="heroes_00",
            DOTAOSS_COVERAGE_DUMP_TICK="5",
        )
        self.assertEqual(res_rec.returncode, 0, res_rec.stdout + res_rec.stderr)
        self.assertIn("EXTENDED-GATE-RECORDED", res_rec.stdout)
        self.assertNotIn("EXTENDED-GATE-OK", res_rec.stdout)

        cov_calls = [e for e in self._trace_entries() if "coverage_determinism" in e["args"]]
        self.assertEqual(len(cov_calls), 1)
        self.assertEqual(cov_calls[0]["env"]["DOTAOSS_COVERAGE_RECORD_PIN"], "1")
        self.assertTrue(cov_calls[0]["token_exists"])
        self.assertNotIn("DOTAOSS_COVERAGE_PIN", cov_calls[0]["env"])
        self.assertNotIn("DOTAOSS_COVERAGE_DUMP_TICK", cov_calls[0]["env"])

        res_dual = self._run(RECORD="1", RECORD_COVERAGE="1")
        self.assertNotEqual(res_dual.returncode, 0)
        self.assertIn("EXTENDED-GATE-FAIL record-mode", res_dual.stderr)

    def test_verify_runs_bench_profile_dummy_digests_and_release_asan_fuzz_smoke(self) -> None:
        res = self._run(EXTENDED_ONLY="1", SKIP_COVERAGE="1", SKIP_WORKSHOP="1")
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        entries = self._trace_entries()
        bench_calls = [e for e in entries if e.get("args", [])[:2] == ["bench", "-q"]]
        self.assertEqual(len(bench_calls), 1, entries)
        self.assertIn("--bench", bench_calls[0]["args"])
        self.assertIn("dummy", bench_calls[0]["args"])
        self.assertIn("--test", bench_calls[0]["args"])

        asan_calls = [e for e in entries if e.get("tool") == "fuzz.sh"]
        self.assertEqual(len(asan_calls), 1, entries)
        self.assertEqual(asan_calls[0]["args"], ["asan", "preamble_decode", "-runs=1"])
        self.assertEqual(asan_calls[0]["env"]["FUZZ_ASAN_PROFILE"], "release")

        res_skip = self._run(EXTENDED_ONLY="1", SKIP_FUZZ_ASAN="1", SKIP_COVERAGE="1", SKIP_WORKSHOP="1")
        self.assertEqual(res_skip.returncode, 0, res_skip.stdout + res_skip.stderr)
        self.assertEqual(
            res_skip.stdout.strip().splitlines()[-1],
            "EXTENDED-GATE-OK (skipped: fuzz-asan, coverage, workshop)",
        )


if __name__ == "__main__":
    unittest.main()
