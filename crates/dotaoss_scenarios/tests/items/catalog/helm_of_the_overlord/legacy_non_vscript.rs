//! Non-VScript unpurchasable (`ItemPurchasable: 0` / `IsObsolete: 1`), Ancient Black Dragon
//! domination, and sell-kills-dominated-creep tests for Helm of the Overlord
//! (`item_helm_of_the_overlord`) + `item_recipe_helm_of_the_overlord`.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{Fixed, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn helm_of_the_overlord_is_unpurchasable_dominates_ancient_and_sell_kills_creep() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(10_000);
    s.advance(100.ms());

    // Obsolete (`ItemPurchasable: 0`): buying either Overlord or its recipe is rejected.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_helm_of_the_overlord"),
        })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_recipe_helm_of_the_overlord"),
        })
        .expect_any_rejected();

    // Grant Overlord via cheat, dominate an Ancient Black Dragon (2000 HP >= 1900 floor, 380 MS),
    // and verify selling Overlord kills the dominated creep.
    s.hero(hero)
        .at(dotaoss_testkit::ARENA_WEST)
        .item("item_helm_of_the_overlord");
    let dragon = s.spawn_demo_neutral_at(foe, NeutralKind::BlackDragon, arena_east(300));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    s.advance(100.ms());
    let dv = s.view_of(hero).unit(dragon.id()).unwrap();
    assert_eq!(dv.team, Team::Radiant);
    assert_eq!(dv.max_hp, 2000);
    assert_eq!(dv.move_speed, Fixed::from_int(380));

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).sell("item_helm_of_the_overlord");
    s.advance(100.ms());
    assert!(s.view_of(hero).unit(dragon.id()).is_none());
}
