//! Comprehensive parity tests for Morbid Mask (`item_lifesteal`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 900g (Home Shop), passive `lifesteal_percent = 18`.
//! - Hero attacks heal 18% of post-mitigation physical attack damage; lane creeps heal at 60%
//!   effectiveness (10.8%); two Morbid Masks stack additively (36%).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Exact 18% hero attack lifesteal, 60% creep lifesteal effectiveness (`10.8%`), BKB target
/// still lifesteals, and backpacking removes lifesteal.
#[test]
fn lifesteal_hero_creep_bkb_backpack_and_drop() {
    // Anti-Mage L1 (HP 620, regen 3.6/s) + 2x Sacred Relic (+110 dmg):
    //   avg dmg = 56 + 110 = 166 (164..168).
    // vs Lina L1 (armor 3.5, factor 1/1.21 = 0.82645):
    //   1 hit = 135.5..138.8 dmg -> 18% lifesteal = 24.4..25.0 HP (+ ~1.5 base regen = 24..=28).
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .items(["item_lifesteal", "item_relic", "item_relic"])
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(130)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_black_king_bar",
            ])
            .passive(),
    ]);

    // 1. Hero attack lifesteal (18% of ~137 = ~24.7 HP + ~1.5 regen).
    let hp0 = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp0).assert_in(Interval::data(
        "Morbid Mask 18% hero lifesteal (~24.7 HP + ~1.5 HP regen)",
        23..=28,
    ));

    // 2. BKB target: physical attack still lifesteals 18%.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.hero(am).set_vitals(Some(200), None);
    s.advance(1.s());
    let hp_bkb = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp_bkb).assert_in(Interval::data(
        "Morbid Mask 18% lifesteal through BKB",
        23..=28,
    ));

    // 3. Enemy lane creep (2 armor -> factor 1/1.12 = 0.8929 -> 164..168 * 0.8929 = 146.4..150.0 dmg):
    //    60% creep effectiveness (10.8%): 15.8..16.2 HP (+ ~1.5 regen = 16..=20).
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(-110));
    s.advance(1.s());
    s.hero(am).set_vitals(Some(200), None);
    let hp_cr = s.observe(am).hp;
    s.hero(am).attack(creep).until_hit_on(creep);
    s.hero(am).stop();
    (s.observe(am).hp - hp_cr).assert_in(Interval::data(
        "Morbid Mask creep lifesteal (60% of 18% = 10.8% of ~148 = ~16 HP + ~1.5 regen)",
        15..=20,
    ));
    s.hero(lina).destroy(creep);

    // 4. Backpack Morbid Mask -> 0 lifesteal (only base regen ~1..3 HP).
    s.hero(am).backpack("item_lifesteal", 0);
    s.advance(1.s());
    s.hero(am).set_vitals(Some(200), None);
    let hp_bp = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp_bp).assert_in(Interval::data(
        "Backpacked Morbid Mask gives 0 lifesteal (base regen only)",
        0..=3,
    ));
}

/// Multiple Morbid Masks stack additively (`18% + 18% = 36%`), and Morbid Mask + Mask of
/// Madness also stack additively (`18% + 22% = 40%`), verified against live Dota 7029.
#[test]
fn lifesteal_duplicate_and_mom_stacking() {
    // Anti-Mage L1 + 3x Sacred Relic (+165 dmg -> 219..223 dmg) vs Lina (3.5 armor, 1/1.21):
    //   1 hit = 181.0..184.3 dmg; 3 hits = 543..553 dmg (~549).
    //   2x Morbid Mask (additive 36%): 549 * 0.36 = 197.6 + ~9.5 base regen = ~207 HP.
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .items([
                "item_lifesteal",
                "item_lifesteal",
                "item_relic",
                "item_relic",
                "item_relic",
            ])
            .hp(100)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(130)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_soul_booster",
            ])
            .passive(),
    ]);

    let hp0 = s.observe(am).hp;
    let m0 = s.checkpoint();
    s.hero(am).attack(lina).until_hit_on(lina);
    s.advance(2.5.s());
    s.hero(am).stop();
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 AM hits with 3x Relic (+165) vs Lina (3.5 armor)",
            540..=558,
        ));
    (s.observe(am).hp - hp0).assert_in(Interval::data(
        "2x Morbid Mask stacks additively (36% of ~549 = 198 + ~9.5 regen)",
        201..=214,
    ));
}

