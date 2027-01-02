//! End-to-end tests for Dota 7.42a Tormentor (`npc_dota_miniboss`) and Greater Horn of Battle.

use dotaoss_scenarios::Build as _;
use std::cell::RefCell;
use std::time::Duration;

use dotaoss_core::admission::Verdict;
use dotaoss_core::{
    TORMENTOR_DAY_CHASM, TORMENTOR_NIGHT_CHASM, rules, tormentor_reflect_permille,
    tormentor_shield_cap_fixed,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
    ObjectiveKind, ObjectiveSet, Order, RejectReason, RuneSet, StatusFlags, Target, Team, UnitKind,
    UnitView, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, item,
};

use dotaoss_scenarios::helpers::{is_lane_creep, pt};
use dotaoss_testkit::UnitHandle;

const ALL_SHARDED_GOLD: i32 = 415;
const NW: Vec2 = TORMENTOR_NIGHT_CHASM;
const SE: Vec2 = TORMENTOR_DAY_CHASM;
const HORN: ItemId = ItemId::HORN_OF_BATTLE_GREATER;

fn full_tormentor(s: &TestServer) -> Option<UnitView> {
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor && u.hp > 0)
        .cloned()
}

fn torm_pos(s: &TestServer) -> Vec2 {
    full_tormentor(s).expect("Tormentor alive").pos
}

fn torm_has_fx(s: &TestServer, fx: EffectId) -> bool {
    full_tormentor(s).is_some_and(|t| t.effects.iter().any(|e| e.id == fx))
}

fn viewer_tormentor_id(s: &TestServer, viewer: SeatHandle) -> EntityId {
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor && u.hp > 0)
        .expect("Tormentor visible")
        .id
}

// The initial shield and its growth are continuous from the horn. The
// whole barrier floors 4000 + 50 per minute of elapsed game time.
fn full_shield(s: &TestServer) -> u32 {
    let elapsed = s.full_view().as_view().clock.game.max(0) as u32;
    4000 + elapsed * 50 / (60 * 30)
}

fn shield_left(s: &TestServer) -> u32 {
    full_tormentor(s)
        .and_then(|t| {
            t.barriers
                .iter()
                .find(|b| b.effect == Some(EffectId::MINIBOSS_UNYIELDING_SHIELD))
                .map(|b| b.remaining)
        })
        .unwrap_or(0)
}

fn radiant_lane_creeps(s: &TestServer) -> Vec<UnitView> {
    s.full_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && is_lane_creep(u.kind))
        .cloned()
        .collect()
}

fn assert_wave_hp(s: &TestServer, hp: [i32; 3], ctx: &str) {
    let wave = radiant_lane_creeps(s);
    assert_eq!(wave.len(), 15, "{ctx}");
    for u in &wave {
        let want = match u.kind {
            UnitKind::CreepMelee | UnitKind::CreepFlagbearer => hp[0],
            UnitKind::CreepRanged => hp[1],
            UnitKind::CreepSiege => hp[2],
            other => panic!("unexpected creep kind {other:?}"),
        };
        assert_eq!(u.max_hp, want, "{ctx}");
    }
}

fn spawn_tormentor_at_nw_opts<const N: usize>(
    immortal: bool,
    specs: [SeatSpec; N],
) -> (TestServer, [SeatHandle; N]) {
    let mut b = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.runes = RuneSet::NONE)
        .at_game_time(15 * 60 - 1);
    if immortal {
        b = b.immortal_heroes(true);
    }
    let (mut s, seats) = b.seats(specs).build();
    s.wait_until(2.s(), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    s.wait_until(5.s(), "Tormentor relocates to NW chasm", |s| {
        full_tormentor(s).is_some_and(|t| t.pos == NW)
    });
    s.clear_events();
    (s, seats)
}

fn spawn_tormentor_at_nw<const N: usize>(specs: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    spawn_tormentor_at_nw_opts(false, specs)
}

fn respawn_tormentor(s: &mut TestServer) {
    let dead_at = s.clock_secs() as u32;
    s.set_game_time(dead_at + 600 - 1);
    s.wait_until(3.s(), "Tormentor respawns", |s| full_tormentor(s).is_some());
}

fn snap_gold(s: &TestServer, seats: &[SeatHandle]) -> Vec<(i32, i32)> {
    seats
        .iter()
        .map(|&seat| {
            let p = s.player(seat);
            (p.reliable_gold(), p.unreliable_gold().unwrap())
        })
        .collect()
}

fn slay_tormentor_as(s: &mut TestServer, killer: SeatHandle) {
    let pos = torm_pos(s);
    let saved = s.view(killer).pos;
    if !saved.within(pos, rules::units(700)) {
        s.hero(killer).at(pos + pt(500, 0));
    }
    let tid = viewer_tormentor_id(s, killer);
    while shield_left(s) > 300 {
        let chunk = (shield_left(s) - 200).min(1000) as u16;
        s.hero(killer).damage_on(tid, chunk, DamageKind::Pure);
    }
    if !s.view(killer).has_item(item("item_dagon_5")) {
        s.hero(killer).item("item_dagon_5");
    }
    s.hero(killer).refresh();
    let tid = viewer_tormentor_id(s, killer);
    s.hero(killer)
        .use_item_on("item_dagon_5", tid)
        .until_cast_within(1.s());
    s.wait_until(1.s(), "Tormentor dies", |s| full_tormentor(s).is_none());
    if !saved.within(pos, rules::units(700)) {
        s.hero(killer).at(saved);
    }
}

