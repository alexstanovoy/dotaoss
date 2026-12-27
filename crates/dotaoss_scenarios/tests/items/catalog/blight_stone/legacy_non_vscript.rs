//! Non-VScript shop economy, combine-lock, and building-armor coverage for Blight Stone
//! (`item_blight_stone`).

use dotaoss_proto::{EffectId, Fixed, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, offset};

#[test]
fn blight_stone_shop_cost_sellback_combine_lock_and_tower_corruption() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .immortal_structures(false)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(5000);

    s.hero(pudge).buy("item_blight_stone");
    assert_eq!(s.player(pudge).gold(), 4700);

    // Full 300g refund within 10s grace window.
    s.advance(5.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_blight_stone");
    assert_eq!(s.player(pudge).gold() - g0, 300);

    // 50% sellback (150g) past 10s grace window.
    s.hero(pudge).buy("item_blight_stone");
    s.advance(11.s());
    let g1 = s.player(pudge).gold();
    s.hero(pudge).sell("item_blight_stone");
    assert_eq!(s.player(pudge).gold() - g1, 150);

    // Combine-lock prevents Desolator assembly; unlocking combines immediately.
    s.hero(pudge)
        .buy("item_blight_stone")
        .set_combine_lock("item_blight_stone", true)
        .buy("item_mithril_hammer")
        .buy("item_mithril_hammer");
    assert!(s.view(pudge).has_item("item_blight_stone"));
    assert!(!s.view(pudge).has_item("item_desolator"));
    s.hero(pudge).set_combine_lock("item_blight_stone", false);
    assert!(s.view(pudge).has_item("item_desolator"));

    // Blight Stone reduces enemy tower armor by 2 (`Affects::Everything`).
    let (mut s2, [attacker, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(800).passive(),
    ])
    .immortal_structures(false)
    .build();
    let tower = s2.tower(attacker, Team::Dire, 1, 1);
    let t_pos = s2.unit_view(tower).pos;
    let t_arm0 = s2.unit_view(tower).armor;
    s2.hero(attacker).at(offset(t_pos, -150, 0));
    s2.hero(attacker).attack(tower).until_hit_on(tower);
    s2.hero(attacker).stop();
    assert!(s2.unit_view(tower).has_effect(EffectId::CORRUPTION));
    assert_eq!(s2.unit_view(tower).armor, t_arm0 - Fixed::from_int(2));
}
