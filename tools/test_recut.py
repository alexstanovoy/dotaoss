"""Unit tests for `tools/recut/` nested kit-split tooling."""

from __future__ import annotations

import collections
from pathlib import Path
import re
import shutil
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
RECUT_DIR = TOOLS / "recut"
ROOT = TOOLS.parent
if str(RECUT_DIR) not in sys.path:
    sys.path.insert(0, str(RECUT_DIR))

import recut


class RecutToolingTests(unittest.TestCase):
    def test_partition_covers_all_128_heroes_and_matches_coverage_kit_buckets(self) -> None:
        crates = ROOT / "crates"
        systems = crates / "dotaoss_sim/src/game/systems"
        cov_src = (crates / "dotaoss_world/tests/coverage_determinism.rs").read_text(encoding="utf-8")
        groups, hero_to_kit, kit_names = recut.partition_heroes(
            crates, systems, num_kits=10, cov_test_src=cov_src
        )
        self.assertEqual(len(groups), 10)
        self.assertEqual(kit_names, tuple(f"kit{i:02d}" for i in range(1, 11)))
        self.assertEqual(len(hero_to_kit), 128)

        cov_buckets = re.findall(r'\("(kit\d{2})",\s*"(\w+)",\s*"(\w+)"\)', cov_src)
        self.assertEqual(len(cov_buckets), 10)
        for (kit, first, last), grp, name in zip(cov_buckets, groups, kit_names):
            self.assertEqual(kit, name)
            self.assertEqual(grp[0], first)
            self.assertEqual(grp[-1], last)
            kit_src = crates / f"kits/dotaoss_{kit}/src"
            self.assertTrue(kit_src.is_dir(), f"missing nested kit crate {kit_src}")
            for hero in grp:
                expected_file = "fiend.rs" if hero == "shadow_fiend" else f"{hero}.rs"
                self.assertTrue((kit_src / expected_file).is_file(), f"missing {kit_src / expected_file}")

    def test_partition_is_invariant_to_hero_file_line_count_changes(self) -> None:
        crates = ROOT / "crates"
        systems = crates / "dotaoss_sim/src/game/systems"
        cov_src = (crates / "dotaoss_world/tests/coverage_determinism.rs").read_text(encoding="utf-8")
        base_groups, base_map, base_kits = recut.partition_heroes(
            crates, systems, num_kits=10, cov_test_src=cov_src
        )

        with tempfile.TemporaryDirectory() as tmp:
            tmp_systems = Path(tmp) / "systems"
            shutil.copytree(systems, tmp_systems)
            abaddon = tmp_systems / "abaddon.rs"
            abaddon.write_text(
                abaddon.read_text(encoding="utf-8") + ("\n// extra comment line\n" * 100),
                encoding="utf-8",
            )
            after_groups, after_map, after_kits = recut.partition_heroes(
                crates, tmp_systems, num_kits=10, cov_test_src=cov_src
            )
            self.assertEqual(after_groups, base_groups)
            self.assertEqual(after_map, base_map)
            self.assertEqual(after_kits, base_kits)

    def test_replace_once_fails_loudly_on_zero_or_multiple_matches(self) -> None:
        self.assertEqual(recut.replace_once("a b c", "b", "B", "single"), "a B c")
        with self.assertRaises(SystemExit):
            recut.replace_once("a b c", "missing", "X", "missing")
        with self.assertRaises(SystemExit):
            recut.replace_once("a b b", "b", "B", "duplicate")

    def test_collect_rust_test_names_finds_troll_warlord_inline_test_and_enforces_parity(self) -> None:
        troll = ROOT / "crates/dotaoss_world/src/game/tests/moved_inline/troll_warlord.rs"
        found = recut.collect_rust_test_names([troll])
        self.assertIn("whirling_axes_hashes_debuff_delta_inline_like_base", found)
        with self.assertRaises(SystemExit):
            recut.assert_test_names_preserved(found, collections.Counter(), "missing-test")

    def test_scenario_hero_module_collector_keeps_single_file_heroes(self) -> None:
        sc_dir = ROOT / "crates/dotaoss_scenarios"
        mods = recut.collect_scenario_hero_modules(sc_dir)
        for single_file in ("earthshaker", "jakiro", "wraith_king"):
            self.assertIn(single_file, mods)
            self.assertEqual(mods[single_file], f"{single_file}.rs")

        declared: set[str] = set()
        for i in range(1, 11):
            text = (sc_dir / f"tests/_targets/heroes_k{i:02d}.rs").read_text(encoding="utf-8")
            declared.update(re.findall(r"^mod (\w+);", text, re.M))
        self.assertEqual(declared, set(mods))

    def test_import_pruner_drops_unused_and_keeps_used_and_aliased(self) -> None:
        src = (
            "use foo::{Alpha, Beta as B, Gamma};\n"
            "use unused_crate::Nothing;\n"
            "pub use kept_pub::Exported;\n"
            "fn work(x: Alpha) -> B { B::from(x) }\n"
        )
        pruned = recut.prune_unused_imports(src, keep_pub_use=True)
        self.assertIn("use foo::{Alpha, Beta as B};", pruned)
        self.assertNotIn("Gamma", pruned)
        self.assertNotIn("unused_crate", pruned)
        self.assertIn("pub use kept_pub::Exported;", pruned)

    def test_recut_scripts_respect_nested_kit_paths_and_zero_prototype_shortcuts(self) -> None:
        recut_src = (RECUT_DIR / "recut.py").read_text(encoding="utf-8")
        move_src = (RECUT_DIR / "move_tests.py").read_text(encoding="utf-8")
        macro_src = (RECUT_DIR / "kit_macro.rs").read_text(encoding="utf-8")

        for forbidden in ("#![allow(warnings)]", "OnceLock", ".init_array", "dotaoss_kits_k", "dotaoss_match"):
            self.assertNotIn(forbidden, recut_src, f"forbidden prototype shortcut `{forbidden}` in recut.py")
            self.assertNotIn(forbidden, move_src, f"forbidden prototype shortcut `{forbidden}` in move_tests.py")
            self.assertNotIn(forbidden, macro_src, f"forbidden prototype shortcut `{forbidden}` in kit_macro.rs")

        self.assertIn("crates/kits/*", recut_src)
        self.assertIn("crates/kits/dotaoss_", recut_src)
        self.assertIn("dotaoss_sim", recut_src)


if __name__ == "__main__":
    unittest.main()