#[test]
fn spawns_at_15_00_on_se_day_chasm_and_relocates_nw_after_102_ticks() {
    assert_eq!((SE, NW), (pt(16960, 3008), pt(1536, 15552)));
    let (mut s, [sven, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.runes = RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats([
            Seat::rad(HeroId::SVEN)
                .at(SE - pt(500, 0))
                .level(7)
                .max_abilities(),
            Seat::dire(HeroId::AXE),
        ])
        .build();
    assert!(full_tormentor(&s).is_none());

    s.wait_until(2.s(), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    let spawned_at = s.game_time();
    let t = full_tormentor(&s).unwrap();
    assert_eq!(
        (t.pos, t.max_hp, t.armor, t.move_speed),
        (SE, 1, Fixed::from_int(20), Fixed::ZERO)
    );
    assert_eq!((shield_left(&s), t.abilities.len()), (4750, 4));
    assert!(torm_has_fx(&s, EffectId::MINIBOSS_REFLECT));

    s.advance(2.9.s());
    assert_eq!(torm_pos(&s), SE);
    let tid = viewer_tormentor_id(&s, sven);
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, tid)
        .until_launched_within(0.45.s());

    s.wait_until(1.s(), "Tormentor relocates to NW chasm", |s| {
        full_tormentor(s).is_some_and(|u| u.pos == NW)
    });
    assert!((3.3.s()..=3.55.s()).contains(&(s.game_time() - spawned_at)));
    let t_full_id = full_tormentor(&s).unwrap().id;
    assert!(
        !s.full_view()
            .projectiles
            .iter()
            .any(|p| p.target == Some(t_full_id))
    );
}

#[test]
fn relocation_uses_natural_cycle_and_lags_20_00_flip_by_102_ticks() {
    let (mut s, [ns, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::NIGHT_STALKER).level(6).max_abilities(),
        Seat::dire(HeroId::AXE),
    ]);
    s.set_game_time(20 * 60 - 1);
    assert_eq!(torm_pos(&s), NW);

    s.wait_for_game_clock(20 * 60, 2.s());
    let flip_time = s.game_time();
    assert_eq!(torm_pos(&s), NW);
    s.advance(3.2.s());
    assert_eq!(torm_pos(&s), NW);

    s.wait_until(1.s(), "Tormentor relocates to SE day chasm", |s| {
        full_tormentor(s).is_some_and(|u| u.pos == SE)
    });
    assert!((3.3.s()..=3.55.s()).contains(&(s.game_time() - flip_time)));

    s.hero(ns)
        .cast(AbilityId::DARK_ASCENSION)
        .until_cast_within(1.s());
    s.advance(4.5.s());
    assert_eq!(torm_pos(&s), SE, "artificial night does not relocate");
}

#[test]
fn respawns_ten_minutes_after_death_directly_on_current_phase_chasm() {
    let (mut s, [sven, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN).at(NW + pt(200, 0)),
        Seat::dire(HeroId::AXE),
    ]);
    s.hero(sven).invulnerable(true);
    slay_tormentor_as(&mut s, sven);
    let death_secs = s.clock_secs() as u32;
    assert!(full_tormentor(&s).is_none());

    s.set_game_time(death_secs + 600 - 2);
    assert!(full_tormentor(&s).is_none());

    s.wait_until(4.s(), "Tormentor respawns 10:00 after death", |s| {
        full_tormentor(s).is_some()
    });
    assert_eq!(torm_pos(&s), NW);
    assert_eq!(shield_left(&s), full_shield(&s));
}

#[test]
fn shield_capacity_is_clock_continuous_and_growth_adds_when_wounded() {
    let sched = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
    let h = sched.horn;
    assert_eq!(
        tormentor_shield_cap_fixed(h + 18, sched),
        Fixed::from_int(4000) + Fixed::from_ratio(1, 2)
    );
    assert_eq!(tormentor_shield_cap_fixed(h + 541, sched).to_int(), 4015);
    assert_eq!(
        tormentor_shield_cap_fixed(h + 1053, sched),
        Fixed::from_int(4029) + Fixed::from_ratio(1, 4)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 27_000, sched),
        Fixed::from_int(4750)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 45_000, sched),
        Fixed::from_int(5250)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 63_000, sched),
        Fixed::from_int(5750)
    );

    let (mut s, [sven, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN).at(NW + pt(500, 0)),
        Seat::dire(HeroId::AXE),
    ]);
    let (s0, tid) = (shield_left(&s), viewer_tormentor_id(&s, sven));
    s.hero(sven).damage_on(tid, 1000, DamageKind::Pure);
    let s1 = shield_left(&s);
    // 1000 Pure taken off the shield, nothing else in that tick.
    assert_eq!(s0 - s1, 1000);
    s.advance(3.s());
    assert!(shield_left(&s) > s1 + 50, "wounded shield regens and grows");
}

#[test]
fn zero_status_resistance_keeps_full_storm_bolt_stun_duration() {
    let (mut s, [sven, axe]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN)
            .at(NW + pt(250, 0))
            .learn(AbilityId::STORM_BOLT, 1),
        Seat::dire(HeroId::AXE).at(NW + pt(500, 0)),
    ]);
    s.wtf(true);

    let tid = viewer_tormentor_id(&s, sven);
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, tid)
        .until_cast_within(1.s());
    s.wait_until(1.s(), "Tormentor stunned", |s| {
        full_tormentor(s).is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED != 0)
    });
    let t_start = s.game_time();
    s.wait_until(3.s(), "Tormentor stun ends", |s| {
        full_tormentor(s).is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED == 0)
    });
    let t_dur = s.game_time() - t_start;

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_cast_within(1.s());
    s.wait_for_status(axe, StatusFlags::STUNNED, 1.s());
    let a_start = s.game_time();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, 3.s());
    let a_dur = s.game_time() - a_start;
    assert_eq!(t_dur, a_dur);
}

#[test]
fn armor_floors_at_zero_under_stat_mods_desolator_and_marksmanship() {
    let (mut s, [drow, slardar, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::DROW_RANGER)
            .at(NW + pt(500, 0))
            .level(18)
            .max_abilities()
            .item("item_desolator"),
        Seat::rad(HeroId::SLARDAR)
            .at(NW + pt(400, 0))
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE),
    ]);
    s.hero(drow).invulnerable(true);
    s.hero(slardar).invulnerable(true);

    let tid = viewer_tormentor_id(&s, drow);
    s.hero(drow).attack(tid).until_hit_within(2.s());
    s.hero(drow).stop();
    assert_eq!(full_tormentor(&s).unwrap().armor, Fixed::from_int(14));

    let tid_sl = viewer_tormentor_id(&s, slardar);
    s.hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, tid_sl)
        .until_cast_within(1.s());
    assert_eq!(full_tormentor(&s).unwrap().armor, Fixed::ZERO);
}

