//! Non-VScript retired recipe (`item_recipe_revenants_brooch`) rejection, neutral artifact
//! unpurchasability, and Dormant Curio potency (`50% -> 65%`) tests for Revenant's Brooch
//! (`item_revenants_brooch`).

use dotaoss_proto::{HeroId, ItemId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn revenants_brooch_retired_recipe_unpurchasable_and_dormant_curio_potency() {
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).at(home).stop();
    s.set_unreliable_gold(am, 10_000);

    // 1. Retired `item_recipe_revenants_brooch` (ItemId(120)) is absent from active catalog lookup
    //    and rejected in shop, and neutral artifact `item_revenants_brooch` is also unpurchasable!
    assert!(dotaoss_core::item_by_key("item_recipe_revenants_brooch").is_none());
    for item_id in [
        ItemId(120),
        dotaoss_core::item_by_key("item_revenants_brooch").unwrap(),
    ] {
        s.hero(am)
            .try_order(Order::Buy { item: item_id })
            .expect_any_rejected();
    }

    // 2. Dormant Curio scales `crit_multiplier` by +30% (50% -> 65%): single proc on 200+ raw dmg
    //    deals 65% Magical instead of 50%!
    let first_proc = |curio: bool| -> i32 {
        let rad = if curio {
            Seat::rad(HeroId::ANTIMAGE)
                .level(1)
                .at(ARENA_WEST)
                .item("item_rapier")
                .item("item_moon_shard")
                .item("item_moon_shard")
                .neutral_curio(3, "item_revenants_brooch", None)
        } else {
            Seat::rad(HeroId::ANTIMAGE)
                .level(1)
                .at(ARENA_WEST)
                .item("item_rapier")
                .item("item_moon_shard")
                .item("item_moon_shard")
                .neutral(3, "item_revenants_brooch", None)
        };
        let (mut s2, [a, foe]) = TestServer::arena([
            rad,
            Seat::dire(HeroId::LION)
                .level(1)
                .at(arena_east(150))
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart"),
        ])
        .seed(7)
        .passive()
        .build();
        let m = s2.checkpoint();
        s2.hero(a).attack(foe);
        s2.wait_until(15.s(), "Revenant's Brooch procs", |s2| {
            s2.events_for(a)
                .since(m)
                .damaged(foe)
                .by_item("item_revenants_brooch")
                .total()
                > 0
        });
        s2.events_for(a)
            .since(m)
            .damaged(foe)
            .by_item("item_revenants_brooch")
            .total()
    };
    let base_proc = first_proc(false);
    let curio_proc = first_proc(true);
    // AM (56) + Rapier (350) = 406 raw -> 50% * 0.72625 = 147 vs 65% * 0.72625 = 191!
    assert!(
        (140..=155).contains(&base_proc),
        "Base 50% Revenant's Brooch proc on ~406 dmg vs 27.375% MR = ~147, got {base_proc}"
    );
    assert!(
        (182..=200).contains(&curio_proc),
        "Curio 65% Revenant's Brooch proc on ~406 dmg vs 27.375% MR = ~191, got {curio_proc}"
    );
}
