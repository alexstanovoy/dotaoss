"""Unit tests for tools/no_systems_gameplay_consts.py."""

from pathlib import Path
import tempfile
import unittest

import no_systems_gameplay_consts


class NoSystemsGameplayConstsTest(unittest.TestCase):
    def test_repository_passes_gate(self):
        self.assertEqual(no_systems_gameplay_consts.check(), [])

    def test_flags_suffix_independent_consts_mixed_exprs_const_fns_and_inline_literals(self):
        src = """
        const FLAG_BIT: u8 = 1 << 2;
        const ITEM_REF: ItemId = ItemId(167);
        const AURA_LINGER_TICKS: u32 = rules::AURA_LINGER_TICKS;
        const CONE_HALF_BRADS: u16 = dotaoss_core::half_degrees_to_brads(FOO_V.angle.first().int());
        const ENGINE_STEP_TICKS: u32 = dotaoss_core::engine_constants::ROSHAN_BASE_ATTACK_SPEED as u32;
        const STONE_GAZE_HALF_ANGLE_BRADS: u16 = cos_str_to_brads(MEDUSA_STONE_GAZE_VISION_CONE_RAW);
        const fn vpk_portal_radius() -> i32 { ABYSSAL_UNDERLORD_PORTAL_WARP.cast_range[0] }

        // No name-based MAX_*: usize exemption (MAX_*_PER_OWNER cannot launder constants):
        const MAX_ACTIVE_MINES: usize = 20;
        const MAX_SPIDERS_PER_OWNER: usize = 18;
        // Rename laundering (no gameplay suffix at all!) must be caught:
        const VINE_PULSE: u32 = r::TICKS_PER_SECOND / 2;
        const MISSILE_HIT_RAD: i32 = 32;
        const SLAM_RADII: [i32; 3] = [550, 450, 350];
        const MAX_AXES_AMP: u16 = 64;
        const STINGER_ITEM_POTENCY: ItemPotency = ItemPotency::from_percent(60);
        // Type-suffixed literals must be caught:
        const TYPED_RANGE: i32 = 150i32;
        const TYPED_BP: u16 = 10_000u16;
        // Mixed VPK + hardcoded literal and `.min(N)` clamp must NOT be exempted:
        const MIXED_BONUS: i32 = FOO_V.radius.first().int() + 150;
        const CLAMPED_CAP: i32 = FOO_V.radius.first().int().min(1200);
        // Static and static mut must be caught:
        static BAD_STATIC: i32 = 75;
        static mut BAD_STATIC_MUT: u32 = 15;
        // Numeric const fn bodies (including tuple / fn-pointer parameters!) must be caught:
        const fn hidden_radius() -> i32 { 450 }
        const fn tuple_param(pair: (i32, i32), f: fn(i32) -> i32) -> i32 { pair.0 + 300i32 }
        // Inline Radius / r::units / bare units / typed / ticks_of_ms literals must be caught:
        fn f() {
            let _a = Radius::aoe(360);
            let _b = r::units(48i32);
            let _c = units(64);
            let _d = ticks_of_ms(500u32);
        }

        #[cfg(test)]
        mod tests {
            const TEST_FOO: i32 = 400;
            const fn test_fn() -> i32 { 999 }
            fn t() { let _ = Radius::aoe(999); }
        }
        """
        found = no_systems_gameplay_consts.find_bare_gameplay_consts(src)
        names = [name for _, name, _ in found]
        self.assertEqual(
            names,
            [
                "MAX_ACTIVE_MINES",
                "MAX_SPIDERS_PER_OWNER",
                "VINE_PULSE",
                "MISSILE_HIT_RAD",
                "SLAM_RADII",
                "MAX_AXES_AMP",
                "STINGER_ITEM_POTENCY",
                "TYPED_RANGE",
                "TYPED_BP",
                "MIXED_BONUS",
                "CLAMPED_CAP",
                "BAD_STATIC",
                "BAD_STATIC_MUT",
            ],
        )
        fns = [name for _, name in no_systems_gameplay_consts.find_numeric_const_fns(src)]
        self.assertEqual(fns, ["hidden_radius", "tuple_param"])
        inlines = no_systems_gameplay_consts.find_inline_gameplay_literals(src)
        self.assertEqual(len(inlines), 4, inlines)

    def test_rejects_new_entries_in_contests_rs_and_stale_allowlists(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sys_dir = root / "crates/dotaoss_world/src/game/systems"
            sys_dir.mkdir(parents=True)
            (sys_dir / "contests.rs").write_text(
                "const LAUNDERED: u32 = 9;\n"
                "const fn sneaky() -> i32 { 250 }\n"
                "fn f() { let _ = Radius::aoe(400); }\n"
            )
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(
                    {("crates/dotaoss_world/src/game/systems/contests.rs", "REMOVED_CONST")}
                ),
                const_fn_allowlist=frozenset(
                    {("crates/dotaoss_world/src/game/systems/contests.rs", "removed_fn")}
                ),
                inline_caps={"crates/dotaoss_world/src/game/systems/stale.rs": 2},
            )
            self.assertTrue(any("LAUNDERED" in m for m in issues), issues)
            self.assertTrue(any("sneaky" in m for m in issues), issues)
            self.assertTrue(any("inline numeric" in m for m in issues), issues)
            self.assertTrue(any("REMOVED_CONST" in m and "shrink" in m for m in issues), issues)
            self.assertTrue(any("removed_fn" in m and "shrink" in m for m in issues), issues)
            self.assertTrue(any("stale.rs" in m and "shrink" in m for m in issues), issues)


if __name__ == "__main__":
    unittest.main()
