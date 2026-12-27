//! Shop cost (2x Mithril Hammer 1600 + Blight Stone 300 = 3500g), lock-combine, and 10s
//! disassemble grace tests for `item_desolator`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn desolator_shop_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blight_stone");
    assert_eq!(g0 - s.player(hero).gold(), 300);
    s.hero(hero).set_combine_lock("item_blight_stone", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_mithril_hammer");
    assert_eq!(g1 - s.player(hero).gold(), 1600);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_mithril_hammer");
    assert_eq!(g2 - s.player(hero).gold(), 1600);
    assert!(!s.view(hero).has_item("item_desolator"));

    s.hero(hero).set_combine_lock("item_blight_stone", false);
    s.wait_for_item(hero, "item_desolator", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_desolator")
            .unwrap()
            .sell_price(),
        Some(3500)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_desolator");
    s.wait_for_item_gone(hero, "item_desolator", 1.s());
    assert!(s.view(hero).has_item("item_blight_stone"));
    assert!(s.view(hero).has_item("item_mithril_hammer"));

    s.hero(hero)
        .set_combine_lock("item_blight_stone", false)
        .set_combine_lock("item_mithril_hammer", false);
    // Unlock every component slot (including both Mithril Hammers).
    for slot in 0..6u8 {
        if s.view(hero)
            .item_in(dotaoss_proto::ItemSlot::new(slot).expect("slot"))
            .is_some()
        {
            s.hero(hero).order(Order::SetCombineLock {
                slot: dotaoss_proto::ItemSlot::new(slot).expect("slot"),
                locked: false,
            });
        }
    }
    s.wait_for_item(hero, "item_desolator", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_desolator");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_desolator")
            .unwrap()
            .sell_price(),
        Some(1750)
    );

    // Desolator Corruption also applies -6 armor to enemy buildings (T1 tower).
    let (mut sb, [lion, _foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();
    let dire_t1 = sb.tower(lion, Team::Dire, 1, 1);
    let t_pos = sb.unit_view(dire_t1).pos;
    let t_arm0 = sb.unit_view(dire_t1).armor;
    sb.hero(lion)
        .at(dotaoss_testkit::offset(t_pos, -350, 0))
        .attack(dire_t1)
        .until_hit()
        .hold();
    sb.expect_effect(dire_t1, dotaoss_proto::EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(
        t_arm0 - sb.unit_view(dire_t1).armor,
        dotaoss_proto::Fixed::from_int(6)
    );
}
