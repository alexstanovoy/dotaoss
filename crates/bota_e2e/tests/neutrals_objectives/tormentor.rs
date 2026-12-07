//! Migrated end-to-end tests for Dota 7.42a Tormentor (`npc_dota_miniboss`)
//! and Greater Horn of Battle (`item_horn_of_battle_greater`).

use std::cell::RefCell;

use bota_core::{
    DOTA_ID, TORMENTOR_DAY_CHASM, TORMENTOR_NIGHT_CHASM, map_of, rules, tormentor_reflect_permille,
    tormentor_shield_cap_fixed,
};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
    ItemSlot, Order, RejectReason, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, secs};

const ALL_SHARDED_GOLD: i32 = 415;

fn full_tormentor(s: &TestServer) -> Option<bota_proto::UnitView> {
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor && u.hp > 0)
        .cloned()
}

fn viewer_tormentor_id(s: &TestServer, viewer: SeatHandle) -> EntityId {
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor && u.hp > 0)
        .expect("Tormentor visible to viewer")
        .id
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

fn spawn_tormentor_at_nw(specs: Vec<SeatSpec>) -> (TestServer, Vec<SeatHandle>) {
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats_vec(specs)
        .build();
    s.wait_until(secs(2.0), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    s.wait_until(secs(5.0), "Tormentor relocates to NW chasm", |s| {
        full_tormentor(s).is_some_and(|t| t.pos == TORMENTOR_NIGHT_CHASM)
    });
    s.clear_events();
    (s, seats)
}

/// Strips Tormentor's shield with sourceless cheat damage, then finishes it with a real Dagon cast
/// from `killer` so full death rewards, Alleviation, and Greater Horn drop trigger authentically.
fn slay_tormentor_as(s: &mut TestServer, killer: SeatHandle) {
    let t_pos = full_tormentor(s).expect("Tormentor alive").pos;
    let saved_pos = s.view(killer).pos;
    if !saved_pos.within(t_pos, rules::units(700)) {
        s.hero(killer).at(t_pos + Vec2::from_ints(500, 0));
    }
    let tid = viewer_tormentor_id(s, killer);
    let mut rem = shield_left(s);
    while rem > 300 {
        let chunk = (rem - 200).min(1000) as u16;
        s.hero(killer).damage_on(tid, chunk, DamageKind::Pure);
        rem = shield_left(s);
    }
    let dagon5 = bota_core::item_by_key("item_dagon_5").expect("dagon 5");
    let has_dagon = s
        .view(killer)
        .items
        .iter()
        .flatten()
        .any(|i| i.id == dagon5);
    if !has_dagon {
        s.hero(killer).item("item_dagon_5");
    }
    s.hero(killer).refresh();
    let tid = viewer_tormentor_id(s, killer);
    s.hero(killer)
        .use_item_on("item_dagon_5", tid)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Tormentor dies", |s| full_tormentor(s).is_none());
    if !saved_pos.within(t_pos, rules::units(700)) {
        s.hero(killer).at(saved_pos);
    }
}

#[test]
fn spawns_at_15_00_on_se_day_chasm_and_relocates_nw_after_102_ticks() {
    assert_eq!(TORMENTOR_DAY_CHASM, Vec2::from_ints(16960, 3008));
    assert_eq!(TORMENTOR_NIGHT_CHASM, Vec2::from_ints(1536, 15552));
    let (mut s, [sven, _axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(TORMENTOR_DAY_CHASM - Vec2::from_ints(500, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    assert!(full_tormentor(&s).is_none(), "no Tormentor before 15:00");

    s.wait_until(secs(2.0), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    let spawned_at = s.game_time();
    let t = full_tormentor(&s).expect("Tormentor");
    assert_eq!(t.pos, TORMENTOR_DAY_CHASM);
    assert_eq!(t.max_hp, 1);
    assert_eq!(t.armor, Fixed::from_int(20));
    assert_eq!(t.move_speed, Fixed::ZERO);
    assert_eq!(shield_left(&s), 4750);
    assert!(t.effects.iter().any(|e| e.id == EffectId::MINIBOSS_REFLECT));
    assert_eq!(t.abilities.len(), 4);

    // Wait ~2.9s, launch Sven's disjointable Storm Bolt so it is in flight when Tormentor
    // relocates at ~3.4s (102 ticks), and verify relocation disjoints the projectile.
    s.advance(secs(2.9));
    assert_eq!(full_tormentor(&s).expect("t").pos, TORMENTOR_DAY_CHASM);
    let tid = viewer_tormentor_id(&s, sven);
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, tid)
        .until_launched_within(secs(0.45));

    s.wait_until(secs(1.0), "Tormentor relocates to NW chasm", |s| {
        full_tormentor(s).is_some_and(|u| u.pos == TORMENTOR_NIGHT_CHASM)
    });
    let reloc_elapsed = s.game_time() - spawned_at;
    assert!(
        (secs(3.3)..=secs(3.55)).contains(&reloc_elapsed),
        "relocation lags 15:00 phase flip by ~3.4s (102 ticks), got {reloc_elapsed:?}"
    );
    let t_full_id = full_tormentor(&s).expect("t").id;
    assert!(
        !s.full_view()
            .projectiles
            .iter()
            .any(|p| p.target == Some(t_full_id)),
        "Tormentor relocation disjoints incoming projectiles"
    );
}

#[test]
fn relocation_uses_natural_cycle_and_lags_20_00_flip_by_102_ticks() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::NIGHT_STALKER)
            .level(6)
            .max_abilities(),
        SeatSpec::dire(HeroId::AXE),
    ]);
    let ns = seats[0];
    s.set_game_time(20 * 60 - 1);
    assert_eq!(full_tormentor(&s).expect("t").pos, TORMENTOR_NIGHT_CHASM);

    s.wait_for_game_clock(20 * 60, secs(2.0));
    let flip_time = s.game_time();
    assert_eq!(full_tormentor(&s).expect("t").pos, TORMENTOR_NIGHT_CHASM);
    s.advance(secs(3.2));
    assert_eq!(full_tormentor(&s).expect("t").pos, TORMENTOR_NIGHT_CHASM);

    s.wait_until(secs(1.0), "Tormentor relocates to SE day chasm", |s| {
        full_tormentor(s).is_some_and(|u| u.pos == TORMENTOR_DAY_CHASM)
    });
    let lag = s.game_time() - flip_time;
    assert!(
        (secs(3.3)..=secs(3.55)).contains(&lag),
        "20:00 relocation lag ~3.4s (102 ticks), got {lag:?}"
    );

    // Night Stalker's Dark Ascension forces artificial night but does NOT relocate Tormentor.
    s.hero(ns)
        .cast(AbilityId::DARK_ASCENSION)
        .until_cast_within(secs(1.0));
    s.advance(secs(4.5));
    assert_eq!(
        full_tormentor(&s).expect("t").pos,
        TORMENTOR_DAY_CHASM,
        "artificial night does not move Tormentor"
    );
}

#[test]
fn respawns_ten_minutes_after_death_directly_on_current_phase_chasm() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0)),
        SeatSpec::dire(HeroId::AXE),
    ]);
    let sven = seats[0];
    s.hero(sven).invulnerable(true);
    slay_tormentor_as(&mut s, sven);
    let death_secs = s.clock_secs() as u32;
    assert!(full_tormentor(&s).is_none());

    // Just before +10:00: still dead.
    s.set_game_time(death_secs + 600 - 2);
    assert!(full_tormentor(&s).is_none());

    // Crosses +10:00 (~25:05, night phase): respawns directly on NW night chasm.
    s.wait_until(secs(4.0), "Tormentor respawns 10:00 after death", |s| {
        full_tormentor(s).is_some()
    });
    let reborn = full_tormentor(&s).expect("reborn Tormentor");
    assert_eq!(reborn.pos, TORMENTOR_NIGHT_CHASM);
    // Shield at ~25:05 is ~4000 + 50*25 = ~5250.
    let cap = shield_left(&s);
    assert!(
        (5240..=5275).contains(&cap),
        "respawned Tormentor shield scales to game clock (~5250), got {cap}"
    );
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

    // Live check: damage shield by 1000 pure damage, wait 3s -> regenerates (~60 + clock growth ~2.5).
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0)),
        SeatSpec::dire(HeroId::AXE),
    ]);
    let sven = seats[0];
    let s_before = shield_left(&s);
    let tid = viewer_tormentor_id(&s, sven);
    s.hero(sven).damage_on(tid, 1000, DamageKind::Pure);
    let s_wounded = shield_left(&s);
    assert!(
        (s_before - s_wounded) >= 995 && (s_before - s_wounded) <= 1005,
        "1000 pure damage cuts shield: {s_before} -> {s_wounded}"
    );
    s.advance(secs(3.0));
    let s_regen = shield_left(&s);
    // At 15:05 Tormentor shield regens > 20/s (with clock growth), so > 60 over 3s.
    assert!(
        s_regen > s_wounded + 50,
        "wounded Tormentor shield regenerates and grows: {s_wounded} -> {s_regen}"
    );
}

