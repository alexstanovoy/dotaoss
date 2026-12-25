//! Comprehensive parity tests for Specialist's Array (`item_specialists_array` +
//! `item_recipe_specialists_array`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 2550g = Blade of Alacrity (1000) + Broadsword (1000) + Recipe (550).
//! - Passive `+15` Agility (`+2.5` armor, `+15` AS), `+20` damage (illusions inherit `+15` AGI,
//!   not `+20` raw damage).
//! - Ranged-only `30%` proc (`count = 2` secondary targets, `+150` range bonus, `120` deg forward
//!   cone, `base_proc_dmg = 20`, `proc_dmg_pct = 75` on secondary targets):
//!   - Hits up to 2 secondary enemies in front cone within `attack_range + 150`; ignores enemies
//!     behind attacker or outside range.
//!   - Never procs for melee carriers or illusions.
//!   - Break & Mute do not disable it; purely passive (non-activatable).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// Auto-combining Blade of Alacrity + Broadsword + Recipe creates Specialist's Array (`+15 AGI`,
/// `+20` dmg); ranged carrier procs `count = 2` secondary hits (`20 + 75%` attack dmg) in the
/// `120 deg` forward cone within `attack_range + 150` while skipping enemies behind (`180 deg`)
/// and out-of-range (`960u`), and hitting exact secondary damage per proc!
#[test]
fn specialists_array_combine_stats_ranged_splitshot_damage_cone_and_range() {
    // Lina L1 attacker (ranged, range 670 -> +150 = 820; base dmg 21..29 + 28 INT + 20 = 69..77;
    //   base armor 3.5 + 2.5 = 6.0).
    // Lina L1 defenders (armor 3.5 -> phys factor 0.82645, 0 damage block):
    //   Secondary proc raw = 20 + 0.75 * (69..77) = 71.75..77.75 -> net = 59.3..64.3 (59..=65)!
    let (mut s, [lina, primary, sec1, sec2, other]) = arena_facing([
        Seat::rad(Hero::LINA).held().no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(400)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(500, 120)
            .held()
            .no_auto_attack(),
        // Within +150 range bonus (760u <= 868u c2c) and inside 120 deg cone!
        Seat::dire(Hero::LINA)
            .offset(740, -100)
            .held()
            .no_auto_attack(),
        // Directly behind attacker (180 deg > 60 deg half-angle) -> never hit! Moved later to
        // east(960), outside attack_range + 150 (+ hulls), which is never hit either.
        Seat::dire(Hero::LINA).east(-250).held().no_auto_attack(),
    ]);

    // 1. Auto-combine Blade of Alacrity + Broadsword + Recipe -> item_specialists_array.
    s.hero(lina)
        .item("item_blade_of_alacrity")
        .item("item_broadsword")
        .item("item_recipe_specialists_array");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_specialists_array")
        .has
        .assert_true();
    s.observe(lina)
        .item("item_recipe_specialists_array")
        .has
        .assert_false();
    s.observe(lina).armor.assert_eq(fixed!(6));
    // Lina L1 average (21..29 + 28 INT = 53) + Specialist's Array 20 = 73 (attack_damage is the average swing).
    s.observe(lina).attack_damage.assert_eq(73);

    // 2. Attack primary until sec1 takes damage (guarantees exactly 1 Splitshot proc!).
    //    Give Lina 2x Hyperstone (+140 AS) so 30% PRD procs rapidly within ~2s!
    s.hero(lina).item("item_hyperstone");
    let m = s.checkpoint();
    s.hero(lina).attack(primary);
    s.wait_for_damage_on(lina, sec1, 10.s());
    s.hero(lina).stop();
    s.advance(400.ms()); // let sec2's slower/longer flight projectile land too!

    // sec1 and sec2 both took 1 splitshot hit (58..66 net); behind & far took 0!
    s.observe_damage_since(m, sec1)
        .total()
        .assert_in(Interval::data(
            "Specialist's Array secondary 1 proc dmg ((20 + 0.75*(69..77)) * 0.82645 = 59.3..64.3)",
            59..=65,
        ));
    s.observe_damage_since(m, sec2)
        .total()
        .assert_in(Interval::data(
            "Specialist's Array secondary 2 within +150 range proc dmg (59.3..64.3)",
            59..=65,
        ));
    s.observe_damage_since(m, other).total().assert_eq(0);

    // Same target moved outside attack_range + 150: the next proc skips it too.
    s.hero(other).at(arena_east(960));
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(lina).attack(primary);
    s.wait_for_damage_on(lina, sec1, 10.s());
    s.hero(lina).stop();
    s.advance(400.ms());
    s.observe_damage_since(m_far, other).total().assert_eq(0);
}

