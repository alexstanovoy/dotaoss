//! Non-oracle-replayable legacy tests for Phoenix:
//! - `s.is_night()` temporary daytime check during Supernova (not exposed in VScript oracle).
//! - Wire `view_of(...).projectiles` linear projectile publication check (wire-only check).

use dotaoss_scenarios::Build as _;
use std::cell::Cell;

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::arena;

fn phx() -> Seat {
    Seat::rad(HeroId::PHOENIX)
}

fn wait_ab(s: &mut TestServer, hero: SeatHandle, ab: Ab) {
    s.wait_until(1.s(), "sub-ability available", |s| {
        s.view(hero).try_ability(ab).is_some()
    });
}

#[test]
fn phoenix_supernova_forces_temporary_daytime_during_night() {
    let (mut s, [phx, _]) = TestServer::arena([
        phx().level(6).learn(Ab::SUPERNOVA, 1),
        Seat::dire(HeroId::SVEN),
    ])
    .night()
    .build();
    assert!(s.is_night());
    let _ = s.hero(phx).cast(Ab::SUPERNOVA);
    s.wait_until(1.s(), "Supernova forces temporary Day", |s| !s.is_night());
}

#[test]
fn phoenix_fire_spirits_and_viper_nethertoxin_publish_linear_projectiles() {
    let (mut s, [phoenix, viper]) = arena([
        phx().learn(Ab::FIRE_SPIRITS, 1),
        Seat::dire(HeroId::VIPER)
            .east(950)
            .learn(Ab::NETHERTOXIN, 1),
    ]);
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    wait_ab(&mut s, phoenix, Ab::LAUNCH_FIRE_SPIRIT);
    let _ = s
        .hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, arena_east(950));
    let _ = s.hero(viper).cast_on(Ab::NETHERTOXIN, ARENA_WEST);
    let (saw_spirit, saw_toxin) = (Cell::new(false), Cell::new(false));
    s.wait_until(2.s(), "both linear projectiles published", |s| {
        for p in &s.view_of(phoenix).projectiles {
            if !p.homing && p.inflictor == Some(Inflictor::Ability(Ab::LAUNCH_FIRE_SPIRIT)) {
                saw_spirit.set(true);
            }
            if !p.homing && p.inflictor == Some(Inflictor::Ability(Ab::NETHERTOXIN)) {
                saw_toxin.set(true);
            }
        }
        saw_spirit.get() && saw_toxin.get()
    });
}
