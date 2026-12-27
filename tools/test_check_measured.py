"""Unit tests for `tools/check_measured.py` (`measured!` scenario provenance gate)."""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import baseline_guard  # noqa: E402
import check_measured  # noqa: E402


def _init_git_repo(root: Path) -> None:
    subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.name", "Test"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.email", "test@example.com"], check=True)


def _git_commit_all(root: Path, msg: str) -> None:
    subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", msg], check=True)


class CheckMeasuredTests(unittest.TestCase):
    def test_repo_measured_constants_all_verify(self):
        problems, count = check_measured.check()
        self.assertEqual(problems, [])
        self.assertEqual(count, 354)

    def test_missing_live_scenario_fails_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            data_file.parent.mkdir(parents=True)
            data_file.write_text(
                'measured! {\n'
                '    pub BOGUS_CONST: i32 = 42,\n'
                '    live = "crates/dotaoss_scenarios/tests/does_not_exist.rs::check",\n'
                '}\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 1)
            self.assertEqual(len(problems), 1)
            self.assertIn("missing live scenario", problems[0])
            self.assertIn("BOGUS_CONST", problems[0])

    def test_missing_symbol_in_existing_scenario_fails_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            scenario = root / "crates/dotaoss_scenarios/tests/combat/attacks.rs"
            data_file.parent.mkdir(parents=True)
            scenario.parent.mkdir(parents=True)
            scenario.write_text(
                "// fn ghost_test() {}\n#[test]\nfn real_test() {}\n",
                encoding="utf-8",
            )
            data_file.write_text(
                'measured! {\n'
                '    pub OK_CONST: i32 = 1,\n'
                '    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs::real_test",\n'
                '}\n'
                'measured! {\n'
                '    pub BAD_FN: i32 = 2,\n'
                '    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs::ghost_test",\n'
                '}\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 2)
            self.assertEqual(len(problems), 1)
            self.assertIn("ghost_test", problems[0])

    def test_non_test_paths_like_readme_and_rules_rs_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            readme = root / "README.md"
            rules_rs = root / "crates/dotaoss_core/src/rules.rs"
            for p in (data_file, readme, rules_rs):
                p.parent.mkdir(parents=True, exist_ok=True)
            readme.write_text("# readme\n", encoding="utf-8")
            rules_rs.write_text("pub fn helper() {}\n", encoding="utf-8")
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "README.md" }\n'
                'measured! { pub B: i32 = 2, live = "crates/dotaoss_core/src/rules.rs::helper" }\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 2)
            self.assertEqual(len(problems), 2)
            self.assertTrue(any("README.md" in p for p in problems), problems)
            self.assertTrue(any("rules.rs" in p for p in problems), problems)

    def test_all_macro_delimiters_are_checked_in_data_and_rejected_outside(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            core_file = root / "crates/dotaoss_core/src/rules.rs"
            world_file = root / "crates/dotaoss_world/src/lib.rs"
            scenario = root / "crates/dotaoss_scenarios/tests/ok.rs"
            for p in (data_file, core_file, world_file, scenario):
                p.parent.mkdir(parents=True, exist_ok=True)
            scenario.write_text("#[test]\nfn ok() {}\n", encoding="utf-8")
            data_file.write_text(
                'measured!(pub PAREN_BAD: i32 = 1, live = "crates/dotaoss_scenarios/tests/nonexistent.rs::ok");\n'
                'measured![pub BRACKET_OK: i32 = 2, live = "crates/dotaoss_scenarios/tests/ok.rs::ok"];\n',
                encoding="utf-8",
            )
            core_file.write_text(
                'dotaoss_data::measured!(pub LEAK_PAREN: i32 = 9, live = "crates/dotaoss_scenarios/tests/ok.rs::ok");\n',
                encoding="utf-8",
            )
            world_file.write_text(
                'dotaoss_data::measured![pub LEAK_BRACKET: i32 = 9, live = "crates/dotaoss_scenarios/tests/ok.rs::ok"];\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 2)
            self.assertTrue(any("PAREN_BAD" in p and "missing live scenario" in p for p in problems), problems)
            self.assertTrue(any("LEAK_PAREN" in p and "only allowed inside" in p for p in problems), problems)
            self.assertTrue(any("LEAK_BRACKET" in p and "only allowed inside" in p for p in problems), problems)

    def test_bare_numeric_const_in_hand_written_data_files_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rules_data = root / "crates/dotaoss_data/src/rules_data.rs"
            scenario = root / "crates/dotaoss_core/tests/dota_turns.rs"
            for p in (rules_data, scenario):
                p.parent.mkdir(parents=True, exist_ok=True)
            scenario.write_text("#[test]\nfn ok() {}\n", encoding="utf-8")
            rules_data.write_text(
                'pub const HERO_BOUND: i32 = crate::engine_constants::HULL_HERO.1;\n'
                'pub const MELEE_HP: i32 = MELEE_DATA.first("StatusHealth").int();\n'
                'pub const ZZ_RADIUS: i32 = 777;\n'
                'pub const ZZ_BRACED: i32 = { 888 };\n'
                'const _: () = assert!(HERO_BOUND == 24);\n'
                'measured! { pub OK: i32 = 5, live = "crates/dotaoss_core/tests/dota_turns.rs::ok" }\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 1)
            self.assertEqual(len(problems), 2, problems)
            self.assertTrue(any("ZZ_RADIUS" in p for p in problems), problems)
            self.assertTrue(any("ZZ_BRACED" in p for p in problems), problems)

    def test_new_file_only_citation_without_fn_name_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            scenario = root / "crates/dotaoss_scenarios/tests/combat/attacks.rs"
            for p in (data_file, scenario):
                p.parent.mkdir(parents=True, exist_ok=True)
            scenario.write_text("#[test]\nfn ok() {}\n", encoding="utf-8")
            data_file.write_text(
                'measured! {\n'
                '    pub NEW_FILE_ONLY: i32 = 10,\n'
                '    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",\n'
                '}\n',
                encoding="utf-8",
            )
            problems, count = check_measured.check(root, enforce_base=False)
            self.assertEqual(count, 1)
            self.assertEqual(len(problems), 1)
            self.assertIn("NEW_FILE_ONLY", problems[0])
            self.assertIn("<fn_name>", problems[0])

    def test_file_only_baseline_enforces_bootstrap_and_post_merge_subset(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_git_repo(root)
            scenario = root / "crates/dotaoss_scenarios/tests/combat/attacks.rs"
            data_file = root / "crates/dotaoss_data/src/measured.rs"
            bl_file = root / "tools/measured_file_only.tsv"
            for p in (scenario, data_file, bl_file):
                p.parent.mkdir(parents=True, exist_ok=True)
            scenario.write_text("#[test]\nfn ok() {}\n", encoding="utf-8")
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n'
                'measured! { pub B: i32 = 2, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n',
                encoding="utf-8",
            )
            # Commit initial base WITHOUT tools/measured_file_only.tsv (bootstrap simulation).
            _git_commit_all(root, "base without baseline")
            subprocess.run(["git", "-C", str(root), "branch", "-M", "main"], check=True)
            initial_entries = {
                ("crates/dotaoss_data/src/measured.rs", "A", "crates/dotaoss_scenarios/tests/combat/attacks.rs"),
                ("crates/dotaoss_data/src/measured.rs", "B", "crates/dotaoss_scenarios/tests/combat/attacks.rs"),
            }
            bl_file.write_text(check_measured.format_file_only_baseline(initial_entries), encoding="utf-8")
            pin = baseline_guard.canonical_digest(check_measured._canonical_file_only_lines(initial_entries))

            # Exact bootstrap pin passes.
            problems, _ = check_measured.check(root, bootstrap_pin=pin, git_ref="main")
            self.assertEqual(problems, [])

            # Swapping B -> C during bootstrap fails the bootstrap pin.
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n'
                'measured! { pub C: i32 = 3, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n',
                encoding="utf-8",
            )
            swapped = {
                ("crates/dotaoss_data/src/measured.rs", "A", "crates/dotaoss_scenarios/tests/combat/attacks.rs"),
                ("crates/dotaoss_data/src/measured.rs", "C", "crates/dotaoss_scenarios/tests/combat/attacks.rs"),
            }
            bl_file.write_text(check_measured.format_file_only_baseline(swapped), encoding="utf-8")
            problems, _ = check_measured.check(root, bootstrap_pin=pin, git_ref="main")
            self.assertTrue(any("bootstrap baseline" in p for p in problems), problems)

            # Now commit initial_entries onto `main` (post-merge simulation).
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n'
                'measured! { pub B: i32 = 2, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n',
                encoding="utf-8",
            )
            bl_file.write_text(check_measured.format_file_only_baseline(initial_entries), encoding="utf-8")
            _git_commit_all(root, "merge baseline onto main")

            # Post-merge shrink (upgrading B to ::ok and dropping B from baseline) PASSES.
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n'
                'measured! { pub B: i32 = 2, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs::ok" }\n',
                encoding="utf-8",
            )
            shrunk = {
                ("crates/dotaoss_data/src/measured.rs", "A", "crates/dotaoss_scenarios/tests/combat/attacks.rs"),
            }
            bl_file.write_text(check_measured.format_file_only_baseline(shrunk), encoding="utf-8")
            problems, _ = check_measured.check(root, git_ref="main")
            self.assertEqual(problems, [])

            # Post-merge 1-for-1 swap (drop B, add C) FAILS.
            data_file.write_text(
                'measured! { pub A: i32 = 1, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n'
                'measured! { pub C: i32 = 3, live = "crates/dotaoss_scenarios/tests/combat/attacks.rs" }\n',
                encoding="utf-8",
            )
            bl_file.write_text(check_measured.format_file_only_baseline(swapped), encoding="utf-8")
            problems, _ = check_measured.check(root, git_ref="main")
            self.assertTrue(any("not in the reviewed base" in p and "C" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