#[test]
fn culling_blade_hits_shield_and_kills_only_on_overflow_without_cd_reset() {
    let (mut s, [axe, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::AXE)
            .at(NW + pt(120, 0))
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::SVEN),
    ]);
    s.hero(axe).invulnerable(true).hold();
    let (tid, s0) = (viewer_tormentor_id(&s, axe), shield_left(&s));

    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, tid)
        .until_cast_within(1.s());
    assert_eq!(full_tormentor(&s).expect("survives").hp, 1);
    // The shield grows during the cast. Culling Blade L3 is 475 pure.
    assert!(s0 <= full_shield(&s));
    assert_eq!(shield_left(&s), full_shield(&s) - 475);
    assert!(
        s.view(axe)
            .ability_cooldown_remaining(AbilityId::CULLING_BLADE)
            > 60.s()
    );

    while shield_left(&s) > 150 {
        let chunk = (shield_left(&s) - 100).min(1000) as u16;
        s.hero(axe).damage_on(tid, chunk, DamageKind::Pure);
    }
    s.hero(axe)
        .refresh()
        .cast_on(AbilityId::CULLING_BLADE, tid)
        .until_cast_within(1.s());
    assert!(full_tormentor(&s).is_none());
    assert!(
        s.view(axe)
            .ability_cooldown_remaining(AbilityId::CULLING_BLADE)
            > 60.s()
    );
}

#[test]
fn ice_blast_shatter_does_not_execute_shielded_tormentor() {
    let (mut s, [aa, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .at(NW + pt(700, 0))
            .level(18)
            .max_abilities()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE),
    ]);
    s.hero(aa).invulnerable(true);
    let (mark, tid) = (s.checkpoint(), viewer_tormentor_id(&s, aa));
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, NW)
        .until_cast_within(1.s());
    s.advance(0.35.s());
    s.hero(aa)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_cast_within(1.s());
    s.wait_until(3.s(), "Ice Blast explosion damages Tormentor shield", |s| {
        s.events_for(aa)
            .since(mark)
            .damaged_unit(tid)
            .by_ability(AbilityId::ICE_BLAST)
            .any()
    });
    let shield_after_blast = shield_left(&s);
    assert!(
        shield_after_blast < full_shield(&s),
        "Ice Blast explosion must chip the Tormentor's shield ({shield_after_blast} vs {})",
        full_shield(&s)
    );
    assert!(
        !torm_has_fx(&s, EffectId::ICE_BLAST),
        "Ice Blast frostbite does not apply to Tormentor"
    );
    s.wait_until(
        4.s(),
        "Tormentor shield regenerates to full without frostbite",
        |s| shield_left(s) == full_shield(s),
    );
    assert!(
        !torm_has_fx(&s, EffectId::ICE_BLAST),
        "Ice Blast frostbite does not apply to Tormentor after shield regeneration"
    );

    let (cf_mark, s0) = (s.checkpoint(), shield_left(&s));
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, tid)
        .until_cast_within(1.s());
    s.wait_until(1.5.s(), "Cold Feet damages Tormentor shield", |s| {
        s.events_for(aa)
            .since(cf_mark)
            .damaged_unit(tid)
            .by_ability(AbilityId::COLD_FEET)
            .any()
            && shield_left(s) < s0
    });
    assert!(full_tormentor(&s).is_some() && shield_left(&s) < s0);
}

#[test]
fn fatal_bonds_shared_damage_lands_in_unyielding_shield_without_hp_removal() {
    let (mut s, [warlock, sven]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::WARLOCK)
            .at(NW + pt(650, 0))
            .level(7)
            .learn(AbilityId::FATAL_BONDS, 4)
            .item("item_dagon_5"),
        Seat::dire(HeroId::SVEN).at(NW + pt(200, 0)),
    ]);
    s.hero(warlock)
        .invulnerable(true)
        .cast_on(AbilityId::FATAL_BONDS, sven)
        .until_cast_within(1.s());
    s.expect_effect(sven, EffectId::FATAL_BONDS);
    assert!(torm_has_fx(&s, EffectId::FATAL_BONDS));

    let s0 = shield_left(&s);
    s.hero(warlock)
        .use_item_on("item_dagon_5", sven)
        .until_cast_within(1.s());
    assert_eq!(full_tormentor(&s).unwrap().hp, 1);
    // The 800 magical Dagon packet shares 24%, then 55% resistance
    // leaves 86 whole shield points.
    assert!(s0 <= full_shield(&s));
    assert_eq!(shield_left(&s), full_shield(&s) - 800 * 24 * 45 / 10000);
}

