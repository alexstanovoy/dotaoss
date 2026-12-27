//! Non-VScript Tier 1 Madstone metadata and planted-tree foraging reward tests for Forager's Kit
//! (`item_foragers_kit`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item, neutral_tier_of};

#[test]
fn foragers_kit_is_tier_1_and_forages_reward_beside_planted_tree() {
    assert_eq!(neutral_tier_of("item_foragers_kit"), Some(1));

    let kit = item("item_foragers_kit");
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .seed(7)
    .passive()
    .build();

    s.plant_tree(lina, arena_east(85));
    s.hero(lina)
        .equip_neutral(1, kit, Some(item("item_enhancement_alert")), false);
    let gold0 = s.player(lina).gold();
    s.wait_until(3.s(), "Forager's Kit completes forage beside tree", |s| {
        s.view(lina).has_item("item_foragers_health")
            || s.view(lina).has_item("item_foragers_stats")
            || s.view(lina).has_item("item_foragers_mana")
            || s.player(lina).gold() >= gold0 + 30
    });
    assert!(
        s.view(lina).neutral_cooldown_remaining() > 40.s(),
        "Forager's Kit should enter 50 s cooldown after foraging"
    );
}