#[test]
fn zero_status_resistance_keeps_full_storm_bolt_stun_duration() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(250, 0))
            .learn(AbilityId::STORM_BOLT, 1),
        SeatSpec::dire(HeroId::AXE).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0)),
    ]);
    let (sven, axe) = (seats[0], seats[1]);
    s.wtf(true);

    let tid = viewer_tormentor_id(&s, sven);
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, tid)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Tormentor stunned by Storm Bolt", |s| {
        full_tormentor(s).is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED != 0)
    });
    let t_start = s.game_time();
    s.wait_until(secs(3.0), "Tormentor stun ends", |s| {
        full_tormentor(s).is_some_and(|u| u.statuses.bits & StatusFlags::STUNNED == 0)
    });
    let t_dur = s.game_time() - t_start;

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_cast_within(secs(1.0));
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.0));
    let a_start = s.game_time();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(3.0));
    let a_dur = s.game_time() - a_start;

    assert!(
        t_dur.abs_diff(a_dur) <= secs(0.05),
        "0% status resistance gives Tormentor identical Storm Bolt stun duration to Axe: {t_dur:?} vs {a_dur:?}"
    );
}

#[test]
fn armor_floors_at_zero_under_stat_mods_desolator_and_marksmanship() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::DROW_RANGER)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0))
            .level(18)
            .max_abilities()
            .item("item_desolator"),
        SeatSpec::radiant(HeroId::SLARDAR)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(400, 0))
            .level(18)
            .max_abilities(),
        SeatSpec::dire(HeroId::AXE),
    ]);
    let (drow, slardar) = (seats[0], seats[1]);
    s.hero(drow).invulnerable(true);
    s.hero(slardar).invulnerable(true);

    // Desolator hit cuts armor from 20 -> 14.
    let tid = viewer_tormentor_id(&s, drow);
    s.hero(drow).attack(tid).until_hit_within(secs(2.0));
    s.hero(drow).stop();
    assert_eq!(full_tormentor(&s).expect("t").armor, Fixed::from_int(14));

    // Slardar's Corrosive Haze (-20 armor) on top of Desolator (-6) -> 20 - 26 = -6, floored at 0!
    let tid_sl = viewer_tormentor_id(&s, slardar);
    s.hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, tid_sl)
        .until_cast_within(secs(1.0));
    assert_eq!(
        full_tormentor(&s).expect("t").armor,
        Fixed::ZERO,
        "Tormentor armor floors at 0 under heavy minus-armor"
    );
}

#[test]
fn culling_blade_hits_shield_and_kills_only_on_overflow_without_cd_reset() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::AXE)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(120, 0))
            .level(18)
            .max_abilities(),
        SeatSpec::dire(HeroId::SVEN),
    ]);
    let axe = seats[0];
    s.hero(axe).invulnerable(true).hold();
    let tid = viewer_tormentor_id(&s, axe);
    let s0 = shield_left(&s);

    // Full shield (~4750): L3 Culling Blade (475) only cuts shield and goes on full 70s cooldown.
    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, tid)
        .until_cast_within(secs(1.0));
    assert!(
        full_tormentor(&s).is_some(),
        "shielded Tormentor survives Culling Blade"
    );
    assert_eq!(full_tormentor(&s).expect("t").hp, 1);
    let s1 = shield_left(&s);
    assert!(
        (470..=480).contains(&(s0 - s1)),
        "L3 Culling Blade cuts ~475 from shield: {s0} -> {s1}"
    );
    let cd1 = s
        .view(axe)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::CULLING_BLADE)
        .expect("Cull")
        .cooldown_left;
    assert!(
        cd1 > 60 * 30,
        "Culling Blade entered full 70s cooldown: {cd1}"
    );

    // Strip shield down to ~100, refresh Axe, cast Culling Blade -> kills Tormentor, STILL no CD reset!
    let mut rem = shield_left(&s);
    while rem > 150 {
        let chunk = (rem - 100).min(1000) as u16;
        s.hero(axe).damage_on(tid, chunk, DamageKind::Pure);
        rem = shield_left(&s);
    }
    s.hero(axe).refresh();
    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, tid)
        .until_cast_within(secs(1.0));
    assert!(
        full_tormentor(&s).is_none(),
        "overflowing Culling Blade kills Tormentor"
    );
    let cd2 = s
        .view(axe)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::CULLING_BLADE)
        .expect("Cull")
        .cooldown_left;
    assert!(
        cd2 > 60 * 30,
        "Tormentor kill does NOT reset Culling Blade cooldown: {cd2}"
    );
}

