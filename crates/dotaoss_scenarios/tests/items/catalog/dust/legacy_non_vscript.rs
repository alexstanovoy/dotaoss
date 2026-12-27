//! Non-VScript shop economy & fog-of-war True Sight reveal tests for Dust of Appearance (`item_dust`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold balance, sellback, and fog-of-war invisibility
//! visibility checks are not observable in VScript oracle.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn dust_shop_cost_stacking_sellback_and_fog_invis_reveal() {
    // 1. Shop cost 80g, stacks charges, 10s full refund vs 50% sellback (40g).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(1000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 1000);

    let before = s.player(lion).gold();
    s.hero(lion).buy("item_dust").buy("item_dust");
    assert_eq!(before - s.player(lion).gold(), 160);
    assert_eq!(s.view(lion).item_charges("item_dust"), 2);

    let before = s.player(lion).gold();
    s.hero(lion).sell("item_dust");
    assert_eq!(s.player(lion).gold() - before, 160);

    s.hero(lion).buy("item_dust");
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_dust");
    assert_eq!(s.player(lion).gold() - before, 40);

    // 2. Under fog-of-war, Dust reveals an invisible enemy hero to Radiant's team view.
    let (mut sf, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dust"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_shadow_amulet"),
    ])
    .with_fog()
    .passive()
    .build();

    sf.hero(dire)
        .use_item_on("item_shadow_amulet", dire)
        .until_cast();
    sf.advance(1.5.s());
    assert!(sf.entity_of(rad, dire).is_none());
    sf.hero(rad).use_item("item_dust").until_cast();
    sf.advance(100.ms());
    assert!(sf.entity_of(rad, dire).is_some());
}
