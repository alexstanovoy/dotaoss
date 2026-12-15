//! Unified setup, arena, combat, neutral/Roshan, and draft-match helpers shared by
//! every `dotaoss_scenarios` integration test binary.

use std::time::Duration;

use dotaoss_core::{Catalogue, DOTA_ID, NeutralAbility, map_of, preset_rules, spell_effect};
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, ItemSlot, MatchRules,
    Order, RulePreset, RuneKind, SlotId, Target, TickMode, UnitKind, Vec2,
};
use dotaoss_testkit::draft_match::{
    DraftSetup, Match, MatchCommand, MatchSetup, SeatChat, SubmitError,
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, IntoActor, IntoTarget, Seat, SeatHandle, TestServer,
    TryOrder, UnitHandle, arena_offset, item,
};

pub const HOME: Vec2 = arena_offset(0, 200);
pub const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
pub const PUDGE_DRAFT: ([Ab; 3], Ab) = ([Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD], Ab::DISMEMBER);

/// Integer fixed-point shorthand.
pub const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Integer 2D position shorthand.
#[must_use]
pub const fn pt(x: i32, y: i32) -> Vec2 {
    Vec2::from_ints(x, y)
}

#[must_use]
pub fn home_at(dx: i32, dy: i32) -> Vec2 {
    HOME + pt(dx, dy)
}

#[must_use]
pub fn home_dx(dx: i32) -> Vec2 {
    home_at(dx, 0)
}

#[must_use]
pub fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).build()
}

#[must_use]
pub fn passive_arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

#[must_use]
pub fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

#[must_use]
pub fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .facing_each_other()
        .passive()
        .build()
}

#[must_use]
pub fn arena_fog<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .with_fog()
        .with_spectator()
        .facing_each_other()
        .build()
}

#[must_use]
pub fn solo_mid<const N: usize>(seed: u64, seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .preset(RulePreset::SoloMid)
        .seed(seed)
        .build()
}

#[must_use]
pub fn solo_mid_passive<const N: usize>(
    seed: u64,
    seats: [Seat; N],
) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats)
        .preset(RulePreset::SoloMid)
        .seed(seed)
        .passive()
        .build()
}

