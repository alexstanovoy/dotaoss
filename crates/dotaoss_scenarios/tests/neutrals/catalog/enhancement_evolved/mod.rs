//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Evolved (`item_enhancement_evolved`, Tier 4).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_evolved_primary_stat_all_four_types_bonus_potency_20pct_and_illusion() {
    // Evolved (`item_enhancement_evolved`, Tier 4):
    //   Passive:
    //     +20 primary_stat (STR / AGI / INT heroes),
    //     +12 primary_stat_universal (+12 STR/AGI/INT for Universal heroes),
    //     +20% bonus_potency (scales `apply_effectiveness` item effects by 1.20x!).
    //   Pair with T4 `item_fallen_sky` (zero passive stat confounds!).
    // 1. Pudge (STR): base 700 HP + 20 STR (+400) = 1100 max_hp.
    // 2. Sniper (AGI): base 27 AGI (4.5 armor) + 20 AGI -> 47/6 = 7.833 armor.
    // 3. Lion (INT): base 303 mana + 20 INT (+240) = 543 max_mana.
    // 4. Death Prophet (Universal, 21/17/24 -> 620 HP, 363 mana, 1+17/6=3.833 armor):
    //    +12 all stats -> 860 max_hp, 507 max_mana, 5.833 armor!
    // 5. +20% bonus_potency on Eye of Skadi (-40% ranged slow -> -48% = 290 * 0.52 = 150.8 MS vs plain 174 MS)!
    // 6. Manta illusion inherits Lion's Evolved +20 INT (+240 mana -> 303 + 240 + 120 = 663)!
    // 7. Break does NOT disable Evolved!
    let (mut s, [pudge, sniper, lion, dp, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::rad(HeroId::SNIPER).level(1).east(150).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_skadi")
            .neutral(4, "item_fallen_sky", Some(item("item_enhancement_evolved"))),
        Seat::rad(HeroId::DEATH_PROPHET).level(1).east(450).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::dire(HeroId::LION).level(1).east(750),
    ])
    .passive()
    .build();

    // 1. STR / AGI / INT / Universal exact bonuses!
    s.observe(pudge).max_hp.assert_eq(1100);
    s.observe(sniper).armor.assert_in(Interval::data(
        "Sniper L1 (27 AGI) + Evolved (+20 AGI) = 47/6 = 7.833 armor",
        Fixed::from_ratio(781, 100)..=Fixed::from_ratio(786, 100),
    ));
    // Lion + Skadi (+32 all stats = +384 mana) + Evolved (+20 INT = +240 mana) = 303 + 384 + 240 = 927 max_mana!
    s.observe(lion).max_mana.assert_eq(927);
    s.observe(dp).max_hp.assert_eq(860);
    s.observe(dp).max_mana.assert_eq(507);
    s.observe(dp).armor.assert_in(Interval::data(
        "Death Prophet L1 (1 + 17/6) + Evolved Universal (+12 AGI -> +2.0) = 5.833 armor",
        Fixed::from_ratio(581, 100)..=Fixed::from_ratio(586, 100),
    ));

    // 2. +20% bonus_potency (even while Broken!): Skadi -40% ranged slow becomes -48% -> 290 * 0.52 = 150.8 MS!
    s.hero(lion)
        .control(Target::None, ControlKind::Break, 3.s());
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Evolved +20% potency amplifies Skadi -40% slow to -48% (290 * 0.52 = 150.8 MS)",
        Fixed::from_ratio(1505, 10)..=Fixed::from_ratio(1511, 10),
    ));

    // 3. Manta illusion inherits Evolved primary stat (+20 INT on Lion -> 927 + 120 = 1047 max_mana)!
    s.hero(lion).item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(1047);
}

/// Evolved (+20% `bonus_potency`) extends Silver Edge's `apply_effectiveness` Break duration from
/// 5.0s to 6.0s, and Manta illusions apply the scaled illusion Skadi slow (`226.2` MS).
#[test]
fn enhancement_evolved_extends_silver_edge_break_to_6s_and_illusion_skadi() {
    let (mut s, [am, lion, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .at(ARENA_WEST)
            .item("item_silver_edge")
            .neutral(4, "item_fallen_sky", Some(item("item_enhancement_evolved"))),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, 200)
            .item("item_skadi")
            .item("item_manta")
            .neutral(4, "item_fallen_sky", Some(item("item_enhancement_evolved"))),
        Seat::dire(HeroId::AXE)
            .east(140)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION).offset(300, 200).item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe1).until_hit_on(foe1);
    s.hero(am).stop();
    s.observe(foe1).broken.assert_true();
    s.advance(5.4.s());
    s.observe(foe1).broken.assert_true();
    s.advance(1.0.s());
    s.observe(foe1).broken.assert_false();

    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.unit(ill).hold();
    s.advance(100.ms());
    s.unit(ill).attack(foe2).until_hit_on(foe2);
    s.unit(ill).stop();
    s.observe(foe2).move_speed.assert_ratio(
        1131,
        5,
        "Manta illusion Skadi slow with Evolved = 226.2 MS",
    );
}
