//! Cross-mechanics & edge-case tests for Centaur Warrunner:
//! TP Scroll channel + IMMEDIATE casts (Hoof Stomp & Stampede), Hoof Stomp interrupting enemy TP,
//! flat + % CDR (L20R -30s + Octarine 20%), Aegis reincarnation, and Scepter backpack/drop.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, ItemSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn centaur_hoof_stomp_interrupts_enemy_tp_scroll_and_cdr_flat_plus_octarine() {
    // 1. Hoof Stomp stun cancels enemy TP Scroll channel cleanly.
    // 2. Flat + % CDR: Stampede R3 (90s) + L20R (-30s flat) + Octarine Core (20%) = (90 - 30) * 0.80 = 48.0s.
    let (mut s, [c, axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .skills(&[(Ab::HOOF_STOMP, 4), (Ab::STAMPEDE, 3)])
            .item(ItemId::OCTARINE_CORE),
        Seat::dire(HeroId::AXE)
            .east(200)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let dire_f = s.fountain_pos(Team::Dire);
    s.hero(axe).refresh_hero(true, true);
    s.advance(100.ms());

    // Axe begins TP Scroll -> Hoof Stomp lands at 0.5s and interrupts TP!
    s.hero(axe).use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_f);
    s.advance(200.ms());
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(3.5.s());
    s.observe(axe).pos.assert_within(
        arena_east(200),
        Interval::data("Hoof Stomp cancels enemy TP Scroll", fx(0)..=fx(50)),
    );

    // Octarine 20% on Stampede R3 before L20R: 90 * 0.80 = 72.0s.
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data(
            "Stampede R3 with Octarine 20% = 72.0s",
            71.7.s()..=72.0.s(),
        ));

    // With L20R (`special_bonus_unique_centaur_5`, -30s flat) + Octarine 20%: (90 - 30) * 0.80 = 48.0s!
    s.hero(c)
        .refresh_hero(true, true)
        .talent("special_bonus_unique_centaur_5");
    s.advance(100.ms());
    s.hero(c).cast(Ab::STAMPEDE).until_cast();
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data(
            "Stampede R3 with L20R -30s + Octarine 20% = 48.0s",
            47.7.s()..=48.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: ordering IMMEDIATE Stampede mid-TP Scroll channel completes TP in Dota 7029 (live: arrives at Radiant fountain, dotaoss: cancels TP at ARENA_WEST / dist 11806; live defers the Stampede cast until arrival (CD 89.5s at the read) while dotaoss casts at the order (86.8s))"]
fn centaur_tp_scroll_completes_when_stampede_ordered_mid_channel() {
    // Control: TP Scroll is started and enters cooldown cleanly.
    // Ordering `centaur_stampede` (IMMEDIATE without IGNORE_CHANNEL) mid-TP Scroll channel:
    // live Dota 7029 completes TP to Radiant fountain, whereas dotaoss cancels TP at ARENA_WEST!
    let (mut s, [c, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(18)
            .learn(Ab::STAMPEDE, 3)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(c).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(c).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.hero(c).cast(Ab::STAMPEDE);
    s.advance(3.2.s());
    s.observe(c).pos.assert_within(
        rad_f,
        Interval::data(
            "Centaur arrives at Radiant fountain after TP despite Stampede order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(c)
        .ability(Ab::STAMPEDE)
        .cooldown
        .assert_in(Interval::data(
            "Stampede cast deferred until TP arrival: CD 89.5s at the read (dotaoss casts at the order: 86.8s)",
            89.4.s()..=89.6.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: ordering IMMEDIATE Hoof Stomp mid-TP Scroll channel completes TP in Dota 7029 (live: arrives at Radiant fountain, dotaoss: cancels TP at ARENA_WEST / dist 11806; live defers the Hoof Stomp cast until arrival (CD 11.5s at the read) while dotaoss casts at the order (8.8s))"]
fn centaur_tp_scroll_completes_when_hoof_stomp_ordered_mid_channel() {
    // Ordering `centaur_hoof_stomp` (IMMEDIATE without IGNORE_CHANNEL) mid-TP Scroll channel:
    // live Dota 7029 completes TP to Radiant fountain, whereas dotaoss cancels TP at ARENA_WEST!
    let (mut s, [c, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(7)
            .learn(Ab::HOOF_STOMP, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(c).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(c).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(500.ms());
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(3.2.s());
    s.observe(c).pos.assert_within(
        rad_f,
        Interval::data(
            "Centaur arrives at Radiant fountain after TP despite Hoof Stomp order",
            fx(0)..=fx(600),
        ),
    );
    s.observe(c)
        .ability(Ab::HOOF_STOMP)
        .cooldown
        .assert_in(Interval::data(
            "Hoof Stomp cast deferred until TP arrival: CD 11.5s at the read (dotaoss casts at the order: 8.8s)",
            11.4.s()..=11.6.s(),
        ));
}

#[test]
fn centaur_aegis_reincarnation_and_scepter_backpack_mid_cart() {
    // 1. Backpacking Aghanim's Scepter while cart is active keeps mounted ally in cart!
    // 2. Lethal damage triggers Aegis: cart ends immediately, Centaur reincarnates after 5s!
    let (mut s, [c, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(18)
            .learn(Ab::STAMPEDE, 3)
            .item("item_ultimate_scepter")
            .item("item_aegis"),
        Seat::rad(HeroId::LION).east(120),
        Seat::dire(HeroId::AXE).east(800).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(c).cast(Ab::WORK_HORSE).until_cast();
    s.hero(c).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    s.advance(0.7.s());
    s.observe(ally).invulnerable.assert_true();

    s.hero(c)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_true();

    // Lethal damage triggers Aegis: cart ends immediately, Centaur reincarnates at ARENA_WEST after 5s!
    s.hero(axe).hit(c, 9999, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(ally).invulnerable.assert_false();
    s.advance(5.5.s());
    s.observe(c).alive.assert_true();
    s.observe(c).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Centaur reincarnates at death spot with Aegis",
            fx(0)..=fx(80),
        ),
    );
}