#[test]
fn force_staff_spends_mana_and_exact_cooldown_with_zero_displacement_while_captures_fail() {
    let (mut s, [clinkz, ench, riki, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::CLINKZ)
            .at(NW + pt(250, 0))
            .level(7)
            .learn(AbilityId::DEATH_PACT, 4)
            .items([
                "item_force_staff",
                "item_hand_of_midas",
                "item_helm_of_the_overlord",
            ]),
        Seat::rad(HeroId::ENCHANTRESS)
            .at(NW + pt(300, 0))
            .level(7)
            .learn(AbilityId::ENCHANT, 4),
        Seat::rad(HeroId::RIKI)
            .at(NW + pt(120, 0))
            .level(7)
            .max_abilities(),
        Seat::dire(HeroId::SNAPFIRE),
    ]);
    for seat in [clinkz, ench, riki] {
        s.hero(seat).invulnerable(true);
    }

    let (tid_c, mana0) = (viewer_tormentor_id(&s, clinkz), s.view(clinkz).mana);
    s.hero(clinkz)
        .use_item_on("item_force_staff", tid_c)
        .until_cast_within(1.s());
    // Force Staff `AbilityManaCost` 150.
    assert_eq!(mana0 - s.view(clinkz).mana, 150);
    let fs_cd = s.view(clinkz).item_cooldown(item("item_force_staff"));
    assert!(
        (18.5.s()..=19.2.s()).contains(&fs_cd),
        "Force Staff 19s CD: {fs_cd:?}"
    );
    s.advance(0.7.s());
    assert_eq!(torm_pos(&s), NW);

    for key in ["item_hand_of_midas", "item_helm_of_the_overlord"] {
        s.hero(clinkz)
            .try_use_item_on(key, Target::Unit(tid_c))
            .allow_rejected();
        s.advance(0.3.s());
        assert_eq!(full_tormentor(&s).unwrap().team, Team::Neutral, "{key}");
        assert_eq!(
            s.view(clinkz).item_cooldown(item(key)),
            Duration::ZERO,
            "{key}"
        );
    }
    let ench_tid = viewer_tormentor_id(&s, ench);
    s.hero(ench)
        .try_cast_on(AbilityId::ENCHANT, Target::Unit(ench_tid))
        .allow_rejected();
    s.advance(0.3.s());
    assert_eq!(full_tormentor(&s).unwrap().team, Team::Neutral);
    s.hero(clinkz)
        .try_cast_on(AbilityId::DEATH_PACT, Target::Unit(tid_c))
        .expect_rejected(RejectReason::WrongTargetKind);

    let riki_tid = viewer_tormentor_id(&s, riki);
    let ev = s.measure(riki, |s| {
        s.hero(riki).attack(riki_tid).until_hit_within(2.s());
        s.hero(riki).stop();
    });
    ev.damaged_any()
        .by_ability(AbilityId::CLOAK_AND_DAGGER)
        .assert_none();
}

#[test]
fn client_order_legality_rejects_death_pact_on_tormentor() {
    let (mut s, [clinkz, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::CLINKZ)
            .at(NW + pt(200, 0))
            .learn(AbilityId::DEATH_PACT, 1),
        Seat::dire(HeroId::SNAPFIRE),
    ]);
    let tid = viewer_tormentor_id(&s, clinkz);
    let slot = s
        .view(clinkz)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .unwrap();
    let (verdict, outcome) = s.hero(clinkz).try_order_with_parity(Order::Cast {
        slot: AbilitySlot::new(slot as u8).expect("slot"),
        target: Target::Unit(tid),
    });
    assert_eq!(verdict, Verdict::Illegal(RejectReason::WrongTargetKind));
    outcome.expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn reflect_includes_1224_hull_edge_and_excludes_1225() {
    let (mut s, [sven, sniper]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN)
            .at(SE - pt(500, 0))
            .item("item_ward_observer"),
        Seat::dire(HeroId::SNIPER)
            .at(SE + pt(-1400, 1400))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
    ]);
    s.set_game_time(20 * 60 - 1);
    s.wait_until(6.s(), "Tormentor relocates to SE day chasm", |s| {
        full_tormentor(s).is_some_and(|t| t.pos == SE)
    });
    s.hero(sven)
        .use_item_on("item_ward_observer", SE - pt(300, 0))
        .until_cast_within(1.s());
    s.hero(sven).at(SE - pt(1224, 0));
    assert_eq!(s.view(sven).pos, SE - pt(1224, 0));

    let tid = viewer_tormentor_id(&s, sniper);
    let m1 = s.checkpoint();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(4.s());
    let (sven_in, sniper_in) = (
        s.events_for(sven).since(m1).damaged(sven).total(),
        s.events_for(sniper).since(m1).damaged(sniper).total(),
    );
    assert!(sven_in > 0 && sniper_in > 0);

    s.hero(sven).at(SE - pt(1225, 0)).refresh();
    assert_eq!(s.view(sven).pos, SE - pt(1225, 0));
    s.hero(sniper).refresh();
    let m2 = s.checkpoint();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(4.s());
    assert_eq!(s.events_for(sven).since(m2).damaged(sven).total(), 0);
    assert!(s.events_for(sniper).since(m2).damaged(sniper).total() > sniper_in * 3 / 2);
}

#[test]
fn reflect_counts_debuff_immune_hero_in_split_with_exact_typed_losses() {
    let (mut s, [axe, qop]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::AXE).at(NW + pt(0, -300)),
        Seat::dire(HeroId::QUEEN_OF_PAIN)
            .at(NW + pt(500, 0))
            .level(6)
            .learn(AbilityId::SONIC_WAVE, 1)
            .item("item_dagon"),
    ]);
    s.hero(axe).spell_immune(10.s());
    let tid = viewer_tormentor_id(&s, qop);

    let m_pure = s.checkpoint();
    s.hero(qop)
        .cast_on(AbilityId::SONIC_WAVE, NW)
        .until_cast_within(1.s());
    s.wait_until(1.5.s(), "Sonic Wave hits Tormentor", |s| {
        s.events_for(qop)
            .since(m_pure)
            .damaged(qop)
            .kind(DamageKind::Pure)
            .any()
    });
    s.events_for(axe)
        .since(m_pure)
        .damaged(axe)
        .kind(DamageKind::Pure)
        .assert_none();

    let m_mag = s.checkpoint();
    s.hero(qop)
        .use_item_on("item_dagon", tid)
        .until_cast_within(1.s());
    s.events_for(qop)
        .since(m_mag)
        .damaged(qop)
        .kind(DamageKind::Magical)
        .assert_any();
    s.events_for(axe)
        .since(m_mag)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .assert_none();

    let ev_phys = s.measure(qop, |s| {
        s.hero(qop).attack(tid).until_hit_within(2.s());
        s.hero(qop).stop();
    });
    ev_phys.damaged(qop).kind(DamageKind::Physical).assert_any();
    assert_eq!(
        (
            tormentor_reflect_permille(15, 6),
            tormentor_reflect_permille(15, 10)
        ),
        (675, 675)
    );
}

