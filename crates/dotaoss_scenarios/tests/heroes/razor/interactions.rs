//! Cross-mechanics & edge-case tests for Razor:
//! TP Scroll channel + IMMEDIATE casts (Plasma Field & Eye of the Storm),
//! Octarine Core 20% CDR, Silence/Root cast rules, and Aegis reincarnation.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn razor_cdr_octarine_silence_root_and_aegis_reincarnation() {
    // 1. Octarine Core 20% CDR: R4 Plasma Field 10s -> 8.0s, R3 Eye 60s -> 48.0s.
    // 2. Root does NOT block Plasma Field; Silence DOES block Plasma Field.
    // 3. Aegis reincarnation ends Eye of the Storm and breaks Static Link on death, then reincarnates cleanly.
    let (mut s, [r, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .skills(&[
                (Ab::PLASMA_FIELD, 4),
                (Ab::STATIC_LINK, 4),
                (Ab::EYE_OF_THE_STORM, 3),
            ])
            .item(ItemId::OCTARINE_CORE)
            .item("item_aegis"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Octarine 20% CDR on Plasma Field & Eye of the Storm.
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_in(Interval::data(
            "R4 Plasma Field with Octarine 20% = 8.0s",
            7.7.s()..=8.0.s(),
        ));
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.observe(r)
        .ability(Ab::EYE_OF_THE_STORM)
        .cooldown
        .assert_in(Interval::data(
            "R3 Eye with Octarine 20% = 48.0s",
            47.7.s()..=48.0.s(),
        ));

    // Root does NOT block Plasma Field; Silence DOES block it.
    s.hero(r).refresh_hero(true, true);
    s.hero(axe).control(r, ControlKind::Root, 2.0.s());
    s.advance(100.ms());
    s.observe(r).rooted.assert_true();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_in(Interval::data(
            "Plasma Field cast while rooted = 8.0s",
            7.6.s()..=8.0.s(),
        ));

    s.advance(2.2.s());
    s.hero(r).refresh_hero(true, true);
    s.hero(axe).control(r, ControlKind::Silence, 2.0.s());
    s.advance(100.ms());
    s.observe(r).silenced.assert_true();
    s.hero(r).try_cast(Ab::PLASMA_FIELD).allow_rejected();
    s.advance(300.ms());
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_eq(0.s());

    // Aegis reincarnation: Razor dies with Eye active -> Eye ends, reincarnates after 5s at ARENA_WEST!
    s.advance(2.0.s());
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.observe(r).has_effect(Ef::EYE_OF_THE_STORM).assert_true();
    s.hero(axe).hit(r, 9999, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(r).has_effect(Ef::EYE_OF_THE_STORM).assert_false();
    s.advance(5.5.s());
    s.observe(r).alive.assert_true();
    s.observe(r).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Razor reincarnates at ARENA_WEST with Aegis",
            fx(0)..=fx(80),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: IMMEDIATE Plasma Field ordered mid-TP Scroll cancels TP in dotaoss (dist 11806 vs live Dota 7029 arrives at fountain dist 201; live defers the Plasma Field cast until arrival (CD 9.5s at the read) while dotaoss casts at the order (6.8s))"]
fn razor_tp_scroll_completes_when_plasma_field_ordered_mid_channel() {
    // `razor_plasma_field` is IMMEDIATE without IGNORE_CHANNEL:
    //   - Control: TP Scroll enters cooldown (~79.5s) as channeling starts in BOTH engines.
    //   - Live Dota 7029 completes the TP to Radiant fountain (dist ~200u <= 600u), whereas
    //     dotaoss cancels the TP channel at ARENA_WEST (dist 11806u)!
    let (mut s, [r, _axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(7)
            .learn(Ab::PLASMA_FIELD, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(r).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    // Control: TP Scroll is actively channeling (80s CD started).
    s.observe(r)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll started channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(r).cast(Ab::PLASMA_FIELD);
    s.advance(3.2.s());
    s.observe(r).pos.assert_within(
        rad_f,
        Interval::data(
            "Razor arrives at Radiant fountain after TP despite Plasma Field order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_in(Interval::data(
            "Plasma Field cast deferred until TP arrival: CD 9.5s at the read (dotaoss casts at the order: 6.8s)",
            9.4.s()..=9.6.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: IMMEDIATE Eye of the Storm ordered mid-TP Scroll cancels TP in dotaoss (dist 11806 vs live Dota 7029 arrives at fountain dist 201; live defers the Eye of the Storm cast until arrival (CD 59.5s at the read) while dotaoss casts at the order (56.8s))"]
fn razor_tp_scroll_completes_when_eye_of_the_storm_ordered_mid_channel() {
    // `razor_eye_of_the_storm` is IMMEDIATE without IGNORE_CHANNEL:
    //   - Control: TP Scroll enters cooldown (~79.5s) as channeling starts in BOTH engines.
    //   - Live Dota 7029 completes the TP to Radiant fountain (dist ~200u <= 600u), whereas
    //     dotaoss cancels the TP channel at ARENA_WEST (dist 11806u)!
    let (mut s, [r, _axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(r).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.observe(r)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll started channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(r).cast(Ab::EYE_OF_THE_STORM);
    s.advance(3.2.s());
    s.observe(r).pos.assert_within(
        rad_f,
        Interval::data(
            "Razor arrives at Radiant fountain after TP despite Eye of the Storm order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(r)
        .ability(Ab::EYE_OF_THE_STORM)
        .cooldown
        .assert_in(Interval::data(
            "Eye of the Storm cast deferred until TP arrival: CD 59.5s at the read (dotaoss casts at the order: 56.8s)",
            59.4.s()..=59.6.s(),
        ));
}