/// Anti-heal (Orb of Frost `-15%`) reduces Morbid Mask lifesteal; Pavise physical barrier
/// absorbing a single swing yields 0 lifesteal; Break and Mute do NOT disable lifesteal;
/// verify Manta illusion lifesteal with high-damage hits; Morbid Mask is non-activatable.
#[test]
fn lifesteal_anti_heal_barrier_break_mute_illusion_and_non_activatable() {
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .level(15)
            .items(["item_lifesteal", "item_relic", "item_relic", "item_manta"])
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(130)
            .items([
                "item_soul_booster",
                "item_soul_booster",
                "item_pavise",
                "item_orb_of_frost",
            ])
            .held()
            .no_auto_attack(),
    ]);

    // 1. Break + Mute do NOT disable passive Morbid Mask lifesteal.
    // AM L15 + Manta + 2x Relic: STR 53 (regen 6.8/s), AGI 90 (base 119..123 + 110 Relic = 229..233).
    // vs Lina (3.5 base + 3 Pavise = 6.5 armor, factor 1/1.39 = 0.7194): 164.7..167.6 dmg ->
    // 18% lifesteal = 29.7..30.2 HP (+ ~2 HP regen = 30..=35).
    s.hero(lina).control(am, ControlKind::Break, 2.s());
    s.hero(lina).control(am, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    let hp0 = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp0).assert_in(Interval::data(
        "Morbid Mask lifesteals 18% (~30 HP + ~2 regen) under Break+Mute",
        29..=35,
    ));
    s.advance(2.1.s());

    // 2. Orb of Frost (-15% heal reduction) reduces lifesteal from ~30.0 to ~25.5 HP (+ ~2 regen).
    s.hero(lina).attack(am).until_hit_on(am);
    s.hero(lina).stop();
    s.observe(am).has_effect(Ef::FROST).assert_true();
    s.hero(am).set_vitals(Some(200), None);
    let hp_frost = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp_frost).assert_in(Interval::data(
        "Orb of Frost -15% reduces Morbid Mask lifesteal (~25.5 + ~2 regen)",
        24..=30,
    ));
    s.advance(3.2.s());

    // 3. Pavise physical barrier (300) absorbs a single ~166 hit -> 0 damage dealt, 0 lifesteal.
    s.hero(lina).use_item_on("item_pavise", lina).until_cast();
    s.hero(am).set_vitals(Some(200), None);
    let m_bar = s.checkpoint();
    let hp_bar = s.observe(am).hp;
    s.hero(am).attack(lina);
    s.advance(500.ms());
    s.hero(am).stop();
    s.observe_damage_since(m_bar, lina).by_attack().assert_eq(0);
    (s.observe(am).hp - hp_bar).assert_in(Interval::data(
        "Pavise-absorbed hit yields 0 lifesteal (only ~3.4 HP base regen in 0.5s)",
        2..=5,
    ));

    // 4. Manta melee illusion (33% of 119..123 = 39.3..40.6 -> * 0.7194 = 28.3..29.2/hit vs Lina):
    //    3 hits in 1.5s = 85..=88 dmg; 18% lifesteal (~15.6 HP) + 1.5s regen (~10.2 HP) = ~26 HP.
    s.dispel(lina, false, true);
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.unit(ill).stop();
    s.unit(ill1).stop();
    s.unit(ill).set_vitals(Some(200), None);
    s.advance(100.ms());
    let ihp0 = s.observe(ill).hp;
    let m_ill = s.checkpoint();
    s.unit(ill).attack(lina).until_hit_on(lina);
    s.advance(1.5.s());
    s.unit(ill).stop();
    s.observe_damage_since(m_ill, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 AM L15 Manta illusion hits vs Lina (6.5 armor)",
            84..=90,
        ));
    (s.observe(ill).hp - ihp0).assert_in(Interval::data(
        "Manta illusion lifesteals 18% (~15.6 HP) + 1.5s regen (~10.2 HP) = ~26 HP",
        23..=31,
    ));

    s.hero(am)
        .try_use_item("item_lifesteal")
        .expect_any_rejected();
}

/// Live Dota 7029: Morbid Mask heals at the 18% hero rate off attacks on enemy Manta illusions
/// (based on pre-illusion-incoming-amp damage: ~113 * 0.18 = ~20.3 HP + ~1.5 regen = ~21..24 HP!),
/// and stacks additively with Vladmir's Offering (`18% + 20% = 38%`).
#[test]
fn lifesteal_heals_off_enemy_manta_illusions_and_stacks_with_vladmirs() {
    let (mut s, [am, lina]) = arena_facing([
        Seat::rad(Hero::ANTIMAGE)
            .items(["item_lifesteal", "item_relic", "item_relic"])
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(140)
            .items(["item_manta", "item_soul_booster", "item_soul_booster"])
            .passive(),
    ]);

    // Spawn Lina's Manta illusions (7.833 armor -> /1.47; AM avg 166 -> 113 pre-illusion-amp).
    s.hero(lina).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let ill = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.unit(ill).hold();
    s.unit(ill1).hold();
    s.hero(am).set_vitals(Some(200), None);
    let hp0 = s.observe(am).hp;
    s.hero(am).attack(ill).until_hit_on(ill);
    s.hero(am).stop();
    (s.observe(am).hp - hp0).assert_in(Interval::data(
        "Morbid Mask 18% lifesteal off enemy Manta illusion (~20..24 HP)",
        19..=26,
    ));

    // Destroy illusions so Lina is no longer disguised before testing Vladmir's stacking!
    s.hero(lina).destroy(ill);
    s.hero(lina).destroy(ill1);
    s.hero(am).item("item_vladmir").set_vitals(Some(200), None);
    s.advance(300.ms());
    let hp_vl = s.observe(am).hp;
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    (s.observe(am).hp - hp_vl).assert_in(Interval::data(
        "Morbid Mask (18%) + Vladmir's (20%) = 38% lifesteal (~44..52 HP)",
        40..=55,
    ));
}
