//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Town Portal Scroll (`item_tpscroll`).
//!
//! Build 7029 KV: cost `100`, `AbilityManaCost = 75`, `AbilityCooldown = 80.0`,
//! `AbilitySharedCooldown = "teleport"`, `AbilityChannelTime = 3.0`,
//! `AbilityBehavior = POINT | CHANNELLED | ROOT_DISABLES | DONT_CANCEL_CHANNEL`,
//! `minimum_distance = 70`, `maximum_distance = 800`, `vision_radius = 200`,
//! `ItemStackable = 1`, `ItemShareability = ITEM_FULLY_SHAREABLE` (Tempest Double clonable).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, fixed};

/// TP Scroll spends `75` mana and 1 charge, puts an `80s` cooldown (reduced to `64s` by Octarine
/// Core 20% CDR; NOT reset by Refresher Orb since `refresh_items = 0` in 7.42a), channels for
/// `3.0s` (still at `ARENA_WEST` at `2.0s`), and teleports to Radiant fountain.
#[test]
fn tpscroll_mana_75_cd_80s_channel_3s_octarine_cdr_and_refresher() {
    // L1 Mars: max_mana 327. Spending 75 -> 252 mana.
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_tpscroll")
            .item("item_refresher"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    let fountain = s.fountain_pos(Team::Radiant);
    // Grant 2nd TP Scroll charge after build so Lua has 2 charges (survives 1st TP use).
    s.hero(hero).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());

    // Start TP Scroll channel: spends 75 mana (327 -> 252), enters 80s CD.
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(100.ms());
    s.observe(hero).mana.assert_in(Interval::data(
        "TP Scroll 75 mana cost from 327 (+ ~0.1 regen)",
        252..=253,
    ));
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data("TP Scroll 80s CD", 79.5.s()..=80.0.s()));

    // Mid-channel at 2.0s: still at ARENA_WEST (not yet teleported).
    s.advance(1.9.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Still at ARENA_WEST mid-TP", fixed!(0)..=fixed!(50)),
    );

    // Past 3.0s channel (at 3.3s): arrived at Radiant fountain!
    s.advance(1.3.s());
    s.observe(hero).pos.assert_within(
        fountain,
        Interval::data(
            "TP Scroll completes at Radiant fountain",
            fixed!(0)..=fixed!(900),
        ),
    );

    // Refresher Orb has `refresh_items = 0` in 7.42a: TP Scroll CD stays running (~76s left)!
    s.hero(hero)
        .at(ARENA_WEST)
        .set_pools(100, 100)
        .use_item("item_refresher")
        .until_cast();
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "Refresher Orb (refresh_items=0) leaves TP Scroll ~76.5s CD running",
            75.5.s()..=77.5.s(),
        ));

    // Octarine Core (20% CDR) reduces TP Scroll CD from 80s to 64s!
    s.hero(hero)
        .item("item_octarine_core")
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(100.ms());
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR cuts TP Scroll 80s -> 64s",
            63.5.s()..=64.0.s(),
        ));
}

/// TP Scroll is blocked and cancelled by Root (`ROOT_DISABLES`) and Stun, blocked on start by
/// Mute or insufficient mana (< 75), NOT blocked by Silence, and NOT cancelled by Force Staff.
#[test]
fn tpscroll_root_stun_mute_mana_silence_and_force_staff_interactions() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_tpscroll")
            .item("item_tpscroll")
            .item("item_tpscroll")
            .item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(300).item("item_force_staff"),
    ])
    .passive()
    .build();
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(hero).refresh_hero(true, true);

    // 1. Insufficient mana (< 75) blocks TP start.
    s.hero(hero).set_vitals(None, Some(50));
    s.hero(hero)
        .try_use_item_on("item_tpscroll", fountain)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_eq(0.s());

    // 2. Mute blocks TP start.
    s.hero(hero).set_pools(100, 100).mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_tpscroll", fountain)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_eq(0.s());

    // 3. Root blocks TP start (`ROOT_DISABLES`).
    s.advance(2.s());
    s.hero(hero).root_self(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_tpscroll", fountain)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(hero)
        .item("item_tpscroll")
        .cooldown
        .assert_eq(0.s());

    // 4. Root applied mid-channel cancels TP (hero stays at ARENA_WEST after 3.5s).
    s.advance(2.s());
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(foe).control(hero, ControlKind::Root, 1.5.s());
    s.advance(3.2.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Root cancelled TP mid-channel", fixed!(0)..=fixed!(50)),
    );

    // 5. Stun applied mid-channel cancels TP.
    s.hero(hero).refresh_hero(true, true).item("item_tpscroll");
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(foe).stun(hero, 1.s());
    s.advance(3.2.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Stun cancelled TP mid-channel", fixed!(0)..=fixed!(50)),
    );

    // 6. Silence does NOT block starting TP, and Force Staff mid-channel does NOT cancel TP!
    s.hero(hero).refresh_hero(true, true).item("item_tpscroll");
    s.hero(hero).control(hero, ControlKind::Silence, 4.s());
    s.advance(100.ms());
    s.observe(hero).silenced.assert_true();
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(foe)
        .use_item_on("item_force_staff", hero)
        .until_cast();
    s.advance(3.2.s());
    s.observe(hero).pos.assert_within(
        fountain,
        Interval::data(
            "Silenced + Force Staffed TP still lands at Radiant fountain",
            fixed!(0)..=fixed!(900),
        ),
    );
}

