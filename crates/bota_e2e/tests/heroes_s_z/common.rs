//! Shared arena setup and causal query helpers for `heroes_s_z`.

pub(crate) use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero,
    Inflictor, ItemId as Item, StatusFlags as Sf, TalentSlot, Team, UnitKind, Vec2,
};
pub(crate) use bota_testkit::{
    ARENA_EAST, ARENA_WEST, IntoActor, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    assert_fixed_near, dist_units, east, fixed, ms, secs,
};

pub(crate) fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad, dire])
        .facing_each_other()
        .passive()
        .build()
}

pub(crate) fn arena_of<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).build()
}

pub(crate) fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

pub(crate) fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .facing_each_other()
        .passive()
        .build()
}

pub(crate) fn arena_fog<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .with_fog()
        .with_spectator()
        .facing_each_other()
        .build()
}

pub(crate) fn dire(hero: Hero, dx: i32) -> Seat {
    Seat::dire(hero).east(dx)
}

pub(crate) fn pudge_at(dx: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(dx)
}

pub(crate) fn axe_at(dx: i32) -> Seat {
    Seat::dire(Hero::AXE).east(dx)
}

pub(crate) fn sven_at(dx: i32) -> Seat {
    Seat::dire(Hero::SVEN).east(dx)
}

pub(crate) fn ab_hits(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> Vec<i32> {
    s.measure(viewer, act).damaged(victim).by(ab).amounts()
}

pub(crate) fn ab_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> i32 {
    s.measure(viewer, act).damaged(victim).by(ab).total()
}

pub(crate) fn total_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    act: impl FnOnce(&mut TestServer),
) -> i32 {
    s.measure(viewer, act).damaged(victim).total()
}

pub(crate) fn assert_no_ab_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).by(ab).assert_none();
}

pub(crate) fn assert_no_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).assert_none();
}

pub(crate) fn assert_cd(s: &TestServer, seat: SeatHandle, ab: Ab, lo: f64, hi: f64) {
    let cd = s.view(seat).ability_cooldown_remaining(ab);
    assert!(cd >= secs(lo) && cd <= secs(hi), "{ab:?} cd={cd:?}");
}

pub(crate) fn summons(s: &TestServer, seat: SeatHandle, ab: Ab) -> Vec<UnitHandle> {
    s.find_units(seat, |u| u.summoned_by == Some(Inflictor::Ability(ab)))
}
