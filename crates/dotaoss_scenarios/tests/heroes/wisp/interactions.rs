//! Cross-mechanics & edge-case tests for Io:
//! Octarine Core 20% + flat CDR stacking, Silence cast blocks, Aegis reincarnation,
//! and TP Scroll + IMMEDIATE casts (`wisp_spirits`, `wisp_overcharge`, `wisp_tether_break`)
//! & `IGNORE_CHANNEL` toggles (`wisp_spirits_in`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn wisp_cdr_octarine_flat_talent_silence_and_aegis() {
    // 1. Flat + Octarine 20% CDR:
    //    - Relocate R3 + L20R (-30s): (70 - 30) * 0.8 = 32.0s
    //    - Overcharge R4: 16 * 0.8 = 12.8s
    //    - Spirits R4: 15 * 0.8 = 12.0s
    // 2. Silence blocks Spirits & Overcharge.
    // 3. Aegis reincarnation ends Tether & Overcharge on death and reincarnates at ARENA_WEST.
    let (mut s, [io, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(20)
            .skills(&[
                (Ab::WISP_TETHER, 4),
                (Ab::WISP_SPIRITS, 4),
                (Ab::WISP_OVERCHARGE, 4),
                (Ab::WISP_RELOCATE, 3),
            ])
            .talent("special_bonus_unique_wisp_6")
            .item(ItemId::OCTARINE_CORE)
            .item("item_aegis"),
        Seat::rad(HeroId::SVEN).east(220),
        Seat::dire(HeroId::AXE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.observe(io)
        .ability(Ab::WISP_SPIRITS)
        .cooldown
        .assert_in(Interval::data(
            "Spirits 15 * 0.8 = 12.0s",
            11.6.s()..=12.0.s(),
        ));
    s.hero(io).cast(Ab::WISP_OVERCHARGE).until_cast();
    s.observe(io)
        .ability(Ab::WISP_OVERCHARGE)
        .cooldown
        .assert_in(Interval::data(
            "Overcharge 16 * 0.8 = 12.8s",
            12.4.s()..=12.9.s(),
        ));

    // Silence blocks Overcharge:
    s.hero(io).refresh_hero(true, true);
    s.hero(axe).control(io, ControlKind::Silence, 2.0.s());
    s.advance(100.ms());
    s.observe(io).silenced.assert_true();
    s.hero(io).try_cast(Ab::WISP_OVERCHARGE).allow_rejected();
    s.advance(300.ms());
    s.observe(io)
        .ability(Ab::WISP_OVERCHARGE)
        .cooldown
        .assert_eq(0.s());

    // Aegis reincarnation: tether ally + Overcharge, kill Io -> Tether & Overcharge end, reincarnates at ARENA_WEST!
    s.advance(2.5.s());
    s.hero(io).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(100.ms());
    s.hero(io).cast(Ab::WISP_OVERCHARGE).until_cast();
    s.advance(100.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.hero(axe).hit(io, 9999, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();
    s.observe(ally)
        .has_effect(Ef::WISP_TETHER_HASTE)
        .assert_false();
    s.advance(5.5.s());
    s.observe(io).alive.assert_true();
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("Io reincarnates at ARENA_WEST with Aegis", fx(0)..=fx(80)),
    );

    // Relocate flat + Octarine CDR checked AFTER Aegis so Relocate doesn't move Io before death!
    s.hero(io)
        .cast_on(
            Ab::WISP_RELOCATE,
            dotaoss_testkit::offset(ARENA_WEST, 600, 100),
        )
        .until_cast();
    s.observe(io)
        .ability(Ab::WISP_RELOCATE)
        .cooldown
        .assert_in(Interval::data(
            "Relocate (70 - 30) * 0.8 = 32.0s",
            31.5.s()..=32.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: ordering IMMEDIATE wisp_spirits mid-TP Scroll cancels TP in dotaoss (dist=11806u) vs completes TP to fountain (dist~201u) on live Dota 7029; live defers the Spirits cast until arrival (CD 14.3s at the read) while dotaoss casts at the order (11.8s)"]
fn wisp_tp_scroll_completes_when_spirits_ordered_mid_channel() {
    // `wisp_spirits` is IMMEDIATE without IGNORE_CHANNEL: live Dota 7029 keeps TP Scroll channeling
    // to Radiant fountain (`dist ~201`), whereas dotaoss cancels TP (`dist = 11806`)!
    let (mut s, [io, _axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(7)
            .learn(Ab::WISP_SPIRITS, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(io).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(io).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.observe(io)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(io).cast(Ab::WISP_SPIRITS);
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        rad_f,
        Interval::data(
            "Io arrives at Radiant fountain after TP despite Spirits order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(io)
        .ability(Ab::WISP_SPIRITS)
        .cooldown
        .assert_in(Interval::data(
            "Spirits cast deferred until TP arrival: CD 14.3s at the read (dotaoss casts at the order: 11.8s)",
            14.2.s()..=14.4.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: ordering IMMEDIATE wisp_overcharge mid-TP Scroll cancels TP in dotaoss (dist=11806u) vs completes TP to fountain (dist~201u) on live Dota 7029; live defers the Overcharge cast until arrival (CD 15.3s at the read) while dotaoss casts at the order (12.8s)"]
fn wisp_tp_scroll_completes_when_overcharge_ordered_mid_channel() {
    // `wisp_overcharge` is IMMEDIATE without IGNORE_CHANNEL: live Dota 7029 keeps TP Scroll channeling
    // to Radiant fountain (`dist ~201`), whereas dotaoss cancels TP (`dist = 11806`)!
    let (mut s, [io, _axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(7)
            .learn(Ab::WISP_OVERCHARGE, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(io).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(io).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.observe(io)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "control: TP Scroll channeling (80s CD)",
            78.5.s()..=80.0.s(),
        ));
    s.hero(io).cast(Ab::WISP_OVERCHARGE);
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        rad_f,
        Interval::data(
            "Io arrives at Radiant fountain after TP despite Overcharge order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(io)
        .ability(Ab::WISP_OVERCHARGE)
        .cooldown
        .assert_in(Interval::data(
            "Overcharge cast deferred until TP arrival: CD 15.3s at the read (dotaoss casts at the order: 12.8s)",
            15.2.s()..=15.4.s(),
        ));
}

#[test]
fn wisp_tp_scroll_with_ignore_channel_spirits_in_toggle() {
    // `wisp_spirits_in` is TOGGLE | IMMEDIATE | IGNORE_CHANNEL -> MUST keep TP Scroll channeling cleanly!
    let (mut s, [io, _axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(7)
            .learn(Ab::WISP_SPIRITS, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(io).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.hero(io).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.hero(io).cast(Ab::WISP_SPIRITS_IN);
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        rad_f,
        Interval::data(
            "Io arrives at Radiant fountain while toggling Spirits In mid-TP",
            fx(0)..=fx(600),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: ordering wisp_tether_break mid-TP Scroll breaks Tether in dotaoss (false) vs keeps Tether active mid-TP (true) on live Dota 7029"]
fn wisp_tp_scroll_keeps_tether_when_tether_break_ordered_mid_channel() {
    // `wisp_tether_break` has NO IGNORE_CHANNEL in KV while dotaoss (`definition.rs:17`) adds
    // `IMMEDIATE | IGNORE_CHANNEL`. When Io orders `WISP_TETHER_BREAK` mid-TP Scroll (after its
    // 1.0s lockout CD), live Dota 7029 keeps Tether active mid-TP (`true`) and completes TP to
    // Radiant fountain, whereas dotaoss breaks Tether immediately (`false`)!
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(7)
            .learn(Ab::WISP_TETHER, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(io).refresh_hero(true, true);
    s.advance(100.ms());

    // Control: when NOT channeling, `wisp_tether_break` (after its 1.0s lockout CD) breaks Tether in BOTH engines!
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(1.15.s());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();

    // Now re-Tether, wait past the 1.0s lockout CD, start TP Scroll, and order `wisp_tether_break` mid-channel:
    // live Dota 7029 keeps TP channeling AND keeps Tether active (no IGNORE_CHANNEL), while dotaoss breaks Tether!
    s.hero(io).refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(1.15.s());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.hero(io).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.advance(3.1.s());
    s.observe(io).pos.assert_within(
        rad_f,
        Interval::data(
            "Io arrives at Radiant fountain despite Tether Break order mid-TP",
            fx(0)..=fx(600),
        ),
    );
}