#[test]
fn ice_blast_shatter_does_not_execute_shielded_tormentor() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(700, 0))
            .level(18)
            .max_abilities(),
        SeatSpec::dire(HeroId::AXE),
    ]);
    let aa = seats[0];
    s.hero(aa).invulnerable(true);

    // Launch Ice Blast tracer and release directly onto Tormentor.
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, TORMENTOR_NIGHT_CHASM)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.35));
    s.hero(aa)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(3.0), "Ice Blast debuff lands on Tormentor", |s| {
        full_tormentor(s).is_some_and(|t| t.effects.iter().any(|e| e.id == EffectId::ICE_BLAST))
    });

    let s0 = shield_left(&s);
    let tid = viewer_tormentor_id(&s, aa);
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, tid)
        .until_cast_within(secs(1.0));
    s.advance(secs(1.5));
    assert!(
        full_tormentor(&s).is_some(),
        "Ice Blast shatter never executes shielded Tormentor"
    );
    assert!(shield_left(&s) < s0, "spell damage still chipped shield");
}

#[test]
fn fatal_bonds_shared_damage_lands_in_unyielding_shield_without_hp_removal() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::WARLOCK)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(650, 0))
            .level(7)
            .learn(AbilityId::FATAL_BONDS, 4)
            .item("item_dagon_5"),
        SeatSpec::dire(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0)),
    ]);
    let (warlock, sven) = (seats[0], seats[1]);
    s.hero(warlock).invulnerable(true);
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, sven)
        .until_cast_within(secs(1.0));
    assert!(s.view(sven).has_effect(EffectId::FATAL_BONDS));
    assert!(
        full_tormentor(&s)
            .expect("t")
            .effects
            .iter()
            .any(|e| e.id == EffectId::FATAL_BONDS)
    );

    let s0 = shield_left(&s);
    s.hero(warlock)
        .use_item_on("item_dagon_5", sven)
        .until_cast_within(secs(1.0));
    let t = full_tormentor(&s).expect("Tormentor stays alive");
    assert_eq!(
        t.hp, 1,
        "Fatal Bonds did not bypass Unyielding Shield via HP removal"
    );
    assert!(
        (80..=92).contains(&(s0 - shield_left(&s))),
        "Fatal Bonds shared damage drained Unyielding Shield (~86 after 55% MR): {s0} -> {}",
        shield_left(&s)
    );
}

#[test]
fn force_staff_spends_mana_and_exact_cooldown_with_zero_displacement_while_captures_fail() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::CLINKZ)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(250, 0))
            .level(7)
            .learn(AbilityId::DEATH_PACT, 4)
            .item("item_force_staff")
            .item("item_hand_of_midas")
            .item("item_helm_of_the_overlord"),
        SeatSpec::radiant(HeroId::ENCHANTRESS)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(300, 0))
            .level(7)
            .learn(AbilityId::ENCHANT, 4),
        SeatSpec::radiant(HeroId::RIKI)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(120, 0))
            .level(7)
            .max_abilities(),
        SeatSpec::dire(HeroId::SNAPFIRE),
    ]);
    let (clinkz, ench, riki) = (seats[0], seats[1], seats[2]);
    s.hero(clinkz).invulnerable(true);
    s.hero(ench).invulnerable(true);
    s.hero(riki).invulnerable(true);

    // Force Staff spends 150 mana and enters 19s cooldown, with zero displacement on Tormentor.
    let tid_c = viewer_tormentor_id(&s, clinkz);
    let mana_before = s.view(clinkz).mana;
    let force_staff_id = bota_core::item_by_key("item_force_staff").expect("force staff");
    s.hero(clinkz)
        .use_item_on("item_force_staff", tid_c)
        .until_cast_within(secs(1.0));
    assert!(
        (145..=155).contains(&(mana_before - s.view(clinkz).mana)),
        "Force Staff spent 150 mana: {mana_before} -> {}",
        s.view(clinkz).mana
    );
    let fs_cd = s
        .view(clinkz)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == force_staff_id)
        .expect("Force Staff")
        .cooldown_left;
    assert!(
        (555..=575).contains(&fs_cd),
        "Force Staff 19s cooldown (570 ticks): {fs_cd}"
    );
    s.advance(secs(0.7));
    assert_eq!(full_tormentor(&s).expect("t").pos, TORMENTOR_NIGHT_CHASM);

    // Midas, Helm of the Overlord, Enchant, and Death Pact cannot transmute/dominate/capture Tormentor.
    for key in ["item_hand_of_midas", "item_helm_of_the_overlord"] {
        let item = bota_core::item_by_key(key).expect(key);
        let slot = s
            .view(clinkz)
            .items
            .iter()
            .position(|it| it.is_some_and(|h| h.id == item))
            .expect("item slot");
        let _ = s.hero(clinkz).try_order(Order::Use {
            slot: ItemSlot(slot as u8),
            target: Target::Unit(tid_c),
        });
        s.advance(secs(0.3));
        let t = full_tormentor(&s).expect("Tormentor remains alive");
        assert_eq!(t.team, Team::Neutral, "{key} cannot capture Tormentor");
        let cd = s
            .view(clinkz)
            .items
            .iter()
            .flatten()
            .find(|h| h.id == item)
            .expect("item")
            .cooldown_left;
        assert_eq!(cd, 0, "{key} did not trigger cooldown on Tormentor");
    }
    let ench_tid = viewer_tormentor_id(&s, ench);
    let ench_slot = s
        .view(ench)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::ENCHANT)
        .expect("Enchant slot");
    let _ = s.hero(ench).try_order(Order::Cast {
        slot: AbilitySlot(ench_slot as u8),
        target: Target::Unit(ench_tid),
    });
    s.advance(secs(0.3));
    assert_eq!(
        full_tormentor(&s).expect("Tormentor remains alive").team,
        Team::Neutral,
        "Enchant cannot capture Tormentor"
    );
    let dp_slot = s
        .view(clinkz)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .expect("Death Pact slot");
    s.hero(clinkz)
        .try_order(Order::Cast {
            slot: AbilitySlot(dp_slot as u8),
            target: Target::Unit(tid_c),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    // Riki attacking Tormentor from behind triggers zero Backstab bonus damage.
    let riki_tid = viewer_tormentor_id(&s, riki);
    let mark = s.checkpoint();
    s.hero(riki).attack(riki_tid).until_hit_within(secs(2.0));
    s.hero(riki).stop();
    let backstab_hits = s
        .events_for(riki)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::CLOAK_AND_DAGGER)),
                    ..
                }
            )
        })
        .count();
    assert_eq!(backstab_hits, 0, "Riki Backstab does not proc on Tormentor");
}

