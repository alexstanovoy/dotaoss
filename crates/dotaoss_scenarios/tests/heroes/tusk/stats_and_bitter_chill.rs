//! Base stats, level growth, L15R HP talent, and Bitter Chill innate tests for Tusk.

use super::*;
use dotaoss_proto::{EffectId as Ef, HeroId, ItemId, fixed};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatSpec, TestServer, arena_east};

#[test]
fn base_stats_l1_growth_and_l15_hp_talent() {
    // L1 Tusk: 23 STR (+3.9), 23 AGI (+1.9), 18 INT (+1.8), 1 base armor, 310 MS, 29..33 dmg.
    // max_hp = 200 + 23*20 = 660, max_mana = 75 + 18*12 = 291, armor = 1 + 23/6 = 29/6.
    let (mut s, [t, _foe]) = duel(me(), target_pudge(500));
    s.observe(t).max_hp.assert_eq(660);
    s.observe(t).max_mana.assert_eq(291);
    s.observe(t).move_speed.assert_eq(fixed!(310));
    s.observe(t).armor.assert_ratio(29, 6, "1 + 23 AGI / 6");
    s.observe(t)
        .attack_damage
        .assert_in(Interval::data("29..=33 base + 23 STR", 52..=56));

    // L11 (+10 levels): STR = 23 + 39 = 62 -> 1440 HP;
    // AGI = 23 + 19 = 42 -> 1 + 42/6 = 8.0 armor (within Q16.16 2-ULP);
    // INT = 18 + 18 = 36 -> 75 + 36*12 = 507 mana.
    s.hero(t).level(11);
    s.observe(t).max_hp.assert_eq(1440);
    s.observe(t).max_mana.assert_eq(507);
    s.observe(t).armor.assert_in(Interval::data(
        "1 + 42 AGI / 6 = 8.0 (Q16.16 rounding)",
        dotaoss_proto::Fixed::try_from_ratio(799, 100).expect("7.99")
            ..=dotaoss_proto::Fixed::try_from_ratio(801, 100).expect("8.01"),
    ));

    // L15 (+14 levels): STR = 23 + floor(54.6) = 77 -> 200 + 77*20 = 1740 HP.
    // L15R (`special_bonus_hp_325`): +325 max HP -> 2065 HP.
    s.hero(t).level(15);
    s.observe(t).max_hp.assert_eq(1740);
    s.hero(t).talent("special_bonus_hp_325");
    s.observe(t).max_hp.assert_eq(2065);

    // L25 (+24 levels): STR = 23 + floor(93.6) = 116 -> 200 + 116*20 + 325 = 2845 HP;
    // INT = 18 + floor(43.2) = 61 -> 75 + 61*12 = 807 mana.
    s.hero(t).level(25);
    s.observe(t).max_hp.assert_eq(2845);
    s.observe(t).max_mana.assert_eq(807);
}