const RADIANT_T2_MID: Vec2 = Vec2::from_ints(6208, 6472);
const RADIANT_T1_TOP: Vec2 = Vec2::from_ints(2880, 11072);

/// TP Scrolls to Radiant towers channel the bare `3s` when no recent teleport landed nearby, and a
/// hero's own recent TP does not slow a TP to a tower `5678u` (`> 1600u`) away from it: both
/// land between `+2.9s` and `+3.1s`.
#[test]
fn tpscroll_own_recent_tp_to_a_far_tower_adds_no_penalty() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.hero(hero).refresh_hero(true, true);

    s.hero(hero).use_item_on("item_tpscroll", RADIANT_T2_MID);
    s.advance(2.9.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Still channelling at +2.9s", fixed!(0)..=fixed!(0)),
    );
    s.advance(200.ms());
    s.observe(hero).pos.assert_within(
        RADIANT_T2_MID,
        Interval::data("Landed at the mid T2 by +3.1s", fixed!(0)..=fixed!(900)),
    );

    s.hero(hero)
        .at(ARENA_WEST)
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", RADIANT_T1_TOP);
    s.advance(2.9.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Still channelling at +2.9s", fixed!(0)..=fixed!(0)),
    );
    s.advance(200.ms());
    s.observe(hero).pos.assert_within(
        RADIANT_T1_TOP,
        Interval::data("Landed at the top T1 by +3.1s", fixed!(0)..=fixed!(900)),
    );
}

/// A hero's own TP Scroll to the tower it teleported to `3.2s` earlier pays the `+2s` multi-TP
/// penalty on live 7029, as an ally's recent TP there does: the second channel lasts `5s` (still
/// at `ARENA_WEST` at `+3.1s` and `+4.9s`, landed at `+5.1s`).
#[test]
fn tpscroll_own_recent_tp_to_the_same_tower_adds_the_2s_multi_tp_penalty() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.hero(hero).refresh_hero(true, true);

    s.hero(hero).use_item_on("item_tpscroll", RADIANT_T2_MID);
    s.advance(3.1.s());
    s.observe(hero).pos.assert_within(
        RADIANT_T2_MID,
        Interval::data("Control: first TP lands by +3.1s", fixed!(0)..=fixed!(900)),
    );

    s.hero(hero)
        .at(ARENA_WEST)
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", RADIANT_T2_MID);
    s.advance(3.1.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Still channelling 3s + 2s at +3.1s", fixed!(0)..=fixed!(0)),
    );
    s.advance(1.8.s());
    s.observe(hero).pos.assert_within(
        ARENA_WEST,
        Interval::data("Still channelling 3s + 2s at +4.9s", fixed!(0)..=fixed!(0)),
    );
    s.advance(200.ms());
    s.observe(hero).pos.assert_within(
        RADIANT_T2_MID,
        Interval::data("Landed at the mid T2 by +5.1s", fixed!(0)..=fixed!(900)),
    );
}

/// Tempest Double copies TP Scroll, as it copies the Ogre Axe beside it.
#[test]
fn tpscroll_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_tpscroll", true);
}

#[test]
fn tpscroll_fountain_is_exempt_from_multi_tp_penalty_and_cancel_spends_charge() {
    // Two allied heroes teleporting to their Fountain both complete in the base 3.0s channel
    // (no +2.0s multi-TP penalty), and canceling a TP Scroll mid-channel still spends the charge.
    let (mut s, [h1, h2, _]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_tpscroll"),
        Seat::rad(HeroId::SVEN).east(120).item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    let home = s.fountain_pos(Team::Radiant);
    s.hero(h1).refresh_hero(true, true);
    s.hero(h2).refresh_hero(true, true);
    s.hero(h1).use_item_on("item_tpscroll", home);
    s.advance(300.ms());
    s.hero(h2).use_item_on("item_tpscroll", home);
    // 2.6s after h2 starts: h2 is still channeling; 0.7s later (3.3s total, < 5.0s penalty): landed!
    s.advance(2.6.s());
    s.observe(h2).pos.assert_within(
        dotaoss_testkit::arena_east(120),
        Interval::data("h2 still channeling at +2.6s", fixed!(0)..=fixed!(20)),
    );
    s.advance(700.ms());
    s.observe(h2).pos.assert_within(
        home,
        Interval::data(
            "2nd hero Fountain TP finishes in 3.0s with no +2s penalty",
            fixed!(0)..=fixed!(900),
        ),
    );

    // Canceling a TP Scroll mid-channel still spends its 75 mana and puts TP on 80s CD.
    // Wait for Fountain aura linger to wear off before measuring exact 75 mana cost.
    // Give two TP Scroll charges so one remains after cancel to read its 80s CD.
    s.hero(h1)
        .at(ARENA_WEST)
        .item("item_tpscroll")
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(3.5.s());
    s.hero(h1).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(h1).use_item_on("item_tpscroll", home);
    s.advance(500.ms());
    s.hero(h1).stop();
    s.advance(200.ms());
    s.observe(h1).mana.assert_in(Interval::data(
        "canceled TP still spends 75 mana from 327",
        251..=256,
    ));
    s.observe(h1)
        .item("item_tpscroll")
        .cooldown
        .assert_in(Interval::data(
            "canceled TP still starts 80s CD",
            78.5.s()..=80.0.s(),
        ));
    s.observe(h1).pos.assert_within(
        ARENA_WEST,
        Interval::data("canceled TP stays at ARENA_WEST", fixed!(0)..=fixed!(20)),
    );
}
