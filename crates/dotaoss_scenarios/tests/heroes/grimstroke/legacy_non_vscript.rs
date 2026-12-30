//! Preserved DotaOSS-only legacy Grimstroke tests exercising fog-of-war visibility and raw
//! `vision_radius` queries outside the VScript oracle.
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

#[test]
fn stroke_of_fate_curved_hits_off_axis_and_leaves_path_vision() {
    let (mut s, [grim, off_axis]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::LION).offset(650, 240),
    ])
    .with_fog()
    .passive()
    .build();
    let aim = arena_east(1300);

    // Auto-cast ON (straight) misses off-axis target.
    s.hero(grim).toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());
    s.hero(grim).cast_on(Ab::STROKE_OF_FATE, aim).until_cast();
    s.advance(1.3.s());
    s.expect_no_effect(off_axis, Ef::STROKE_OF_FATE_SLOW);

    // Toggle back OFF (curved default) -> hits off-axis target AND grants lingering path vision.
    s.hero(grim).refresh().toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, aim)
        .until_effect(off_axis, Ef::STROKE_OF_FATE_SLOW);
    s.hero(grim).at(arena_offset(-2200, 0));
    s.advance(0.6.s());
    assert!(s.can_see(grim, off_axis));
}

#[test]
fn ink_trail_tracks_invisible_hero_for_source_team_and_phantom_grants_200_vision() {
    // 1. Ink Trail reveals an invisible enemy 2300u away until expiry.
    let (mut s, [grim, nyx]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).learn(Ab::STROKE_OF_FATE, 1),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(300)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .passive(),
    ])
    .with_fog()
    .build();
    // An attack of his leaves no trail (measured on build 7029); what his abilities deal does.
    s.hero(grim).cast_on(Ab::STROKE_OF_FATE, arena_east(600));
    s.wait_effect(nyx, Ef::INK_TRAIL_DEBUFF);
    s.hero(nyx)
        .cast(Ab::VENDETTA)
        .until_cast()
        .at(arena_east(2300));
    s.advance(150.ms());
    s.expect_status(nyx, StatusFlags::INVISIBLE);
    assert!(s.can_see(grim, nyx));
    s.wait_effect_end(nyx, Ef::INK_TRAIL_DEBUFF);
    s.advance(100.ms());
    assert!(!s.can_see(grim, nyx));

    // 2. Phantom unit grants 200u vision radius around its latched position (130u in front of
    //    host, so east(430) reveals east(580) at 150u and not east(730) at 300u).
    let (mut s2, [grim2, target, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::PUDGE).east(300).facing(arena_east(1000)),
        Seat::dire(HeroId::LION).east(580),
        Seat::dire(HeroId::SVEN).east(730),
    ])
    .with_fog()
    .passive()
    .build();
    s2.hero(grim2)
        .cast_on(Ab::PHANTOMS_EMBRACE, target)
        .until_effect(target, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s2.hero(grim2).at(arena_offset(-2200, 0));
    s2.advance(150.ms());
    assert!(s2.can_see(grim2, near_foe) && !s2.can_see(grim2, far_foe));
}

#[test]
fn grimstroke_dark_portrait_suffers_illusion_vision_penalty() {
    let (mut s, [grim, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).scepter(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .day()
    .build();
    let sven_vis = s.view(sven).vision_radius().unwrap().to_int();
    assert_eq!(sven_vis, 1800);
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, sven).until_cast();
    let portrait = s.wait_spawn(grim, "Dark Portrait Sven illusion", |u| {
        u.team == Team::Radiant && u.is_illusion && u.hero == Some(HeroId::SVEN)
    });
    assert_eq!(
        s.unit_view(portrait).vision_radius().unwrap().to_int(),
        sven_vis
    );
}
