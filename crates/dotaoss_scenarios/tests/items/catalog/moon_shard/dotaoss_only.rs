//! What the client is told of a consumed Moon Shard (Dota 7.42a, build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live Dota 7.42a build 7029 places a permanent `modifier_item_moon_shard_consumed` buff on the
/// hero's HUD after consuming a Moon Shard (whose tooltip prints +60 attack speed and +200 night
/// vision). `dotaoss` stores only a seat upgrade bit and projects no effect row.
#[test]
#[ignore = "pv3 RED: consuming Moon Shard projects no modifier_item_moon_shard_consumed row in UnitView.effects (live Dota 7029: permanent modifier_item_moon_shard_consumed; dotaoss: absent)"]
fn moon_shard_consumed_shows_its_modifier_in_unit_view() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(1).item("item_moon_shard"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(mars)
        .use_item_on("item_moon_shard", mars)
        .until_cast();
    s.advance(200.ms());
    // Control: Moon Shard was consumed out of the inventory.
    assert!(!s.view(mars).has_item("item_moon_shard"));
    let has_consumed = s.view(mars).effects.iter().any(|row| {
        dotaoss_core::effect_def(row.id)
            .is_some_and(|def| def.key == "modifier_item_moon_shard_consumed")
    });
    assert!(
        has_consumed,
        "live Dota 7029 shows modifier_item_moon_shard_consumed in UnitView.effects"
    );
}
