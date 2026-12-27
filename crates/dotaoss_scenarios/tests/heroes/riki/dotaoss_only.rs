//! What the client is told about Riki, the reach of his casts, and the experience a replay cannot pay
//! him.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Blink Strike's told reach stays at its first rank's: live 600/700/800/900 by rank, dotaoss 600 at every rank"]
fn blink_strike_reach_grows_with_its_rank() {
    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(riki).learn(Ab::BLINK_STRIKE, 1);
        s.advance(100.ms());
        told.push(s.view(riki).ability(Ab::BLINK_STRIKE).range());
    }
    assert_eq!(told[0], Some(600), "rank 1 is told right");
    assert_eq!(told, [600, 700, 800, 900].map(Some));
}

#[test]
#[ignore = "pv3 RED: Tricks of the Trade's told reach ignores Aghanim's Scepter: live 900, dotaoss 400"]
fn tricks_of_the_trade_reach_grows_with_a_scepter() {
    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI)
        .level(12)
        .learn(Ab::TRICKS_OF_THE_TRADE, 1)])
    .build();
    let reach = |s: &TestServer| s.view(riki).ability(Ab::TRICKS_OF_THE_TRADE).range();
    assert_eq!(reach(&s), Some(400));
    s.hero(riki).scepter();
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(900));
}

/// A kill pays Cloak and Dagger's bonus on top of the kill's own experience.
///
/// Dota 7.42a (build 7029) pays it to a player's hero: a rank 3 Riki that shares a level 1 Lion's
/// 101 with an ally gets 350, and 101 for an assist. A hero a script creates is nobody's and gets
/// the 101 alone, so the spectator here keeps this test out of the replays.
#[test]
fn cloak_and_dagger_pays_its_kill_bonus_xp_by_rank() {
    let (mut s, [riki, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RIKI).level(18).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .with_spectator()
    .build();

    // Control: solo kill L1 Lion WITHOUT Cloak and Dagger learned (R0 -> ~100/101 XP).
    s.hero(foe1).set_pools(10, 100);
    s.advance(100.ms());
    let xp0 = s.observe(riki).xp;
    s.hero(riki).attack(foe1);
    s.advance(1.0.s());
    s.hero(riki).hold();
    s.observe(foe1).alive.assert_false();
    (s.observe(riki).xp - xp0).assert_in(Interval::data(
        "Control R0 solo L1 kill XP: live Dota 7029 101",
        100..=101,
    ));

    // R3 Cloak and Dagger adds its 300 (KV bonus_xp_kill 100/200/300).
    s.hero(riki)
        .learn(Ab::CLOAK_AND_DAGGER, 3)
        .at(arena_east(140))
        .hold();
    s.hero(foe2).set_pools(10, 100);
    s.advance(100.ms());
    let xp1 = s.observe(riki).xp;
    s.hero(riki).attack(foe2);
    s.advance(1.0.s());
    s.hero(riki).hold();
    s.observe(foe2).alive.assert_false();
    (s.observe(riki).xp - xp1).assert_in(Interval::data(
        "R3 Cloak solo L1 kill XP: 100 and the bonus of 300",
        400..=401,
    ));
}

#[test]
#[ignore = "pv3 RED: Riki innate Backstab modifier uses wrong word order (live Dota 7029: modifier_innate_riki_backstab; dotaoss: modifier_riki_innate_backstab)"]
fn riki_innate_backstab_modifier_has_the_name_of_dota() {
    // Live Dota 7029 puts `modifier_innate_riki_backstab` on Riki at spawn; dotaoss registers
    // `EffectId::RIKI_INNATE_BACKSTAB` under `modifier_riki_innate_backstab`.
    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI).level(1)]).build();
    s.advance(100.ms());
    s.observe(riki).alive.assert_true();
    let key = dotaoss_core::effect_def(dotaoss_proto::EffectId::RIKI_INNATE_BACKSTAB)
        .expect("Riki innate backstab effect registered")
        .key;
    assert_eq!(key, "modifier_innate_riki_backstab");
}
