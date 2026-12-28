"""Unit and live-repo verification tests for the seam codemods under tools/codemods/."""

from __future__ import annotations

import io
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS / "codemods"))

import effect_policies  # noqa: E402
import hit_credit  # noqa: E402
import order_seam  # noqa: E402
import split_item_waves  # noqa: E402


class EffectPoliciesCodemodTests(unittest.TestCase):
    def test_live_repo_passes_check(self) -> None:
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = effect_policies.main(["--check"])
        self.assertEqual(rc, 0, buf.getvalue())

    def test_check_fails_when_devour_stack_policy_drifts(self) -> None:
        doom_path = effect_policies.CORE_SRC / "heroes/doom_bringer/definition.rs"
        original = doom_path.read_text(encoding="utf-8")
        self.assertIn('"modifier_doom_bringer_devour"', original)

        idx = original.index('"modifier_doom_bringer_devour"')
        mutated = (
            original[:idx]
            + original[idx:].replace("StackPolicy::Multiple", "StackPolicy::Replace", 1)
        )
        self.assertNotEqual(mutated, original)

        changed, fixed, errors = effect_policies.process_text(
            mutated, False, "doom_bringer/definition.rs"
        )
        self.assertTrue(changed)
        self.assertTrue(
            any(
                "modifier_doom_bringer_devour" in err and "StackPolicy::Multiple" in err
                for err in errors
            ),
            errors,
        )
        # Re-checking the rewritten text succeeds cleanly.
        changed_after, _, errors_after = effect_policies.process_text(
            fixed, False, "doom_bringer/definition.rs"
        )
        self.assertFalse(changed_after)
        self.assertEqual(errors_after, [])

    def test_check_fails_when_traced_clock_drifts(self) -> None:
        effect_path = effect_policies.CORE_SRC / "effect.rs"
        original = effect_path.read_text(encoding="utf-8")

        idx_inv = original.index('"modifier_fountain_invulnerability"')
        mutated_inv = (
            original[:idx_inv]
            + original[idx_inv:].replace("Clock::Endless", "Clock::Timed", 1)
        )
        changed, _, errors = effect_policies.process_text(mutated_inv, True, "effect.rs")
        self.assertTrue(changed)
        self.assertTrue(
            any(
                "modifier_fountain_invulnerability" in err and "Clock::Endless" in err
                for err in errors
            ),
            errors,
        )

        idx_aura = original.index('"modifier_fountain_aura_buff"')
        mutated_aura = (
            original[:idx_aura]
            + original[idx_aura:].replace("Ticks::new(90)", "Ticks::new(15)", 1)
        )
        changed2, _, errors2 = effect_policies.process_text(mutated_aura, True, "effect.rs")
        self.assertTrue(changed2)
        self.assertTrue(
            any(
                "modifier_fountain_aura_buff" in err and "Ticks::new(90)" in err
                for err in errors2
            ),
            errors2,
        )

    def test_legacy_row_migrates_with_authoritative_policy(self) -> None:
        sample = (
            "const EFFECTS: &[EffectDef] = &[\n"
            '    buff(1, "modifier_doom_bringer_devour"),\n'
            '    buff(2, "modifier_silencer_glaives_of_wisdom_buff_counter"),\n'
            "];\n"
        )
        changed, migrated, errors = effect_policies.process_text(sample, False, "sample.rs")
        self.assertTrue(changed)
        self.assertEqual(len(errors), 2)
        devour_row, glaives_row = migrated.split('"modifier_silencer_glaives_of_wisdom_buff_counter"')
        self.assertIn("crate::StackPolicy::Multiple", devour_row)
        self.assertIn("crate::Count::None", devour_row)
        self.assertIn("crate::Clock::Timed", devour_row)
        self.assertIn("crate::StackPolicy::Multiple", glaives_row)
        self.assertIn("crate::Count::Rows", glaives_row)
        # Idempotent on a second pass.
        changed2, _, errors2 = effect_policies.process_text(migrated, False, "sample.rs")
        self.assertFalse(changed2)
        self.assertEqual(errors2, [])


