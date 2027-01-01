//! Section E: E — Thirst (`bloodseeker_thirst`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use super::bs_passive_vs_axe;
use dotaoss_proto::DamageKind;
use dotaoss_proto::Fixed;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatSpec;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::arena_east;

#[test]
fn thirst_rank_sweep_linear_scaling_and_multi_hero_stacking() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // min_bonus_pct = 100%, max_bonus_pct = 25%, bonus_movement_speed = 12 / 20 / 28 / 36%.
    // Base Bloodseeker MS = 290.
    for (rank, max_pct) in [(1u8, 12), (2, 20), (3, 28), (4, 36)] {
        let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::THIRST, rank)], 1000);
        s.advance(100.ms());
        s.observe(bs).move_speed.assert_eq(fx(290));

        // Enemy at <= 25% HP (140 / 700 = 20% HP): full bonus_movement_speed!
        s.hero(axe).set_vitals(Some(140), None);
        s.wait_for_effect(bs, Ef::BLOODSEEKER_THIRST_SPEED, 1.s());
        s.observe(bs).move_speed.assert_ratio(
            290 * (100 + max_pct),
            100,
            "Max Thirst MS at <=25% HP",
        );
    }

    // Multi-hero additive stacking: BOTH Sven and Axe at <= 25% HP -> 2 * 36% = +72% MS (290 * 1.72 = 498.8)!
    let (mut s2, [bs2, sven2, axe2]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::SVEN).east(1000),
        Seat::dire(HeroId::AXE).east(1100),
    ])
    .passive()
    .build();
    s2.hero(sven2).set_vitals(Some(100), None);
    s2.hero(axe2).set_vitals(Some(100), None);
    s2.advance(200.ms());
    s2.observe(bs2)
        .move_speed
        .assert_ratio(290 * 172, 100, "2 enemies <=25% HP -> +72% MS");

    // Healing enemies back to full removes Thirst speed immediately.
    s2.hero(sven2).set_pools(100, 100);
    s2.hero(axe2).set_pools(100, 100);
    s2.advance(200.ms());
    s2.observe(bs2).move_speed.assert_eq(fx(290));
}

#[test]
fn thirst_50_pct_hp_continuous_linear_scaling() {
    let (mut s, [bs, sven]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::SVEN)
            .east(1000)
            .item("item_ogre_axe")
            .item("item_belt_of_strength"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control: 1000 max HP, full bonus at <= 25% HP = 394.4.
    s.observe(sven).max_hp.assert_eq(1000);
    s.hero(sven).set_vitals(Some(200), None);
    s.advance(100.ms());
    s.observe(bs)
        .move_speed
        .assert_ratio(290 * 136, 100, "Control: <=25% HP -> +36% MS");

    // At 500/1000 = 50% HP: (100 - 50)/(100 - 25) * 36% = exact +24% MS -> 290 * 1.24 = 359.6. Live
    // Dota 7029 gives 359.6.
    s.hero(sven).set_vitals(Some(500), None);
    s.advance(100.ms());
    s.observe(bs)
        .move_speed
        .assert_ratio(290 * 124, 100, "Thirst 50% HP -> +24% MS");
}

#[test]
fn thirst_l25l_talent_uncapped_speed_vision_threshold_and_bkb() {
    // 1. L25L TalentSlot::of::<6>() (+15% -> +51% at R4) + Travel Boots 2 (+110 MS -> 400 base):
    //    400 * 1.51 = 604 MS (> normal 550 MS cap -> uncapped speed!).
    let (mut s, [bs, axe]) = bs_passive_vs_axe(25, &[(Ab::THIRST, 4)], 1000);
    s.hero(bs)
        .talent(TalentSlot::of::<6>())
        .item(ItemId::TRAVEL_BOOTS_2);
    s.advance(100.ms());
    s.observe(bs).move_speed.assert_eq(fx(400));

    // Visibility threshold = 25% HP: at 30% HP (210/700) NO vision debuff; at 20% HP (140/700) HAS vision debuff!
    s.hero(axe).set_vitals(Some(210), None);
    s.advance(200.ms());
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_false();

    s.hero(axe).set_vitals(Some(140), None);
    s.advance(200.ms());
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_true();
    s.observe(bs).move_speed.assert_eq(fx(604));

    // 2. Pierces BKB: low-HP BKB'd enemy still grants Thirst MS and vision!
    s.hero(axe).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_true();
    s.observe(bs).move_speed.assert_eq(fx(604));
}

#[test]
fn thirst_break_and_non_hero_exclusion() {
    // 1. Break suppresses Thirst MS & vision; restoring Break restores them!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::THIRST, 4)], 600);
    s.hero(axe).set_vitals(Some(100), None);
    s.advance(200.ms());
    s.observe(bs)
        .move_speed
        .assert_ratio(290 * 136, 100, "Active Thirst before Break");
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_true();

    s.hero(bs).break_passives(2.s());
    s.advance(200.ms());
    s.observe(bs).move_speed.assert_eq(fx(290));
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_false();

    s.advance(2.2.s());
    s.observe(bs)
        .move_speed
        .assert_ratio(290 * 136, 100, "Thirst restored after Break");

    // 2. Low-HP enemy lane creep does NOT grant Thirst MS!
    let (mut s2, [bs2, _axe2]) = bs_passive_vs_axe(7, &[(Ab::THIRST, 4)], 1000);
    let creep = s2.spawn_demo_melee_creep(bs2, Team::Dire, offset(ARENA_WEST, 300, 0));
    s2.unit(creep).set_vitals(Some(50), None);
    s2.advance(200.ms());
    s2.observe(bs2).move_speed.assert_eq(fx(290));
}

#[test]
fn thirst_does_not_linger_after_enemy_hero_death() {
    // Control: low-HP Axe grants +36% Thirst MS (394.4) before death. After Bloodseeker kills Axe,
    // live Dota 7029 immediately drops MS to 290.
    let (mut s, [bs, axe]) = super::bs_vs_axe(7, &[(Ab::THIRST, 4)], 120);
    s.hero(axe).set_vitals(Some(10), None);
    s.advance(200.ms());
    s.observe(bs).move_speed.assert_ratio(
        290 * 136,
        100,
        "Control: Thirst active before melee kill",
    );

    s.hero(bs).attack(axe);
    s.wait_death(axe);
    s.advance(0.5.s());
    s.observe(bs).move_speed.assert_eq(fx(290));
}

#[test]
fn thirst_lets_bloodseeker_strike_an_invisible_enemy_below_25_pct_health() {
    // Stock `invis_threshold_pct` 25: an enemy hero below it is seen through invisibility too.
    let (mut s, [bs, lina]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::LINA).east(130).item("item_invis_sword"),
    ])
    .no_auto_attack()
    .build();
    s.set_hp(lina, 120);
    s.hero(lina).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(lina)
        .has_effect(Ef::SHADOW_BLADE_INVIS)
        .assert_true();

    // Without the sight there is nobody to give the order against.
    let blow = s.checkpoint();
    s.hero(bs).attack(lina).until_hit_on(lina);
    s.observe_damage_since(blow, lina)
        .total()
        .assert_in(Interval::data(
            "a blow of 77..=83 through 3.5 armor",
            63..=69,
        ));
}