#[test]
fn bitter_chill_innate_active_at_l1_radius_boundary_aoe_bonus_and_skips_creeps() {
    // Bitter Chill innate (350 radius, KV marks `affected_by_aoe_increase = 1`): affects enemy
    // heroes at L1, skips lane creeps, absent at 380u, widened to 410u with Gleipnir (+60 AoE).
    let (mut s, [t, near_foe, far_foe]) =
        arena_passive([me(), target_pudge(250), target_sven(380)]);
    let creep = s.spawn_demo_melee_creep(t, Team::Dire, dotaoss_testkit::arena_offset(150, 100));
    s.advance(600.ms());

    s.observe(near_foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_true();
    s.observe(far_foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_false();
    s.observe(creep)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_false();

    // Gleipnir widens radius from 350 to 410, reaching far_foe at 380u.
    // Confirmed Valve 7.42a (build 7029) bug: even though `tusk_bitter_chill` KV sets
    // `affected_by_aoe_increase = 1` and `GetSpecialValueFor("radius")` returns 410, the aura
    // stays at 350u in Dota 7029.
    s.hero(t).item("item_gungir");
    s.advance(600.ms());
    s.observe(far_foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .expect_dota_bug(
            "tusk-bitter-chill-aoe-bonus",
            "Valve 7029: Bitter Chill aura stays at 350u despite KV affected_by_aoe_increase=1 and GetSpecialValueFor(radius)=410 with Gleipnir",
        )
        .assert_true();
}

#[test]
fn bitter_chill_disabled_by_break_and_restored_after_break_ends() {
    // At L25, Bitter Chill slows enemy attack speed by -87 AS (Pudge L1: 116 -> 29 AS -> ~1 hit in 4.0s).
    // L25 Tusk has ~12.4 armor (~41 dmg per Pudge hit): while Broken Pudge lands >= 2 hits (>= 75 dmg),
    // and after Break ends Bitter Chill returns (1 hit = 30..=55 dmg in 4.0s).
    let (mut s, [t, foe]) = duel(
        me().level(25).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        target_pudge(140),
    );
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);

    // While Broken, Pudge attacks at full un-slowed speed (>= 2 hits in 4.0s -> > 70 dmg).
    s.break_passives(t, 4.5.s());
    s.advance(100.ms());
    let mark_broken = s.checkpoint();
    let _ = s.hero(foe).attack(t);
    s.advance(4.0.s());
    s.hero(foe).stop();
    s.observe_damage_since(mark_broken, t)
        .total()
        .assert_in(Interval::data("three hits of 36..=41", 108..=123));

    // After Break ends and Pudge's attack cooldown resets, Bitter Chill slows Pudge to 1 hit in 4.0s.
    s.wait_status_end(t, Sf::BROKEN);
    s.advance(2.0.s());
    let mark_after = s.checkpoint();
    let _ = s.hero(foe).attack(t);
    s.advance(4.0.s());
    s.hero(foe).stop();
    s.observe_damage_since(mark_after, t)
        .total()
        .assert_in(Interval::data(
            "1 slowed Pudge hit over 4.0s after Break ends",
            30..=55,
        ));
}

#[test]
fn bitter_chill_attack_speed_slow_scales_with_level_and_blocked_by_bkb() {
    // Verify Bitter Chill visibly slows enemy attack cadence at L25 (-87 AS on Pudge L1:
    // base 1.7s BAT, 116 AS -> 29 AS -> ~5.8s/hit vs ~1.46s/hit when BKB blocks it).
    let (mut s, [t, foe]) = duel(
        me().level(25).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        target_pudge(140).item("item_black_king_bar"),
    );
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);

    // Under Bitter Chill (-87 AS), over 3.5s Pudge lands only 1 attack.
    let mark_slow = s.checkpoint();
    let _ = s.hero(foe).attack(t);
    s.advance(3.5.s());
    s.hero(foe).stop();
    let dmg_slow = s.observe_damage_since(mark_slow, t).total();
    dmg_slow.assert_in(Interval::data("1 slowed Pudge hit over 3.5s", 40..=80));

    // Under BKB, Bitter Chill is suppressed so Pudge attacks at normal ~1.46s cadence (>= 2 hits in 3.5s).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    let mark_bkb = s.checkpoint();
    let _ = s.hero(foe).attack(t);
    s.advance(3.5.s());
    s.hero(foe).stop();
    let dmg_bkb = s.observe_damage_since(mark_bkb, t).total();
    dmg_bkb.assert_in(Interval::data("two hits of 54..=62", 108..=124));
}

#[test]
fn bitter_chill_aura_lingers_half_a_second_after_leaving_radius() {
    let (mut s, [_tusk, foe]) = duel(me().level(10), target_pudge(200));
    s.wait_effect(foe, Ef::TUSK_BITTER_CHILL_SLOW);

    // Control: active inside 350u radius in both engines.
    s.observe(foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_true();

    // Move Pudge well outside the 350u aura; live lingers 0.50s (still present at +0.30s, gone by +0.75s).
    s.hero(foe).at(arena_east(1200));
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_true();

    // Control: expired past the 0.50s linger window in both engines.
    s.advance(450.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_false();
}

/// A hero of the Radiant that does only what it is ordered to.
fn quiet_rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn quiet_dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// An image of Tusk chills the heroes about it as he does.
#[test]
#[ignore = "pv3 RED: an illusion of Tusk spreads Bitter Chill (live attack speed 168 to 81; dotaoss leaves it)"]
fn bitter_chill_slows_the_attacks_of_a_hero_beside_an_illusion_of_tusk() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK).level(25).item(ItemId::MANTA),
        quiet_dire(HeroId::AXE).level(25).east(300),
    ])
    .build();
    let images = s.spawn_manta_illusions(tusk);
    for &image in &images {
        s.unit(image).hold();
    }
    s.hero(tusk).at(arena_east(-1500)).hold();
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::TUSK_BITTER_CHILL_SLOW)
        .assert_true();
}