class HitCreditCodemodTests(unittest.TestCase):
    def test_live_repo_passes_check(self) -> None:
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = hit_credit.main(["--check"])
        self.assertEqual(rc, 0, buf.getvalue())

    def test_unknown_instant_attack_fn_fails_closed(self) -> None:
        src = (
            "fn unmapped_hero_strike(a: Entity, b: Entity) {\n"
            "    let _ = InstantAttackSpec::with_procs(a, b);\n"
            "}\n"
        )
        with self.assertRaises(hit_credit.UnknownInstantAttackFnError):
            hit_credit.transform_file(src)

    def test_listed_instant_attack_fn_migrates_idempotently(self) -> None:
        src = (
            "fn apply_mist_coil_target(a: Entity, b: Entity) {\n"
            "    let _ = InstantAttackSpec::with_procs(a, b);\n"
            "}\n"
        )
        once = hit_credit.transform_file(src)
        self.assertIn("dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::MIST_COIL)", once)
        self.assertEqual(hit_credit.transform_file(once), once)

    def test_production_silent_world_fallback_is_rejected(self) -> None:
        src = (
            "pub fn f(inflictor: Option<Inflictor>) {\n"
            "    let _ = dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::World);\n"
            "}\n"
        )
        errors = hit_credit.check_production_invariants(src, "sample.rs")
        self.assertEqual(len(errors), 1)
        self.assertIn("Credit::World", errors[0])


class OrderSeamCodemodTests(unittest.TestCase):
    def test_live_repo_passes_check(self) -> None:
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = order_seam.main(["--check"])
        self.assertEqual(rc, 0, buf.getvalue())

    def test_rewrites_rank_and_reflecting_reads_idempotently(self) -> None:
        src = (
            "fn f(&mut self, level: u8) {\n"
            "    let i = usize::from(level.max(1) - 1);\n"
            "    if self.cast_tracking.reflecting { self.cast_tracking.reflecting = false; }\n"
            "}\n"
        )
        once = order_seam.replace_reflecting_reads(
            order_seam.replace_max_one_minus_one(src), True
        )
        self.assertIn(
            "dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index)", once
        )
        self.assertIn("if self.is_reflecting_cast()", once)
        self.assertIn("self.cast_tracking.reflecting = false;", once)
        twice = order_seam.replace_reflecting_reads(
            order_seam.replace_max_one_minus_one(once), True
        )
        self.assertEqual(once, twice)


class SplitItemWavesCodemodTests(unittest.TestCase):
    def test_live_repo_passes_check(self) -> None:
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = split_item_waves.main(["--check"])
        self.assertEqual(rc, 0, buf.getvalue())

    def test_rewrites_legacy_item_waves_to_semantic_tables_idempotently(self) -> None:
        kit_path = split_item_waves.REPO_ROOT / "crates/kits/dotaoss_kit01/src/sample.rs"
        src = (
            "fn f(&mut self) {\n"
            "    let _ = self.item_wave_c.echo_cooldowns.len();\n"
            "    let _ = self.item_wave_c.spell_proc_cooldowns.len();\n"
            "    let _ = self.item_wave_c.dust_zones.len();\n"
            "    let _ = self.item_wave_e.manta_splits.len();\n"
            "    let _ = self.item_wave_c.echo_cast;\n"
            "}\n"
        )
        once = split_item_waves.transform_source(kit_path, src)
        self.assertIn("self.item_proc_counters.echo_cooldowns", once)
        self.assertIn("self.item_proc_counters.spell_proc_cooldowns", once)
        self.assertIn("self.item_zones.dust_zones", once)
        self.assertIn("self.manta.splits", once)
        self.assertIn("self.is_echo_cast()", once)
        self.assertEqual(split_item_waves.transform_source(kit_path, once), once)


if __name__ == "__main__":
    unittest.main()