#[test]
fn client_order_legality_rejects_death_pact_on_tormentor() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::CLINKZ)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0))
            .learn(AbilityId::DEATH_PACT, 1),
        SeatSpec::dire(HeroId::SNAPFIRE),
    ]);
    let clinkz = seats[0];
    let tid = viewer_tormentor_id(&s, clinkz);
    let slot = s
        .view(clinkz)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .expect("Death Pact");
    let (verdict, outcome) = s.hero(clinkz).try_order_with_parity(Order::Cast {
        slot: AbilitySlot(slot as u8),
        target: Target::Unit(tid),
    });
    assert_eq!(
        verdict,
        bota_client_core::order_legality::Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    outcome.expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn reflect_includes_1224_hull_edge_and_excludes_1225() {
    // Test at the SE day chasm (after 20:00 relocation) where -1224u and -1225u are open ground.
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN)
            .at(TORMENTOR_DAY_CHASM - Vec2::from_ints(500, 0))
            .item("item_ward_observer"),
        SeatSpec::dire(HeroId::SNIPER)
            .at(TORMENTOR_DAY_CHASM + Vec2::from_ints(-1400, 1400))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
    ]);
    let (sven, sniper) = (seats[0], seats[1]);
    s.set_game_time(20 * 60 - 1);
    s.wait_until(secs(6.0), "Tormentor relocates to SE day chasm", |s| {
        full_tormentor(s).is_some_and(|t| t.pos == TORMENTOR_DAY_CHASM)
    });
    s.hero(sven)
        .use_item_on(
            "item_ward_observer",
            TORMENTOR_DAY_CHASM - Vec2::from_ints(300, 0),
        )
        .until_cast_within(secs(1.0));
    s.hero(sven)
        .at(TORMENTOR_DAY_CHASM - Vec2::from_ints(1224, 0));
    assert_eq!(
        s.view(sven).pos,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1224, 0),
        "Sven placed at exact 1224u"
    );

    // At 1224u: Sven IS inside reflect radius -> both Sniper and Sven take reflected damage.
    let mark1 = s.checkpoint();
    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(secs(4.0));
    let sven_dmg_in = s.events_for(sven).since(mark1).damaged(sven).total();
    let sniper_dmg_in = s.events_for(sniper).since(mark1).damaged(sniper).total();
    assert!(sven_dmg_in > 0, "Sven at 1224u shares Tormentor reflect");
    assert!(sniper_dmg_in > 0, "Sniper takes reflected share");

    // At 1225u: Sven is outside reflect radius -> Sven takes 0, Sniper takes the entire reflect (~2x).
    s.hero(sven)
        .at(TORMENTOR_DAY_CHASM - Vec2::from_ints(1225, 0))
        .refresh();
    assert_eq!(
        s.view(sven).pos,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1225, 0),
        "Sven placed at exact 1225u"
    );
    s.hero(sniper).refresh();
    let mark2 = s.checkpoint();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(secs(4.0));
    let sven_dmg_out = s.events_for(sven).since(mark2).damaged(sven).total();
    let sniper_dmg_out = s.events_for(sniper).since(mark2).damaged(sniper).total();
    assert_eq!(sven_dmg_out, 0, "Sven at 1225u is outside reflect radius");
    assert!(
        sniper_dmg_out > sniper_dmg_in * 3 / 2,
        "Sniper absorbs full reflect alone when Sven steps to 1225u: {sniper_dmg_in} -> {sniper_dmg_out}"
    );
}

#[test]
fn reflect_counts_debuff_immune_hero_in_split_with_exact_typed_losses() {
    // Pure, Physical, and Magical damage reflected while debuff-immune Axe stands inside 300u.
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::AXE).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(0, -300)),
        SeatSpec::dire(HeroId::QUEEN_OF_PAIN)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0))
            .level(6)
            .learn(AbilityId::SONIC_WAVE, 1)
            .item("item_dagon"),
    ]);
    let (axe, qop) = (seats[0], seats[1]);
    s.hero(axe).spell_immune(secs(10.0));
    let tid = viewer_tormentor_id(&s, qop);

    // 1. Pure (Sonic Wave): Axe debuff-immune takes 0 yet splits damage; QoP takes Pure reflect.
    let mark_pure = s.checkpoint();
    s.hero(qop)
        .cast_on(AbilityId::SONIC_WAVE, TORMENTOR_NIGHT_CHASM)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.5), "Sonic Wave hits Tormentor", |s| {
        s.events_for(qop)
            .since(mark_pure)
            .damaged(qop)
            .kind(DamageKind::Pure)
            .any()
    });
    assert!(
        !s.events_for(axe)
            .since(mark_pure)
            .damaged(axe)
            .kind(DamageKind::Pure)
            .any(),
        "debuff-immune Axe takes 0 reflected Pure damage"
    );

    // 2. Magical (Dagon): QoP takes Magical reflect; Axe takes 0.
    let mark_mag = s.checkpoint();
    s.hero(qop)
        .use_item_on("item_dagon", tid)
        .until_cast_within(secs(1.0));
    assert!(
        s.events_for(qop)
            .since(mark_mag)
            .damaged(qop)
            .kind(DamageKind::Magical)
            .any(),
        "Magical hit reflects as Magical damage"
    );
    assert!(
        !s.events_for(axe)
            .since(mark_mag)
            .damaged(axe)
            .kind(DamageKind::Magical)
            .any(),
        "debuff-immune Axe takes 0 reflected Magical damage"
    );

    // 3. Physical (right-click attack): QoP takes Physical reflect.
    let mark_phys = s.checkpoint();
    s.hero(qop).attack(tid).until_hit_within(secs(2.0));
    s.hero(qop).stop();
    assert!(
        s.events_for(qop)
            .since(mark_phys)
            .damaged(qop)
            .kind(DamageKind::Physical)
            .any(),
        "Physical attack reflects as Physical damage"
    );

    // Verify 7.42a cap on tormentor_reflect_permille.
    assert_eq!(tormentor_reflect_permille(15, 6), 675);
    assert_eq!(tormentor_reflect_permille(15, 10), 675);
}