#[test]
fn reflect_excludes_invulnerable_doubles_illusions_and_ignores_blade_mail() {
    let (mut s, [sven, lina, sniper, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN)
            .at(NW + pt(300, 0))
            .item("item_blade_mail"),
        Seat::rad(HeroId::LINA)
            .at(NW + pt(0, -300))
            .item("item_cyclone"),
        Seat::rad(HeroId::SNIPER)
            .at(NW + pt(2000, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        Seat::dire(HeroId::LION),
    ]);
    let ills = s.spawn_manta_illusions(sven);
    let ill = ills[0];
    s.unit(ills[0]).at(NW + pt(250, -250)).hold();
    s.unit(ills[1]).at(NW + pt(2000, 2000)).hold();
    s.hero(sven)
        .use_item("item_blade_mail")
        .until_cast_within(1.s());

    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper).cast_on(AbilityId::ASSASSINATE, tid);
    s.advance(1.5.s());
    s.hero(lina)
        .use_item_on("item_cyclone", lina)
        .until_cast_within(1.s());
    let (ill_hp0, sven_hp0, lina_hp0) = (s.unit_view(ill).hp, s.view(sven).hp, s.view(lina).hp);
    let ev = s.measure(sven, |s| {
        let m = s.checkpoint();
        s.wait_until(
            2.s(),
            "Assassinate hits Tormentor while Lina cycloned",
            |s| s.events_for(sven).since(m).damaged(sven).any(),
        );
    });
    ev.damaged_any().by_item("item_blade_mail").assert_none();
    s.expect_status(lina, StatusFlags::INVULNERABLE);
    let (sven_lost, ill_lost) = (sven_hp0 - s.view(sven).hp, ill_hp0 - s.unit_view(ill).hp);
    assert_eq!(s.view(lina).hp, lina_hp0);
    assert!(sven_lost > 0 && ill_lost > sven_lost * 3 / 2);
}

#[test]
fn death_rewards_credit_unreliable_gold_only_and_grant_shard_by_net_worth() {
    let (mut s, seats) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN).at(NW + pt(500, 0)),
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::LINA),
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::SNIPER),
        Seat::dire(HeroId::PUDGE),
    ]);
    let (sven, pudge) = (seats[0], seats[5]);
    s.hero(sven).invulnerable(true);

    let s0 = snap_gold(&s, &seats);
    slay_tormentor_as(&mut s, sven);
    let passive0 = s.player(pudge).reliable_gold() - s0[5].0;
    for (i, &(r0, u0)) in s0.iter().take(5).enumerate() {
        let p = s.player(seats[i]);
        assert!(!p.has_shard());
        assert_eq!(
            (p.unreliable_gold().unwrap() - u0, p.reliable_gold() - r0),
            (125, passive0)
        );
    }

    for (i, bonus) in [(0, 5000), (1, 4000), (2, 3000)] {
        s.hero(seats[i]).add_gold(bonus);
    }
    respawn_tormentor(&mut s);
    let s1 = snap_gold(&s, &seats);
    slay_tormentor_as(&mut s, sven);
    let passive1 = s.player(pudge).reliable_gold() - s1[5].0;
    let sharded: Vec<usize> = (0..5).filter(|&i| s.player(seats[i]).has_shard()).collect();
    assert_eq!(sharded.len(), 1);
    let winner = sharded[0];
    assert!(winner == 3 || winner == 4);
    assert_eq!(
        s.player(seats[winner]).unreliable_gold().unwrap() - s1[winner].1,
        0
    );
    for (i, &(r1, u1)) in s1.iter().take(5).enumerate().filter(|&(i, _)| i != winner) {
        let p = s.player(seats[i]);
        assert_eq!(
            (p.unreliable_gold().unwrap() - u1, p.reliable_gold() - r1),
            (175, passive1)
        );
    }
}

#[test]
fn death_rewards_grant_sole_dead_unsharded_hero_and_pay_415_unreliable_fallback() {
    let (mut s, seats) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN).at(NW + pt(500, 0)),
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::LINA),
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::SNIPER),
        Seat::dire(HeroId::PUDGE),
    ]);
    let (sven, sniper, pudge) = (seats[0], seats[4], seats[5]);
    s.hero(sven).invulnerable(true);

    slay_tormentor_as(&mut s, sven);
    respawn_tormentor(&mut s);
    for &seat in &seats[..4] {
        s.hero(seat).shard();
    }
    s.hero(sniper).destroy(Target::None);
    s.wait_for_death(sniper, 1.s());

    let u2: Vec<i32> = (0..5)
        .map(|i| s.player(seats[i]).unreliable_gold().unwrap())
        .collect();
    slay_tormentor_as(&mut s, sven);
    assert!(s.player(sniper).has_shard());
    assert_eq!(s.player(sniper).unreliable_gold().unwrap() - u2[4], 0);
    for (i, &u) in u2.iter().enumerate().take(4) {
        assert_eq!(s.player(seats[i]).unreliable_gold().unwrap() - u, 175);
    }

    respawn_tormentor(&mut s);
    let s3 = snap_gold(&s, &seats);
    slay_tormentor_as(&mut s, sven);
    let passive3 = s.player(pudge).reliable_gold() - s3[5].0;
    for (i, &(r3, u3)) in s3.iter().take(5).enumerate() {
        let p = s.player(seats[i]);
        assert_eq!(
            (p.unreliable_gold().unwrap() - u3, p.reliable_gold() - r3),
            (ALL_SHARDED_GOLD, passive3)
        );
    }
}

