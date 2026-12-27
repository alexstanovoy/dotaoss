//! Shop cost (Sange 2000 + Yasha 2000 = 4000g), lock-combine, and `DOTA_ITEM_DISASSEMBLE_ALWAYS`
//! (disassemblable even AFTER the 10s grace window!) tests for `item_sange_and_yasha`.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn sange_and_yasha_shop_cost_combine_lock_and_disassemble_always_past_10s() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_sange");
    assert_eq!(g0 - s.player(hero).gold(), 2000);
    s.hero(hero).set_combine_lock("item_sange", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_yasha");
    assert_eq!(g1 - s.player(hero).gold(), 2000);
    assert!(!s.view(hero).has_item("item_sange_and_yasha"));

    s.hero(hero).set_combine_lock("item_sange", false);
    s.wait_for_item(hero, "item_sange_and_yasha", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_sange_and_yasha")
            .unwrap()
            .sell_price(),
        Some(4000)
    );

    // Wait 15s (> 10s sellback grace): sell price drops to 50% (2000), YET Sange and Yasha
    // STILL disassembles (`ItemDisassembleRule = DOTA_ITEM_DISASSEMBLE_ALWAYS`) into Sange + Yasha!
    s.advance(15.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_sange_and_yasha")
            .unwrap()
            .sell_price(),
        Some(2000)
    );
    s.hero(hero).disassemble("item_sange_and_yasha");
    s.wait_for_item_gone(hero, "item_sange_and_yasha", 1.s());
    assert!(s.view(hero).has_item("item_sange"));
    assert!(s.view(hero).has_item("item_yasha"));
}
