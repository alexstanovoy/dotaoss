//! Non-VScript shop, unsellable, courier-restriction, backpack-restriction, and `300s` expiry
//! regeneration coverage for Aegis of the Immortal (`item_aegis`).

use dotaoss_proto::{DamageKind, EffectId, HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn aegis_unpurchasable_unsellable_no_backpack_no_courier_and_300s_expiry_regen() {
    let (mut s, [pudge, foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::LINA).east(300)])
            .at_game_time(0)
            .passive()
            .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(5000);

    // Unpurchasable from shop.
    s.hero(pudge)
        .try_order(Order::Buy {
            item: item("item_aegis"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Cheat-grant Aegis: unsellable (sell_price == None), cannot backpack, cannot put on courier.
    s.hero(pudge).item("item_aegis");
    assert_eq!(
        s.view(pudge).try_item("item_aegis").unwrap().sell_price(),
        None
    );
    let slot = s.view(pudge).item_slot("item_aegis");
    s.hero(pudge)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_rejected(RejectReason::ItemRestricted);
    let cour = s.courier_unit(pudge);
    s.unit(cour).at(home);
    s.hero(pudge)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Unit(cour.id()),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Move out of fountain and advance 300s -> Aegis expires and grants 5s full-recovery buff,
    // which breaks on enemy hero damage.
    s.hero(pudge)
        .at(dotaoss_testkit::ARENA_WEST)
        .set_vitals(Some(200), Some(50));
    s.advance(301.s());
    assert!(!s.view(pudge).has_item("item_aegis"));
    assert!(s.view(pudge).has_effect(EffectId::AEGIS_REGENERATION));

    // Enemy hero damage cancels Aegis expiry regeneration.
    s.hero(foe).hit(pudge, 50, DamageKind::Magical);
    s.advance(0.1.s());
    assert!(!s.view(pudge).has_effect(EffectId::AEGIS_REGENERATION));
}
