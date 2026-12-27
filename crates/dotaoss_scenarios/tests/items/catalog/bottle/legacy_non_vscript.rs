//! Non-VScript shop economy, stored-rune lock/redaction, Water Rune refill, and `90s` rune
//! expiry coverage for Bottle (`item_bottle`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, RuneKind, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, offset};

#[test]
fn bottle_shop_cost_sellback_stored_rune_lock_water_refill_and_90s_expiry() {
    let (mut s, [pudge, foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(3000);

    // Costs 675g; full refund within 10s; 50% sellback (337g) past 10s.
    s.hero(pudge).buy("item_bottle");
    assert_eq!(s.player(pudge).gold(), 2325);
    assert_eq!(s.view(pudge).item_charges("item_bottle"), 3);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_bottle");
    assert_eq!(s.player(pudge).gold() - g0, 675);

    s.hero(pudge).buy("item_bottle");
    s.advance(11.s());
    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_bottle");
    assert_eq!(s.player(pudge).gold() - g_sell, 337);

    // Re-buy, leave fountain + wait past 3s fountain linger buff, empty to 0 charges, store a Power Rune.
    s.hero(pudge).buy("item_bottle").at(ARENA_WEST);
    s.advance(3.5.s());
    for _ in 0..3 {
        s.hero(pudge).use_item("item_bottle").until_cast();
        s.advance(0.6.s());
    }
    assert_eq!(s.view(pudge).item_charges("item_bottle"), 0);

    // Water Rune either refills 2 charges directly or is stored in Bottle and drinking it refills 2 charges.
    let water = s.spawn_rune_visible(pudge, RuneKind::Water, ARENA_WEST);
    let rpos = water.pos;
    s.hero(pudge).at(offset(rpos, -50, 0)).take(water.id);
    s.wait_until(3.s(), "Water Rune stored or refills 2 charges", |srv| {
        srv.view(pudge)
            .try_item("item_bottle")
            .is_some_and(|b| b.rune.is_some() || b.charges == Some(2))
    });
    if s.view(pudge)
        .try_item("item_bottle")
        .unwrap()
        .rune
        .is_some()
    {
        s.advance(0.6.s());
        s.hero(pudge).use_item("item_bottle").until_cast();
    }
    assert_eq!(s.view(pudge).item_charges("item_bottle"), 2);

    // Store Haste rune -> drop and backpack rejected; enemy timer redacted; auto-activates at 90s.
    let haste = s.spawn_rune_visible(pudge, RuneKind::Haste, rpos);
    s.hero(pudge).at(offset(haste.pos, -50, 0)).take(haste.id);
    s.wait_until(2.s(), "Bottle stores Haste rune", |srv| {
        srv.view(pudge)
            .try_item("item_bottle")
            .is_some_and(|b| b.rune.is_some())
    });
    let own = s.view(pudge).try_item("item_bottle").unwrap();
    let seen = s
        .view_of(foe)
        .seat_hero(pudge)
        .unwrap()
        .try_item("item_bottle")
        .unwrap();
    assert_eq!(own.rune, Some(RuneKind::Haste));
    assert!(own.own.and_then(|o| o.rune_left).is_some());
    assert_eq!(
        (seen.rune, seen.own.and_then(|o| o.rune_left)),
        (Some(RuneKind::Haste), None)
    );

    let slot = s.view(pudge).item_slot("item_bottle");
    s.hero(pudge)
        .try_order(Order::Swap {
            from: slot,
            to: ItemSlot::of::<6>(),
        })
        .expect_rejected(RejectReason::HoldsRune);

    s.advance(91.s());
    assert!(
        s.view(pudge)
            .try_item("item_bottle")
            .unwrap()
            .rune
            .is_none()
    );
    assert_eq!(s.view(pudge).item_charges("item_bottle"), 3);
}
