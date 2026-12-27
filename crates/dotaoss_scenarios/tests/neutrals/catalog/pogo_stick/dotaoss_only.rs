//! What the client is told mid-hop during Tumbler's Toy (`item_pogo_stick`) beside live Dota 7.42a
//! (`build 7029`): live lifts the hero `+169.23u` airborne (`z: 128 -> 297.23`) and applies
//! `modifier_item_pogostick_active`.

use dotaoss_core::effect_def;
use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Tumbler's Toy hop omits airborne height and modifier_item_pogostick_active (live dz=+169.23 and modifier_item_pogostick_active; dotaoss height=0, mods=[])"]
fn pogo_stick_vault_is_airborne_and_tells_its_active_modifier() {
    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).neutral(1, "item_pogo_stick", None),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();

    s.hero(pudge).use_neutral();
    s.advance(100.ms());
    let view = s.view(pudge);
    let height = view.forced.as_ref().map(|m| m.height);
    let mods: Vec<_> = view
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect();
    assert!(
        height.is_some_and(|h| h > Fixed::ZERO) && mods.contains(&"modifier_item_pogostick_active"),
        "expected airborne vault (height > 0) with modifier_item_pogostick_active, got height={height:?}, mods={mods:?}"
    );
}
