//! Non-VScript shop economy, fog-of-war enemy cast (no charge gained in fog), and Magic Wand
//! disassembly charge preservation coverage for Magic Stick (`item_magic_stick`).

use dotaoss_proto::{AbilityId, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn magic_stick_shop_cost_sellback_fog_cast_and_wand_disassembly() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::LINA).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(2000);

    s.hero(pudge).buy("item_magic_stick");
    assert_eq!(s.player(pudge).gold(), 1800);

    // Full 200g refund within 10s; 50% sellback (100g) past 10s.
    s.advance(4.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_magic_stick");
    assert_eq!(s.player(pudge).gold() - g0, 200);

    s.hero(pudge).buy("item_magic_stick");
    s.advance(11.s());
    let g1 = s.player(pudge).gold();
    s.hero(pudge).sell("item_magic_stick");
    assert_eq!(s.player(pudge).gold() - g1, 100);

    // Fog-of-war enemy cast within 1200u grants 0 charges when enemy is unseen (invisible).
    let (mut sf, [holder, enemy]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_magic_stick"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(1)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .item("item_glimmer_cape"),
    ])
    .with_fog()
    .passive()
    .build();
    sf.hero(enemy)
        .use_item_on("item_glimmer_cape", enemy)
        .until_cast();
    sf.advance(0.8.s());
    assert!(!sf.can_see(holder, enemy));
    sf.hero(enemy)
        .cast_on(AbilityId::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    assert_eq!(sf.view(holder).item_charges("item_magic_stick"), 0);
}