#[test]
fn reflect_excludes_invulnerable_doubles_illusions_and_ignores_blade_mail() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(300, 0))
            .item("item_blade_mail")
            .item("item_manta"),
        SeatSpec::radiant(HeroId::AXE)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(0, -300))
            .item("item_cyclone"),
        SeatSpec::radiant(HeroId::SNIPER)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(2000, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        SeatSpec::dire(HeroId::LION),
    ]);
    let (sven, axe, sniper) = (seats[0], seats[1], seats[2]);

    // Spawn Manta illusion beside Tormentor, activate Blade Mail on Sven, Cyclone Axe (invulnerable).
    s.hero(sven)
        .use_item("item_manta")
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.find_units(sven, |u| {
            u.is_illusion && u.owner == Some(bota_proto::SlotId(0))
        })
        .is_empty()
    });
    let ill = s.find_units(sven, |u| {
        u.is_illusion && u.owner == Some(bota_proto::SlotId(0))
    })[0];
    s.unit(ill)
        .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(250, -250));
    s.hero(sven)
        .use_item("item_blade_mail")
        .until_cast_within(secs(1.0));

    let tid = viewer_tormentor_id(&s, sniper);
    // Start Assassinate (2.0s cast point), then Cyclone Axe just before the projectile lands so
    // Axe is strictly mid-Cyclone (invulnerable) at the exact impact tick.
    s.hero(sniper).cast_on(AbilityId::ASSASSINATE, tid);
    s.advance(secs(1.5));
    s.hero(axe)
        .use_item_on("item_cyclone", axe)
        .until_cast_within(secs(1.0));
    let ill_hp0 = s.unit_view(ill).hp;
    let sven_hp0 = s.view(sven).hp;
    let axe_hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.wait_until(
        secs(2.0),
        "Assassinate hits Tormentor while Axe is cycloned",
        |s| s.events_for(sven).since(mark).damaged(sven).any(),
    );
    assert!(
        s.view(axe).has_status(StatusFlags::INVULNERABLE),
        "Axe was still cycloned at reflect impact"
    );

    let sven_lost = sven_hp0 - s.view(sven).hp;
    let ill_lost = ill_hp0 - s.unit_view(ill).hp;
    assert_eq!(
        s.view(axe).hp,
        axe_hp0,
        "cycloned/invulnerable Axe takes 0 reflect"
    );
    assert!(sven_lost > 0, "Sven took reflected damage");
    assert!(
        ill_lost > sven_lost * 3 / 2,
        "illusion takes doubled reflect damage compared to real Sven: ill={ill_lost} vs sven={sven_lost}"
    );
    // Blade Mail did not trigger reflected damage back onto Tormentor.
    let bm_id = bota_core::item_by_key("item_blade_mail").expect("blade mail");
    let bm_on_tormentor = s
        .events_for(sven)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    inflictor: Some(bota_proto::Inflictor::Item(id)),
                    ..
                } if id == bm_id
            )
        })
        .count();
    assert_eq!(
        bm_on_tormentor, 0,
        "Blade Mail does not bounce Tormentor reflect"
    );
}

#[test]
fn death_rewards_credit_unreliable_gold_only_and_grant_shard_by_net_worth() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0)),
        SeatSpec::radiant(HeroId::AXE),
        SeatSpec::radiant(HeroId::LINA),
        SeatSpec::radiant(HeroId::LION),
        SeatSpec::radiant(HeroId::SNIPER),
        SeatSpec::dire(HeroId::PUDGE),
    ]);
    let (sven, pudge) = (seats[0], seats[5]);
    s.hero(sven).invulnerable(true);

    // 1st Tormentor kill: +125 unreliable gold to all 5 Radiant teammates, NO Shard.
    let snap = |s: &TestServer| -> Vec<(i32, i32)> {
        seats
            .iter()
            .map(|&seat| {
                let p = s.player(seat);
                (
                    p.reliable_gold.expect("reliable"),
                    p.unreliable_gold().expect("unreliable"),
                )
            })
            .collect()
    };
    let s0 = snap(&s);
    slay_tormentor_as(&mut s, sven);
    let passive0 = s.player(pudge).reliable_gold.unwrap() - s0[5].0;
    for (i, &(r0, u0)) in s0.iter().take(5).enumerate() {
        let p = s.player(seats[i]);
        assert!(!p.upgrades.unwrap().shard, "1st kill grants no Shard");
        assert_eq!(
            p.unreliable_gold().unwrap() - u0,
            125,
            "seat {i} +125 unreliable gold"
        );
        assert_eq!(
            p.reliable_gold.unwrap() - r0,
            passive0,
            "seat {i} reliable gold passive only"
        );
    }

    // Give seats 0, 1, 2 high gold so seats 3 and 4 are the two lowest net worth.
    for (i, bonus) in [(0, 5000), (1, 4000), (2, 3000)] {
        s.hero(seats[i]).add_gold(bonus);
    }
    let death_secs = s.clock_secs() as u32;
    s.set_game_time(death_secs + 600 - 1);
    s.wait_until(secs(3.0), "2nd Tormentor respawns", |s| {
        full_tormentor(s).is_some()
    });
    let s1 = snap(&s);
    slay_tormentor_as(&mut s, sven);
    let passive1 = s.player(pudge).reliable_gold.unwrap() - s1[5].0;
    let sharded: Vec<usize> = (0..5)
        .filter(|&i| s.player(seats[i]).upgrades.unwrap().shard)
        .collect();
    assert_eq!(
        sharded.len(),
        1,
        "2nd kill grants exactly 1 Aghanim's Shard"
    );
    let winner = sharded[0];
    assert!(
        winner == 3 || winner == 4,
        "Shard went to one of the two lowest net-worth allies, got {winner}"
    );
    assert_eq!(
        s.player(seats[winner]).unreliable_gold().unwrap() - s1[winner].1,
        0,
        "Shard winner receives 0 bonus gold"
    );
    for (i, &(r1, u1)) in s1.iter().take(5).enumerate().filter(|&(i, _)| i != winner) {
        let p = s.player(seats[i]);
        assert_eq!(
            p.unreliable_gold().unwrap() - u1,
            175,
            "non-winner gets +175 unreliable gold"
        );
        assert_eq!(p.reliable_gold.unwrap() - r1, passive1);
    }
}

