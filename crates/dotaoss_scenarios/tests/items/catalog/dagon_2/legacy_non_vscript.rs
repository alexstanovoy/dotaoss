//! Non-VScript shop upgrade, mid-CD upgrade inheritance, and sellback parity tests for Dagon 2 (`item_dagon_2`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn dagon_2_upgrade_cost_mid_cd_inheritance_and_sellback() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).at(arena_east(400)),
    ])
    .at_game_time(10)
    .passive()
    .build();

    // 1. Put Dagon 1 on 27s CD, then upgrade via `item_recipe_dagon` (1100g) at fountain -> preserves CD!
    s.hero(lion).item("item_dagon");
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    let cd_before = s.view(lion).item_cooldown("item_dagon");
    assert!(cd_before >= 26.5.s());

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 5_000);
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_dagon");
    assert_eq!(g0 - s.player(lion).gold(), 1100);
    assert!(s.view(lion).has_item("item_dagon_2"));
    assert!(!s.view(lion).has_item("item_dagon"));
    // Mid-CD upgrade retains remaining cooldown (does NOT reset to 0).
    let cd_after = s.view(lion).item_cooldown("item_dagon_2");
    assert!(cd_after >= 22.s());

    // 2. Total value 4100g -> 50% sellback 2050g after 10s grace; disassemble rejected post-10s.
    s.advance(10.5.s());
    assert_eq!(
        s.view(lion).try_item("item_dagon_2").unwrap().sell_price(),
        Some(2050)
    );
    let slot = s.view(lion).slot_of("item_dagon_2").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
}
