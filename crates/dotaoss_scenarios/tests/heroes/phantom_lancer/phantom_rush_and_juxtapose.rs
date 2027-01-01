//! Phantom Rush (E) and Juxtapose (R + Shard) scenarios for Phantom Lancer.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use super::fx;

#[test]
fn pl_phantom_rush_speed_phased_toggle_zero_cd_break_and_scepter_pass_through() {
    // Phantom Rush (phantom_lancer_phantom_edge):
    // 1. Triggers on attack order in [275..825]u at R4: 800 MS + phased, 3s CD!
    // 2. Toggling Phantom Rush does NOT start its cooldown (cd == 0s) AND disables rushing!
    // 3. Silver Edge Break suppresses Phantom Rush without spending CD!
    // 4. Scepter extends max range to 1350 (rushes at 1100u!) and spawns a Juxtapose illusion on pass-through!
    let (mut s, [pl, sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(10)
            .skills(&[(Ab::PHANTOM_RUSH, 4), (Ab::JUXTAPOSE, 1)]),
        Seat::dire(HeroId::SVEN)
            .offset(225, 75)
            .level(1)
            .item(ItemId::SILVER_EDGE),
        Seat::dire(HeroId::PUDGE).east(550).level(1),
    ])
    .passive()
    .build();

    // 1. Toggle OFF leaves CD at 0s (and prevents rushing)!
    s.hero(pl).try_cast(Ab::PHANTOM_RUSH).allow_rejected();
    s.advance(300.ms());
    s.observe(pl)
        .ability(Ab::PHANTOM_RUSH)
        .cooldown
        .assert_eq(0.ms());

    s.hero(pl).attack(foe);
    s.advance(200.ms());
    s.observe(pl)
        .has_effect(Ef::PHANTOM_RUSH_BOOST)
        .assert_false();
    s.hero(pl).stop();
    s.hero(pl).at(ARENA_WEST).hold();

    // Toggle back ON -> attacking foe at 550u triggers 800 MS + phased!
    s.hero(pl).try_cast(Ab::PHANTOM_RUSH).allow_rejected();
    s.advance(200.ms());
    s.hero(pl).attack(foe);
    s.wait_for_effect(pl, Ef::PHANTOM_RUSH_BOOST, 1.0.s());
    s.observe(pl).move_speed.assert_eq(fx(800));
    s.observe(pl).phased.assert_true();
    s.hero(pl).stop();
    s.advance(200.ms());
    s.observe(pl)
        .has_effect(Ef::PHANTOM_RUSH_BOOST)
        .assert_false();

    // 2. Silver Edge Break suppresses Phantom Rush without spending CD!
    s.hero(pl).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(sven).at(arena_east(140)).hold();
    s.advance(100.ms());
    s.hero(sven).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(sven, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(sven).attack(pl).until_hit_on(pl);
    s.hero(sven).stop();
    s.observe(pl).broken.assert_true();
    s.hero(pl).attack(foe);
    s.advance(200.ms());
    s.observe(pl)
        .has_effect(Ef::PHANTOM_RUSH_BOOST)
        .assert_false();
    s.observe(pl)
        .ability(Ab::PHANTOM_RUSH)
        .cooldown
        .assert_eq(0.ms());
    s.hero(pl).stop();
    s.advance(5.2.s());

    // 3. Scepter extends max distance to 1350 (triggers at 1100u!) and spawns Juxtapose illusion on pass-through!
    s.hero(pl)
        .at(ARENA_WEST)
        .hold()
        .scepter()
        .refresh_hero(true, true);
    s.hero(sven).at(offset(ARENA_WEST, 225, 75)).hold();
    s.hero(foe).at(arena_east(1100)).hold();
    s.advance(100.ms());
    s.hero(pl).attack(foe);
    s.wait_for_effect(pl, Ef::PHANTOM_RUSH_BOOST, 1.0.s());
    s.advance(0.6.s());
    let pass_ill = s.illusion(pl, 0);
    s.observe(pass_ill).alive.assert_true();
    s.hero(pl).stop();
    s.unit(pass_ill).stop();
}

#[test]
fn pl_phantom_rush_toggle_immediate_mid_tp_scroll() {
    // Phantom Rush is IMMEDIATE | NO_TARGET | TOGGLE | IGNORE_SILENCE WITHOUT IGNORE_CHANNEL!
    // Control: bare TP Scroll completes (>800u from ARENA_WEST).
    // Test: ordering Phantom Rush toggle mid-TP Scroll keeps TP channeling on live.
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(7)
            .learn(Ab::PHANTOM_RUSH, 1)
            .item("item_tpscroll"),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    // Control: bare TP Scroll completes!
    s.hero(pl).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pl)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(pl).pos.assert_outside(ARENA_WEST, fx(800));

    // Return to ARENA_WEST, 2nd TP Scroll to Radiant fountain (2200,2200), toggle Phantom Rush mid-TP!
    s.hero(pl)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pl)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(pl).try_cast(Ab::PHANTOM_RUSH).allow_rejected();
    s.advance(3.6.s());
    s.observe(pl).pos.assert_outside(ARENA_WEST, fx(800));
    // The toggle never enters a cooldown in either engine (live act 0s / SOFT 0s) and has no oracle-observable
    // toggle state, so the replay cannot prove that live took the order.
    s.observe(pl)
        .ability(Ab::PHANTOM_RUSH)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn pl_juxtapose_shard_invis_ms_cd_and_breaks_on_spell_or_attack() {
    // Shard Juxtapose active:
    // 1. Mana 75, CD 20s, 8s invisibility (JUXTAPOSE_INVIS, invisible=true, phased=true, +15% MS = 327.75)!
    // 2. Spell cast (Spirit Lance) breaks Juxtapose invisibility!
    // 3. Attacking enemy in melee reach (130u < 225u) breaks Juxtapose invisibility!
    let (mut s, [pl, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(20)
            .skills(&[(Ab::SPIRIT_LANCE, 1), (Ab::JUXTAPOSE, 1)])
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(130)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Cast Shard Juxtapose -> 75 mana, 20s CD, invisible + phased + 327.75 MS!
    s.hero(pl).cast(Ab::JUXTAPOSE).until_cast();
    s.observe(pl)
        .ability(Ab::JUXTAPOSE)
        .cooldown
        .assert_in(Interval::data(
            "Shard Juxtapose 20s CD",
            19.7.s()..=20.0.s(),
        ));
    s.observe(pl).has_effect(Ef::JUXTAPOSE_INVIS).assert_true();
    s.observe(pl).invisible.assert_true();
    s.observe(pl).phased.assert_true();
    s.observe(pl).move_speed.assert_in(Interval::data(
        "Shard Juxtapose +15% MS (285 * 1.15 = 327.75)",
        fx(327)..=fx(328),
    ));

    // 2. Casting Spirit Lance breaks Juxtapose invisibility!
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(100.ms());
    s.observe(pl).has_effect(Ef::JUXTAPOSE_INVIS).assert_false();
    s.observe(pl).invisible.assert_false();

    // 3. Recast Shard Juxtapose, then attack Pudge at 130u -> attack release breaks invisibility!
    s.hero(pl)
        .refresh_hero(true, true)
        .cast(Ab::JUXTAPOSE)
        .until_cast();
    s.observe(pl).has_effect(Ef::JUXTAPOSE_INVIS).assert_true();
    s.hero(pl).attack(foe);
    s.advance(0.8.s());
    s.hero(pl).stop();
    s.observe(pl).has_effect(Ef::JUXTAPOSE_INVIS).assert_false();
    s.observe(pl).invisible.assert_false();
    let _ = (DamageKind::Pure, TalentSlot::of::<4>());
}

#[test]
fn pl_juxtapose_without_shard_is_rejected() {
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(6)
            .learn(Ab::JUXTAPOSE, 1),
        Seat::dire(HeroId::AXE).east(400).level(1),
    ])
    .passive()
    .build();
    s.hero(pl).try_cast(Ab::JUXTAPOSE).expect_any_rejected();
}

