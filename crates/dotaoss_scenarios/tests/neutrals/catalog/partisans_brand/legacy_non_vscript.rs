//! Non-VScript lane-creep exclusion, Dormant Curio fractional potency (+7% -> +9.1%), and
//! shop unpurchasability tests for Partisan's Brand (`item_partisans_brand`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn partisans_brand_excludes_lane_creeps_scales_with_dormant_curio_and_unpurchasable() {
    // 1. Lane creep (not player-controlled) receives ZERO +7% amplification from Partisan's Brand:
    //    Dagon 1 (400 Magical vs 0% MR melee creep) deals exact 400 (NOT 428!).
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .item("item_dagon")
            .neutral(2, "item_partisans_brand", None),
        Seat::dire(HeroId::LION).level(1).at(arena_east(1200)),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(400));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon", creep).until_cast();
    s.advance(100.ms());
    let dmg = s
        .events_for(lina)
        .since(m)
        .damaged(creep)
        .by_item("item_dagon")
        .total();
    assert_eq!(
        dmg, 400,
        "Partisan's Brand must NOT amplify damage vs non-player creeps"
    );

    // 2. Dormant Curio boosts +7% -> +9.1% (400 * 1.091 * 0.72625 = 316.9 vs 310.8!).
    let (mut s2, [lina_c, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .item("item_dagon")
            .neutral_curio(2, "item_partisans_brand", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart"),
    ])
    .passive()
    .build();
    let mc = s2.checkpoint();
    s2.hero(lina_c).use_item_on("item_dagon", foe).until_cast();
    s2.advance(100.ms());
    let curio_dmg = s2
        .events_for(lina_c)
        .since(mc)
        .damaged(foe)
        .by_item("item_dagon")
        .total();
    assert!(
        (316..=318).contains(&curio_dmg),
        "Dormant Curio Partisan's Brand +9.1% on 400 Dagon vs 27.375% MR = 316.9, got {curio_dmg}"
    );

    // 3. Unpurchasable in shop.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).stop();
    s.set_unreliable_gold(lina, 5_000);
    s.hero(lina)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_partisans_brand").unwrap(),
        })
        .expect_any_rejected();
}