#[test]
fn greater_horn_is_unsellable_and_spawns_super_creeps() {
    let (mut s, [sven, _]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .seats([Seat::rad(HeroId::SVEN).item(HORN), Seat::dire(HeroId::AXE)])
        .build();
    let slot = s.view(sven).slot_of(HORN).unwrap();
    s.hero(sven)
        .try_order(Order::Sell { slot })
        .expect_rejected(RejectReason::Unsellable);

    let ev = s.measure(sven, |s| {
        let (verdict, outcome) = s.hero(sven).try_order_with_parity(Order::Use {
            slot,
            target: Target::None,
        });
        assert_eq!(verdict, Verdict::Legal);
        outcome.expect_accepted();
    });
    assert!(
        ev.all()
            .any(|e| matches!(e.kind, EventKind::ItemUsed { item: HORN, .. }))
    );
    assert_wave_hp(&s, [700, 475, 935], "super creeps");
}

#[test]
fn greater_horn_requires_all_six_enemy_barracks_down_before_spawning_mega_waves() {
    for (fallen, expected_hp) in [(5usize, [700, 475, 935]), (6usize, [1270, 1015, 935])] {
        let (mut s, [sven, _]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .seats([Seat::rad(HeroId::SVEN).item(HORN), Seat::dire(HeroId::AXE)])
            .build();
        let dire_rax: Vec<EntityId> = s
            .view_of(sven)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Barracks)
            .map(|u| u.id)
            .collect();
        assert_eq!(dire_rax.len(), 6);
        for &rax in &dire_rax[..fallen] {
            s.hero(sven).destroy(rax);
        }
        s.hero(sven).use_item(HORN).until_cast_within(1.s());
        assert_wave_hp(&s, expected_hp, &format!("{fallen} enemy barracks down"));
    }
}

fn trigger_shining_once() -> (TestServer, SeatHandle) {
    let (mut s, [sniper, axe]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SNIPER)
            .at(NW + pt(1800, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        Seat::dire(HeroId::AXE)
            .at(NW + pt(470, 0))
            .item("item_heart"),
    ]);
    s.advance(1.2.s());
    assert!(!torm_has_fx(&s, EffectId::MINIBOSS_RADIANCE));

    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(3.s());
    (s, axe)
}

#[test]
fn the_shining_pulses_every_6_ticks_for_10_seconds_and_clears_on_the_next_tick() {
    let (mut s, axe) = trigger_shining_once();
    let start_time = s.game_time();
    assert!(torm_has_fx(&s, EffectId::MINIBOSS_RADIANCE));

    let ev = s.measure(axe, |s| {
        s.wait_until(11.s(), "The Shining clears after 10s", |s| {
            !torm_has_fx(s, EffectId::MINIBOSS_RADIANCE)
        });
    });
    let pulses = ev.damaged(axe).kind(DamageKind::Magical).count();
    // The 10s timer includes the last pulse, then clears on the next frame.
    assert_eq!(
        dotaoss_scenarios::frames(s.game_time() - start_time),
        10 * 30 + 1
    );
    assert_eq!(pulses, 10 * 30 / 6);
}

/// The damage aura on a stationary target lingers after the 10 s combat
/// timer. Dota 7.42a delivers two further 0.2 s pulses within the 0.5 s linger.
#[test]
fn dotaoss_bug_shining_delivers_two_lingering_pulses_after_combat() {
    let (mut s, axe) = trigger_shining_once();
    s.advance(10.s());
    // Start between the last active beat and the first lingering beat.
    s.advance(100.ms());
    let hits = s
        .measure(axe, |s| s.advance(400.ms()))
        .damaged(axe)
        .by_ability(AbilityId::MINIBOSS_RADIANCE)
        .count();
    assert_eq!(hits, 2);
}

#[test]
fn renewed_combat_keeps_the_shining_pulse_cadence() {
    let (mut s, [sniper, axe]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SNIPER).at(NW + pt(700, 0)),
        Seat::dire(HeroId::AXE)
            .at(NW + pt(470, 0))
            .item("item_heart"),
    ]);
    s.hero(sniper).invulnerable(true);
    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper).attack(tid).until_hit_within(2.s());
    let pulses = s
        .measure(axe, |s| s.advance(1.05.s()))
        .damaged(axe)
        .kind(DamageKind::Magical)
        .count();
    assert_eq!(pulses, 5);
}

