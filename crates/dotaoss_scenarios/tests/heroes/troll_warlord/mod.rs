//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Troll Warlord (`npc_dota_hero_troll_warlord`).

mod axes;
mod rage_fervor_trance;

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind as Dk, Fixed, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

pub(super) fn me() -> Seat {
    Seat::rad(HeroId::TROLL_WARLORD)
}

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), Switch Stance Innate & AD Kit
// =============================================================================

#[test]
fn troll_warlord_ability_draft_kit() {
    let pool = dotaoss_core::draftable_kit(HeroId::TROLL_WARLORD).expect("troll ad pool");
    assert_eq!(
        pool.basics,
        [Ab::WHIRLING_AXES_RANGED, Ab::FERVOR, Ab::BERSERKERS_RAGE]
    );
    assert_eq!(pool.ultimate, Ab::BATTLE_TRANCE);
    assert_eq!(
        dotaoss_core::draft_bundle(Ab::WHIRLING_AXES_RANGED),
        &[Ab::WHIRLING_AXES_MELEE]
    );
}

#[test]
fn troll_warlord_base_stats_growth_battle_stance_armor_and_switch_stance() {
    // Troll Warlord 7.42a (`build 7029`, Agility):
    // STR 21 (+2.5), AGI 24 (+3.3), INT 13 (+1.0), base armor -1, base HP 200 (+20/STR),
    // base mana 75 (+12/INT), dmg 27..35 (avg 31 + floor(AGI)), MS 290, ranged range 500 / BAT 1.7.
    // Switch Stance innate (L1): continuous +1 armor per 30 bonus AS in BOTH ranged and melee
    // (not breakable), toggles to melee (150 range, 1.4 BAT) while Silenced or Invisible without
    // breaking invisibility.
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(1).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(15)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // L1 bare: HP 620, Mana 231, dmg 55, MS 290, armor = -1 + 24/6 + 24/30 = 3.80.
    s.observe(troll)
        .ability(Ab::SWITCH_STANCE)
        .level
        .assert_eq(1);
    s.observe(troll).max_hp.assert_eq(620);
    s.observe(troll).max_mana.assert_eq(231);
    s.observe(troll).attack_damage.assert_eq(55);
    s.observe(troll).move_speed.assert_eq(fx(290));
    s.observe(troll).armor.assert_in(Interval::data(
        "L1 armor -1 + 24/6 + 24/30 = 3.80",
        Fixed::from_ratio(378, 100)..=Fixed::from_ratio(382, 100),
    ));

    // Growth L6, L11, L21, L30 (L11 & L21 attack_damage Q16.16 truncation isolated in RED below).
    s.hero(troll).level(6);
    s.advance(100.ms());
    s.observe(troll).max_hp.assert_eq(860);
    s.observe(troll).max_mana.assert_eq(291);
    s.observe(troll).attack_damage.assert_eq(71);
    s.observe(troll).armor.assert_in(Interval::data(
        "L6 armor -1 + 40.5/6 + 40.5/30 = 7.10",
        Fixed::from_ratio(708, 100)..=Fixed::from_ratio(712, 100),
    ));

    s.hero(troll).level(11);
    s.advance(100.ms());
    s.observe(troll).max_hp.assert_eq(1120);
    s.observe(troll).max_mana.assert_eq(351);
    s.observe(troll).armor.assert_in(Interval::data(
        "L11 armor -1 + 57/6 + 57/30 = 10.40",
        Fixed::from_ratio(1038, 100)..=Fixed::from_ratio(1042, 100),
    ));

    s.hero(troll).level(21);
    s.advance(100.ms());
    s.observe(troll).max_hp.assert_eq(1620);
    s.observe(troll).max_mana.assert_eq(471);
    s.observe(troll).armor.assert_in(Interval::data(
        "L21 armor -1 + 90/6 + 90/30 = 17.00",
        Fixed::from_ratio(1698, 100)..=Fixed::from_ratio(1702, 100),
    ));

    s.hero(troll).level(30);
    s.advance(100.ms());
    s.observe(troll).max_hp.assert_eq(2060);
    s.observe(troll).max_mana.assert_eq(579);
    s.observe(troll).attack_damage.assert_eq(150);
    s.observe(troll).armor.assert_in(Interval::data(
        "L30 armor -1 + 119.7/6 + 119.7/30 = 22.94",
        Fixed::from_ratio(2292, 100)..=Fixed::from_ratio(2296, 100),
    ));

    // Continuous Battle Stance armor with non-multiple-of-30 bonus AS (Gloves +20 AS -> +0.667 armor)
    // and +60 AS Hyperstone (+2.0 armor), persisting in Ranged under Break (not breakable).
    s.hero(troll).item(ItemId::GLOVES);
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "L30 + Gloves (+20/30 = +0.667 armor -> 23.61)",
        Fixed::from_ratio(2359, 100)..=Fixed::from_ratio(2363, 100),
    ));
    s.hero(troll).item("item_hyperstone");
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "L30 + Gloves + Hyperstone (+60/30 = +2.0 armor -> 25.61)",
        Fixed::from_ratio(2559, 100)..=Fixed::from_ratio(2563, 100),
    ));
    s.hero(foe).control(troll, ControlKind::Break, 2.s());
    s.advance(200.ms());
    s.observe(troll).broken.assert_true();
    s.observe(troll).armor.assert_in(Interval::data(
        "Battle Stance armor persists under Break (25.61)",
        Fixed::from_ratio(2559, 100)..=Fixed::from_ratio(2563, 100),
    ));
    s.advance(2.2.s());

    // Switch Stance works while Silenced: switches to Melee (range 150 -> walks east toward 350u foe)
    // while keeping identical Battle Stance armor.
    s.hero(foe).control(troll, ControlKind::Silence, 3.s());
    s.advance(100.ms());
    s.observe(troll).silenced.assert_true();
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Melee stance keeps identical Battle Stance armor (25.61)",
        Fixed::from_ratio(2559, 100)..=Fixed::from_ratio(2563, 100),
    ));
    s.hero(troll).attack(foe);
    s.advance(400.ms());
    s.hero(troll).hold();
    s.observe(troll).pos.assert_within(
        arena_east(126),
        Interval::data(
            "Melee walks ~116..136u east in 0.4s at 290 MS",
            fx(0)..=fx(20),
        ),
    );

    // Switching back to Ranged while Invisible (Shadow Blade) does NOT break invisibility,
    // and Ranged Troll attacks 350u foe without walking east.
    s.hero(troll)
        .at(ARENA_WEST)
        .hold()
        .item("item_invis_sword")
        .use_item("item_invis_sword")
        .until_cast();
    s.advance(500.ms());
    s.observe(troll).invisible.assert_true();
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.observe(troll).invisible.assert_true();
    s.hero(troll).attack(foe);
    s.advance(200.ms());
    s.hero(troll).hold();
    s.observe(troll).pos.assert_within(
        ARENA_WEST,
        Interval::data("Ranged attacks from 0u", fx(0)..=fx(5)),
    );
}

