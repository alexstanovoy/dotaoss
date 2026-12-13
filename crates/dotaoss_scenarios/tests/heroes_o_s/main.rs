//! Causal protocol-only E2E test suite for `heroes_o_s`.

use dotaoss_proto::{AbilityId as Ab, DraftedKit, Fixed, RulePreset, SlotId, Vec2};
use dotaoss_testkit::{Seat, SeatHandle, TestServer, arena_offset};

mod ogre_magi;
mod omniknight;
mod oracle;
mod pangolier;
mod phantom_assassin;
mod phantom_lancer;
mod phoenix;
mod primal_beast;
mod puck;
mod pudge;
mod pugna;
mod queen_of_pain;
mod rattletrap;
mod razor;
mod riki;
mod ringmaster;
mod rubick;
mod sand_king;
mod shadow_demon;
mod shadow_shaman;
mod shredder;

pub(crate) const HOME: Vec2 = arena_offset(0, 200);
pub(crate) const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
pub(crate) const PUDGE_DRAFT: ([Ab; 3], Ab) =
    ([Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD], Ab::DISMEMBER);

pub(crate) const fn pt(x: i32, y: i32) -> Vec2 {
    Vec2::from_ints(x, y)
}

pub(crate) fn home_at(dx: i32, dy: i32) -> Vec2 {
    HOME + pt(dx, dy)
}

pub(crate) fn home_dx(dx: i32) -> Vec2 {
    home_at(dx, 0)
}

pub(crate) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(crate) fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).build()
}

pub(crate) fn passive_arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

pub(crate) fn solo_mid<const N: usize>(
    seed: u64,
    seats: [Seat; N],
) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .preset(RulePreset::SoloMid)
        .seed(seed)
        .build()
}

pub(crate) fn solo_mid_passive<const N: usize>(
    seed: u64,
    seats: [Seat; N],
) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .preset(RulePreset::SoloMid)
        .seed(seed)
        .passive()
        .build()
}

pub(crate) fn draft_arena<const N: usize>(
    kits: [([Ab; 3], Ab); N],
    seats: [Seat; N],
) -> (TestServer, [SeatHandle; N]) {
    let drafted = kits
        .into_iter()
        .enumerate()
        .map(|(i, (basics, ult))| DraftedKit::from_picks(SlotId(i as u8), basics, ult))
        .collect();
    TestServer::builder()
        .arena_defaults()
        .ability_draft(drafted)
        .seats(seats)
        .build()
}

pub(crate) fn dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: SeatHandle,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> i32 {
    s.measure(viewer, act).damaged(victim).by(ab).total()
}

pub(crate) fn dmg_amounts_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: SeatHandle,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> Vec<i32> {
    s.measure(viewer, act).damaged(victim).by(ab).amounts()
}

pub(crate) fn assert_dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: SeatHandle,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).by(ab).assert_any();
}

pub(crate) fn assert_no_dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: SeatHandle,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).by(ab).assert_none();
}
