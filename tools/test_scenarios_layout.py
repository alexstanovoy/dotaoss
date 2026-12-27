"""Unit tests for tools/scenarios_layout.py layout ratchet invariants."""

from pathlib import Path
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import scenarios_layout  # noqa: E402


class ScenariosLayoutTests(unittest.TestCase):
    def make_valid_tree(self) -> Path:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        # Core hero directories (2 heroes: one flat `abaddon`, one multi-file `batrider`)
        for slug in ("abaddon", "batrider", "zeus"):
            (root / "crates/dotaoss_core/src/heroes" / slug).mkdir(parents=True)

        tests = root / "crates/dotaoss_scenarios/tests"
        for domain in scenarios_layout.APPROVED_DOMAINS:
            (tests / domain).mkdir(parents=True)
            if domain != "heroes":
                (tests / domain / "main.rs").write_text("mod sample;\n")
                (tests / domain / "sample.rs").write_text("#[test]\nfn sample_passes() {}\n")

        # Flat hero + multi-file hero dir
        (tests / "heroes/abaddon.rs").write_text("#[test]\nfn abaddon_ok() {}\n")
        (tests / "heroes/batrider").mkdir()
        (tests / "heroes/batrider/mod.rs").write_text("mod firefly;\n")
        (tests / "heroes/batrider/firefly.rs").write_text("#[test]\nfn firefly_ok() {}\n")
        (tests / "heroes/zeus.rs").write_text("#[test]\nfn zeus_ok() {}\n")

        # Kit crates owning the heroes
        (root / "crates/kits/dotaoss_kit01/src").mkdir(parents=True)
        (root / "crates/kits/dotaoss_kit01/src/abaddon.rs").write_text("")
        (root / "crates/kits/dotaoss_kit01/src/batrider.rs").write_text("")
        (root / "crates/kits/dotaoss_kit02/src").mkdir(parents=True)
        (root / "crates/kits/dotaoss_kit02/src/zeus.rs").write_text("")

        targets = tests / "_targets"
        targets.mkdir()
        (targets / "heroes_k01.rs").write_text(
            '#[path = "../heroes/abaddon.rs"]\nmod abaddon;\n'
            '#[path = "../heroes/batrider/mod.rs"]\nmod batrider;\n'
        )
        (targets / "heroes_k02.rs").write_text(
            '#[path = "../heroes/zeus.rs"]\nmod zeus;\n'
        )
        return root

    def test_valid_layout_passes(self):
        root = self.make_valid_tree()
        self.assertEqual(scenarios_layout.check(root), [])

    def test_loose_root_file_and_unapproved_dir_rejected(self):
        root = self.make_valid_tree()
        tests = root / "crates/dotaoss_scenarios/tests"
        (tests / "stray.rs").write_text("#[test]\nfn x() {}\n")
        (tests / "draft_modes").mkdir()
        issues = scenarios_layout.check(root)
        self.assertTrue(any("tests/stray.rs: loose file" in p for p in issues), issues)
        self.assertTrue(any("tests/draft_modes/: unapproved top-level directory" in p for p in issues), issues)

    def test_grab_bag_filenames_banned(self):
        root = self.make_valid_tree()
        tests = root / "crates/dotaoss_scenarios/tests"
        (tests / "combat/main.rs").write_text("mod sample;\nmod known_red_foo;\n")
        (tests / "combat/known_red_foo.rs").write_text("#[test]\nfn x() {}\n")
        issues = scenarios_layout.check(root)
        self.assertTrue(any("known_red_foo.rs" in p and "banned" in p for p in issues), issues)

    def test_hero_slug_bijection_catches_missing_and_stray(self):
        root = self.make_valid_tree()
        (root / "crates/dotaoss_core/src/heroes/axe").mkdir()
        (root / "crates/dotaoss_scenarios/tests/heroes/fiend.rs").write_text("#[test]\nfn x() {}\n")
        issues = scenarios_layout.check(root)
        self.assertTrue(any("missing scenario suite for core hero `axe`" in p for p in issues), issues)
        self.assertTrue(any("stray hero suite" in p and "fiend" in p for p in issues), issues)

    def test_shard_partition_and_orphan_files_enforced(self):
        root = self.make_valid_tree()
        tests = root / "crates/dotaoss_scenarios/tests"
        # Put zeus in wrong kit shard + add orphan in batrider/ and items/
        (tests / "_targets/heroes_k01.rs").write_text(
            '#[path = "../heroes/abaddon.rs"]\nmod abaddon;\n'
            '#[path = "../heroes/batrider/mod.rs"]\nmod batrider;\n'
            '#[path = "../heroes/zeus.rs"]\nmod zeus;\n'
        )
        (tests / "_targets/heroes_k02.rs").write_text("")
        (tests / "heroes/batrider/orphan.rs").write_text("#[test]\nfn o() {}\n")
        (tests / "items/orphan.rs").write_text("#[test]\nfn o() {}\n")
        issues = scenarios_layout.check(root)
        self.assertTrue(any("zeus" in p and "kit01" in p for p in issues), issues)
        self.assertTrue(any("heroes/batrider/orphan.rs: orphan file" in p for p in issues), issues)
        self.assertTrue(any("items/orphan.rs: orphan file" in p for p in issues), issues)

    def test_empty_test_module_and_dota_bug_quarantine_rejected(self):
        root = self.make_valid_tree()
        tests = root / "crates/dotaoss_scenarios/tests"
        (tests / "combat/sample.rs").write_text("fn helper_only() {}\n")
        (tests / "items/sample.rs").write_text(
            "#[test]\nfn a() { s.expect_dota_bug(\"a\", \"x\"); }\n"
            "#[test]\nfn b() { s.expect_dota_bug(\"b\", \"y\"); }\n"
        )
        issues = scenarios_layout.check(root)
        self.assertTrue(any("combat/sample.rs: empty test module" in p for p in issues), issues)
        self.assertTrue(any("items/sample.rs: quarantine file" in p for p in issues), issues)

    def test_this_repository_passes_scenarios_layout(self):
        self.assertEqual(scenarios_layout.check(), [])


if __name__ == "__main__":
    unittest.main()
