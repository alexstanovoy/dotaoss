//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Cloak (`item_cloak`).
//!
//! Build 7029 KV: cost `900`, passive `bonus_magical_armor = 18` (`18%` multiplicative magic
//! resistance).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

/// Cloak grants `18%` magic resistance that stacks multiplicatively with base `25%` + INT MR
/// (`0.125%` per INT added to base 25% in Dota 7.42a), with a second Cloak, and with active BKB
/// (`60%` MR).
///
/// L1 Sven has 16 INT (`25% + 16 * 0.125% = 27.0%` base MR -> `0.73` multiplier):
/// - 0 Cloaks: `1000 * 0.73 = 730`.
/// - 1 Cloak: `1000 * 0.73 * 0.82 = 598.6 -> 599`.
/// - 2 Cloaks: `1000 * 0.73 * 0.82^2 = 490.852 -> 491`.
/// - 2 Cloaks + active BKB (`60%` MR): `1000 * 0.73 * 0.82^2 * 0.40 = 196.34 -> 197` (both engines).
#[test]
fn cloak_grants_18_pct_multiplicative_magic_resistance_and_stacks() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();

    // Control: 0 Cloaks -> 1000 * 0.73 = 730.
    let m0 = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m0, hero).assert_eq(730);

    // +1 Cloak -> 1000 * 0.73 * 0.82 = 598.6 -> 599.
    s.hero(hero).refresh_hero(true, true).item("item_cloak");
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m1, hero).assert_eq(599);

    // +2nd Cloak -> 1000 * 0.73 * 0.82^2 = 490.85 -> 491.
    s.hero(hero).refresh_hero(true, true).item("item_cloak");
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m2, hero).assert_eq(491);

    // +BKB active (60% MR): 1000 * 0.73 * 0.82^2 * 0.40 = 196.34 -> 197.
    s.hero(hero)
        .refresh_hero(true, true)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m3, hero).assert_in(Interval::data(
        "2 Cloaks + active BKB (60% MR): 1000 * 0.73 * 0.82^2 * 0.40 = 196.34",
        196..=197,
    ));
}

/// Cloak's passive magic resistance persists through Mute and Break, is lost immediately when
/// moved to backpack or dropped on the ground, and stays muted for 6s when returning from
/// backpack outside fountain (after >5s in backpack).
#[test]
fn cloak_ignores_mute_and_break_and_loses_mr_in_backpack_and_on_drop() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::HEART)
            .item("item_cloak"),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();

    // Under Mute: passive MR still applies (599).
    s.hero(hero).mute(2.s());
    s.advance(100.ms());
    s.observe(hero).muted.assert_true();
    let m_mute = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mute, hero).assert_eq(599);

    // Under Break: passive MR still applies (599).
    s.advance(2.1.s());
    s.hero(hero).refresh_hero(true, true).break_passives(2.s());
    s.advance(100.ms());
    s.observe(hero).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_brk, hero).assert_eq(599);

    // Move Cloak to backpack -> immediately drops MR back to base (730).
    s.advance(2.1.s());
    s.hero(hero)
        .refresh_hero(true, true)
        .backpack("item_cloak", 0);
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_bp, hero).assert_eq(730);

    // Wait >5s in backpack, then move back to active slot outside fountain ->
    // 6s mute CD keeps MR off at 2s (730), restored at 6.3s (599).
    s.advance(5.5.s());
    s.hero(hero)
        .refresh_hero(true, true)
        .unbackpack("item_cloak", 1);
    s.advance(2.s());
    let m_bp_mute = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_bp_mute, hero).assert_eq(730);

    s.hero(hero).refresh_hero(true, true);
    s.advance(4.3.s());
    let m_restored = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_restored, hero).assert_eq(599);

    // Drop adjacent on ground -> loses MR immediately (730).
    s.hero(hero)
        .refresh_hero(true, true)
        .drop_item("item_cloak", ARENA_WEST);
    s.advance(200.ms());
    s.observe(hero).item("item_cloak").has.assert_false();
    let m_drop = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_drop, hero).assert_eq(730);
}

/// Live Dota 7029: moving an already-carried active item into the backpack and back out within
/// 5 seconds outside fountain STILL triggers the 6s backpack mute (`730` magical damage at 2s).
/// `dotaoss` grants a 5s first-entry `BackpackHistory` grace when manually dragging an active
/// item into the backpack, leaving Cloak unmuted (`599` damage at 2s).
#[test]
#[ignore = "pv3 RED: manual active->backpack->active swap within 5s skips 6s mute in dotaoss (live Dota 7029: 730 dmg muted, dotaoss: 599 dmg unmuted)"]
fn cloak_manual_backpack_roundtrip_within_5s_still_incurs_6s_mute() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::HEART)
            .item("item_cloak"),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();

    // Control (passes in both engines): active Cloak cuts 1000 magical dmg to 599.
    let m_ctrl = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_ctrl, hero).assert_eq(599);

    // Move active Cloak into backpack for 0.5s, then back to active slot outside fountain.
    s.hero(hero)
        .refresh_hero(true, true)
        .backpack("item_cloak", 0);
    s.advance(500.ms());
    s.hero(hero).unbackpack("item_cloak", 1);
    s.advance(2.s());

    // Live Dota 7029: Cloak is muted (730 damage). dotaoss: unmuted via first-entry grace (599).
    let m_muted = s.checkpoint();
    s.hero(foe).hit(hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m_muted, hero).assert_eq(730);
}

/// Manta illusions do NOT inherit Cloak's `18%` magic resistance (only INT-based MR from Manta).
///
/// L1 Sven + Manta (+10 INT -> 26 INT): base MR = `25% + 26 * 0.125% = 28.25%` (`0.7175` mult).
/// - Hero with Cloak taking 100 magical: `100 * 0.7175 * 0.82 = 58.835 -> 59`.
/// - Manta melee illusion (300% incoming) taking 100 magical: `300 * 0.7175 = 215.25 -> 215..=216`
///   (would be `177` if Cloak MR were inherited).
#[test]
fn cloak_magic_resistance_is_not_inherited_by_manta_illusions() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MANTA)
            .item("item_cloak"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();

    s.hero(hero).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(hero, 0);
    s.advance(100.ms());

    let m_hero = s.checkpoint();
    s.hero(hero).hit(hero, 100, DamageKind::Magical);
    s.observe_damage_since(m_hero, hero)
        .assert_in(Interval::data(
            "Hero with Manta + Cloak: 100 * 0.7175 * 0.82 = 58.835",
            58..=59,
        ));

    let m_ill = s.checkpoint();
    s.hero(hero).hit(ill, 100, DamageKind::Magical);
    s.observe_damage_since(m_ill, ill).assert_in(Interval::data(
        "Manta melee illusion (300% incoming, no Cloak MR): 300 * 0.7175 = 215.25",
        215..=216,
    ));
}