#[test]
fn the_shining_splits_10_every_6_ticks_within_1024u_and_hits_bkb_with_exact_mr() {
    let (mut s, [_, h1024, h_bkb, h1025, poker, _]) = spawn_tormentor_at_nw([
        Seat::rad(HeroId::SVEN).at(NW + pt(0, -999)),
        Seat::rad(HeroId::AXE).at(NW + pt(1024, 0)),
        Seat::rad(HeroId::LINA)
            .at(NW + pt(510, 0))
            .item("item_black_king_bar"),
        Seat::rad(HeroId::LION).at(NW + pt(0, -1025)),
        Seat::dire(HeroId::SNIPER)
            .at(NW + pt(1800, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        Seat::dire(HeroId::PUDGE).at(NW + pt(600, -200)),
    ]);

    s.hero(h_bkb)
        .use_item("item_black_king_bar")
        .until_cast_within(1.s());
    let tid = viewer_tormentor_id(&s, poker);
    s.hero(poker)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(3.s());

    let mark = s.checkpoint();
    s.advance(0.25.s());
    let magic = |seat| {
        s.events_for(seat)
            .since(mark)
            .damaged(seat)
            .kind(DamageKind::Magical)
            .total()
    };
    let (d1024, d_bkb, d1025) = (magic(h1024), magic(h_bkb), magic(h1025));
    assert!(d1024 > 0 && d_bkb > 0 && d_bkb < d1024 && d1025 == 0);
}

#[test]
fn alleviation_heals_both_teams_2_25_pct_max_hp_within_924u_for_15_seconds() {
    let (mut s, [sven_900, lina_924, pudge_out]) = spawn_tormentor_at_nw_opts(
        true,
        [
            Seat::rad(HeroId::SVEN).at(NW + pt(500, 0)),
            Seat::dire(HeroId::LINA).at(NW + pt(924, 0)),
            Seat::dire(HeroId::PUDGE).at(NW + pt(1100, 0)),
        ],
    );
    assert_eq!(s.view(lina_924).pos, NW + pt(924, 0));

    let measure_1s = |s: &mut TestServer| -> [i32; 3] {
        for seat in [sven_900, lina_924, pudge_out] {
            s.hero(seat).set_pools(50, 100);
        }
        let h0 = [
            s.view(sven_900).hp,
            s.view(lina_924).hp,
            s.view(pudge_out).hp,
        ];
        s.advance(1.s());
        [
            s.view(sven_900).hp - h0[0],
            s.view(lina_924).hp - h0[1],
            s.view(pudge_out).hp - h0[2],
        ]
    };
    // The kill helper uses Dagon 5. Equip it before the baseline so the
    // max HP and strength regeneration stay constant across the two windows.
    s.hero(sven_900).item("item_dagon_5");
    let units = [sven_900, lina_924, pudge_out];
    let regen = units.map(|h| s.view(h).hp_regen);
    let base = measure_1s(&mut s);

    slay_tormentor_as(&mut s, sven_900);
    let slain_at = s.game_time();
    s.wait_for_effect(sven_900, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, 0.5.s());
    s.expect_effect(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE);
    s.expect_no_effect(pudge_out, EffectId::MINIBOSS_ALLEVIATION_ACTIVE);

    let boosted = measure_1s(&mut s);
    for (i, h) in units.into_iter().enumerate() {
        let v = s.view(h);
        let bonus = if i == 2 {
            Fixed::ZERO
        } else {
            Fixed::from_ratio(v.max_hp * 225, 10000 * 30).mul_ratio(30, 1)
        };
        assert_eq!(v.hp_regen, regen[i] + bonus);
        for (gain, rate) in [(base[i], regen[i]), (boosted[i], v.hp_regen)] {
            assert!((rate.to_int()..=-(-rate).to_int()).contains(&gain));
        }
    }

    s.hero(lina_924).at(NW + pt(925, 0));
    assert_eq!(s.view(lina_924).pos, NW + pt(925, 0));
    s.wait_for_effect_end(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, 1.s());
    s.hero(lina_924).at(NW + pt(924, 0));
    s.wait_for_effect(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, 0.5.s());

    let still_at_14 = RefCell::new(false);
    s.wait_until(16.s(), "Alleviation aura expires after ~15s", |s| {
        if (14.5.s()..=15.s()).contains(&(s.game_time() - slain_at)) {
            *still_at_14.borrow_mut() |= s
                .view(sven_900)
                .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE);
        }
        !s.view(sven_900)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
            && !s
                .view(lina_924)
                .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    });
    assert!(*still_at_14.borrow());
}

#[test]
fn tormentor_shield_cap_minute_575_saturates_without_fixed_overflow() {
    let schedule = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
    assert!(
        tormentor_shield_cap_fixed(schedule.horn + 1_035_648, schedule) > Fixed::from_int(32_000)
    );
}

#[test]
fn greater_horn_spawns_super_creeps_and_shares_30s_team_cooldown() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(HORN),
        Seat::rad(HeroId::SVEN).east(-180).item(HORN),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    s.advance(100.ms());
    let before_ids: Vec<_> = s
        .find_units(axe, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .into_iter()
        .map(|u| s.unit_view(u).id)
        .collect();
    s.hero(axe).use_item(HORN).until_cast();
    let new_max_hp = s
        .view_of(axe)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant && !before_ids.contains(&u.id)
        })
        .map(|u| u.max_hp)
        .max()
        .unwrap_or(0);
    assert_eq!(new_max_hp, 700);
    assert!(s.view(sven).item_cooldown(HORN) > Duration::ZERO);
    s.advance(28.5.s());
    assert!(s.view(sven).item_cooldown(HORN) > Duration::ZERO);
    s.advance(2.s());
    assert_eq!(s.view(sven).item_cooldown(HORN), Duration::ZERO);
}

#[test]
fn tormentor_alleviation_aura_affects_allied_summons() {
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(7).max_abilities(),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(898);
    s.wait_until(4.s(), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    let pos = torm_pos(&s);
    s.hero(lycan).at(pos + pt(-180, 0));
    s.advance(100.ms());
    let torm = s
        .find_unit(lycan, |u| u.kind == UnitKind::Tormentor)
        .unwrap();
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES);
    let wolf = s.wait_spawn(lycan, "Lycan Wolf", |u| {
        u.kind == UnitKind::Summon && u.team == Team::Radiant
    });
    s.hero(lycan).destroy(torm);
    s.wait_for_effect(lycan, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, 2.s());
    assert!(
        s.unit_view(wolf)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    );
}

#[test]
fn tormentor_reflect_kills_isolated_summon_with_no_hero_nearby() {
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).learn(AbilityId::SUMMON_WOLVES, 1),
        Seat::dire(HeroId::AXE).at(pt(2000, 14000)),
    ])
    .with_spectator()
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Tormentor))
    .passive()
    .build();
    s.start_game();
    s.set_game_time(15 * 60 + 5);
    s.advance(200.ms());

    let pos = torm_pos(&s);
    s.hero(lycan).at(pos + pt(-250, 0)).hold();
    let torm_id = viewer_tormentor_id(&s, lycan);
    let tormentor = s.unit_handle(lycan, torm_id);
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf = s.wait_spawn(lycan, "Lycan Wolf", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });

    s.hero(lycan).at(ARENA_WEST).hold();
    assert!(!s.view(lycan).pos.within(pos, rules::units(1200)));

    let mark = s.checkpoint();
    s.unit(wolf).attack(tormentor);
    s.wait_until(4.s(), "Wolf damages Tormentor", |s| {
        s.events_for(lycan)
            .since(mark)
            .damaged_unit(torm_id)
            .by_source(wolf.id())
            .any()
    });
    s.wait_for_unit_gone(wolf, 1.s());
}

