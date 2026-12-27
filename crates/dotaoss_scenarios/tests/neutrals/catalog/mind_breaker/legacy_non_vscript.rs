//! Non-VScript shop, Tier 4 Madstone crafting, and Dormant Curio + Evolved multiplicative scaling
//! coverage for Mind Breaker (`item_mind_breaker`, Tier 4 neutral).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{Order, RejectReason, StatusFlags, Team};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn mind_breaker_unpurchasable_tier4_craft_and_curio_evolved_scaling() {
    let mb = item("item_mind_breaker");
    assert_eq!(neutral_artifact_tier(mb), Some(4));
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].start_seconds, 3000);
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].craft_cost, 14);

    // 1. Unpurchasable from shop.
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(Hero::PUDGE).neutral(4, "item_mind_breaker", None),
        Seat::dire(Hero::LINA).east(1500),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(5000);
    s.hero(pudge)
        .try_order(Order::Buy { item: mb })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30% -> 2.6s), Evolved (+20% -> 2.4s), and both multiplicatively (3.12s).
    let silence_dur = |ench: &str, curio: bool| -> Duration {
        let seat = if curio {
            Seat::rad(Hero::PUDGE).neutral_curio(4, "item_mind_breaker", Some(item(ench)))
        } else {
            Seat::rad(Hero::PUDGE).neutral(4, "item_mind_breaker", Some(item(ench)))
        };
        let (mut sc, [atk, def]) = TestServer::arena([seat, Seat::dire(Hero::LINA).east(120)])
            .neutral_items(true)
            .passive()
            .build();
        sc.hero(atk).attack(def);
        sc.wait_status(def, StatusFlags::SILENCED);
        sc.hero(atk).stop();
        let t0 = sc.game_time();
        sc.wait_status_end(def, StatusFlags::SILENCED);
        sc.game_time() - t0
    };
    let plain = silence_dur("item_enhancement_fleetfooted", false);
    let curio = silence_dur("item_enhancement_fleetfooted", true);
    let evolved = silence_dur("item_enhancement_evolved", false);
    let both = silence_dur("item_enhancement_evolved", true);
    assert!((1950.ms()..=2050.ms()).contains(&plain), "plain={plain:?}");
    assert!((2550.ms()..=2650.ms()).contains(&curio), "curio={curio:?}");
    assert!(
        (2350.ms()..=2450.ms()).contains(&evolved),
        "evolved={evolved:?}"
    );
    assert!((3050.ms()..=3200.ms()).contains(&both), "both={both:?}");
}
