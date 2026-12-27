//! What the client is told about Shadow Amulet (Dota 7.42a, build 7029): the slow row of its
//! fade modifier and its cast range with Aether Lens. Every value was read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: effect_stat has no stat row for modifier_item_shadow_amulet_fade -35% movement slow (live: -35%; dotaoss: None)"]
fn shadow_amulet_fade_has_a_stat_row_for_its_slow() {
    // Live Dota 7029: Shadow Amulet slows movement speed by 35% (`movement_speed_reduction = 35`).
    let laying = Laying::unbonused(0).with_item(item("item_shadow_amulet"), 1, 0);
    let slow_bp = effect_stat(Ef::SHADOW_AMULET_FADE, &laying).map(|s| s.delta.move_speed_bp);
    assert_eq!(slow_bp, Some(-3500));
}

#[test]
#[ignore = "pv3 RED: Shadow Amulet ItemView.range omits Aether Lens +200 (live: 800; dotaoss: 600)"]
fn shadow_amulet_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Shadow Amulet is 600 bare and 800 with Aether Lens.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    assert_eq!(
        s.view(lion).item("item_shadow_amulet").range().unwrap(),
        600
    );
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(
        s.view(lion).item("item_shadow_amulet").range().unwrap(),
        800
    );
}