#[test]
#[ignore = "pv3 RED: dotaoss truncates the 3.3 AGI gain to Q16.16 (89.99.. AGI at L21, attack_damage 120); live Dota 7029 adds the gain in float32 each level and reaches 90 AGI (121)"]
fn troll_warlord_fractional_agi_growth_l11_and_l21_attack_damage() {
    let (mut s, [troll, _foe]) = TestServer::arena([
        me().level(1).no_auto_attack(),
        Seat::dire(HeroId::LION).east(500).no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Controls: L1 (55) and L6 (71) agree in both engines.
    s.observe(troll).attack_damage.assert_eq(55);
    s.hero(troll).level(6);
    s.advance(100.ms());
    s.observe(troll).attack_damage.assert_eq(71);

    // Live Dota 7029 adds 3.3 AGI in float32 at every level: the sum lands just below 57 at L11
    // (both engines 87) and on 90 at L21, where dotaoss's Q16.16 gain falls short (120).
    s.hero(troll).level(11);
    s.advance(100.ms());
    s.observe(troll).attack_damage.assert_in(Interval::data(
        "L11 AGI 24 + 10 float32 steps of 3.3 = 56.99.. -> 31 + 56",
        87..=87,
    ));
    s.hero(troll).level(21);
    s.advance(100.ms());
    s.observe(troll).attack_damage.assert_in(Interval::data(
        "L21 AGI 24 + 20 float32 steps of 3.3 = 90.00.. -> 31 + 90",
        121..=121,
    ));
}

#[test]
#[ignore = "pv3 RED: Switch Stance melee stance persists through death and respawn in live Dota 7029 (dotaoss strips TROLL_MELEE_STANCE on death)"]
fn switch_stance_melee_persists_through_death_and_respawn() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(7).learn(Ab::BERSERKERS_RAGE, 4).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(15)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control: Ranged MS = 290; after Switch Stance -> Melee MS = 320 (+30 from Berserker's Rage R4).
    s.observe(troll).move_speed.assert_eq(fx(290));
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.observe(troll).move_speed.assert_eq(fx(320));

    // Die naturally to enemy damage and wait for respawn (L7 respawn completes within 28s).
    s.hero(foe).hit(troll, 5000, Dk::Pure);
    s.advance(200.ms());
    s.observe(troll).alive.assert_false();
    s.advance(28.s());
    s.observe(troll).alive.assert_true();
    s.advance(100.ms());

    // Live Dota 7029: Troll stays in Melee stance after respawn (MS 320).
    // dotaoss (`systems/troll_warlord.rs:149`): strips TROLL_MELEE_STANCE on death (MS 290).
    s.observe(troll).move_speed.assert_eq(fx(320));
}
