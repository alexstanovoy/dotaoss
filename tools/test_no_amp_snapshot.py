"""Unit tests for tools/no_amp_snapshot.py."""
from __future__ import annotations

import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import no_amp_snapshot as ratchet


class NoAmpSnapshotTests(unittest.TestCase):
    def _make_tree(self, root: Path, world_src: str, core_src: str = "", flags_src: str = "") -> None:
        wdir = root / "crates" / "dotaoss_world" / "src" / "game" / "systems"
        wdir.mkdir(parents=True)
        (wdir / "hero.rs").write_text(world_src, encoding="utf-8")
        if flags_src:
            fdir = wdir / "modifiers"
            fdir.mkdir(parents=True)
            (fdir / "flags.rs").write_text(flags_src, encoding="utf-8")
        if core_src:
            cdir = root / "crates" / "dotaoss_core" / "src"
            cdir.mkdir(parents=True)
            (cdir / "modifier.rs").write_text(core_src, encoding="utf-8")

    def test_measure_tree_ignores_comments_tests_and_flags_rs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._make_tree(
                root,
                world_src="""
struct State {
    spell_amp_bp: i32,
    // commented_amp_bp: i32,
}
fn tick() {
    if u.broken(x) && t.is_multiple_of(8) {
        let r = widened_of(u, 300);
        let r2 = widened_units_of(u, 300);
    }
}
fn widened_of() {}
#[cfg(test)]
mod tests {
    struct T { amp_bp: i32 }
    fn t() { u.broken(x); t.is_multiple_of(8); widened_of(u, 1); }
}
""",
                core_src="pub struct Payload { pub amp_bp: i32 }\n",
                flags_src="pub fn gate() { u.broken(x); }\n",
            )
            counts, _ = ratchet.measure_tree(root)
            self.assertEqual(
                counts,
                {
                    "stored_amp_bp": 2,
                    "raw_broken": 1,
                    "hand_beat_is_multiple_of": 1,
                    "raw_widened_of": 2,
                },
            )

    def test_check_ceilings_rejects_any_rise(self) -> None:
        caps = {"stored_amp_bp": 2, "raw_broken": 1, "hand_beat_is_multiple_of": 1, "raw_widened_of": 2}
        self.assertEqual(ratchet.check_ceilings(caps, caps), [])
        raised = dict(caps, raw_broken=2)
        probs = ratchet.check_ceilings(raised, caps)
        self.assertEqual(len(probs), 1)
        self.assertIn("raw_broken: 2 exceeds ceiling 1", probs[0])

    def test_shrink_rewrites_ceilings_downward_and_refuses_to_raise(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._make_tree(root, world_src="fn ok() {}\n")
            script_copy = root / "no_amp_snapshot_copy.py"
            shutil.copy2(Path(ratchet.__file__), script_copy)

            rc = ratchet.main(["--root", str(root), "--shrink", "--script-path", str(script_copy)])
            self.assertEqual(rc, 0)
            text = script_copy.read_text(encoding="utf-8")
            self.assertIn('"stored_amp_bp": 0,', text)
            self.assertIn('"raw_broken": 0,', text)
            self.assertIn('"hand_beat_is_multiple_of": 0,', text)
            self.assertIn('"raw_widened_of": 0,', text)

    def test_cfg_test_field_const_and_impl_do_not_hide_production_code_or_ufcs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._make_tree(
                root,
                world_src="""
#[cfg(test)]
pub(crate) const TEST_ONLY: u32 = 1;

pub struct PugnaState {
    #[cfg(test)]
    pub oblivion_charges: [u8; 0],
    pub spell_amp_bp: i32,
}

#[cfg(test)]
impl PugnaState {
    fn hidden_in_test() {
        let _ = u.broken(1);
        let _ = widened_of(u, 2);
        let _ = 6u32.is_multiple_of(3);
        let _amp_bp: i32 = 0;
    }
}

impl PugnaState {
    pub fn prod_below_cfg_test_field(&self) -> bool {
        let a = m.broken(1);
        let b = Modifier::broken(m, 2);
        let c = widened_of(1, 2) > 0;
        let d = 7u32.is_multiple_of(3);
        let e = u32::is_multiple_of(9, 3);
        let f = usize::is_multiple_of(12, 4);
        a && b && c && d && e && f
    }
}
""",
            )
            counts, _ = ratchet.measure_tree(root)
            self.assertEqual(
                counts,
                {
                    "stored_amp_bp": 1,
                    "raw_broken": 2,
                    "hand_beat_is_multiple_of": 3,
                    "raw_widened_of": 1,
                },
            )
            # Mutating above ceilings must fail loudly.
            probs = ratchet.check_ceilings(
                counts,
                {
                    "stored_amp_bp": 0,
                    "raw_broken": 1,
                    "hand_beat_is_multiple_of": 2,
                    "raw_widened_of": 0,
                },
            )
            self.assertEqual(len(probs), 4)

    def test_an_allowed_line_leaves_the_count_and_only_that_line(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._make_tree(root, world_src="struct S {\n    kept_amp_bp: i32,\n    spell_amp_bp: i32,\n}\n")
            hero = "crates/dotaoss_world/src/game/systems/hero.rs"
            allowed = (ratchet.Allowed("stored_amp_bp", hero, "kept_amp_bp: i32,", "a reason"),)
            self.assertEqual(ratchet.measure_tree(root, ())[0]["stored_amp_bp"], 2)
            self.assertEqual(ratchet.measure_tree(root, allowed)[0]["stored_amp_bp"], 1)
            other_metric = (allowed[0]._replace(metric="raw_broken"),)
            self.assertEqual(ratchet.measure_tree(root, other_metric)[0]["stored_amp_bp"], 2)
            self.assertEqual(ratchet.stale_allowances(root, allowed), [])

    def test_an_allowance_whose_line_is_gone_or_doubled_fails(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            twice = "struct A { \n    amp_bp: i32,\n}\nstruct B {\n    amp_bp: i32,\n}\n// gone_amp_bp: i32,\n"
            self._make_tree(root, world_src=twice)
            hero = "crates/dotaoss_world/src/game/systems/hero.rs"
            for line, times in (("gone_amp_bp: i32,", 0), ("amp_bp: i32,", 2)):
                entry = ratchet.Allowed("stored_amp_bp", hero, line, "a reason")
                problems = ratchet.stale_allowances(root, (entry,))
                self.assertEqual(len(problems), 1, line)
                self.assertIn(f"allowed line found {times} times, not once: {hero}: {line}", problems[0])

    def test_every_allowance_of_the_repo_names_one_line_and_says_why(self) -> None:
        self.assertEqual(ratchet.stale_allowances(), [])
        for entry in ratchet.ALLOWED:
            self.assertIn(entry.metric, ratchet.CEILINGS)
            self.assertTrue(entry.reason, entry.line)

    def test_live_repo_passes_committed_ceilings(self) -> None:
        counts, _ = ratchet.measure_tree(ratchet.ROOT)
        self.assertEqual(ratchet.check_ceilings(counts, ratchet.CEILINGS), [])


if __name__ == "__main__":
    unittest.main()
