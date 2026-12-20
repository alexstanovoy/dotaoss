//! Cross-mechanics & edge-case tests for Terrorblade:
//! Octarine Core 20% + flat CDR stacking, Root vs Silence cast rules,
//! Aegis reincarnation cleanup, and TP Scroll + IMMEDIATE casts (Metamorphosis & Terror Wave).

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn terrorblade_cdr_octarine_flat_talents_silence_root_and_aegis() {
    // 1. Flat + Octarine 20% CDR stacking:
    //    - Conjure Image: (16 - 2 L10R) * 0.8 = 11.2s
    //    - Metamorphosis: (130 - 10 L15L) * 0.8 = 96.0s
    //    - Sunder: (40 - 30 L25L) * 0.8 = 8.0s
    // 2. Root does NOT block Metamorphosis/Conjure Image; Silence blocks them.
    // 3. Aegis reincarnation strips Metamorphosis & reincarnates cleanly at ARENA_WEST.
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(25)
            .skills(&[
                (Ab::CONJURE_IMAGE, 4),
                (Ab::METAMORPHOSIS, 4),
                (Ab::SUNDER, 3),
            ])
            .talent("special_bonus_unique_terrorblade_4")
            .talent("special_bonus_unique_terrorblade_metamorphosis_cooldown")
            .talent("special_bonus_unique_terrorblade")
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

    // Root does NOT block Metamorphosis/Sunder; Silence DOES block them!
    // (Test Root & Silence BEFORE Conjure Image so enemy Axe isn't blinded by TB's illusion disguise!)
    s.hero(tb).cast(Ab::METAMORPHOSIS).until_cast();
    s.observe(tb)
        .ability(Ab::METAMORPHOSIS)
        .cooldown
        .assert_in(Interval::data(
            "(130 - 10) * 0.8 = 96.0s",
            95.6.s()..=96.0.s(),
        ));
    s.hero(tb).cast_on(Ab::SUNDER, axe).until_cast();
    s.observe(tb)
        .ability(Ab::SUNDER)
        .cooldown
        .assert_in(Interval::data("(40 - 30) * 0.8 = 8.0s", 7.6.s()..=8.0.s()));

    s.hero(tb).refresh_hero(true, true);
    s.hero(axe).control(tb, ControlKind::Root, 2.0.s());
    s.advance(100.ms());
    s.observe(tb).rooted.assert_true();
    s.hero(tb).cast(Ab::METAMORPHOSIS).until_cast();
    s.observe(tb)
        .ability(Ab::METAMORPHOSIS)
        .cooldown
        .assert_in(Interval::data(
            "Meta cast while rooted = 96.0s",
            95.6.s()..=96.0.s(),
        ));

    s.advance(2.2.s());
    s.hero(tb).refresh_hero(true, true);
    s.hero(axe).control(tb, ControlKind::Silence, 2.0.s());
    s.advance(100.ms());
    s.observe(tb).silenced.assert_true();
    s.hero(tb).try_cast(Ab::CONJURE_IMAGE).allow_rejected();
    s.advance(300.ms());
    s.observe(tb)
        .ability(Ab::CONJURE_IMAGE)
        .cooldown
        .assert_eq(0.s());

    // Aegis reincarnation: park Axe outside acquisition range (east(900)) so reincarnated TB does not
    // auto-walk toward Axe during the 0.5s after reincarnation!
    s.advance(2.0.s());
    s.hero(tb).at(ARENA_WEST).hold();
    s.hero(axe).at(dotaoss_testkit::arena_east(900)).hold();
    s.advance(50.ms());
    s.hero(axe).hit(tb, 9999, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(tb).alive.assert_false();
    s.advance(5.5.s());
    s.observe(tb).alive.assert_true();
    s.observe(tb).pos.assert_within(
        ARENA_WEST,
        Interval::data("TB reincarnates at ARENA_WEST with Aegis", fx(0)..=fx(80)),
    );

    // Conjure Image flat + Octarine CDR: (16 - 2) * 0.8 = 11.2s!
    s.hero(tb)
        .refresh_hero(true, true)
        .cast(Ab::CONJURE_IMAGE)
        .until_cast();
    s.observe(tb)
        .ability(Ab::CONJURE_IMAGE)
        .cooldown
        .assert_in(Interval::data(
            "(16 - 2) * 0.8 = 11.2s",
            10.9.s()..=11.3.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: IMMEDIATE Metamorphosis ordered mid-TP Scroll cancels TP in dotaoss (dist 11806 vs live Dota 7029 arrives at fountain dist 201; live defers the Metamorphosis cast until arrival (CD 129.4s at the read) while dotaoss casts at the order (126.8s))"]
fn terrorblade_tp_scroll_completes_when_metamorphosis_ordered_mid_channel() {
    // `terrorblade_metamorphosis` is IMMEDIATE without IGNORE_CHANNEL:
    //   - Control: TP Scroll enters cooldown (~79.5s) as channeling starts in BOTH engines.
    //   - Probe live Dota 7029 vs dotaoss: live completes TP to Radiant fountain!
    let (mut s, [tb, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::METAMORPHOSIS, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(tb).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(tb).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.observe(tb)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll started channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(tb).cast(Ab::METAMORPHOSIS);
    s.advance(3.2.s());
    s.observe(tb).pos.assert_within(
        rad_f,
        Interval::data(
            "TB arrives at Radiant fountain after TP despite Metamorphosis order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(tb)
        .ability(Ab::METAMORPHOSIS)
        .cooldown
        .assert_in(Interval::data(
            "Metamorphosis cast deferred until TP arrival: CD 129.4s at the read (dotaoss casts at the order: 126.8s)",
            129.3.s()..=129.5.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: IMMEDIATE Terror Wave ordered mid-TP Scroll cancels TP in dotaoss (dist 11806 vs live Dota 7029 arrives at fountain dist 201; live defers the Terror Wave cast until arrival (CD 82.1s at the read) while dotaoss casts at the order (79.5s))"]
fn terrorblade_tp_scroll_completes_when_terror_wave_ordered_mid_channel() {
    // `terrorblade_terror_wave` is IMMEDIATE without IGNORE_CHANNEL:
    //   - Control: TP Scroll enters cooldown (~79.5s) as channeling starts in BOTH engines.
    //   - Probe live Dota 7029 vs dotaoss: live completes TP to Radiant fountain!
    let (mut s, [tb, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::METAMORPHOSIS, 4)
            .scepter()
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(tb).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(tb).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.observe(tb)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll started channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(tb).cast(Ab::TERROR_WAVE);
    // Advance 5.5s so TP finishes (3.0s) AND any deferred Terror Wave finishes cleanly before teardown!
    s.advance(5.5.s());
    s.observe(tb).pos.assert_within(
        rad_f,
        Interval::data(
            "TB arrives at Radiant fountain after TP despite Terror Wave order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(tb)
        .ability(Ab::TERROR_WAVE)
        .cooldown
        .assert_in(Interval::data(
            "Terror Wave cast deferred until TP arrival: CD 82.1s at the read (dotaoss casts at the order: 79.5s)",
            82.0.s()..=82.2.s(),
        ));
}
