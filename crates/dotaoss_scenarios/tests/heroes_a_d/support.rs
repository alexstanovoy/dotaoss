//! Shared domain helpers for `heroes_a_d`.

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, RuneKind, Vec2};
use dotaoss_testkit::{
    Checkpoint, DurationExt, IntoActor, IntoTarget, Seat, SeatHandle, TestServer,
};

/// Integer fixed-point shorthand.
pub const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held 1v1 arena: Radiant `rad` (level + skills) vs Dire `dire` at `east(dx)`.
pub fn duel(
    rad: HeroId,
    dire: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(rad).held();
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(dire).east(dx).held()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant `rad` vs Dire `dire` at `east(dx)`.
pub fn pduel(
    rad: HeroId,
    dire: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(rad);
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(dire).east(dx)])
        .passive()
        .build()
}

/// Held 1v1 against Pudge.
pub fn vs_pudge(
    rad: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    duel(rad, HeroId::PUDGE, dx, lvl, skills)
}

/// Passive (held + disarmed) 1v1 against Pudge.
pub fn pvs_pudge(
    rad: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    pduel(rad, HeroId::PUDGE, dx, lvl, skills)
}

/// Damage amounts dealt by `ab` to `target` since `mark`.
pub fn ab_hits(
    s: &TestServer,
    v: SeatHandle,
    mark: Checkpoint,
    target: impl IntoActor,
    ab: Ab,
) -> Vec<i32> {
    s.events_for(v).since(mark).damaged(target).by(ab).amounts()
}

/// Total damage dealt by `ab` to `target` since `mark`.
pub fn ab_dmg(
    s: &TestServer,
    v: SeatHandle,
    mark: Checkpoint,
    target: impl IntoActor,
    ab: Ab,
) -> i32 {
    s.events_for(v).since(mark).damaged(target).by(ab).total()
}

/// Advance `dur` and return all hit amounts dealt by `ab` to `target`.
pub fn ab_hits_over(
    s: &mut TestServer,
    v: SeatHandle,
    target: impl IntoActor,
    ab: Ab,
    dur: Duration,
) -> Vec<i32> {
    let m = s.checkpoint();
    s.advance(dur);
    ab_hits(s, v, m, target, ab)
}

/// Cast `ab` (no target), wait until cast, and return hit amounts on `target`.
#[track_caller]
pub fn cast_hits(
    s: &mut TestServer,
    caster: SeatHandle,
    ab: Ab,
    target: impl IntoActor,
) -> Vec<i32> {
    let m = s.checkpoint();
    s.hero(caster).cast(ab).until_cast();
    ab_hits(s, caster, m, target, ab)
}

/// Cast `ab` on `aim`, wait until cast, and return hit amounts on `target`.
#[track_caller]
pub fn cast_on_hits(
    s: &mut TestServer,
    caster: SeatHandle,
    ab: Ab,
    aim: impl IntoTarget,
    target: impl IntoActor,
) -> Vec<i32> {
    let m = s.checkpoint();
    s.hero(caster).cast_on(ab, aim).until_cast();
    ab_hits(s, caster, m, target, ab)
}

/// Wait up to `timeout` for `ab` to damage `target`, returning all hit amounts since `mark`.
#[track_caller]
pub fn wait_ab_hits(
    s: &mut TestServer,
    v: SeatHandle,
    mark: Checkpoint,
    target: impl IntoActor,
    ab: Ab,
    timeout: Duration,
) -> Vec<i32> {
    s.wait_until(timeout, &format!("{ab:?} damages target"), |s| {
        s.events_for(v).since(mark).damaged(target).by(ab).any()
    });
    ab_hits(s, v, mark, target, ab)
}

/// Land a single auto-attack from `attacker` on `victim`, hold `attacker`, return first hit amount.
#[track_caller]
pub fn land_attack(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) -> i32 {
    let dmg = s
        .hero(attacker)
        .attack(victim)
        .until_hit_on(victim)
        .amounts_on(victim)[0];
    s.hero(attacker).hold();
    dmg
}

/// Spawn `kind` rune near `near` and have `seat` pick it up.
#[track_caller]
pub fn pickup_rune(s: &mut TestServer, seat: SeatHandle, kind: RuneKind, near: Vec2) {
    let (rid, rpos) = s.spawn_and_find_rune(seat, kind, near);
    s.hero(seat).at(rpos);
    s.advance(50.ms());
    s.hero(seat).take(rid);
}

/// Verify targeted cast of `ab` fails to fire within `dur`.
#[track_caller]
pub fn assert_cast_on_refused(
    s: &mut TestServer,
    caster: SeatHandle,
    ab: Ab,
    target: impl IntoTarget,
    dur: Duration,
) {
    let m = s.checkpoint();
    // Refused on admission or when the cast would begin: no cast either way.
    s.hero(caster).try_cast_on(ab, target).allow_rejected();
    s.advance(dur);
    s.events_for(caster)
        .since(m)
        .casts()
        .by_seat(caster)
        .ability(ab)
        .assert_none();
}

/// Verify no-target cast of `ab` fails to fire within `dur`.
#[track_caller]
pub fn assert_cast_refused(s: &mut TestServer, caster: SeatHandle, ab: Ab, dur: Duration) {
    let m = s.checkpoint();
    s.hero(caster).cast(ab);
    s.advance(dur);
    s.events_for(caster)
        .since(m)
        .casts()
        .by_seat(caster)
        .ability(ab)
        .assert_none();
}
