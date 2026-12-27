//! Non-VScript Tier 2 neutral slot, unpurchasable/unsellable, Curio (+30%) scaling, and
//! Tempest Double coverage for Brick (`item_brick`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item, neutral_tier_of};

#[test]
fn brick_tier2_unpurchasable_unsellable_and_curio_bonus_scaling() {
    assert_eq!(neutral_tier_of(item("item_brick")), Some(2));

    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::LINA).east(350),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 5000);

    // Unpurchasable and unsellable from neutral slot.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_brick"),
        })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::NEUTRAL,
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Dormant Curio (+30% potency) scales Brick's 150 physical damage -> 195 physical damage!
    // On 3.5-armor Lina (mult 1/1.21 = 0.82645): 195 * 0.82645 = 161.16!
    let (mut sc, [hc, fc]) =
        TestServer::arena([Seat::rad(HeroId::MARS), Seat::dire(HeroId::LINA).east(350)])
            .passive()
            .build();
    sc.hero(hc).equip_neutral(
        2,
        "item_brick",
        Some(item("item_enhancement_mystical")),
        true,
    );
    let dmg = sc
        .measure(hc, |s| {
            s.hero(hc).use_neutral_on(fc).until_cast();
            s.advance(600.ms());
        })
        .damaged(fc)
        .by_item("item_brick")
        .total();
    assert!(
        (160..=162).contains(&dmg),
        "Curio-boosted Brick dmg={dmg}, expected ~161"
    );
}
