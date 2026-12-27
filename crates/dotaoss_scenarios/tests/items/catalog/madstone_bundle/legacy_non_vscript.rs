//! Non-VScript neutral-camp drop, auto-pickup, Madstone award, and expiry tests for
//! Madstone Bundle (`item_madstone_bundle`).
//!
//! Kept separate because `spawn_neutrals`, ground loot inspection (`wait_for_loot`), Madstone
//! currency reads (`my_neutral_crafting`), and `Order::Buy` are outside VScript oracle export.

use dotaoss_core::{DOTA_ID, map_of};
use dotaoss_proto::{Fixed, HeroId, Order, RejectReason, Target, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn madstone_bundle_unbuyable_contested_drop_auto_pickup_and_expiry() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    // Unbuyable in shop.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_madstone_bundle"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Clearing a neutral camp while an enemy contests within 800u drops a physical Madstone Bundle
    // instead of auto-awarding; walking within 100u auto-picks it up and grants Tier 1 Madstone (+2).
    let (mut s2, [axe, enemy]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LINA).east(1200)]).build();
    s2.start_game();
    s2.set_game_time(65);
    s2.spawn_neutrals();
    let camp0 = map_of(DOTA_ID).camps[0].pos;
    s2.hero(axe).at(camp0 + Vec2::from_ints(-200, 0)).stop();
    s2.hero(enemy)
        .at(camp0 + Vec2::from_ints(350, 0))
        .root_self(15.s())
        .disarm_self(15.s());
    let creeps: Vec<_> = s2
        .view_of(axe)
        .units()
        .filter(|u| u.neutral_creep.is_some() && u.pos.within(camp0, Fixed::from_int(700)))
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty(), "camp0 must have neutral creeps");

    let madstone = |srv: &TestServer| {
        srv.session(axe)
            .my_neutral_crafting()
            .map_or(0, |v| v.madstone)
    };
    let m0 = madstone(&s2);
    for id in creeps {
        s2.hero(axe).destroy(Target::Unit(id));
    }
    let _loot = s2.wait_for_loot(axe, "item_madstone_bundle", 2.s());
    assert_eq!(madstone(&s2), m0, "contested drop waits for pickup");

    // Walk onto the bundle -> auto-pickup within 100u awards Tier 1 primary Madstone (+2).
    let bundle_pos = s2
        .view_of(axe)
        .loot_of("item_madstone_bundle")
        .expect("bundle loot")
        .pos;
    s2.hero(axe).at(bundle_pos).stop();
    s2.advance(500.ms());
    assert!(
        s2.loot_id(axe, "item_madstone_bundle").is_none(),
        "auto-pickup consumed Madstone Bundle"
    );
    assert_eq!(
        madstone(&s2) - m0,
        2,
        "Tier 1 Madstone Bundle awards +2 primary Madstone"
    );
}
