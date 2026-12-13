//! Causal protocol-only E2E test suite for `heroes_k_o`.

use std::time::Duration;

use dotaoss_proto::{AbilityId, DraftedKit, HeroId, SlotId};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, IntoActor, IntoTarget, Seat, SeatHandle, TestServer,
};

mod kunkka;
mod largo;
mod legion_commander;
mod leshrac;
mod lich;
mod life_stealer;
mod lina;
mod lion;
mod lone_druid;
mod luna;
mod lycan;
mod magnataur;
mod marci;
mod mars;
mod medusa;
mod meepo;
mod mirana;
mod monkey_king;
mod morphling;
mod muerta;
mod naga_siren;
mod necrophos;
mod night_stalker;
mod nyx_assassin;
mod obsidian_destroyer;

pub(crate) fn rad(hero: HeroId, lvl: u8, skills: &[(AbilityId, u8)]) -> Seat {
    Seat::rad(hero).level(lvl).skills(skills)
}

pub(crate) fn ally(hero: HeroId, dx: i32, lvl: u8, skills: &[(AbilityId, u8)]) -> Seat {
    Seat::rad(hero).level(lvl).skills(skills).east(dx)
}

pub(crate) fn dire(hero: HeroId, dx: i32, lvl: u8, skills: &[(AbilityId, u8)]) -> Seat {
    Seat::dire(hero).level(lvl).skills(skills).east(dx)
}

pub(crate) fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .facing_each_other()
        .passive()
        .build()
}

pub(crate) fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

pub(crate) fn passive_vs_pudge(
    hero: HeroId,
    lvl: u8,
    skills: &[(AbilityId, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    arena_passive([rad(hero, lvl, skills), Seat::dire(HeroId::PUDGE).east(dx)])
}

pub(crate) fn duel_vs_pudge(
    hero: HeroId,
    lvl: u8,
    skills: &[(AbilityId, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    arena_facing([rad(hero, lvl, skills), Seat::dire(HeroId::PUDGE).east(dx)])
}

pub(crate) fn pudge_kit(slot: u8) -> DraftedKit {
    DraftedKit::new(
        SlotId(slot),
        vec![
            AbilityId::ROT,
            AbilityId::FLESH_HEAP,
            AbilityId::MEAT_HOOK,
            AbilityId::DISMEMBER,
        ],
    )
}

pub(crate) fn ad_duel(
    rad_kit: Vec<AbilityId>,
    rad: Seat,
    dx: i32,
    passive: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![DraftedKit::new(SlotId(0), rad_kit), pudge_kit(1)])
        .facing_each_other()
        .seats([rad.at(ARENA_WEST), Seat::dire(HeroId::PUDGE).east(dx)]);
    if passive {
        b = b.passive();
    }
    b.build()
}

pub(crate) fn ab_amounts(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    victim: impl IntoActor,
    ab: AbilityId,
) -> Vec<i32> {
    s.events_for(viewer)
        .since(mark)
        .damaged(victim)
        .by_ability(ab)
        .amounts()
}

pub(crate) fn cast_dmg(
    s: &mut TestServer,
    caster: SeatHandle,
    ab: AbilityId,
    target: impl IntoTarget,
    victim: impl IntoActor,
) -> Vec<i32> {
    s.measure(caster, |s| {
        s.hero(caster).cast_on(ab, target).until_hit();
    })
    .damaged(victim)
    .by_ability(ab)
    .amounts()
}

pub(crate) fn hit_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    attacker: impl IntoActor,
    target: impl IntoActor,
) -> i32 {
    s.measure(viewer, |s| {
        s.actor(attacker).attack(target).until_hit().stop();
    })
    .damaged(target)
    .by_attack()
    .total()
}

pub(crate) fn wait_ab_hit(
    s: &mut TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    victim: impl IntoActor,
    ab: AbilityId,
    timeout: Duration,
) {
    s.wait_until(timeout, "ability hits victim", |s| {
        s.events_for(viewer)
            .since(mark)
            .damaged(victim)
            .by_ability(ab)
            .any()
    });
}
