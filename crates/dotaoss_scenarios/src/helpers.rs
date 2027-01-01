//! Unified setup, arena, combat, neutral/Roshan, and draft-match helpers shared by
//! every `dotaoss_scenarios` integration test binary.

use crate::Build as _;
use std::time::Duration;

use dotaoss_core::{
    Catalogue, DOTA_ID, NeutralAbility, cell_is_walkable, fountain_landing_aim, hero_by_key,
    map_of, preset_rules, rules as core_rules, spell_effect,
};
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    MatchRules, Order, RulePreset, RuneKind, SlotId, Target, Team, TickMode, UnitKind, Vec2,
};
use dotaoss_testkit::draft_match::{
    DraftSetup, Match, MatchCommand, MatchSetup, SeatChat, SubmitError,
};
use dotaoss_testkit::vscript::catalog;
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Interval, IntoActor, IntoTarget, Seat, SeatHandle,
    SeatSpec, TestServer, TryOrder, UnitHandle, arena_east, arena_offset, item, offset,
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
        .map(|(i, (basics, ult))| {
            DraftedKit::from_picks(SlotId::new(i as u8).expect("slot"), basics, ult)
        })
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
        SlotId::new(slot).expect("slot"),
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
        .ability_draft(vec![
            DraftedKit::new(SlotId::of::<0>(), rad_kit),
            pudge_kit(1),
        ])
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

#[must_use]
pub fn hero_key(key: &str) -> HeroId {
    hero_by_key(key).unwrap_or_else(|| panic!("unknown hero key: {key}"))
}

#[must_use]
pub fn ab_key(key: &str) -> Ab {
    catalog::resolve_ability_key(key).unwrap_or_else(|| panic!("unknown ability key: {key}"))
}

#[must_use]
pub fn arena_all<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats(seats)
        .build()
}

#[must_use]
pub fn arena_fog_plain<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats(seats)
        .build()
}

#[must_use]
pub fn arena_fog_replay<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats(seats)
        .build()
}

#[must_use]
pub fn fountain(team: Team) -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), team)
}

#[must_use]
pub fn has_ev(
    s: &TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    pred: impl Fn(&EventKind) -> bool,
) -> bool {
    s.events_for(seat).since(mark).find(pred).is_some()
}

#[must_use]
pub fn find_flat_isolated_tree(
    srv: &TestServer,
    seat: SeatHandle,
    clear_radius: i32,
) -> (usize, Vec2) {
    let statics = srv.session(seat).statics();
    let terrain = statics.terrain();
    let walkable = |p: Vec2| {
        statics
            .cell_of(p)
            .is_some_and(|(cx, cy)| cell_is_walkable(terrain[cy * core_rules::GRID_CELLS + cx]))
    };
    let tier = |p: Vec2| statics.ground_tier(p);
    let trees = statics.trees();
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let (front, behind) = (offset(p, -180, 0), offset(p, 260, 0));
            walkable(front)
                && walkable(behind)
                && walkable(offset(p, 0, 96))
                && walkable(offset(p, 0, -96))
                && walkable(offset(p, 96, 0))
                && tier(front) == tier(behind)
                && trees
                    .iter()
                    .all(|&other| other == p || !other.within(p, Fixed::from_int(clear_radius)))
        })
        .expect("flat isolated standing tree on Dota map")
}

/// [`spirit_bear_at`], disarmed and rooted so that nothing it does is in the way.
#[track_caller]
pub fn idle_spirit_bear_at(s: &mut TestServer, druid: SeatHandle, spot: Vec2) -> UnitHandle {
    let bear = spirit_bear_at(s, druid, spot);
    s.unit(bear).disarm_self(30.s()).root_self(30.s());
    bear
}

/// One Manta image of `owner` held at `image`, with the owner put back at `home`.
#[track_caller]
pub fn manta_image_at(
    s: &mut TestServer,
    owner: SeatHandle,
    home: (i32, i32),
    image: (i32, i32),
) -> UnitHandle {
    s.hero(owner).use_item(ItemId::MANTA).until_cast();
    s.advance(500.ms());
    let (first, second) = (s.illusion(owner, 0), s.illusion(owner, 1));
    s.hero(owner).destroy(second);
    s.hero(owner).at(arena_offset(home.0, home.1)).hold();
    s.unit(first).at(arena_offset(image.0, image.1)).hold();
    first
}

/// Passive seats in the fog of war by night, where most heroes see 800.
pub fn night_arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, seats) = TestServer::arena(seats)
        .with_fog()
        .night()
        .passive()
        .build();
    // Live the sight of the day takes a second and more to fade.
    s.advance(2.s());
    (s, seats)
}

