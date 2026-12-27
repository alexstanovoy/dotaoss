//! Non-VScript shop, night-vision, lock-combine, disassemble, and sellback coverage for
//! Moon Shard (`item_moon_shard`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn moon_shard_secret_shop_cost_4000_night_vision_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .night()
    .passive()
    .build();
    s.start_game();
    s.hero(hero)
        .cheat(dotaoss_proto::Cheat::TimeOfDay { night: true });
    let secret = s.secret_shop_pos(Team::Radiant);
    let base_night = s.view(hero).vision_radius().unwrap().to_int();

    // 2x Hyperstone (2000 each at Secret Shop = 4000 total) auto-combine into Moon Shard.
    s.hero(hero).at(secret);
    s.set_unreliable_gold(hero, 5000);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_hyperstone").buy("item_hyperstone");
    assert_eq!(g0 - s.player(hero).gold(), 4000);
    assert!(s.view(hero).has_item("item_moon_shard"));

    // Carried grants +400 night vision (non-stacking with 2nd Moon Shard).
    assert_eq!(
        s.view(hero).vision_radius().unwrap().to_int(),
        base_night + 400
    );
    s.hero(hero).item("item_moon_shard");
    assert_eq!(
        s.view(hero).vision_radius().unwrap().to_int(),
        base_night + 400
    );

    // Sell 2nd Moon Shard within 10s / after 10s, consume 1st -> +200 night vision.
    s.advance(11.s());
    let slot = s.view(hero).item_slot(item("item_moon_shard"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_moon_shard");
    assert_eq!(s.player(hero).gold() - g_sell, 2000);

    s.hero(hero)
        .use_item_on("item_moon_shard", hero)
        .until_cast();
    assert!(!s.view(hero).has_item("item_moon_shard"));
    assert_eq!(
        s.view(hero).vision_radius().unwrap().to_int(),
        base_night + 200
    );
}