/// Live Dota 7029: Thirst's vision and full 36% haste require strictly <= 25.0% HP; at 25.5% HP
/// (255 / 1000) the enemy does not receive `modifier_bloodseeker_thirst_vision`, whereas at 24.9%
/// HP (249 / 1000) it does.
#[test]
fn thirst_vision_requires_strictly_at_or_below_25_percent_hp() {
    // L1 Sven (680 HP) + Ogre Axe (+200) + Belt of Strength (+120) = 1000 max HP.
    let (mut s, [bs, sven]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::SVEN)
            .east(800)
            .items(["item_ogre_axe", "item_belt_of_strength"]),
    ])
    .passive()
    .build();
    let _ = bs;
    s.observe(sven).max_hp.assert_eq(1000);

    // Control: at 249 / 1000 (24.9% <= 25.0%), Thirst vision is applied in both engines.
    s.hero(sven).set_vitals(Some(249), None);
    s.advance(200.ms());
    s.observe(sven)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_true();

    // At 255 / 1000 (25.5% > 25.0%), live Dota 7029 clears Thirst vision (dotaoss integer-truncates
    // 255 * 100 / 1000 = 25 <= 25 and keeps BLOODSEEKER_THIRST_VISION applied).
    s.hero(sven).set_vitals(Some(255), None);
    s.advance(200.ms());
    s.observe(sven)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_false();
}

#[test]
fn morphling_clears_thirst_speed_and_vision_after_morph_replicate() {
    let (mut s, [morph, bs, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(18).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::BLOODSEEKER)
            .east(400)
            .level(7)
            .learn(Ab::THIRST, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(axe).set_vitals(Some(100), None);
    s.hero(morph)
        .cast_on(Ab::MORPH, bs)
        .until_effect(morph, Ef::MORPH);
    s.advance(200.ms());
    s.observe(morph)
        .has_effect(Ef::BLOODSEEKER_THIRST_SPEED)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_true();

    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(3.s());
    s.observe(morph)
        .has_effect(Ef::BLOODSEEKER_THIRST_SPEED)
        .assert_false();
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_THIRST_VISION)
        .assert_false();
}

/// `hero` and an enemy Spirit Bear of 3020 health, 400 units east of him.
fn hero_and_bear(hero: SeatSpec) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [hero, druid]) =
        TestServer::arena([hero, Seat::dire(HeroId::LONE_DRUID).east(1400).level(18)])
            .passive()
            .build();
    s.hero(druid).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(300.ms());
    s.observe(bear).max_hp.assert_eq(3020);
    (s, hero, bear)
}

#[test]
#[ignore = "pv3 RED: Thirst passes the wounds of a Spirit Bear by"]
fn thirst_quickens_bloodseeker_for_the_wounds_of_a_spirit_bear() {
    let (mut s, bloodseeker, bear) = hero_and_bear(
        Seat::rad(HeroId::BLOODSEEKER)
            .level(18)
            .learn(Ab::THIRST, 4),
    );
    s.observe(bloodseeker)
        .move_speed
        .assert_eq(Fixed::from_int(290));
    s.hero(bloodseeker).hit(bear, 2800, DamageKind::Pure);
    s.advance(300.ms());
    // All of its 36 %, for an enemy below a quarter of his health.
    s.observe(bloodseeker)
        .move_speed
        .assert_eq(Fixed::from_ratio(3944, 10));
}