/// Lone Druid's Spirit Bear, a hero to most of Dota's rules, called and held at `spot`.
#[track_caller]
pub fn spirit_bear_at(s: &mut TestServer, druid: SeatHandle, spot: Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(300.ms());
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    // Rooted for the move: an idle bear goes for the nearest enemy before `hold` reaches it.
    s.unit(bear).root_self(66.ms()).at(spot).hold();
    s.advance(100.ms());
    bear
}

/// A Warlock Golem, a creep-hero, called out of the way and then held at `spot`.
#[track_caller]
pub fn warlock_golem_at(s: &mut TestServer, warlock: SeatHandle, spot: Vec2) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_offset(400, 700))
        .until_cast();
    s.advance(800.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(spot).hold();
    golem
}

/// A level 20 Lion with two Hearts at `(x, y)` from the caster: a tanky mark that stands still.
#[must_use]
pub fn mark_at((x, y): (i32, i32)) -> Seat {
    Seat::dire(HeroId::LION)
        .offset(x, y)
        .level(20)
        .items([ItemId::HEART; 2])
}

/// Casts `ability` at `aim`, and `wait` later asks that it has dealt `each` mark its damage.
pub fn assert_dealt<const N: usize>(
    s: &mut TestServer,
    caster: SeatHandle,
    (ability, aim): (Ab, Option<Vec2>),
    wait: Duration,
    each: [(SeatHandle, i32); N],
) {
    let mark = s.checkpoint();
    match aim {
        Some(aim) => s.hero(caster).cast_on(ability, aim).until_cast(),
        None => s.hero(caster).cast(ability).until_cast(),
    };
    s.advance(wait);
    for (unit, damage) in each {
        s.observe_damage_since(mark, unit)
            .by_ability(ability)
            .assert_eq(damage);
    }
}

/// A duel between `hero` and a level 20 Lion 400 units away who holds `items` besides his Hearts.
#[must_use]
pub fn against_lion(hero: Seat, items: &[&str]) -> (TestServer, [SeatHandle; 2]) {
    let lion = items
        .iter()
        .fold(mark_at((400, 0)), |lion, item| lion.item(*item));
    let (mut s, seats) = TestServer::arena([hero, lion]).passive().build();
    s.advance(100.ms());
    (s, seats)
}

/// The armor of so many tenths of agility and so many tenths of armor more, to a hundredth.
pub fn armor_near(agility: i32, tenths: i32) -> Interval<Fixed> {
    let armor = Fixed::from_ratio(agility, 60) + Fixed::from_ratio(tenths, 10);
    let hundredth = Fixed::from_ratio(1, 100);
    Interval::data(
        "agility / 6 and what is added",
        armor - hundredth..=armor + hundredth,
    )
}

/// `thief` of level 20 and a Pudge of 1840 maximum health, half of it left.
#[must_use]
pub fn against_half_dead_pudge(thief: HeroId, ability: Ab) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(thief).level(20).learn(ability, 4),
        Seat::dire(HeroId::PUDGE).offset(200, 0).level(20),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(seats[1]).max_hp.assert_eq(1840);
    s.set_hp(seats[1], 920);
    (s, seats)
}

/// `hero` with a Spirit Bear of the other side 200 units ahead of him, its druid far away.
#[must_use]
pub fn against_bear(hero: Seat) -> (TestServer, SeatHandle, UnitHandle) {
    let druid = Seat::dire(HeroId::LONE_DRUID).offset(0, 1000).level(20);
    let (mut s, [hero, druid]) = TestServer::arena([hero, druid]).passive().build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(200, 0)).hold();
    s.advance(200.ms());
    (s, hero, bear)
}

#[must_use]
pub fn quiet(seat: SeatSpec) -> SeatSpec {
    seat.held().no_auto_attack()
}

/// An enemy who stands `east` units away, with a Heart to live through what is measured.
#[must_use]
pub fn sturdy(hero: HeroId, east: i32) -> SeatSpec {
    quiet(Seat::dire(hero).east(east).level(20).item(ItemId::HEART))
}

/// `caster` and an enemy Warlock's Golem that stands 500 east of them.
#[must_use]
pub fn facing_a_golem(caster: SeatSpec) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [caster, warlock]) = TestServer::arena([
        quiet(caster.level(20)),
        quiet(
            Seat::dire(HeroId::WARLOCK)
                .east(1500)
                .level(20)
                .learn(Ab::CHAOTIC_OFFERING, 1),
        ),
    ])
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(1100))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(500)).hold();
    s.advance(100.ms());
    (s, caster, golem)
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
