//! Marci Rebound (`marci_companion_run`) live-oracle tests: all 4 ranks (mana/CD), ally +25% MS
//! buff & Basic dispel, Root disables Rebound, Shard (enemy bounce, self +25% MS, Linken's block,
//! no Lotus reflect), target abort on far teleport, and Blink disjoint (build 7029).
//!
//! Note: directional vector-landing impact checks (75/150/225/300 dmg, +20% Shard, stun duration,
//! L10L/Gleipnir radius) live in `legacy_non_vscript.rs` because `dotaoss_testkit`'s `CastVectorUnit`
//! VScript exporter omits vector target binding for `marci_companion_run` (Dota falls back to `(0,0)`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn marci_rebound_all_ranks_mana_cd_ally_ms_dispel_and_root_disable() {
    // Rebound: mana 70/80/90/100, CD 24/20/16/12, ally buff +25% MS for 4.0s (Basic dispellable),
    // Root disables Rebound!
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(10),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    let ranks: [(i32, u64); 4] = [(70, 24), (80, 20), (90, 16), (100, 12)];

    for (mana_cost, cd_s) in ranks {
        s.hero(marci)
            .at(arena_east(0))
            .learn(Ab::MARCI_REBOUND, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.hero(ally).at(arena_east(250)).dispel(false, true);
        s.advance(100.ms());

        s.hero(marci)
            .cast_vector(Ab::MARCI_REBOUND, ally, arena_east(600))
            .until_effect(ally, Ef::MARCI_REBOUND_SPEED);
        s.observe(marci).mana.assert_in(Interval::data(
            "Rebound mana cost",
            (300 - mana_cost - 1)..=(300 - mana_cost + 3),
        ));
        s.observe(marci)
            .ability(Ab::MARCI_REBOUND)
            .cooldown
            .assert_in(Interval::data(
                "Rebound CD",
                (cd_s * 1000 - 800).ms()..=(cd_s * 1000).ms(),
            ));
        // Ally Sven (325 MS) gets +25% MS -> 406.25!
        s.observe(ally)
            .move_speed
            .assert_ratio(325 * 5, 4, "Sven +25% Rebound MS");
        // Let Marci's lob finish before resetting her position for the next rank!
        s.advance(700.ms());
    }

    // Basic dispel removes ally Rebound speed buff.
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::MARCI_REBOUND_SPEED)
        .assert_false();
    s.observe(ally).move_speed.assert_eq(fx(325));

    // Root disables Rebound (CD stays 0, Marci stays at origin)!
    s.hero(marci).at(arena_east(0)).refresh_hero(true, true);
    s.hero(foe)
        .dispel(true, false)
        .set_vitals(Some(500), None)
        .item("item_rod_of_atos")
        .at(arena_east(400));
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_rod_of_atos", marci);
    s.wait_status(marci, dotaoss_proto::StatusFlags::ROOTED);
    s.hero(marci)
        .try_cast_vector(Ab::MARCI_REBOUND, ally, arena_east(600))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(marci)
        .ability(Ab::MARCI_REBOUND)
        .cooldown
        .assert_eq(0.ms());
    s.observe(marci).pos.assert_eq(arena_east(0));
}

#[test]
fn marci_rebound_shard_enemy_bounce_self_ms_linkens_and_no_lotus_reflect() {
    // 1. Without Shard, Rebound rejects enemy targets (CD stays 0).
    // 2. With Shard: jumps off enemies, grants Marci +25% MS (315 -> 393.75), NOT reflected by Lotus!
    // 3. Linken's Sphere on enemy blocks Shard Rebound!
    let (mut s, [marci, anchor_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_REBOUND, 4),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .items([ItemId::HEART, ItemId::LOTUS_ORB]),
    ])
    .passive()
    .build();

    // Without Shard: enemy target rejected (CD stays 0).
    s.hero(marci)
        .try_cast_vector(Ab::MARCI_REBOUND, anchor_foe, arena_east(700))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(marci)
        .ability(Ab::MARCI_REBOUND)
        .cooldown
        .assert_eq(0.ms());

    // With Shard + Lotus Orb on enemy: jumps off enemy, NOT reflected by Lotus (enemy stays at +300),
    // grants Marci +25% MS (393.75)!
    s.hero(marci).shard();
    s.hero(anchor_foe)
        .use_item_on(ItemId::LOTUS_ORB, anchor_foe)
        .until_cast();
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, anchor_foe, arena_east(700))
        .until_effect(marci, Ef::MARCI_REBOUND_SPEED);
    s.observe(marci)
        .move_speed
        .assert_ratio(315 * 5, 4, "Shard Rebound grants Marci +25% MS");
    s.advance(700.ms());
    s.observe(anchor_foe).pos.assert_eq(arena_east(300));

    // Linken's Sphere on enemy blocks Shard Rebound!
    s.hero(marci)
        .at(arena_east(0))
        .dispel(false, true)
        .refresh_hero(true, true);
    s.hero(anchor_foe).item(ItemId::LINKENS_SPHERE);
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, anchor_foe, arena_east(700))
        .until_cast();
    s.advance(500.ms());
    s.observe(anchor_foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by Shard Rebound",
            11.s()..=14.s(),
        ));
    s.observe(marci)
        .has_effect(Ef::MARCI_REBOUND_SPEED)
        .assert_false();
}

#[test]
fn marci_rebound_blink_disjoint_aborts_enemy_dash() {
    // Enemy Blinking away mid-Shard-Rebound dash disjoints Rebound (0 damage, no Rebound MS buff!).
    let (mut s, [marci, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_REBOUND, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(550).item(ItemId::BLINK_DAGGER),
    ])
    .passive()
    .build();

    let blink_dest = arena_offset(550, 200);
    let m_blink = s.checkpoint();
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, foe, arena_east(850));
    s.advance(200.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, blink_dest)
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_blink, foe)
        .by_ability(Ab::MARCI_REBOUND)
        .assert_eq(0);
    s.observe(marci)
        .has_effect(Ef::MARCI_REBOUND_SPEED)
        .assert_false();
}