/// Melee carriers and Manta illusions NEVER proc Specialist's Array; Manta illusions still inherit
/// `+15 AGI` (not `+20` raw damage); Break & Mute do not disable Specialist's Array; backpack &
/// drop remove stats; purely passive (non-activatable).
#[test]
fn specialists_array_melee_and_illusion_no_proc_break_mute_backpack_and_passive() {
    let (mut s, [melee, ranged, primary, sec]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items(["item_specialists_array", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 200)
            .items(["item_specialists_array", "item_manta", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(140)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(240, 120)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Melee hero attacking primary for 6s (~8+ hits) NEVER procs Splitshot on `sec` (0 dmg)!
    let m_melee = s.checkpoint();
    s.hero(melee).attack(primary);
    s.advance(6.s());
    s.hero(melee).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_melee, sec).total().assert_eq(0);

    // 2. Break & Mute do not disable stats or ranged proc; purely passive (non-activatable).
    s.hero(primary).control(ranged, ControlKind::Break, 6.s());
    s.hero(primary).control(ranged, ControlKind::Mute, 6.s());
    s.advance(100.ms());
    s.observe(ranged).armor.assert_eq(Fixed::from_ratio(62, 6)); // 21 + 26 Manta + 15 SA = 62/6
    s.hero(ranged)
        .try_use_item("item_specialists_array")
        .expect_any_rejected();
    let m_bm = s.checkpoint();
    s.hero(ranged).attack(primary);
    s.wait_for_damage_on(ranged, sec, 10.s());
    s.hero(ranged).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_bm, sec)
        .total()
        .assert_in(Interval::data(
            "Specialist's Array procs under Break+Mute (Manta +10 INT: (20 + 0.75*(79..87))*0.82645 = 65.5..70.5)",
            65..=71,
        ));

    // 3. Manta illusion inherits +15 AGI (armor 62/6) but NEVER procs Splitshot on `sec` over 6s!
    s.advance(6.2.s());
    s.hero(melee).at(offset(ARENA_WEST, -300, 0));
    s.hero(ranged).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(ranged, 0);
    let ill1 = s.illusion(ranged, 1);
    s.hero(ranged).at(offset(ARENA_WEST, -300, 200));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(62, 6));
    let m_ill = s.checkpoint();
    s.unit(ill).attack(primary);
    s.advance(6.s());
    s.unit(ill).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_ill, sec).total().assert_eq(0);

    // 4. Backpack removes +15 AGI immediately.
    s.hero(ranged).backpack("item_specialists_array", 0);
    s.advance(100.ms());
    s.observe(ranged).armor.assert_eq(Fixed::from_ratio(47, 6));
}

/// Live Dota 7029: Specialist's Array Splitshot only selects visible targets and never fires at an
/// invisible enemy hero (Nyx Assassin under Vendetta) standing inside the forward 120-degree cone.
#[test]
fn specialists_array_splitshot_skips_invisible_enemies() {
    let (mut s, [lina, primary, vis_sec, inv_nyx]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_specialists_array", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN)
            .east(400)
            .level(15)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(500, 120)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::NYX_ASSASSIN)
            .offset(500, -120)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ]);
    s.hero(inv_nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());
    s.observe(inv_nyx).invisible.assert_true();

    let m = s.checkpoint();
    s.hero(lina).attack(primary);
    s.wait_for_damage_on(lina, vis_sec, 10.s());
    s.hero(lina).stop();
    s.advance(400.ms());

    // Control: visible secondary target takes a Splitshot hit in both engines.
    s.observe_damage_since(m, vis_sec)
        .total()
        .assert_in(Interval::data("Visible secondary Splitshot hit", 55..=70));
    // Invisible Nyx inside the same cone takes 0 damage on live Dota 7029.
    s.observe_damage_since(m, inv_nyx).total().assert_eq(0);
}

/// Live Dota 7029: Specialist's Array Splitshot skips an ethereal (Ghost Scepter) enemy in the
/// forward cone rather than wasting one of its two secondary shots on an attack-immune target, so
/// both valid visible enemies behind it still get struck.
#[test]
fn specialists_array_splitshot_skips_ethereal_enemies_for_valid_secondary() {
    let (mut s, [lina, primary, eth_near, vis_mid, vis_far]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_specialists_array", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN)
            .east(400)
            .level(15)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(440, -80)
            .item("item_ghost")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(520, 100)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(620, -100)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ]);
    s.hero(eth_near).use_item("item_ghost").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina).attack(primary);
    s.wait_for_damage_on(lina, vis_mid, 10.s());
    s.hero(lina).stop();
    s.advance(400.ms());

    // Control: vis_mid takes a Splitshot hit and ethereal enemy takes 0 in both engines.
    s.observe_damage_since(m, vis_mid)
        .total()
        .assert_in(Interval::data("Control visible secondary 1 hit", 55..=70));
    s.observe_damage_since(m, eth_near).total().assert_eq(0);
    // Live skips the closer ethereal enemy so the second valid secondary (vis_far) IS hit!
    s.observe_damage_since(m, vis_far)
        .total()
        .assert_in(Interval::data(
            "Valid farther secondary hit when closer enemy is ethereal",
            55..=70,
        ));
}

/// Live Dota 7029: Specialist's Array secondary hits do not apply Skadi's slow, and Troll Warlord
/// procs Splitshot only in ranged form (never in melee Berserker's Rage).
#[test]
fn specialists_array_no_skadi_on_secondary_and_troll_melee_vs_ranged() {
    let (mut s, [troll, primary, sec]) = arena_facing([
        Seat::rad(Hero::TROLL_WARLORD)
            .level(7)
            .learn(Ab::BERSERKERS_RAGE, 4)
            .items(["item_specialists_array", "item_skadi", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN)
            .east(140)
            .level(15)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(280, 100)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ]);
    // Ranged form (default): procs Splitshot on sec without applying Skadi slow to sec (primary gets Skadi!).
    let m_rng = s.checkpoint();
    s.hero(troll).attack(primary);
    s.wait_for_damage_on(troll, sec, 10.s());
    s.hero(troll).stop();
    s.advance(300.ms());
    s.observe(primary).has_effect(Ef::SKADI_SLOW).assert_true();
    s.observe(sec).has_effect(Ef::SKADI_SLOW).assert_false();
    s.observe_damage_since(m_rng, sec)
        .total()
        .assert_in(Interval::data(
            "Troll ranged Splitshot hit on sec",
            60..=160,
        ));

    // Switch stance to melee form: attacking primary for 5 s never procs Splitshot on sec.
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    let m_mel = s.checkpoint();
    s.hero(troll).attack(primary);
    s.advance(5.s());
    s.hero(troll).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_mel, sec).total().assert_eq(0);
}
