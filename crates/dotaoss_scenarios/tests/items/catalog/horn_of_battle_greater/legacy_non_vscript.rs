//! Non-VScript wave-spawn & shop-restriction tests for Greater Horn of Battle
//! (`item_horn_of_battle_greater`).
//!
//! Kept separate because lane creep wave inspection (`UnitKind::CreepSiege`, `CreepTier`),
//! `Order::Buy`, and `RejectReason` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team, UnitKind};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn horn_of_battle_greater_spawns_upgraded_wave_and_is_unbuyable_unsellable() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_horn_of_battle_greater"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    s.hero(hero).item("item_horn_of_battle_greater");
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::Unsellable);

    let before = s.lane_creeps(hero, Team::Radiant).len();
    s.hero(hero)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.advance(200.ms());
    let after = s.lane_creeps(hero, Team::Radiant);
    assert!(
        after.len() > before,
        "Greater Horn spawns lane creep wave: {before} -> {}",
        after.len()
    );
    assert!(
        s.view_of(hero)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepSiege),
        "Greater Horn wave includes a siege creep"
    );
    assert!(
        s.view_of(hero)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepFlagbearer),
        "Greater Horn wave includes a flagbearer creep"
    );
}
