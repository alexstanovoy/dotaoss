//! Non-VScript shop economy, recipe cost, Secret Shop Mystic Staff, disassembly window, and
//! tower `40%` effectiveness coverage for Parasma (`item_devastator`) and
//! `item_recipe_devastator`.

use dotaoss_proto::{
    DamageKind, EffectId, Fixed, HeroId, ItemSlot, Order, RejectReason, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item, offset};

#[test]
fn devastator_recipe_cost_secret_shop_auto_combine_disassemble_and_sellback() {
    let (mut s, [lina, _foe]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lina).at(fountain).set_gold(10000);

    // Recipe alone costs 400g and refunds in full within 10s.
    s.hero(lina).buy("item_recipe_devastator");
    assert_eq!(s.player(lina).gold(), 9600);
    s.advance(3.s());
    let g0 = s.player(lina).gold();
    s.hero(lina).sell("item_recipe_devastator");
    assert_eq!(s.player(lina).gold() - g0, 400);

    // Build Witch Blade (2775g) + recipe_devastator (400g) at base shop; Mystic Staff (2800g) is
    // Secret Shop only -> buying at fountain is rejected, buying at Secret Shop auto-combines
    // into Parasma (total 5975g, verified by exact 10s full-refund and 50% sellback = 2987g).
    s.hero(lina)
        .buy("item_blitz_knuckles")
        .buy("item_chainmail")
        .buy("item_robe")
        .buy("item_sobi_mask")
        .buy("item_recipe_witch_blade")
        .buy("item_recipe_devastator");
    assert!(s.view(lina).has_item("item_witch_blade"));
    assert!(s.view(lina).has_item("item_recipe_devastator"));
    s.hero(lina)
        .try_order(Order::Buy {
            item: item("item_mystic_staff"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    s.hero(lina).at(secret).buy("item_mystic_staff");
    assert!(s.view(lina).has_item("item_devastator"));

    // Within 10s grace window: disassemble returns Witch Blade + Mystic Staff + recipe (locked).
    s.advance(4.s());
    s.hero(lina).disassemble("item_devastator");
    assert!(!s.view(lina).has_item("item_devastator"));
    assert!(s.view(lina).has_item("item_witch_blade"));
    assert!(s.view(lina).has_item("item_mystic_staff"));
    assert!(s.view(lina).has_item("item_recipe_devastator"));

    // Unlock re-combines; past 10s disassemble refused and sellback is 50% of 5975g = 2987g.
    s.hero(lina)
        .set_combine_lock("item_witch_blade", false)
        .set_combine_lock("item_mystic_staff", false)
        .set_combine_lock("item_recipe_devastator", false);
    assert!(s.view(lina).has_item("item_devastator"));

    s.advance(11.s());
    s.hero(lina)
        .at(fountain)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lina).gold();
    s.hero(lina).sell("item_devastator");
    assert_eq!(s.player(lina).gold() - g_sell, 2987);
}

#[test]
fn devastator_tower_effectiveness_forty_percent() {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(offset(tower_pos, -330, -220))
            .item("item_devastator"),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .immortal_structures(false)
    .build();

    let tower_dire = s.require_unit(axe, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    let initial_mr = s.unit_view(tower_dire).magic_resist;
    let tower_rad = s.require_unit(lina, |u| u.kind == UnitKind::Tower && u.pos == tower_pos);

    let mark = s.checkpoint();
    s.hero(lina).attack(tower_rad);
    s.wait_until(3.s(), "Parasma attack hits tower", |srv| {
        srv.events_for(axe)
            .since(mark)
            .damaged(tower_dire)
            .by_attack()
            .positive()
            .any()
    });
    s.hero(lina).stop();

    let unit = s.unit_view(tower_dire);
    assert!(unit.has_effect(EffectId::DEVASTATOR_MAGIC_RESIST));
    assert!(unit.magic_resist < initial_mr);

    s.advance(2.5.s());
    let beats = s
        .events_for(axe)
        .damaged(tower_dire)
        .kind(DamageKind::Magical)
        .by_item("item_devastator")
        .amounts();
    assert!(!beats.is_empty());
    // Lina L1 (28 INT) + Parasma (40 INT) = 68 INT * 0.85 * 0.40 = 23.12 raw magic/tick.
    let tower_mr = s.unit_view(tower_dire).magic_resist;
    let expected =
        Fixed::from_int(68) * Fixed::from_ratio(85 * 40, 10_000) * (Fixed::ONE - tower_mr);
    let floor = expected.to_int();
    assert!(
        beats.iter().all(|a| (floor..=floor + 1).contains(a)),
        "beats={beats:?} expected={floor}..={}",
        floor + 1
    );
}
