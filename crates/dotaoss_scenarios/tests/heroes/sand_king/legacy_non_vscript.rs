//! Non-oracle-replayable legacy tests for Sand King (`npc_dota_hero_sand_king`).
//!
//! Retained intact for `dotaoss_testkit` VScript-exporter gaps:
//! - `sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps`: uses `spawn_camp_neutral`
//!   (`AncientFrog` camp spawn) + `with_spectator`.
//! - `sand_king_burrowstrike_alt_cast_casts_immediately_without_walking`: `ToggleAuto` emits
//!   `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO` instead of `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT` for
//!   `ALT_CASTABLE` abilities.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{passive_arena, pt};

#[test]
fn sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps() {
    let (mut s, [sk, _]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING).learn(Ab::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(35 * 60);
    let (frog, fpos) = s.spawn_camp_neutral(sk, NeutralKind::AncientFrog);
    s.hero(sk).at(fpos + pt(-220, 0)).stop();
    let frog_id = s.unit_view(frog).id;
    s.measure(sk, |s| {
        s.hero(sk)
            .cast_on(Ab::BURROWSTRIKE, fpos + pt(100, 0))
            .until_cast();
        s.advance(650.ms());
    })
    .damaged_unit(frog_id)
    .by(Ab::BURROWSTRIKE)
    .positive()
    .assert_any();
    assert!(!s.unit_view(frog).has_effect(Ef::CAUSTIC_FINALE_ORB));
}

/// S11-10: Alt-cast Burrowstrike casts immediately past range and clamps to rank-1 550u.
#[test]
fn sand_king_burrowstrike_alt_cast_casts_immediately_without_walking() {
    let (mut s, [sk, _]) = passive_arena([
        Seat::rad(HeroId::SAND_KING).learn(Ab::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).east(1600),
    ]);
    s.hero(sk).toggle_auto(Ab::BURROWSTRIKE);
    assert!(s.view(sk).ability(Ab::BURROWSTRIKE).on);
    let far_aim = arena_east(1200);
    s.hero(sk)
        .face_toward(far_aim)
        .cast_on(Ab::BURROWSTRIKE, far_aim)
        .until_cast();
    s.advance(0.35.s());
    s.expect_cooldown(sk, Ab::BURROWSTRIKE);
    assert_eq!(s.view(sk).pos, arena_east(550));
}
