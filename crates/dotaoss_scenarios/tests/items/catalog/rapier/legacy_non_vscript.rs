//! Non-VScript Secret Shop, unsellable, non-backpackable, non-disassemblable, ownership/drop, and
//! courier rejection coverage for Divine Rapier (`item_rapier`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, item};

#[test]
fn rapier_secret_shop_5600_unsellable_no_backpack_ownership_drop_and_courier() {
    let (mut s, [owner, enemy, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::rad(HeroId::SVEN).offset(0, 80),
    ])
    .passive()
    .build();
    s.start_game();
    let secret = s.secret_shop_pos(Team::Radiant);

    // Sacred Relic (3400 Secret) + Demon Edge (2200 Secret) = 5600 auto-combines into Rapier.
    s.hero(owner).at(secret);
    s.set_unreliable_gold(owner, 6000);
    let g0 = s.player(owner).gold();
    s.hero(owner).buy("item_relic").buy("item_demon_edge");
    assert_eq!(g0 - s.player(owner).gold(), 5600);
    assert!(s.view(owner).has_item("item_rapier"));

    // Cannot sell, cannot disassemble (even immediately), cannot move into backpack.
    let slot = s.view(owner).item_slot(item("item_rapier"));
    s.hero(owner)
        .try_order(Order::Sell { slot })
        .expect_rejected(RejectReason::Unsellable);
    s.hero(owner)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(owner)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Move to arena, die -> drops Rapier; courier cannot pick it up; ally picks up muted
    // (Original Rapier); enemy picks up Free Rapier (+350 dmg).
    s.hero(owner).at(ARENA_WEST);
    s.hero(enemy).destroy(owner);
    s.wait_for_death(owner, 1.s());
    let loot = s.wait_for_loot(ally, "item_rapier", 1.s());

    let cour = s.courier_unit(ally);
    s.unit(cour).at(ARENA_WEST);
    s.unit(cour)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    let ally_dmg0 = s.view(ally).attack_damage;
    s.hero(ally).take(loot);
    s.wait_for_item(ally, "item_rapier", 2.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg0);

    // Kill ally -> enemy picks up Rapier -> Free Rapier grants +350 damage!
    s.hero(enemy).destroy(ally);
    s.wait_for_death(ally, 1.s());
    let loot2 = s.wait_for_loot(enemy, "item_rapier", 1.s());
    let enemy_dmg0 = s.view(enemy).attack_damage;
    s.hero(enemy).take(loot2);
    s.wait_for_item(enemy, "item_rapier", 2.s());
    assert_eq!(s.view(enemy).attack_damage, enemy_dmg0 + 350);
}
