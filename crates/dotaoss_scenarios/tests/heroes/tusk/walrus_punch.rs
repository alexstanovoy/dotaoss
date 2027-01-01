//! Walrus PUNCH! (R) rank sweep, crit formula, talents, autocast, True Strike, BKB, ethereal, cleave, and dispels.

use super::*;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, fixed};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatSpec, TestServer};

#[test]
fn walrus_punch_rank_sweep_crit_formula_mana_cooldown_and_no_removed_slow() {
    // Ranks 1..3: bonus_damage 60/90/120, crit 200/250/300%, air_time 1.0s, CD 16/13/10s, mana 75.
    // Damage formula: (attack_dmg + bonus_damage) * crit_multiplier * armor_factor.
    // L18 Tusk: STR = 23 + floor(17*3.9 = 66.3) = 89 -> atk 118..122, max_mana = 75 + 48*12 = 651.
    // Target: L1 Lina (ranged -> 0 innate melee damage block, armor 3.5 -> * 1/1.21 = 0.82645, 290 MS).
    // R1: (118..122 + 60) * 2.0 * 0.82645 = 294..301.
    // R2: (118..122 + 90) * 2.5 * 0.82645 = 429..439.
    // R3: (118..122 + 120) * 3.0 * 0.82645 = 590..601.
    let (mut s, [t, foe]) = duel(
        me().level(18),
        dire(Hero::LINA, 120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    for (expected_cd, lo, hi) in [(16.s(), 293, 302), (13.s(), 429, 440), (10.s(), 589, 602)] {
        s.hero(t).learn(Ab::WALRUS_PUNCH, 1).refresh();
        s.hero(foe).refresh();
        let mark = s.checkpoint();
        s.hero(t)
            .cast_on(Ab::WALRUS_PUNCH, foe)
            .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
            .stop();
        s.observe(t).mana.assert_eq(651 - 75);
        s.observe(t)
            .ability(Ab::WALRUS_PUNCH)
            .cooldown
            .assert_in(Interval::data(
                "Walrus Punch CD",
                (expected_cd - 200.ms())..=expected_cd,
            ));
        s.observe(foe).stunned.assert_true();
        s.observe(foe).phased.assert_true();
        // Removed 40% slow must NOT be applied.
        s.observe(foe).move_speed.assert_eq(fixed!(290));
        s.observe_damage_since(mark, foe)
            .total()
            .assert_in(Interval::data(
                "(118..122 + bonus) * crit * 0.82645",
                lo..=hi,
            ));
        s.wait_effect_end(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
        s.observe(foe).stunned.assert_false();
    }
}

#[test]
fn walrus_punch_l10_air_time_and_l20_crit_talents() {
    // L10L (`special_bonus_unique_tusk_7`): +0.75s air_time (1.0 -> 1.75s).
    // L20L (`special_bonus_unique_tusk`): +75% crit (300% -> 375%); learn via order so Dota updates crit.
    // L20 Tusk: STR = 23 + floor(19*3.9 = 74.1) = 97 -> atk 126..130.
    // R3 + L20L on L1 Lina (ranged, 3.5 armor -> * 0.82645): (126..130 + 120) * 3.75 * 0.82645 = 762..775.
    let (mut s, [t, foe]) = duel(
        me().level(20)
            .learn(Ab::WALRUS_PUNCH, 3)
            .talent("special_bonus_unique_tusk_7"),
        dire(Hero::LINA, 120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    s.hero(t).talent("special_bonus_unique_tusk").refresh();
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe_damage_since(mark, foe)
        .total()
        .assert_in(Interval::data(
            "(126..130 + 120) * 3.75 * 0.82645",
            761..=776,
        ));

    // Air stun is still active at 1.4s (> 1.0s base) and gone by 1.95s.
    s.advance(1.4.s());
    s.observe(foe).stunned.assert_true();
    s.advance(550.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn walrus_punch_pierces_bkb_true_strike_evasion_and_bypasses_linkens_lotus() {
    // Pierces BKB (damage + air stun) and ignores Linken's Sphere and Lotus Orb.
    let (mut s, [t, foe]) = duel(
        me().level(18).learn(Ab::WALRUS_PUNCH, 3),
        target_pudge(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
            "item_sphere",
            "item_lotus_orb",
        ]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe(foe).stunned.assert_true();
    s.observe(t).stunned.assert_false();
    s.observe(foe).item("item_sphere").cooldown.assert_eq(0.s());
    // Lotus (+10 armor) + Sphere (+16 AGI -> +2.67 armor) + Pudge base 2.17 = 14.83 armor (*0.529):
    // ~720 * 0.529 = ~375.
    s.observe_damage_since(mark, foe)
        .total()
        .assert_in(Interval::data(
            "Walrus Punch R3 through BKB/Lotus/Sphere armor",
            355..=395,
        ));

    // True Strike lands through Windranger's 100% Windrun evasion.
    let (mut s2, [t2, wr]) = duel(
        me().level(18).learn(Ab::WALRUS_PUNCH, 3),
        dire(Hero::WINDRUNNER, 120)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    );
    s2.hero(wr).cast(Ab::WINDRUN).until_cast();
    let mark_wr = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::WALRUS_PUNCH, wr)
        .until_effect(wr, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s2.observe(wr).stunned.assert_true();
    s2.observe_damage_since(mark_wr, wr)
        .total()
        .assert_in(Interval::data("543 for 120, the roll 118..=122", 534..=553));
}

#[test]
fn walrus_punch_autocast_ethereal_silence_disarm_and_cleave_stacking() {
    // Autocast triggers Walrus PUNCH! on a normal right-click attack, spending mana & CD.
    let (mut s, [t, foe]) = duel(
        me().level(18).learn(Ab::WALRUS_PUNCH, 3),
        target_pudge(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_ghost",
        ]),
    );
    s.hero(t).toggle_auto(Ab::WALRUS_PUNCH);
    s.hero(t)
        .attack(foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe(foe).stunned.assert_true();
    s.observe(t)
        .ability(Ab::WALRUS_PUNCH)
        .cooldown
        .assert_in(Interval::data("10 s from the punch", 9.9.s()..=10.s()));

    // Ethereal target rejects manual Walrus PUNCH! (0 damage, no air stun).
    s.wait_effect_end(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
    s.hero(t).toggle_auto(Ab::WALRUS_PUNCH).refresh();
    s.hero(foe).use_item("item_ghost").until_cast();
    s.wait_status(foe, Sf::ETHEREAL);
    let mark_eth = s.checkpoint();
    s.hero(t)
        .try_cast_on(Ab::WALRUS_PUNCH, foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe_damage_since(mark_eth, foe).total().assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_PUNCH_AIR)
        .assert_false();

    // Silence blocks manual Walrus PUNCH! cast; Disarm blocks manual Walrus PUNCH! cast.
    s.wait_status_end(foe, Sf::ETHEREAL);
    s.hero(t).control(t, ControlKind::Silence, 1.5.s());
    s.observe(t).silenced.assert_true();
    s.hero(t)
        .try_cast_on(Ab::WALRUS_PUNCH, foe)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(t)
        .ability(Ab::WALRUS_PUNCH)
        .cooldown
        .assert_eq(0.s());
    s.wait_status_end(t, Sf::SILENCED);

    s.hero(t).control(t, ControlKind::Disarm, 1.5.s());
    s.observe(t).disarmed.assert_true();
    s.hero(t)
        .try_cast_on(Ab::WALRUS_PUNCH, foe)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(t)
        .ability(Ab::WALRUS_PUNCH)
        .cooldown
        .assert_eq(0.s());
    s.wait_status_end(t, Sf::DISARMED);

    // Battle Fury cleaves the Walrus PUNCH! critical strike onto a nearby enemy behind the target.
    let (mut s2, [t2, front, back]) = arena_passive([
        me().level(18).learn(Ab::WALRUS_PUNCH, 3).item("item_bfury"),
        target_pudge(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        target_sven(240).items(["item_vitality_booster", "item_vitality_booster"]),
    ]);
    let mark_c = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::WALRUS_PUNCH, front)
        .until_effect(front, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s2.observe_damage_since(mark_c, back)
        .total()
        .assert_in(Interval::data(
            "436 for 170, the roll 168..=172 and a point a hit",
            425..=447,
        ));
}

#[test]
fn walrus_punch_l25_passive_proc_triggers_free_with_zero_cd() {
    // L25L (`special_bonus_unique_tusk_4`): 12% chance on normal attacks to trigger Walrus PUNCH!
    // with 0 mana cost and 0 cooldown.
    let (mut s, [t, foe]) = duel(
        me().level(25)
            .learn(Ab::WALRUS_PUNCH, 3)
            .talent("special_bonus_unique_tusk_4")
            .items(["item_moon_shard", "item_moon_shard", "item_moon_shard"]),
        target_pudge(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_heart",
        ]),
    );
    s.hero(t)
        .attack(foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe(t)
        .ability(Ab::WALRUS_PUNCH)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7.42a (build 7029): Tusk's L25L (`special_bonus_unique_tusk_4`) 12% passive Walrus
/// PUNCH! proc is NOT disabled by Break (`tusk_walrus_punch` is not marked `IsBreakable`).
/// `dotaoss` checks `&& !self.broken(attacker)` (`systems/tusk.rs:455`) and suppresses all procs
/// while Broken.
#[test]
fn walrus_punch_l25_passive_proc_still_triggers_while_broken() {
    let (mut s, [t, foe]) = duel(
        me().level(25)
            .learn(Ab::WALRUS_PUNCH, 3)
            .talent("special_bonus_unique_tusk_4")
            .items(["item_moon_shard", "item_moon_shard", "item_moon_shard"]),
        target_pudge(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_heart",
        ]),
    );
    s.break_passives(t, 12.0.s());
    s.observe(t).broken.assert_true();
    s.hero(t)
        .attack(foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR)
        .stop();
    s.observe(t).broken.assert_true();
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_PUNCH_AIR)
        .assert_true();
}

/// Walrus PUNCH! disables unit collision on its victim during the airborne stun.
#[test]
fn dotaoss_bug_airborne_walrus_punch_victim_is_phased() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tusk, sven]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(6)
            .learn(Ab::WALRUS_PUNCH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, sven)
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Dota waits for the attack windup to finish before charging mana for Walrus PUNCH!
/// `crates/dotaoss_server/src/game/systems/tusk.rs:411` resolves the attack immediately on cast,
/// so the cast pays at once. Rule class is attack ability windup.
#[test]
fn dotaoss_bug_walrus_punch_spends_mana_after_the_attack_windup() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(6)
            .learn(Ab::WALRUS_PUNCH, 1)
            .mana(200)
            .passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ])
    .build();
    let _ = s.hero(tusk).cast_on(Ab::WALRUS_PUNCH, axe);
    s.advance(100.ms());
    s.observe(tusk).mana.assert_eq(200);
}

/// A hero of the Radiant that does only what it is ordered to.
fn quiet_rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn quiet_dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// Status Resistance shortens no flight: a punched hero falls after the whole second.
#[test]
#[ignore = "pv3 RED: Status Resistance does not shorten the flight of Walrus PUNCH! (live 1 s at 50%; dotaoss 0.5 s)"]
fn walrus_punch_keeps_a_status_resistant_hero_in_the_air_for_a_second() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK).level(18).learn(Ab::WALRUS_PUNCH, 3),
        quiet_dire(HeroId::PUDGE)
            .level(18)
            .east(120)
            .item(ItemId::HEART),
    ])
    .build();
    s.set_status_resist(foe, 5_000, 30.s());
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_PUNCH_AIR)
        .assert_true();
    s.observe(foe).stunned.assert_true();
}

