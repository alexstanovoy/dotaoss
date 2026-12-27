//! What the client is told about Spirit Vessel: how far it reaches in its holder's hands and the
//! numbers its heal and drain modifiers carry.

use dotaoss_core::effect_def;
use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, effect};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 950 with an Aether Lens, dotaoss 750"]
fn spirit_vessel_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_spirit_vessel")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_spirit_vessel").range().unwrap();
    assert_eq!(reach(&s), 750);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 950);
}

#[test]
#[ignore = "pv3 RED: Spirit Vessel heal and drain modifiers have no effect_stat rows for their tooltip values (stock: 2/2 true; dotaoss: 0/2 true)"]
fn spirit_vessel_effects_have_the_numbers_their_tooltips_print() {
    // Stock `AbilityValues`: soul_heal_amount 40, restoration_reduction_enemy 70.
    let told = [
        "modifier_item_spirit_vessel_heal",
        "modifier_item_spirit_vessel_damage",
    ]
    .map(|key| {
        (
            key,
            effect_def(effect(key)).is_some_and(|def| def.stat.is_some()),
        )
    });
    assert_eq!(told, told.map(|(key, _)| (key, true)));
}
