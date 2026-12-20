//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Boots of Travel 2
//! (`item_travel_boots_2`).
//!
//! Covers: auto-combine from `item_travel_boots` + `item_recipe_travel_boots`, +110 MS passive
//! (non-stacking with other boots, stacks with Wind Lace, Manta illusion inheritance, immediate
//! backpack/drop loss), Town Portal Scroll upgrade (targets allied heroes and allied creeps,
//! 2.0 s channel time instead of 3.0 s, 40 s cooldown instead of 80 s, preserves TP Scroll charge,
//! tracks moving allied hero), interrupt by Stun/Root, backpack swap reverting TP rules, and
//! non-VScript 4500 g multi-tier upgrade (Boots -> BoT1 -> BoT2), lock-combine, disassemble,
//! and sellback checks.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId, ItemId, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn travel_boots_2_passive_110_ms_no_boots_stack_manta_illusions_and_auto_combine() {
    // L1 Earthshaker (base 315 MS):
    // Auto-combine Travel Boots + Travel Boots Recipe -> Travel Boots 2 (+110 MS -> 425 MS)!
    // Adding Boots of Speed / Phase Boots / Travel Boots 1 does NOT stack MS (still 425).
    // Adding Wind Lace (+20 MS) DOES stack -> 445 MS!
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_travel_boots")
            .item("item_manta"),
        Seat::dire(HeroId::LINA).east(2000),
    ])
    .passive()
    .build();

    // Travel Boots 1 (+90 MS) + Manta (+10% MS): (315 + 90) * 1.10 = 445.5 -> wait: verify without Manta first!
    // Actually give Manta AFTER verifying base 315 + 110 = 425!
    s.observe(es).item("item_travel_boots_2").has.assert_false();
    s.hero(es).item("item_recipe_travel_boots");
    s.advance(100.ms());
    s.observe(es).item("item_travel_boots_2").has.assert_true();

    // With Manta (+6% MS): (315 + 110) * 1.06 = 450.5!
    s.observe(es).move_speed.assert_in(Interval::data(
        "(315 + 110) * 1.06 = 450.5",
        fx(450)..=fx(451),
    ));

    // Manta illusion inherits +110 MS (+ Manta 6% -> 450.5)!
    s.hero(es).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    s.observe(ill0).move_speed.assert_in(Interval::data(
        "illusion inherits +110 MS + 6%",
        fx(450)..=fx(451),
    ));

    // Manta shuffles the hero among the illusion spots: walk clear of them so the final drop next
    // to the hero is instant.
    s.hero(es).move_to(arena_east(300)).until_arrived();

    // Move Manta to backpack so we assert exact flat MS arithmetic cleanly: 315 + 110 = 425!
    s.hero(es).backpack("item_manta", 0);
    s.advance(100.ms());
    s.observe(es).move_speed.assert_eq(fx(425));

    // Adding Boots of Speed (+45) and Travel Boots 1 (+90) does NOT stack with BoT2 (+110)!
    s.hero(es).item("item_boots").item("item_travel_boots");
    s.advance(100.ms());
    s.observe(es).move_speed.assert_eq(fx(425));

    // Adding Wind Lace (+15 flat) DOES stack -> 440!
    s.hero(es).item("item_wind_lace");
    s.advance(100.ms());
    s.observe(es).move_speed.assert_eq(fx(440));

    // Drop BoT2 -> falls back to Travel Boots 1 (+90) + Wind Lace (+15) = 420!
    s.hero(es).drop_item("item_travel_boots_2", arena_east(330));
    s.advance(300.ms());
    s.observe(es).move_speed.assert_eq(fx(420));
}