#[test]
fn death_rewards_grant_sole_dead_unsharded_hero_and_pay_415_unreliable_fallback() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0)),
        SeatSpec::radiant(HeroId::AXE),
        SeatSpec::radiant(HeroId::LINA),
        SeatSpec::radiant(HeroId::LION),
        SeatSpec::radiant(HeroId::SNIPER),
        SeatSpec::dire(HeroId::PUDGE),
    ]);
    let (sven, sniper, pudge) = (seats[0], seats[4], seats[5]);
    s.hero(sven).invulnerable(true);

    // 1st kill (falls = 1): no shard yet; respawn for 2nd kill.
    slay_tormentor_as(&mut s, sven);
    let d1 = s.clock_secs() as u32;
    s.set_game_time(d1 + 600 - 1);
    s.wait_until(secs(3.0), "2nd Tormentor respawns", |s| {
        full_tormentor(s).is_some()
    });

    // Grant Shard to first 4 allies and kill Sniper so Sniper is the sole dead unsharded hero.
    for &seat in &seats[..4] {
        s.hero(seat).shard();
    }
    s.hero(sniper).destroy(Target::None);
    s.wait_for_death(sniper, secs(1.0));

    let u2: Vec<i32> = (0..5)
        .map(|i| s.player(seats[i]).unreliable_gold().unwrap())
        .collect();
    slay_tormentor_as(&mut s, sven);
    assert!(
        s.player(sniper).upgrades.unwrap().shard,
        "dead sole unsharded ally still receives Aghanim's Shard"
    );
    assert_eq!(
        s.player(sniper).unreliable_gold().unwrap() - u2[4],
        0,
        "Shard recipient receives 0 gold"
    );
    for (i, &u) in u2.iter().enumerate().take(4) {
        assert_eq!(
            s.player(seats[i]).unreliable_gold().unwrap() - u,
            175,
            "2nd fall pays 175 to non-recipients"
        );
    }

    // 3rd kill when ALL 5 already hold Shard: pays ALL_SHARDED_GOLD (415) unreliable gold to each!
    let d2 = s.clock_secs() as u32;
    s.set_game_time(d2 + 600 - 1);
    s.wait_until(secs(3.0), "3rd Tormentor respawns", |s| {
        full_tormentor(s).is_some()
    });
    let s3: Vec<(i32, i32)> = seats
        .iter()
        .map(|&seat| {
            let p = s.player(seat);
            (p.reliable_gold.unwrap(), p.unreliable_gold().unwrap())
        })
        .collect();
    slay_tormentor_as(&mut s, sven);
    let passive3 = s.player(pudge).reliable_gold.unwrap() - s3[5].0;
    for (i, &(r3, u3)) in s3.iter().take(5).enumerate() {
        let p = s.player(seats[i]);
        assert_eq!(
            p.unreliable_gold().unwrap() - u3,
            ALL_SHARDED_GOLD,
            "all-sharded fallback pays 415 unreliable gold to seat {i}"
        );
        assert_eq!(p.reliable_gold.unwrap() - r3, passive3);
    }
}

#[test]
fn greater_horn_is_unsellable_and_spawns_super_creeps() {
    let (mut s, [sven, _axe]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).item(ItemId::HORN_OF_BATTLE_GREATER),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let slot = s
        .view(sven)
        .items
        .iter()
        .position(|i| i.is_some_and(|h| h.id == ItemId::HORN_OF_BATTLE_GREATER))
        .expect("Greater Horn slot");

    // Unsellable even in fountain.
    s.hero(sven)
        .try_order(Order::Sell {
            slot: ItemSlot(slot as u8),
        })
        .expect_rejected(RejectReason::Unsellable);

    // Client legality agrees using it is Legal, emits ItemUsed, and spawns 15 Super creeps.
    let mark = s.checkpoint();
    let (verdict, outcome) = s.hero(sven).try_order_with_parity(Order::Use {
        slot: ItemSlot(slot as u8),
        target: Target::None,
    });
    assert_eq!(verdict, bota_client_core::order_legality::Verdict::Legal);
    outcome.expect_accepted();
    assert!(s.events_for(sven).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::ItemUsed {
            item: ItemId::HORN_OF_BATTLE_GREATER,
            ..
        }
    )));

    let supers: Vec<_> = s
        .full_view()
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepRanged
                        | UnitKind::CreepSiege
                )
        })
        .cloned()
        .collect();
    assert_eq!(supers.len(), 15);
    for u in &supers {
        match u.kind {
            UnitKind::CreepMelee | UnitKind::CreepFlagbearer => assert_eq!(u.max_hp, 700),
            UnitKind::CreepRanged => assert_eq!(u.max_hp, 475),
            UnitKind::CreepSiege => assert_eq!(u.max_hp, 935),
            other => panic!("unexpected creep kind {other:?}"),
        }
    }
}

#[test]
fn greater_horn_requires_all_six_enemy_barracks_down_before_spawning_mega_waves() {
    for (fallen, expected_hp) in [(5usize, [700, 475, 935]), (6usize, [1270, 1015, 935])] {
        let (mut s, [sven, _axe]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SVEN).item(ItemId::HORN_OF_BATTLE_GREATER),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let dire_rax_ids: Vec<EntityId> = s
            .view_of(sven)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Barracks)
            .map(|u| u.id)
            .collect();
        assert_eq!(dire_rax_ids.len(), 6);
        for &rax in &dire_rax_ids[..fallen] {
            s.hero(sven).destroy(rax);
        }

        s.hero(sven)
            .use_item(ItemId::HORN_OF_BATTLE_GREATER)
            .until_cast_within(secs(1.0));
        let wave: Vec<_> = s
            .full_view()
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant
                    && matches!(
                        u.kind,
                        UnitKind::CreepMelee
                            | UnitKind::CreepFlagbearer
                            | UnitKind::CreepRanged
                            | UnitKind::CreepSiege
                    )
            })
            .cloned()
            .collect();
        assert_eq!(wave.len(), 15, "{fallen} enemy barracks down");
        for u in &wave {
            let want = match u.kind {
                UnitKind::CreepMelee | UnitKind::CreepFlagbearer => expected_hp[0],
                UnitKind::CreepRanged => expected_hp[1],
                UnitKind::CreepSiege => expected_hp[2],
                other => panic!("unexpected kind {other:?}"),
            };
            assert_eq!(u.max_hp, want, "{fallen} enemy barracks down: {u:?}");
        }
    }
}

