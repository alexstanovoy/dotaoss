//! What the client is told about Disperser: how far it reaches in its holder's hands and the
//! tooltip stat row of its slow debuff.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, effect};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 800 with an Aether Lens, dotaoss 600"]
fn disperser_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_disperser")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_disperser").range();
    assert_eq!(reach(&s), 600);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 800);
}

/// Stock Dota 7029 `modifier_item_diffusal_blade_slow` tooltip prints
/// `%dMODIFIER_PROPERTY_MOVESPEED_BONUS_PERCENTAGE%%%` (`-100%` initial slow).
#[test]
#[ignore = "pv3 RED: modifier_item_diffusal_blade_slow has no effect_stat row for its tooltip's movement slow: stock -100% (-10000 bp), dotaoss None"]
fn diffusal_slow_tells_its_movement_slow() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_diffusal_blade"), 1, 0);
    let told = effect_stat(
        effect("modifier_item_diffusal_blade_slow"),
        &laying,
    )
    .map(|stat| stat.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            move_speed_bp: -10_000,
            ..StatDelta::ZERO
        })
    );
}