/// How many of the procs in `outcomes` came within `span` attacks of the one before.
fn procs_soon_after_another(outcomes: &[bool], span: usize) -> usize {
    let at: Vec<usize> = (0..outcomes.len()).filter(|&i| outcomes[i]).collect();
    at.windows(2)
        .filter(|pair| pair[1] - pair[0] <= span)
        .count()
}

/// The 12% punch grows likelier with every attack that did not carry it, so it seldom comes twice
/// within three attacks: 12% of the time, and not 32% as with an even roll.
#[test]
#[ignore = "pv3 RED: the 12% punch is pseudo-random (live 12 in 100 within three attacks of another; dotaoss rolls evenly)"]
fn walrus_punch_talent_rolls_with_the_pseudo_random_distribution() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK)
            .level(25)
            .learn(Ab::WALRUS_PUNCH, 3)
            .talent("special_bonus_unique_tusk_4")
            .items(["item_moon_shard"; 5]),
        quiet_dire(HeroId::PUDGE)
            .level(30)
            .east(120)
            .items([ItemId::HEART; 6]),
    ])
    .build();
    let punched: Vec<bool> = s
        .sample_hero_swings(tusk, foe, 900)
        .iter()
        .map(|swing| swing.critical)
        .collect();
    let procs = punched.iter().filter(|&&punch| punch).count();
    Interval::data("12% of 900", 80..=136).assert_contains(procs, "punches");
    Interval::data("12% of 108 with room for chance", 0..=procs * 22 / 100)
        .assert_contains(procs_soon_after_another(&punched, 3), "soon after another");
}

#[test]
fn walrus_punch_lifts_roshan() {
    let (mut s, [tusk, _foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK)
            .level(18)
            .learn(Ab::WALRUS_PUNCH, 3)
            .items([ItemId::HEART; 4]),
        quiet_dire(HeroId::AXE).east(1500),
    ])
    .build();
    let (roshan, _) = s.find_roshan_in_pit(tusk);
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, roshan)
        .until_effect(roshan, Ef::TUSK_WALRUS_PUNCH_AIR);
    s.observe(roshan).stunned.assert_true();
}
