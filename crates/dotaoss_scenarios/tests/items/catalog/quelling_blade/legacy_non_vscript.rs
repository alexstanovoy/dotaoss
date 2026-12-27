//! Shop cost, sellback, and active Chop Tree tests for `item_quelling_blade`
//! (VScript exporter emits `CAST_POSITION` for `UseItemPoint`, whereas Dota requires
//! `DOTA_UNIT_ORDER_CAST_TARGET_TREE` with a tree index to chop planted trees).

use dotaoss_proto::{ControlKind, HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, TestServer, arena_east};

#[test]
fn quelling_blade_shop_cost_refund_sellback_and_chop_tree_cd_silence_root_mute() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Purchase costs exact 100 gold.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_quelling_blade");
    assert_eq!(g0 - s.player(hero).gold(), 100);
    assert_eq!(
        s.view(hero)
            .try_item("item_quelling_blade")
            .unwrap()
            .sell_price(),
        Some(100)
    );

    // Sell within 10s refunds 100%, after 10s refunds 50% (50 gold).
    s.advance(2.s());
    s.hero(hero).sell("item_quelling_blade");
    s.hero(hero).buy("item_quelling_blade");
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_quelling_blade")
            .unwrap()
            .sell_price(),
        Some(50)
    );

    // Chop planted tree within 350u while Silenced + Rooted -> removes tree, 4.0s CD, 0 mana!
    s.hero(hero).at(ARENA_WEST).hold();
    s.advance(3.5.s()); // let fountain mana-regen linger expire
    let tree = arena_east(200);
    s.plant_tree(hero, tree);
    assert!(s.view_of(hero).planted_trees.iter().any(|t| t.pos == tree));
    s.set_mana(hero, 100);
    s.hero(hero)
        .control(hero, ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(100.ms());
    let mana_before = s.view(hero).mana;
    s.hero(hero)
        .use_item_on("item_quelling_blade", tree)
        .until_cast();
    assert!(!s.view_of(hero).planted_trees.iter().any(|t| t.pos == tree));
    assert_eq!(s.view(hero).mana, mana_before);
    Interval::data("Quelling Chop Tree CD = 4.0s", 3800.ms()..=4050.ms())
        .assert_contains(s.view(hero).item_cooldown("item_quelling_blade"), "qb_cd");

    // Wait for CD to expire; Mute blocks Chop Tree!
    s.advance(4.2.s());
    s.plant_tree(hero, tree);
    s.hero(hero).mute(3.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_quelling_blade", tree)
        .expect_any_rejected();
    assert!(s.view_of(hero).planted_trees.iter().any(|t| t.pos == tree));
}
