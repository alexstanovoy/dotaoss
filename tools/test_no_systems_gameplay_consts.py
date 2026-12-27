"""Unit tests for tools/no_systems_gameplay_consts.py."""

from __future__ import annotations

from pathlib import Path
import subprocess
import tempfile
import unittest

import baseline_guard
import no_systems_gameplay_consts


def _init_git_repo(root: Path) -> None:
    subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.name", "Test"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.email", "test@example.com"], check=True)


def _git_commit_all(root: Path, msg: str) -> None:
    subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", msg], check=True)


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
        // Inline Radius / r::units / bare units / ticks_of_ms / Fixed::from_int / GameSpan::from_millis:
        fn f() {
            let _a = Radius::aoe(360);
            let _b = r::units(48i32);
            let _c = units(64);
            let _d = ticks_of_ms(500u32);
            let _e = Fixed::from_int(777);
            let _f = dotaoss_proto::GameSpan::from_millis(777);
            let _ok0 = Fixed::from_int(0);
            let _ok1 = GameSpan::from_millis(0);
        }

        #[cfg(test)]
        mod tests {
            const TEST_FOO: i32 = 400;
            const fn test_fn() -> i32 { 999 }
            fn t() {
                let _ = Radius::aoe(999);
                let _ = Fixed::from_int(999);
                let _ = GameSpan::from_millis(999);
            }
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
        self.assertEqual(len(inlines), 6, inlines)

    def test_rejects_new_entries_in_contests_rs_and_stale_allowlists(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sys_dir = root / "crates/dotaoss_world/src/game/systems"
            sys_dir.mkdir(parents=True)
            (sys_dir / "contests.rs").write_text(
                "const LAUNDERED: u32 = 9;\n"
                "const fn sneaky() -> i32 { 250 }\n"
                "fn f() { let _ = Radius::aoe(400); }\n",
                encoding="utf-8",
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
                enforce_base=False,
            )
            self.assertTrue(any("LAUNDERED" in m for m in issues), issues)
            self.assertTrue(any("sneaky" in m for m in issues), issues)
            self.assertTrue(any("inline numeric" in m for m in issues), issues)
            self.assertTrue(any("REMOVED_CONST" in m and "shrink" in m for m in issues), issues)
            self.assertTrue(any("removed_fn" in m and "shrink" in m for m in issues), issues)
            self.assertTrue(any("stale.rs" in m and "shrink" in m for m in issues), issues)

    def test_guards_all_crates_for_dec_constructors_aliases_and_from_legacy_milli(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel, body in [
                ("crates/dotaoss_core/src/new_rule.rs", "const CORE_MAGIC: i32 = 420;\nfn x() { let _ = Dec(1000); }\n"),
                ("crates/dotaoss_core/src/alias_escape.rs", "use dotaoss_core::Dec as Dd;\nfn y() { let _ = Dd(777); }\n"),
                ("crates/dotaoss_world/src/game/world_helper.rs", "const WORLD_MAGIC: i32 = 300;\nfn z() { let _ = dotaoss_data::Dec::from_legacy_milli(777); }\n"),
                ("crates/dotaoss_sim/src/step.rs", "const SIM_MAGIC: u32 = 15;\n"),
                ("crates/kits/dotaoss_kit01/src/axe.rs", "const KIT_MAGIC: i32 = 250;\nfn k() { let _ = Lv::new(&X); }\n"),
                ("crates/dotaoss_client_sdk/src/fake.rs", "fn c() { let _ = Dec(777); }\n"),
                ("crates/dotaoss_server/src/fake.rs", "fn s() { let _ = Dec(777); }\n"),
                ("crates/dotaoss_bot/src/fake.rs", "fn b() { let _ = Dec(777); }\n"),
            ]:
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(body, encoding="utf-8")
            tsv = root / "tools/legacy_gameplay_consts.tsv"
            tsv.parent.mkdir(parents=True, exist_ok=True)
            tsv.write_text(
                "# shrink-only baseline\n"
                "const\tcrates/dotaoss_core/src/stale.rs\tGONE_CONST\n"
                "value_ctor_cap\tcrates/dotaoss_core/src/stale.rs\t1\n",
                encoding="utf-8",
            )
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                extra_baseline_path=tsv,
                enforce_base=False,
            )
            self.assertTrue(any("CORE_MAGIC" in m for m in issues), issues)
            self.assertTrue(any("WORLD_MAGIC" in m for m in issues), issues)
            self.assertTrue(any("SIM_MAGIC" in m for m in issues), issues)
            self.assertTrue(any("KIT_MAGIC" in m for m in issues), issues)
            self.assertTrue(any("new_rule.rs" in m and "Dec(" in m for m in issues), issues)
            self.assertTrue(any("alias_escape.rs" in m and "Dec as Dd" in m for m in issues), issues)
            self.assertTrue(any("world_helper.rs" in m and "from_legacy_milli" in m for m in issues), issues)
            self.assertTrue(any("axe.rs" in m and "Lv::new(" in m for m in issues), issues)
            self.assertTrue(any("dotaoss_client_sdk/src/fake.rs" in m for m in issues), issues)
            self.assertTrue(any("dotaoss_server/src/fake.rs" in m for m in issues), issues)
            self.assertTrue(any("dotaoss_bot/src/fake.rs" in m for m in issues), issues)
            self.assertTrue(any("GONE_CONST" in m and "shrink" in m for m in issues), issues)
            self.assertTrue(any("value constructor cap" in m and "shrink" in m for m in issues), issues)

    def test_enforces_bootstrap_pin_and_post_merge_git_subset_on_legacy_tsv(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_git_repo(root)
            core_rules = root / "crates/dotaoss_core/src/rules.rs"
            tsv = root / "tools/legacy_gameplay_consts.tsv"
            core_rules.parent.mkdir(parents=True)
            tsv.parent.mkdir(parents=True)
            core_rules.write_text("const A: i32 = 10;\nconst B: i32 = 20;\n", encoding="utf-8")

            # Initial commit on `main` WITHOUT tools/legacy_gameplay_consts.tsv (bootstrap phase).
            _git_commit_all(root, "base without tsv")
            subprocess.run(["git", "-C", str(root), "branch", "-M", "main"], check=True)

            base_lines = [
                "const\tcrates/dotaoss_core/src/rules.rs\tA",
                "const\tcrates/dotaoss_core/src/rules.rs\tB",
            ]
            tsv.write_text("\n".join(base_lines) + "\n", encoding="utf-8")
            pin = baseline_guard.canonical_digest(base_lines)

            # Matching bootstrap pin passes.
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                bootstrap_pin=pin,
                git_ref="main",
            )
            self.assertEqual(issues, [])

            # Adding a new const + its TSV row during bootstrap fails the bootstrap pin.
            core_rules.write_text("const A: i32 = 10;\nconst B: i32 = 20;\nconst C: i32 = 30;\n", encoding="utf-8")
            tsv.write_text("\n".join(base_lines + ["const\tcrates/dotaoss_core/src/rules.rs\tC"]) + "\n", encoding="utf-8")
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                bootstrap_pin=pin,
                git_ref="main",
            )
            self.assertTrue(any("bootstrap baseline" in m for m in issues), issues)

            # Now commit the 2-entry baseline onto `main` (post-merge phase).
            core_rules.write_text("const A: i32 = 10;\nconst B: i32 = 20;\n", encoding="utf-8")
            tsv.write_text("\n".join(base_lines) + "\n", encoding="utf-8")
            _git_commit_all(root, "land legacy_gameplay_consts.tsv on main")

            # Post-merge shrink (removing B from code and TSV) PASSES.
            core_rules.write_text("const A: i32 = 10;\n", encoding="utf-8")
            tsv.write_text("const\tcrates/dotaoss_core/src/rules.rs\tA\n", encoding="utf-8")
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                git_ref="main",
            )
            self.assertEqual(issues, [])

            # Post-merge growth (adding C + its row) FAILS.
            core_rules.write_text("const A: i32 = 10;\nconst B: i32 = 20;\nconst C: i32 = 30;\n", encoding="utf-8")
            tsv.write_text("\n".join(base_lines + ["const\tcrates/dotaoss_core/src/rules.rs\tC"]) + "\n", encoding="utf-8")
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                git_ref="main",
            )
            self.assertTrue(any("not in the reviewed base" in m and "C" in m for m in issues), issues)

            # Post-merge 1-for-1 swap (drop B, add C + its row) FAILS.
            core_rules.write_text("const A: i32 = 10;\nconst C: i32 = 30;\n", encoding="utf-8")
            tsv.write_text(
                "const\tcrates/dotaoss_core/src/rules.rs\tA\n"
                "const\tcrates/dotaoss_core/src/rules.rs\tC\n",
                encoding="utf-8",
            )
            issues = no_systems_gameplay_consts.check(
                root=root,
                allowlist=frozenset(),
                const_fn_allowlist=frozenset(),
                inline_caps={},
                git_ref="main",
            )
            self.assertTrue(any("not in the reviewed base" in m and "C" in m for m in issues), issues)


if __name__ == "__main__":
    unittest.main()