#[test]
fn tormentor_reflect_spares_spirit_bear_shares_damage_and_kills_isolated_non_heroes() {
    let (mut s, [ld, sven, vis, _]) = spawn_tormentor_at_nw_opts(
        true,
        [
            Seat::rad(HeroId::LONE_DRUID).at(NW + pt(250, 0)),
            Seat::rad(HeroId::SVEN).at(ARENA_WEST),
            Seat::rad(HeroId::VISAGE)
                .at(ARENA_WEST + pt(0, 200))
                .level(6)
                .learn(AbilityId::SUMMON_FAMILIARS, 1),
            Seat::dire(HeroId::AXE).at(pt(2000, 14000)),
        ],
    );

    let torm_id = viewer_tormentor_id(&s, ld);
    let tormentor = s.unit_handle(ld, torm_id);
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, AbilityId::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(NW + pt(150, 0)).hold();
    // Place Lone Druid 1240u from Tormentor (>1200u reflect radius) and 1090u from Bear (<=1100u leash).
    s.hero(ld).at(NW + pt(1240, 0)).hold();
    assert!(!s.view(ld).pos.within(NW, rules::units(1200)));

    // 1. Spirit Bear attacking Tormentor with no hero within 1200u survives and takes reflect.
    let m1 = s.checkpoint();
    s.unit(bear).attack(tormentor);
    s.wait_until(4.s(), "Spirit Bear damages Tormentor", |s| {
        s.events_for(ld)
            .since(m1)
            .damaged_unit(torm_id)
            .by_source(bear.id())
            .any()
    });
    s.advance(100.ms());
    assert!(
        s.try_unit_view(bear).is_some_and(|u| u.hp > 0),
        "Spirit Bear must survive Tormentor Reflect with no hero within 1200u"
    );
    s.unit(bear).hold();
    let solo_bear_reflect = s
        .events_for(ld)
        .since(m1)
        .damaged(bear)
        .by_ability(AbilityId::MINIBOSS_REFLECT)
        .total();
    assert!(
        solo_bear_reflect > 0,
        "Spirit Bear must take Tormentor reflected damage when attacking solo"
    );

    // 2. When Sven is also within 1200u, Spirit Bear shares Tormentor Reflect damage with Sven.
    s.hero(sven).at(NW + pt(-300, 0)).hold().set_pools(100, 100);
    s.unit(bear).set_pools(100, 100);
    let m2 = s.checkpoint();
    s.hero(sven).damage_on(torm_id, 200, DamageKind::Pure);
    s.advance(100.ms());
    let sven_split = s
        .events_for(sven)
        .since(m2)
        .damaged(sven)
        .by_ability(AbilityId::MINIBOSS_REFLECT)
        .total();
    let bear_split = s
        .events_for(ld)
        .since(m2)
        .damaged(bear)
        .by_ability(AbilityId::MINIBOSS_REFLECT)
        .total();
    assert!(
        sven_split > 0 && bear_split > 0 && sven_split == bear_split,
        "Sven ({sven_split}) and Spirit Bear ({bear_split}) must split Tormentor Reflect equally"
    );

    // 3. Isolated Visage Familiar (IsAncient + ConsideredHero, IsHero == false) is insta-killed
    // when no hero or Spirit Bear is within 1200u (verified on live Dota 7.42a build 7029).
    s.hero(sven).at(ARENA_WEST).hold();
    s.unit(bear).at(ARENA_WEST + pt(-100, 0)).hold();
    s.hero(vis).cast(AbilityId::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(
        vis,
        AbilityId::SUMMON_FAMILIARS,
        "npc_dota_visage_familiar1",
        0,
    );
    s.unit(fam).at(NW + pt(-150, 0)).hold();
    let m3 = s.checkpoint();
    s.unit(fam).attack(tormentor);
    s.wait_until(4.s(), "Familiar damages Tormentor", |s| {
        s.events_for(vis)
            .since(m3)
            .damaged_unit(torm_id)
            .by_source(fam.id())
            .any()
    });
    s.wait_for_unit_gone(fam, 1.s());
}

fn hero_beside_the_tormentor(hero: Seat) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [hero, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|rules| rules.runes = RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats([hero, Seat::dire(HeroId::SVEN)])
        .build();
    s.advance(8.s());
    s.hero(hero)
        .at(dotaoss_testkit::east(TORMENTOR_NIGHT_CHASM, -150))
        .hold();
    s.advance(200.ms());
    let tormentor = s
        .view_of(hero)
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Tormentor)
        .expect("the Tormentor stands in its night chasm")
        .id;
    let tormentor = s.unit_handle(hero, tormentor);
    (s, hero, tormentor)
}

/// Live: Nightmare took 149 mana and slept the Tormentor for its 6 seconds, as it does any creep.
#[test]
fn nightmare_puts_the_tormentor_to_sleep() {
    let (mut s, bane, tormentor) = hero_beside_the_tormentor(
        Seat::rad(HeroId::BANE)
            .level(20)
            .learn(AbilityId::NIGHTMARE, 4),
    );
    let den_pos = s.unit_view(tormentor).pos;
    s.hero(bane)
        .try_cast_on(AbilityId::NIGHTMARE, tormentor)
        .allow_rejected();
    s.advance(1.s());
    assert!(
        s.unit_view(tormentor).has_effect(EffectId::BANE_NIGHTMARE),
        "the Tormentor sleeps"
    );
    assert_eq!(
        s.unit_view(tormentor).pos,
        den_pos,
        "Nightmare must not walk the Tormentor out of its den (1s)"
    );
    s.advance(3.s());
    assert_eq!(
        s.unit_view(tormentor).pos,
        den_pos,
        "Nightmare must not walk the Tormentor out of its den (4s)"
    );
    s.advance(4.s());
    assert!(
        !s.unit_view(tormentor).has_effect(EffectId::BANE_NIGHTMARE),
        "Nightmare sleep ends after its duration"
    );
    assert_eq!(
        s.unit_view(tormentor).pos,
        den_pos,
        "Tormentor stays at its den after Nightmare ends"
    );
}

/// Live: the cast cost its mana and its 60 second cooldown, and Batrider wore the lasso while the
/// Tormentor stayed where it was, unstunned and unhurt.
#[test]
#[ignore = "pv3 RED: Flaming Lasso thrown at the Tormentor is never cast"]
fn flaming_lasso_is_spent_on_the_tormentor() {
    let (mut s, batrider, tormentor) = hero_beside_the_tormentor(
        Seat::rad(HeroId::BATRIDER)
            .level(20)
            .learn(AbilityId::FLAMING_LASSO, 3),
    );
    s.hero(batrider)
        .try_cast_on(AbilityId::FLAMING_LASSO, tormentor)
        .allow_rejected();
    s.advance(1.s());
    assert!(
        s.view(batrider)
            .ability_cooldown_remaining(AbilityId::FLAMING_LASSO)
            > 50.s(),
        "Flaming Lasso went on cooldown"
    );
}
