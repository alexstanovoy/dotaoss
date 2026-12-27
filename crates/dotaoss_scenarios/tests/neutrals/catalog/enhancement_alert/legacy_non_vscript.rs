//! Non-VScript attribute offer pools, T1/T2/T3 night vision fog boundaries (+0/+150/+200),
//! and shop unpurchasability rules for Alert enchantment (`item_enhancement_alert`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn enhancement_alert_attribute_pools_night_vision_and_unpurchasable() {
    let alert = dotaoss_core::item_by_key("item_enhancement_alert").unwrap();

    // 1. Offered to Agility (Anti-Mage) and Universal (Abaddon), NOT Strength (Axe) or Intelligence (Lion).
    let offer_has_alert = |hero: HeroId| -> bool {
        let (mut s, [rad, _]) =
            TestServer::arena([Seat::rad(hero).level(1), Seat::dire(HeroId::LION).level(1)])
                .seed(42)
                .build();
        s.start_game();
        s.hero(rad).madstone(6);
        let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T1 offer");
        enchs.iter().any(|e| e.item == alert)
    };
    assert!(offer_has_alert(HeroId::ANTIMAGE));
    assert!(offer_has_alert(HeroId::ABADDON));
    assert!(!offer_has_alert(HeroId::AXE));
    assert!(!offer_has_alert(HeroId::LION));

    // 2. Night vision scaling under fog at night (game time 310s = 5:10):
    //    Base night vision 800; T1 Alert = +0 (800), T2 Alert = +150 (950), T3 Alert = +200 (1000).
    let sees_foe_at = |tier: u8, artifact: &str, dist: i32| -> bool {
        let (mut s, [am, foe]) = TestServer::arena([
            Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST).neutral(
                tier,
                artifact,
                Some(alert),
            ),
            Seat::dire(HeroId::LION).level(1).at(arena_east(dist)),
        ])
        .with_fog()
        .at_game_time(310)
        .passive()
        .build();
        s.advance(100.ms());
        s.can_see(am, foe)
    };
    assert!(!sees_foe_at(1, "item_chipped_vest", 900));
    assert!(sees_foe_at(2, "item_partisans_brand", 900));
    assert!(!sees_foe_at(2, "item_partisans_brand", 980));
    assert!(sees_foe_at(3, "item_harmonizer", 980));

    // 3. Unpurchasable in shop.
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).at(home).stop();
    s.set_unreliable_gold(am, 5_000);
    s.hero(am)
        .try_order(Order::Buy { item: alert })
        .expect_any_rejected();
    s.advance(100.ms());
}