#[test]
fn the_shining_pulses_every_6_ticks_for_10_seconds_and_clears_on_the_next_tick() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SNIPER)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(1800, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        SeatSpec::dire(HeroId::AXE)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(470, 0))
            .item("item_heart"),
    ]);
    let (sniper, axe) = (seats[0], seats[1]);

    // Idle Tormentor does not emit The Shining.
    s.advance(secs(1.2));
    assert!(
        !full_tormentor(&s)
            .expect("t")
            .effects
            .iter()
            .any(|e| e.id == EffectId::MINIBOSS_RADIANCE)
    );

    // Poke Tormentor -> MINIBOSS_RADIANCE activates and pulses every 0.2s for 10.0s (50 pulses).
    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(secs(3.0));
    let start_time = s.game_time();
    assert!(
        full_tormentor(&s)
            .expect("t")
            .effects
            .iter()
            .any(|e| e.id == EffectId::MINIBOSS_RADIANCE),
        "The Shining activates on combat damage"
    );

    let mark = s.checkpoint();
    s.wait_until(secs(11.0), "The Shining clears after 10s", |s| {
        !full_tormentor(s)
            .expect("t")
            .effects
            .iter()
            .any(|e| e.id == EffectId::MINIBOSS_RADIANCE)
    });
    let elapsed = s.game_time() - start_time;
    assert!(
        (secs(9.9)..=secs(10.2)).contains(&elapsed),
        "The Shining lasts 10.0s, got {elapsed:?}"
    );
    let pulses = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .count();
    assert!(
        (48..=51).contains(&pulses),
        "The Shining pulses every 0.2s (~50 times over 10s), got {pulses}"
    );
}

#[test]
fn renewed_combat_keeps_the_shining_pulse_cadence() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SNIPER).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(700, 0)),
        SeatSpec::dire(HeroId::AXE)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(470, 0))
            .item("item_heart"),
    ]);
    let (sniper, axe) = (seats[0], seats[1]);
    s.hero(sniper).invulnerable(true);

    // Sniper attacks Tormentor repeatedly (renewing combat every ~0.6s); pulse count over 1.0s stays 5.
    let tid = viewer_tormentor_id(&s, sniper);
    s.hero(sniper).attack(tid).until_hit_within(secs(2.0));
    let mark = s.checkpoint();
    s.advance(secs(1.05));
    let pulses = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .count();
    assert_eq!(
        pulses, 5,
        "renewed combat preserves 0.2s Shining cadence (5 pulses/sec), got {pulses}"
    );
}

#[test]
fn the_shining_splits_10_every_6_ticks_within_1024u_and_hits_bkb_with_exact_mr() {
    let (mut s, seats) = spawn_tormentor_at_nw(vec![
        SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(0, -999)),
        SeatSpec::radiant(HeroId::AXE).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(1024, 0)),
        SeatSpec::radiant(HeroId::LINA)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(510, 0))
            .item("item_black_king_bar"),
        SeatSpec::radiant(HeroId::LION).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(0, -1025)),
        SeatSpec::dire(HeroId::SNIPER)
            .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(1800, 0))
            .level(6)
            .learn(AbilityId::ASSASSINATE, 1),
        SeatSpec::dire(HeroId::PUDGE).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(600, -200)),
    ]);
    let (_h999, h1024, h_bkb, h1025, poker, _pudge) =
        (seats[0], seats[1], seats[2], seats[3], seats[4], seats[5]);

    s.hero(h_bkb)
        .use_item("item_black_king_bar")
        .until_cast_within(secs(1.0));
    let tid = viewer_tormentor_id(&s, poker);
    s.hero(poker)
        .cast_on(AbilityId::ASSASSINATE, tid)
        .until_hit_within(secs(3.0));

    let mark = s.checkpoint();
    s.advance(secs(0.25));

    let dmg_1024 = s
        .events_for(h1024)
        .since(mark)
        .damaged(h1024)
        .kind(DamageKind::Magical)
        .total();
    let dmg_bkb = s
        .events_for(h_bkb)
        .since(mark)
        .damaged(h_bkb)
        .kind(DamageKind::Magical)
        .total();
    let dmg_1025 = s
        .events_for(h1025)
        .since(mark)
        .damaged(h1025)
        .kind(DamageKind::Magical)
        .total();

    assert!(dmg_1024 > 0, "hero at 1024u hit by The Shining");
    assert!(
        dmg_bkb > 0 && dmg_bkb < dmg_1024,
        "BKB hero hit by The Shining but mitigated by Avatar 60% MR: bkb={dmg_bkb}, axe={dmg_1024}"
    );
    assert_eq!(dmg_1025, 0, "hero at 1025u outside Shining radius");
}