/// Phantom Lancer with rank 3 Juxtapose, and Pudge, whose regeneration outlasts him.
fn juxtaposer(target_east: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(20)
            .learn(Ab::JUXTAPOSE, 3),
        Seat::dire(HeroId::PUDGE).east(target_east).level(25),
    ])
    .passive()
    .build()
}

/// Strikes `target` once and tells whether an illusion came of it. What came is taken away again.
fn strike_juxtaposes(s: &mut TestServer, lancer: SeatHandle, target: SeatHandle) -> bool {
    s.hero(lancer).attack(target).until_hit_on(target);
    let born = s.illusions_of(lancer);
    for &illusion in &born {
        s.hero(lancer).destroy(illusion);
    }
    !born.is_empty()
}

/// Live rolls Juxtapose by pseudo-random sequences, where no more than six blows in a row can miss a
/// 50 % chance; independent rolls miss seven in a row about once in 250 blows.
#[test]
#[ignore = "pv3 RED: Juxtapose rolls every blow on its own"]
fn juxtapose_misses_no_more_than_six_blows_in_a_row() {
    let (mut s, [lancer, foe]) = juxtaposer(140);
    let mut misses = 0;
    for blow in 0..300 {
        if blow % 20 == 0 {
            s.hero(foe).refresh_hero(true, true);
        }
        misses = if strike_juxtaposes(&mut s, lancer, foe) {
            0
        } else {
            misses + 1
        };
        assert!(
            misses <= 6,
            "{misses} blows in a row without an illusion, the last of them blow {blow}"
        );
    }
}

/// The 825 units of rank 4 lie between the two bodies: from 860 between the centers he still rushes.
#[test]
#[ignore = "pv3 RED: Phantom Rush measures from center to center"]
fn phantom_rush_reaches_825_units_between_the_bodies() {
    let (mut s, [lancer, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(20)
            .learn(Ab::PHANTOM_RUSH, 4),
        Seat::dire(HeroId::PUDGE).east(860).level(25),
    ])
    .passive()
    .build();
    s.hero(lancer).attack(foe);
    s.advance(66.ms());
    s.observe(lancer)
        .has_effect(Ef::PHANTOM_RUSH_BOOST)
        .assert_true();
}

/// The invisibility of Juxtapose's Shard is no buff that a dispel takes.
#[test]
#[ignore = "pv3 RED: a dispel of buffs ends the invisibility of Juxtapose"]
fn juxtapose_invisibility_outlasts_a_dispel_of_buffs() {
    let (mut s, [lancer, _]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(20)
            .learn(Ab::JUXTAPOSE, 3)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(800).level(20),
    ])
    .passive()
    .build();
    s.hero(lancer).cast(Ab::JUXTAPOSE).until_cast();
    s.advance(100.ms());
    s.observe(lancer).invisible.assert_true();
    s.dispel(lancer, false, true);
    s.advance(100.ms());
    s.observe(lancer).invisible.assert_true();
}
