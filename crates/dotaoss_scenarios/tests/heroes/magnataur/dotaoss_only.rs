//! What a client is told of Magnus (`npc_dota_hero_magnataur`, Dota 7.42a build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. Expected heights, motion
//! flags, and modifier names were read off a dedicated build 7029 server in the same scenarios.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Skewer steps Magnus and dragged victims outside forced motion (live 7029: horizontal motion control on both + modifier_magnataur_skewer_movement; dotaoss: is_forced_moving()=false)"]
fn skewer_tells_forced_motion_and_movement_modifier() {
    // Live Dota 7029: mid-Skewer, both Magnus and a dragged enemy hero are under horizontal
    // forced motion control, and Magnus wears `modifier_magnataur_skewer_movement`.
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(18).learn(Ab::SKEWER, 4),
        Seat::dire(HeroId::AXE).east(150).items([ItemId::HEART; 2]),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());
    let start_m = s.view(magnus).pos;
    let start_f = s.view(foe).pos;
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(1100))
        .until_cast();
    s.advance(400.ms());
    // Control: both Magnus and the dragged victim are moving along the Skewer path.
    assert!(s.view(magnus).dist_to(start_m) > 100.0);
    assert!(s.view(foe).dist_to(start_f) > 50.0);
    assert!(s.view(magnus).is_forced_moving());
    assert!(s.view(foe).is_forced_moving());
}