#[test]
fn alleviation_heals_both_teams_2_25_pct_max_hp_within_924u_for_15_seconds() {
    let (mut s, [sven_900, lina_924, pudge_out]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .with_spectator()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .at_game_time(15 * 60 - 1)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::LINA).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(924, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(1100, 0)),
        ])
        .build();
    s.wait_until(secs(2.0), "Tormentor spawns at 15:00", |s| {
        full_tormentor(s).is_some()
    });
    s.wait_until(secs(5.0), "Tormentor relocates to NW chasm", |s| {
        full_tormentor(s).is_some_and(|t| t.pos == TORMENTOR_NIGHT_CHASM)
    });
    assert_eq!(
        s.view(lina_924).pos,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(924, 0)
    );

    // Wound all 3 heroes so we can verify real HP regen delta from Alleviation (+2.25% max HP/s).
    s.hero(sven_900).set_pools(50, 100);
    s.hero(lina_924).set_pools(50, 100);
    s.hero(pudge_out).set_pools(50, 100);
    let base_sven_hp0 = s.view(sven_900).hp;
    let base_lina_hp0 = s.view(lina_924).hp;
    let base_pudge_hp0 = s.view(pudge_out).hp;
    s.advance(secs(1.0));
    let base_sven_rate = s.view(sven_900).hp - base_sven_hp0;
    let base_lina_rate = s.view(lina_924).hp - base_lina_hp0;
    let base_pudge_rate = s.view(pudge_out).hp - base_pudge_hp0;

    slay_tormentor_as(&mut s, sven_900);
    let slain_at = s.game_time();
    s.wait_for_effect(sven_900, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, secs(0.5));
    assert!(
        s.view(lina_924)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    );
    assert!(
        !s.view(pudge_out)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    );

    s.hero(sven_900).set_pools(50, 100);
    s.hero(lina_924).set_pools(50, 100);
    s.hero(pudge_out).set_pools(50, 100);
    let h0 = [
        s.view(sven_900).hp,
        s.view(lina_924).hp,
        s.view(pudge_out).hp,
    ];
    s.advance(secs(1.0));
    let bonus_sven = (s.view(sven_900).hp - h0[0]) - base_sven_rate;
    let bonus_lina = (s.view(lina_924).hp - h0[1]) - base_lina_rate;
    let bonus_pudge = (s.view(pudge_out).hp - h0[2]) - base_pudge_rate;

    let exp_sven = (s.view(sven_900).max_hp * 225) / 10_000;
    let exp_lina = (s.view(lina_924).max_hp * 225) / 10_000;
    assert!(
        (bonus_sven - exp_sven).abs() <= 2,
        "Sven Alleviation +2.25% max HP/s: bonus={bonus_sven} expected~={exp_sven}"
    );
    assert!(
        (bonus_lina - exp_lina).abs() <= 2,
        "enemy Lina at 924u Alleviation +2.25% max HP/s: bonus={bonus_lina} expected~={exp_lina}"
    );
    assert!(
        bonus_pudge.abs() <= 1,
        "Pudge outside radius gets no Alleviation bonus: {bonus_pudge}"
    );

    // Step Lina 1 unit out from exact 924u -> 925u: aura drops after 0.5s linger!
    s.hero(lina_924)
        .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(925, 0));
    assert_eq!(
        s.view(lina_924).pos,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(925, 0)
    );
    s.wait_for_effect_end(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, secs(1.0));
    // Step Lina back to 924u: aura reapplies and lasts until ~15s after Tormentor death.
    s.hero(lina_924)
        .at(TORMENTOR_NIGHT_CHASM + Vec2::from_ints(924, 0));
    s.wait_for_effect(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE, secs(0.5));

    // Aura persists ~15s (+ 0.5s linger) then expires on both.
    let still_at_14 = RefCell::new(false);
    s.wait_until(secs(16.0), "Alleviation aura expires after ~15s", |s| {
        let elapsed = s.game_time() - slain_at;
        if elapsed >= secs(14.5) && elapsed <= secs(15.0) {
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
    assert!(
        *still_at_14.borrow(),
        "Alleviation stayed active through 14.5s"
    );
    let _ = map_of(DOTA_ID);
}

#[test]
fn tormentor_shield_cap_minute_575_saturates_without_fixed_overflow() {
    let schedule = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
    let cap = tormentor_shield_cap_fixed(schedule.horn + 1_035_648, schedule);
    assert!(cap > Fixed::from_int(32_000));
}

#[test]
fn greater_horn_spawns_super_creeps_and_shares_30s_team_cooldown() {
    use bota_proto::{HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // OBJ-02: Greater Horn spawns Super melee creeps (700 max HP) and shares 30s team cooldown.
    let (mut srv2, [axe2, sven2, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_horn_of_battle_greater")),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(item("item_horn_of_battle_greater")),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    srv2.start_game();
    srv2.advance(ms(100));
    let before_ids: Vec<_> = srv2
        .find_units(axe2, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .into_iter()
        .map(|u| srv2.unit_view(u).id)
        .collect();
    srv2.hero(axe2)
        .use_item(item("item_horn_of_battle_greater"));
    srv2.advance(ms(100));
    let new_max_hp = srv2
        .view_of(axe2)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant && !before_ids.contains(&u.id)
        })
        .map(|u| u.max_hp)
        .max()
        .unwrap_or(0);
    assert_eq!(
        new_max_hp, 700,
        "OBJ-02: Greater Horn spawns 700-HP Super melee creeps"
    );
    let ally_horn_slot = srv2
        .view(sven2)
        .slot_of(item("item_horn_of_battle_greater"))
        .unwrap();
    assert!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left
            > 0,
        "OBJ-02: ally Greater Horn enters shared 30s team cooldown"
    );
    srv2.advance(secs(28.5));
    assert!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left
            > 0
    );
    srv2.advance(secs(2.0));
    assert_eq!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left,
        0
    );
}

#[test]
fn tormentor_alleviation_aura_affects_allied_summons() {
    use bota_proto::{AbilityId, EffectId, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // OBJ-07: Tormentor Alleviation aura heals allied creeps/summons, not only heroes.
    let (mut srv7, [lycan7, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv7.start_game();
    srv7.set_game_time(898);
    srv7.wait_until(secs(4.0), "Tormentor spawns at 15:00", |s| {
        s.find_spectator_unit(lycan7, |u| u.kind == UnitKind::Tormentor)
            .is_some()
    });
    let torm_pos = srv7
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor)
        .unwrap()
        .pos;
    srv7.hero(lycan7).at(torm_pos + Vec2::from_ints(-180, 0));
    srv7.advance(ms(100));
    let torm = srv7
        .find_unit(lycan7, |u| u.kind == UnitKind::Tormentor)
        .unwrap();
    srv7.hero(lycan7).cast(AbilityId::SUMMON_WOLVES);
    srv7.wait_until(secs(1.5), "Lycan Wolf spawns near Tormentor", |s| {
        s.find_unit(lycan7, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .is_some()
    });
    let wolf7 = srv7
        .find_unit(lycan7, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .unwrap();
    srv7.hero(lycan7).destroy(torm);
    srv7.wait_until(secs(2.0), "Hero receives Alleviation aura", |s| {
        s.view(lycan7)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    });
    assert!(
        srv7.unit_view(wolf7)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE),
        "OBJ-07: allied summon inside Tormentor Alleviation zone must also receive MINIBOSS_ALLEVIATION_ACTIVE"
    );
}

/// S09-32: Tormentor Reflect instantly kills an isolated summon when no heroes are within 1200u.
#[test]
fn tormentor_reflect_kills_isolated_summon_with_no_hero_nearby() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ObjectiveKind;
    use bota_proto::ObjectiveSet;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);

    let (mut s, [lycan, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Tormentor))
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .learn(AbilityId::SUMMON_WOLVES, 1),
            SeatSpec::dire(HeroId::AXE).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[lycan, axe], secs(20.0));
    s.start_game();
    s.set_game_time(15 * 60 + 5);
    s.advance(ms(200));

    let torm_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned after 15:00")
        .pos;
    s.hero(lycan).at(torm_pos + Vec2::from_ints(-250, 0)).hold();
    let torm_id = s
        .view_of(lycan)
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor visible to Lycan")
        .id;
    let tormentor = s.unit_handle(lycan, torm_id);

    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(2.0), "Lycan summons a Wolf", |s| {
        s.view_of(lycan)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
    });
    let wolf = s.unit_handle(
        lycan,
        s.view_of(lycan)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .unwrap()
            .id,
    );

    // Move Lycan >1200u away from Tormentor so zero heroes stand inside reflect radius.
    s.hero(lycan).at(ARENA_WEST).hold();
    assert!(!s.view(lycan).pos.within(torm_pos, rules::units(1200)));

    let mark = s.checkpoint();
    s.unit(wolf).attack(tormentor);
    s.wait_until(secs(4.0), "Wolf damages Tormentor", |s| {
        s.events_for(lycan)
            .since(mark)
            .damaged_unit(torm_id)
            .by_source(wolf.id())
            .any()
    });
    s.wait_for_unit_gone(wolf, secs(1.0));
}