#[must_use]
pub fn draft_arena<const N: usize>(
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

#[must_use]
pub fn rad(hero: HeroId, lvl: u8, skills: &[(Ab, u8)]) -> Seat {
    Seat::rad(hero).level(lvl).skills(skills)
}

#[must_use]
pub fn ally(hero: HeroId, dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> Seat {
    Seat::rad(hero).level(lvl).skills(skills).east(dx)
}

#[must_use]
pub fn dire(hero: HeroId, dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> Seat {
    Seat::dire(hero).level(lvl).skills(skills).east(dx)
}

#[must_use]
pub fn pudge_at(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[must_use]
pub fn axe_at(dx: i32) -> Seat {
    Seat::dire(HeroId::AXE).east(dx)
}

#[must_use]
pub fn sven_at(dx: i32) -> Seat {
    Seat::dire(HeroId::SVEN).east(dx)
}

/// Held 1v1 arena: Radiant `rad` (level + skills) vs Dire `dire` at `east(dx)`.
#[must_use]
pub fn duel(
    rad_hero: HeroId,
    dire_hero: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(rad_hero).held();
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(dire_hero).east(dx).held()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant `rad` vs Dire `dire` at `east(dx)`.
#[must_use]
pub fn pduel(
    rad_hero: HeroId,
    dire_hero: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(rad_hero);
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(dire_hero).east(dx)])
        .passive()
        .build()
}

/// Held 1v1 against Pudge.
#[must_use]
pub fn vs_pudge(
    rad_hero: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    duel(rad_hero, HeroId::PUDGE, dx, lvl, skills)
}

/// Passive (held + disarmed) 1v1 against Pudge.
#[must_use]
pub fn pvs_pudge(
    rad_hero: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    pduel(rad_hero, HeroId::PUDGE, dx, lvl, skills)
}

#[must_use]
pub fn passive_vs_pudge(
    hero: HeroId,
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    arena_passive([rad(hero, lvl, skills), Seat::dire(HeroId::PUDGE).east(dx)])
}

#[must_use]
pub fn duel_vs_pudge(
    hero: HeroId,
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    arena_facing([rad(hero, lvl, skills), Seat::dire(HeroId::PUDGE).east(dx)])
}

#[must_use]
pub fn pudge_kit(slot: u8) -> DraftedKit {
    DraftedKit::new(
        SlotId(slot),
        vec![Ab::ROT, Ab::FLESH_HEAP, Ab::MEAT_HOOK, Ab::DISMEMBER],
    )
}

#[must_use]
pub fn ad_duel(
    rad_kit: Vec<Ab>,
    rad_seat: Seat,
    dx: i32,
    passive: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![DraftedKit::new(SlotId(0), rad_kit), pudge_kit(1)])
        .facing_each_other()
        .seats([rad_seat.at(ARENA_WEST), Seat::dire(HeroId::PUDGE).east(dx)]);
    if passive {
        b = b.passive();
    }
    b.build()
}

/// Damage amounts dealt by `ab` to `target` since `mark`.
#[must_use]
pub fn ab_hits(
    s: &TestServer,
    v: SeatHandle,
    mark: Checkpoint,
    target: impl IntoActor,
    ab: Ab,
) -> Vec<i32> {
    s.events_for(v).since(mark).damaged(target).by(ab).amounts()
}

pub use ab_hits as ab_amounts;

/// Total damage dealt by `ab` to `target` since `mark`.
#[must_use]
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

/// Cast `ab` on `target`, wait until hit, and return hit amounts on `victim`.
#[track_caller]
pub fn cast_dmg(
    s: &mut TestServer,
    caster: SeatHandle,
    ab: Ab,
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

/// Attack `target` from `attacker` until one hit lands, stop, and return attack damage total.
#[track_caller]
pub fn hit_dmg(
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

/// Wait up to `timeout` for `ab` to damage `victim`.
#[track_caller]
pub fn wait_ab_hit(
    s: &mut TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    victim: impl IntoActor,
    ab: Ab,
    timeout: Duration,
) {
    let _ = wait_ab_hits(s, viewer, mark, victim, ab, timeout);
}

pub fn dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> i32 {
    s.measure(viewer, act).damaged(victim).by(ab).total()
}

pub fn dmg_amounts_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) -> Vec<i32> {
    s.measure(viewer, act).damaged(victim).by(ab).amounts()
}

pub fn total_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    act: impl FnOnce(&mut TestServer),
) -> i32 {
    s.measure(viewer, act).damaged(victim).total()
}

#[track_caller]
pub fn assert_dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).by(ab).assert_any();
}

#[track_caller]
pub fn assert_no_dmg_by(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    ab: Ab,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).by(ab).assert_none();
}

#[track_caller]
pub fn assert_no_dmg(
    s: &mut TestServer,
    viewer: SeatHandle,
    victim: impl IntoActor,
    act: impl FnOnce(&mut TestServer),
) {
    s.measure(viewer, act).damaged(victim).assert_none();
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

#[must_use]
pub fn summons(s: &TestServer, seat: SeatHandle, ab: Ab) -> Vec<UnitHandle> {
    s.find_units(seat, |u| u.summoned_by == Some(Inflictor::Ability(ab)))
}

#[must_use]
pub fn is_lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
    )
}

#[must_use]
pub fn spell_fx(ability: NeutralAbility) -> EffectId {
    spell_effect(ability).expect("neutral ability has a projected effect")
}

#[must_use]
pub fn sf_neutral_with(
    tier: u8,
    art: &str,
    ench: Option<&str>,
    curio: bool,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let ench_id = ench.map(item);
    let rad = if curio {
        Seat::rad(HeroId::SHADOW_FIEND).neutral_curio(tier, art, ench_id)
    } else {
        Seat::rad(HeroId::SHADOW_FIEND).neutral(tier, art, ench_id)
    };
    TestServer::arena([rad, Seat::dire(HeroId::SHADOW_FIEND).east(dx)])
        .at_game_time(0)
        .seed(7)
        .build()
}

#[must_use]
pub fn sf_neutral(tier: u8, art: &str) -> (TestServer, [SeatHandle; 2]) {
    sf_neutral_with(tier, art, None, false, 250)
}