#[test]
fn travel_boots_2_upgrades_tp_scroll_to_allied_hero_2s_channel_40s_cd_and_keeps_charge() {
    // BoT2 upgrades Town Portal Scroll:
    // - Can target allied hero (even one moving away!) and invulnerable Guardian Angel ally
    // - Channel time is 2.0 s (still at start at 1.6 s, arrived by 2.3 s!)
    // - Cooldown is 40.0 s (not 80 s!)
    // - Does NOT consume TP Scroll charge (stays 1)!
    let (mut s, [es, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_travel_boots_2")
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(1200)
            .level(6)
            .learn(Ab::GUARDIAN_ANGEL, 1),
        Seat::dire(HeroId::LINA).east(2200),
    ])
    .passive()
    .build();

    s.hero(es).refresh();
    s.advance(100.ms());
    s.observe(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .has
        .assert_true();

    // Cast Guardian Angel on ally and TP onto ally; ally walks east to 1500 during the 2.0 s channel!
    s.hero(ally).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::TOWN_PORTAL_SCROLL, ally);
    s.hero(ally).move_to(arena_east(1500));

    // At 1.5 s into the 2.0 s channel: still at ARENA_WEST!
    s.advance(1.5.s());
    s.observe(es).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data("still channeling at 1.5s of 2.0s", Fixed::ZERO..=fx(30)),
    );

    // At 2.3 s (+0.8 s): TP completed near moving ally (who reached ~1500), 40s CD, TP Scroll kept!
    s.advance(800.ms());
    s.observe(es).pos.assert_within(
        arena_east(1500),
        Interval::data(
            "arrived on moving allied hero in 2.0s",
            Fixed::ZERO..=fx(250),
        ),
    );
    s.observe(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .has
        .assert_true();
    s.observe(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "BoT2 40s TP CD (~37.7s left after 2.3s)",
            36.5.s()..=40.s(),
        ));
}

#[test]
fn travel_boots_2_tp_to_allied_creep_and_stun_or_root_interrupts_channel() {
    let (mut s, [es, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_travel_boots_2")
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::rad(HeroId::LINA).east(1200),
        Seat::dire(HeroId::LINA).east(2400),
    ])
    .passive()
    .build();

    // 1. Allied lane creep at east(1000): TP completes in 2.0 s!
    let creep = s.spawn_demo_melee_creep(es, Team::Radiant, arena_east(1000));
    s.hero(es).refresh();
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::TOWN_PORTAL_SCROLL, creep);
    s.advance(2.3.s());
    s.observe(es).pos.assert_within(
        arena_east(1000),
        Interval::data(
            "TP onto allied creep completes in 2.0s",
            Fixed::ZERO..=fx(250),
        ),
    );

    // 2. Stun mid-TP cancels channel (hero stays at origin, TP Scroll enters 40 s CD).
    s.hero(es).at(dotaoss_testkit::ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::TOWN_PORTAL_SCROLL, ally);
    s.advance(800.ms());
    s.hero(es).control(es, ControlKind::Stun, 1.s());
    s.advance(2.0.s());
    s.observe(es).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data("Stun cancelled BoT2 TP channel", Fixed::ZERO..=fx(30)),
    );
    s.observe(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "TP still enters 40s CD on interrupt",
            36.s()..=39.s(),
        ));

    // 3. Root mid-TP also cancels channel!
    s.hero(es).refresh();
    s.advance(100.ms());
    s.hero(es).use_item_on(ItemId::TOWN_PORTAL_SCROLL, ally);
    s.advance(800.ms());
    s.hero(es).control(es, ControlKind::Root, 1.s());
    s.advance(2.0.s());
    s.observe(es).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data("Root cancelled BoT2 TP channel", Fixed::ZERO..=fx(30)),
    );

    // 4. Moving BoT2 to backpack loses +110 MS and restores 80 s base TP cooldown on fountain TP!
    // Grant a 2nd TP scroll before casting so the slot remains present on live 7029 after consumption.
    s.hero(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh()
        .backpack("item_travel_boots_2", 0);
    s.advance(100.ms());
    s.observe(es).move_speed.assert_eq(fx(315));
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(es).use_item_on(ItemId::TOWN_PORTAL_SCROLL, fountain);
    s.advance(3.5.s());
    s.observe(es)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "base 80s TP CD without BoT2 (~76.5s)",
            74.s()..=78.s(),
        ));
}
