//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Aghanim's Scepter
//! (`item_ultimate_scepter`) and its recipes (`item_recipe_ultimate_scepter` cost 0,
//! `item_recipe_ultimate_scepter_2` 1600g Aghanim's Blessing upgrade).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Aghanim's Scepter (`item_ultimate_scepter`, 4200g = Point Booster 1200 + Staff 1000 + Ogre Axe 1000 + Blade 1000):
/// - Auto-combines from its 4 components (0 recipe cost).
/// - Stats: +10 all stats (+200 HP, +120 mana, +1.667 armor), +175 HP (+375 total), +175 mana (+295 total).
/// - Grants hero Scepter upgrade (L6 Lion Finger of Death: +100 damage 570 -> 670 AND splashes to adjacent enemies!).
/// - Backpack or foreign-owner transfer IMMEDIATELY disables Scepter stats and upgrade; restored after 6s unbackpack mute!
/// - `item_recipe_ultimate_scepter_2` (1600g) consumes Scepter into permanent Aghanim's Blessing (no slot/stats, keeps upgrade!).
/// - Manta illusions inherit +10 all stats, +175 HP, +175 mana.
#[test]
fn ultimate_scepter_auto_combine_stats_upgrade_backpack_blessing_illusions_and_foreign_mute() {
    let (mut s, [lion, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)]),
        Seat::rad(HeroId::LION)
            .level(6)
            .at(arena_east(120))
            .skills(&[(Ab::FINGER_OF_DEATH, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(560)) // 160u from foe1 -> hit by Scepter Finger splash!
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Baseline L6 Lion: base HP 120 + STR(23 + 5*2.2 = 34)*20 = 800 HP;
    // INT 19 + 5*3.5 = 36.5 -> floor 36 -> 75 + 36*12 = 507 mana.
    s.observe(lion).max_hp.assert_eq(800);
    s.observe(lion).max_mana.assert_eq(507);

    // Base Finger of Death (R1) = 570 Magical -> 570 * 0.72625 = 413.96 -> 413..=415 on foe1, 0 on foe2!
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(400.ms()); // 0.25s damage_delay
    s.observe_damage_since(m0, foe1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Base R1 Finger of Death 570 * 0.72625 = 414",
            413..=415,
        ));
    s.observe_damage_since(m0, foe2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);

    // Auto-combine from 4 components -> `item_ultimate_scepter` (+375 HP -> 1175, +295 mana -> 802).
    s.hero(lion)
        .item("item_point_booster")
        .item("item_staff_of_wizardry")
        .item("item_ogre_axe")
        .item("item_blade_of_alacrity");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(1175);
    s.observe(lion).max_mana.assert_eq(802);

    // 1. Scepter Finger of Death: 670 Magical -> 670 * 0.72625 = 486.58 -> 485..=488 on BOTH foe1 AND foe2!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    let m_scep = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_scep, foe1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Scepter R1 Finger 670 * 0.72625 = 486.6",
            485..=488,
        ));
    s.observe_damage_since(m_scep, foe2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Scepter R1 Finger splashes foe2 at 160u (486.6)",
            485..=488,
        ));

    // 2. Move Scepter to backpack: IMMEDIATELY loses stats (800 HP) AND Scepter upgrade (414 single-target)!
    s.hero(lion)
        .backpack("item_ultimate_scepter", 0)
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(800);
    let m_bp = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_bp, foe1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Backpacked Scepter drops Finger back to 414",
            413..=415,
        ));
    s.observe_damage_since(m_bp, foe2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);

    // Unbackpack + wait 6.2s mute -> Scepter stats (1175 HP) & upgrade return!
    s.hero(lion).unbackpack("item_ultimate_scepter", 1);
    s.advance(6.2.s());
    s.observe(lion).max_hp.assert_eq(1175);

    // 3. Manta illusion inherits Scepter (+375 HP, +295 mana) + Manta (+200 HP, +120 mana) -> 1375 HP, 922 mana!
    s.hero(lion).item("item_manta").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1375);
    s.observe(ill).max_mana.assert_eq(922);

    // 4. Foreign-owner mute: give Scepter to ally -> ally gains 0 stats (stays 800 HP) and 0 Scepter upgrade;
    //    original owner loses Scepter immediately!
    s.hero(lion).put_item("item_ultimate_scepter", ally);
    s.advance(300.ms());
    s.observe(lion)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(ally).max_hp.assert_eq(800);
    let m_ally = s.checkpoint();
    s.hero(ally).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_ally, foe2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);

    // 5. Return Scepter to Lion and upgrade via `item_recipe_ultimate_scepter_2` (1600g -> Aghanim's Blessing):
    //    consumes item (no slot, no stats -> back to 800 + 200 Manta = 1000 HP), permanently keeps Scepter upgrade!
    s.hero(ally).put_item("item_ultimate_scepter", lion);
    s.advance(300.ms());
    s.hero(lion)
        .item("item_recipe_ultimate_scepter_2")
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ultimate_scepter")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1000);
    let m_bl = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_bl, foe1)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Aghanim's Blessing permanently retains 670 Finger (486.6)",
            485..=488,
        ));
    s.observe_damage_since(m_bl, foe2)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Aghanim's Blessing permanently retains Finger splash",
            485..=488,
        ));
}

#[test]
fn ultimate_scepter_and_blessing_stats_do_not_double_stack() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(1),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();

    s.observe(lina).max_hp.assert_eq(620);
    s.hero(lina).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(995);

    // Consuming Aghanim's Blessing while also holding a Scepter keeps the Scepter's single +375 HP.
    s.hero(lina).item("item_ultimate_scepter_2");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(995);
}