#[must_use]
pub fn sf_neutral_at(tier: u8, art: &str, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    sf_neutral_with(tier, art, None, false, dx)
}

pub fn try_use_neutral(s: &mut TestServer, seat: SeatHandle, target: impl IntoTarget) -> TryOrder {
    let resolved = target.resolve_target(s, seat.index());
    s.hero(seat).try_order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: resolved,
    })
}

pub fn craft_other_neutral(
    s: &mut TestServer,
    seat: SeatHandle,
    game_time: u32,
    madstone: u16,
    avoid: &str,
) -> ItemId {
    if (s.clock_secs().max(0) as u32) < game_time {
        s.set_game_time(game_time);
    }
    s.hero(seat).madstone(madstone);
    let avoid_id = item(avoid);
    let (_, arts, _) = s.session(seat).my_neutral_offer().expect("neutral offer");
    let idx = arts
        .iter()
        .position(|&id| id != avoid_id)
        .expect("alternate neutral artifact offered");
    let chosen = arts[idx];
    s.hero(seat).craft_neutral(idx as u8, 0);
    chosen
}

#[must_use]
pub fn roshan_pos(s: &TestServer) -> Option<Vec2> {
    s.full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| u.pos)
}

#[track_caller]
pub fn kill_roshan(s: &mut TestServer, killer: SeatHandle) -> Vec2 {
    let pos = roshan_pos(s).expect("Roshan standing");
    s.hero(killer).at(pos + pt(80, 0)).stop();
    let rosh_id = s.roshan_id(killer).expect("Roshan visible inside pit");
    s.hero(killer).destroy(Target::Unit(rosh_id));
    s.wait_until(1.s(), "Roshan dies", |s| roshan_pos(s).is_none());
    pos
}

#[track_caller]
pub fn respawn_roshan(s: &mut TestServer) -> Vec2 {
    let now = s.clock_secs().max(0) as u32;
    s.set_game_time((now + 700).min(7150));
    s.wait_until(2.s(), "Roshan respawns", |s| roshan_pos(s).is_some());
    roshan_pos(s).expect("respawned Roshan")
}

#[must_use]
pub fn rules(preset: RulePreset) -> MatchRules {
    preset_rules(map_of(DOTA_ID), preset)
}

#[must_use]
pub fn base_setup(preset: RulePreset, draft: DraftSetup) -> MatchSetup {
    MatchSetup {
        map: DOTA_ID,
        rules: rules(preset),
        mode: TickMode::Realtime,
        ack_timeout_ticks: 30,
        draft,
        delays: Vec::new(),
        starting_gold_lost: Vec::new(),
        neutral_items: false,
        catalogue: Catalogue::FULL,
        sandbox: None,
        chat: SeatChat::All,
        disconnect_grace_ticks: None,
    }
}

pub fn submit(m: &mut Match, slot: SlotId, cmd: MatchCommand) -> Result<(), SubmitError> {
    m.submit(slot, 0, None, cmd)
}

/// Concise seat-first arena prelude used by hero suites migrated from `heroes_s_z`.
pub mod prelude {
    pub use dotaoss_proto::{
        AbilityId as Ab, ControlKind, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero,
        Inflictor, ItemId as Item, StatusFlags as Sf, TalentSlot, Team, UnitKind, Vec2,
    };
    pub use dotaoss_testkit::{
        ARENA_EAST, ARENA_WEST, DurationExt, IntoActor, Seat, SeatHandle, TestServer, UnitHandle,
        arena_east, dist_units, east,
    };

    pub use super::{
        arena as arena_of, arena_facing, arena_fog, arena_passive, assert_no_dmg,
        assert_no_dmg_by as assert_no_ab_dmg, axe_at, dmg_amounts_by as ab_hits, dmg_by as ab_dmg,
        pudge_at, summons, sven_at, total_dmg,
    };

    #[must_use]
    pub fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
        super::arena_passive([rad, dire])
    }

    #[must_use]
    pub fn dire(hero: Hero, dx: i32) -> Seat {
        Seat::dire(hero).east(dx)
    }
}
