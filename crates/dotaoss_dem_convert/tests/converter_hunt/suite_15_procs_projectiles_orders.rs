//! synthetic RED contracts for item procs, subtle-flag invisibility handling,
//! projectile lifecycle, aggro state, order actor resolution, cast range, and Edda passives.

#![allow(clippy::unwrap_used, reason = "integration test helpers")]
#![allow(clippy::indexing_slicing, reason = "integration test assertions")]

use crate::support::*;
use dotadem::Handle;
#[cfg(feature = "viewer")]
use dotaoss_proto::ItemId;
use dotaoss_proto::{
    AbilityId, ActionPhase, EffectId, EventKind, Fixed, FlightEnd, Order, RecordedOrder, SlotId,
    StatusFlags, Team,
};

/// `ChainLink::proc_event` omits `.filter(|item| item.mute_left.is_zero())`, unlike
/// `SphereState::read` and `carried_critical_item` in the same module. When a hero carries an
/// active Mjollnir alongside a backpack-swapped muted Maelstrom (`mute_left > 0`), the muted
/// Maelstrom makes `chain_items.all(|id| id == item)` false and drops the genuine
/// `EventKind::ItemProc { item: MJOLLNIR }`.
#[test]
#[cfg(feature = "viewer")]
fn muted_maelstrom_does_not_suppress_active_mjollnir_chain_item_proc() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);

    let mjollnir_name = demo.add_entity_name("item_mjollnir");
    let maelstrom_name = demo.add_entity_name("item_maelstrom");
    demo.items.push(ItemSpec::new(20, mjollnir_name, 0));
    let mut muted_maelstrom = ItemSpec::new(21, maelstrom_name, 0);
    muted_maelstrom.enable_time = 106.0; // > 100.067s -> backpack mute active
    demo.items.push(muted_maelstrom);
    demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
    demo.rad_hero.items.push((1, Handle::new(21, 1).raw()));

    let carrier = Handle::new(10, 1);
    let target = Handle::new(11, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_create_for_modifiers(
                    80,
                    "particles/items_fx/chain_lightning.vpcf",
                    carrier.raw(),
                ),
            ),
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_update_transform(80, 0, 0.0, 0.0, 128.0),
            ),
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_update_ent(80, 1, target.raw()),
            ),
        ],
    });

    let replay = convert_and_validate(demo.build());
    let lina_id = replay.snapshots[1]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let am_id = replay.snapshots[1]
        .player(SlotId::of::<5>())
        .unwrap()
        .unit
        .unwrap();
    let lina = replay.snapshots[1].unit(lina_id).unwrap();
    let slot0 = lina.items[0].as_ref().expect("slot 0 Mjollnir present");
    let slot1 = lina.items[1].as_ref().expect("slot 1 Maelstrom present");
    assert_eq!(slot0.id, ItemId::MJOLLNIR);
    assert!(slot0.mute_left().is_zero(), "Mjollnir must be active");
    assert_eq!(slot1.id, ItemId::MAELSTROM);
    assert!(!slot1.mute_left().is_zero(), "Maelstrom must be muted");

    let procs: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .filter(|ev| {
            matches!(
                ev,
                EventKind::Proc {
                    inflictor: dotaoss_proto::Inflictor::Item(ItemId::MJOLLNIR),
                    carrier: Some(c),
                    target: Some(t),
                } if *c == lina_id && *t == am_id
            )
        })
        .collect();
    assert_eq!(
        procs.len(),
        1,
        "muted Maelstrom must not suppress active Mjollnir EventKind::ItemProc; events={:?}",
        replay.events
    );
}

/// `ModifierTracker::observe` computes `fade: entry.subtle.and(entry.fade_time)`. Because
/// `Option::and` checks `is_some()` rather than the inner bool, Source 2 entries with
/// `subtle == Some(false)` and `fade_time.is_some()` (such as
/// `modifier_obsidian_destroyer_equilibrium_barrier` or `modifier_smoke_of_deceit`) produce
/// `LiveModifier::hides == true` on completely visible heroes, causing Dust of Appearance to
/// apply its invisibility-only slow (`scripted_modifiers.rs`).
#[test]
fn non_subtle_modifier_with_fade_time_does_not_trigger_dust_invis_slow() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.move_speed = 300;
    demo.rad_hero.state64 = 0; // visible, not invisible

    let barrier_cls = demo.add_modifier_name("modifier_obsidian_destroyer_equilibrium_barrier");
    let dust_cls = demo.add_modifier_name("modifier_item_dustofappearance");

    let mut barrier = ModSpec::new(Handle::new(10, 1).raw(), 0, barrier_cls);
    barrier.subtle = Some(false);
    barrier.fade_time = Some(0.0);
    barrier.creation_time = 99.0;
    barrier.duration = 10.0;
    demo.modifiers.push(barrier);

    let mut dust = ModSpec::new(Handle::new(10, 1).raw(), 1, dust_cls);
    dust.caster_handle = Some(Handle::new(11, 1).raw());
    dust.creation_time = 99.0;
    dust.duration = 12.0;
    demo.modifiers.push(dust);

    let replay = convert_and_validate(demo.build());
    let lina_id = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let lina = replay.snapshots[0].unit(lina_id).unwrap();
    assert_eq!(
        lina.statuses.bits & StatusFlags::INVISIBLE,
        0,
        "Lina must not be invisible"
    );
    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::DUST_OF_APPEARANCE),
        "Lina must carry Dust of Appearance effect"
    );
    assert_eq!(
        lina.move_speed,
        Fixed::from_int(300),
        "visible hero with subtle=Some(false) modifier must not be slowed by Dust of Appearance; got {:?}",
        lina.move_speed
    );
}

#[test]
fn subtle_false_invisibility_modifiers_still_trigger_dust_invis_slow() {
    // Wind Walk rank 1 grants +9% move speed -> +9% - 20% Dust = 267; Invisibility Rune -> 240.
    for (mod_name, expected_speed) in [
        ("modifier_bounty_hunter_wind_walk", 267),
        ("modifier_rune_invis", 240),
    ] {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.rad_hero.move_speed = 300;
        demo.rad_hero.state64 = 0;

        let invis_cls = demo.add_modifier_name(mod_name);
        let dust_cls = demo.add_modifier_name("modifier_item_dustofappearance");

        let mut invis = ModSpec::new(Handle::new(10, 1).raw(), 0, invis_cls);
        invis.subtle = Some(false);
        invis.fade_time = Some(0.0);
        invis.creation_time = 99.0;
        invis.duration = 20.0;
        demo.modifiers.push(invis);

        let mut dust = ModSpec::new(Handle::new(10, 1).raw(), 1, dust_cls);
        dust.caster_handle = Some(Handle::new(11, 1).raw());
        dust.creation_time = 99.0;
        dust.duration = 12.0;
        demo.modifiers.push(dust);

        let replay = convert_and_validate(demo.build());
        let lina_id = replay.snapshots[0]
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .unwrap();
        let lina = replay.snapshots[0].unit(lina_id).unwrap();
        assert_eq!(
            lina.move_speed,
            Fixed::from_int(expected_speed),
            "{mod_name} with subtle=Some(false) and fade_time must still trigger Dust 20% slow; got {:?}",
            lina.move_speed
        );
        assert_ne!(
            lina.statuses.bits & StatusFlags::SLOWED,
            0,
            "{mod_name} under Dust must set StatusFlags::SLOWED"
        );
    }
}

/// `convert.rs` dispatches `LinearProjectile::Destroy` before `step_and_project` advances active
/// linear projectiles for the current tick. When Source 2 destroys a linear projectile at natural
/// max-range expiry, `proj.remaining_dist` still holds the unstepped last-interval distance
/// (`speed * dt_secs > 1.0`), causing `projectiles.rs` to misclassify expiry as `FlightEnd::Impact`.
#[test]
fn linear_projectile_destroyed_at_max_range_emits_expired_not_impact() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (0.0, 2000.0); // completely out of line of fire

    // Linear projectile: speed 1000 u/s, distance 1000 u -> exact 1.0s (30 ticks) flight.
    // Created at tick 3002, expires at tick 3032.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_CREATE_LINEAR_PROJECTILE,
            encode_create_linear_projectile(10, 42, (0.0, 0.0), (1000.0, 0.0), 1000.0, 1000.0),
        )],
    });
    for tick in (3004..=3030).step_by(2) {
        demo.extra_ticks.push(ExtraTick {
            server_tick: tick,
            ops: vec![],
            msgs: vec![],
        });
    }
    // At tick 3032 (30 ticks = 1.0s elapsed), projectile reaches 1000u max range and Source 2
    // sends DestroyLinearProjectile.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3032,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_DESTROY_LINEAR_PROJECTILE,
            encode_destroy_linear_projectile(42),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let launched_id = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { missile, .. } => Some(missile),
            _ => None,
        })
        .expect("linear projectile must emit ProjectileLaunched");

    // On tick 3030 (one broadcast before tick 3032 expiry and trailing tick 3034), the missile
    // must still be in flight.
    let pre_end_snap = &replay.snapshots[replay.snapshots.len() - 3];
    assert!(
        pre_end_snap.projectiles.iter().any(|p| p.id == launched_id),
        "linear projectile must still be active on the tick before max-range expiry"
    );

    let end_reason = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileEnded {
                missile, reason, ..
            } if missile == launched_id => Some(reason),
            _ => None,
        })
        .expect("linear projectile must emit ProjectileEnded");
    assert_eq!(
        end_reason,
        FlightEnd::Expired,
        "natural max-range DestroyLinearProjectile must emit FlightEnd::Expired, not Impact"
    );
}

#[test]
fn linear_projectile_destroyed_on_unpause_does_not_advance_by_paused_ticks() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);

    // Launch a 3000u wave (1000 u/s -> 3.0s max range) at tick 3002.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_CREATE_LINEAR_PROJECTILE,
            encode_create_linear_projectile(10, 43, (0.0, 0.0), (1000.0, 0.0), 1000.0, 3000.0),
        )],
    });
    // Advance 4 ticks (133u traveled, 2867u remaining).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![],
        msgs: vec![],
    });
    // Pause at tick 3008 for 90 server ticks (3.0s).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(true)), (&[0, 3], Val::I32(3008))],
        )],
        msgs: vec![],
    });
    // Unpause at tick 3098 (`total_paused_ticks = 90`, so effective tick advances only 2 ticks
    // from 3006 -> 3008) while the wave impacts a target and is destroyed early.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3098,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(false)), (&[0, 2], Val::I32(90))],
        )],
        msgs: vec![(
            DOTA_UM_DESTROY_LINEAR_PROJECTILE,
            encode_destroy_linear_projectile(43),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let launched_id = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { missile, .. } => Some(missile),
            _ => None,
        })
        .expect("linear projectile must emit ProjectileLaunched");

    let (end_reason, end_at) = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileEnded {
                missile,
                reason,
                at,
                ..
            } if missile == launched_id => Some((reason, at)),
            _ => None,
        })
        .expect("linear projectile must emit ProjectileEnded");
    assert_eq!(
        end_reason,
        FlightEnd::Impact,
        "wave destroyed on unpause after only 2 gameplay ticks must emit Impact, not Expired"
    );
    // Source2 (200, 0) maps near map center + 200; advancing by 90 paused ticks would move +3000u.
    let origin = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { missile, from, .. } if missile == launched_id => {
                Some(from)
            }
            _ => None,
        })
        .expect("launch origin");
    let moved_x = end_at.x.to_int() - origin.x.to_int();
    assert!(
        (100..=400).contains(&moved_x),
        "wave destroyed on unpause must stay near impact (~200u from origin), moved_x={moved_x}"
    );
}

/// Source 2 `TE_Projectile` messages omit `expire_time` (or leave it unset), hitting the
/// hardcoded 5.0-second fallback TTL in `ActiveProjectile::advance`. A slow or long-range
/// tracking spell still chasing a living target past 5.0 seconds prematurely expires and vanishes
/// from `WorldView::projectiles`.
#[test]
fn long_flight_tracking_spell_survives_past_five_seconds_toward_live_target() {
    let mut demo = SyntheticDemo::new(HERO_SKYWRATH_MAGE, HERO_ANTIMAGE);
    demo.rad_hero.pos = (-2000.0, 0.0);
    demo.dire_hero.pos = (2000.0, 0.0); // 4000u away -> 8.0s flight at 500 u/s

    let bolt_name = demo.add_entity_name("skywrath_mage_arcane_bolt");
    demo.abilities.push(AbilitySpec::new(20, bolt_name, 1));
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());

    // Launch Arcane Bolt at tick 3002 (speed 500 u/s, no expire_time).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(
                Handle::new(10, 1).raw(),
                Handle::new(11, 1).raw(),
                500,
                false,
                Some(Handle::new(20, 1).raw()),
                55,
                3002,
            ),
        )],
    });
    // Advance in 15-tick (0.5s) steps up to 5.5s elapsed (tick 3167): bolt has only flown 2750u
    // of 4000u toward a live target.
    for step in 1..=11 {
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002 + step * 15,
            ops: vec![],
            msgs: vec![],
        });
    }

    let replay = convert_and_validate(demo.build());
    let missile_id = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { missile, .. } => Some(missile),
            _ => None,
        })
        .expect("Arcane Bolt must emit ProjectileLaunched");

    // Sanity: still in flight at 4.5s (step 9 -> snapshot index 10).
    let at_4_5s = &replay.snapshots[10];
    assert!(
        at_4_5s.projectiles.iter().any(|p| p.id == missile_id),
        "tracking spell must still be in flight at 4.5s"
    );

    // At 5.5s (last snapshot), target AM is still alive and 1250u ahead.
    let at_5_5s = replay.snapshots.last().unwrap();
    let am_id = at_5_5s.player(SlotId::of::<5>()).unwrap().unit.unwrap();
    assert!(at_5_5s.unit(am_id).is_some_and(|u| u.hp > 0));
    assert!(
        at_5_5s.projectiles.iter().any(|p| p.id == missile_id),
        "long-flight tracking spell must remain in flight at 5.5s while chasing a live target; ended events={:?}",
        replay
            .events
            .iter()
            .flat_map(|(_, evs)| evs)
            .filter(|ev| matches!(ev, EventKind::ProjectileEnded { .. }))
            .collect::<Vec<_>>()
    );
}

/// `ProjectileTracker::drain_events` records every ended attack missile in `ended_attacks`
/// regardless of `FlightEnd` reason (including `Disjointed`) and without target identity. A
/// same-tick `EventKind::Damaged { inflictor: None }` from the same shooter without a matching
/// in-flight missile then invokes `strike_with_ended` and overwrites `FlightEnd::Disjointed`
/// into `FlightEnd::Impact`.
#[test]
fn same_tick_attack_damage_does_not_overwrite_disjointed_missile_to_impact() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (700.0, 0.0);
    let mut creep = NpcSpec::new(15, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 0.0));
    creep.unit_name_idx = Some(demo.add_unit_name("npc_dota_creep_badguys_melee"));
    demo.npcs.push(creep);

    demo.combat_log_names.push("");
    let cl_lina = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push("npc_dota_hero_lina");
    let cl_creep = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push("npc_dota_creep_badguys_melee");

    // Tick 3002: Lina launches a dodgeable ranged attack toward AM (700u away, 900 u/s).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(
                Handle::new(10, 1).raw(),
                Handle::new(11, 1).raw(),
                900,
                true,
                None,
                66,
                3002,
            ),
        )],
    });
    // Tick 3004: AM disjoints Lina's incoming attack, while Lina deals a physical attack hit to
    // the nearby Dire creep (which has no in-flight projectile in `view.projectiles`).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(15, vec![(&[6], Val::I32(490))])],
        msgs: vec![
            (
                DOTA_UM_DODGE_TRACKING_PROJECTILES,
                encode_dodge_tracking_projectiles(11, false),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_damage_ex(
                    cl_lina,
                    cl_creep,
                    None,
                    60,
                    1, // Physical
                    true,
                    false,
                    false,
                    TEAM_RADIANT as u32,
                    TEAM_DIRE as u32,
                    100.133_33,
                ),
            ),
        ],
    });

    let replay = convert_and_validate(demo.build());
    let missile_id = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { missile, .. } => Some(missile),
            _ => None,
        })
        .expect("attack projectile must emit ProjectileLaunched");

    let creep_damaged = replay.events.iter().flat_map(|(_, evs)| evs).any(|ev| {
        matches!(
            ev,
            EventKind::Damaged {
                inflictor: None,
                amount: 60,
                ..
            }
        )
    });
    assert!(
        creep_damaged,
        "same-tick attack damage on creep must be emitted"
    );

    let end_reason = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::ProjectileEnded {
                missile, reason, ..
            } if missile == missile_id => Some(reason),
            _ => None,
        })
        .expect("disjointed attack missile must emit ProjectileEnded");
    assert_eq!(
        end_reason,
        FlightEnd::Disjointed,
        "same-tick damage on another unit must not overwrite FlightEnd::Disjointed to Impact"
    );
}

/// `aggro::may_provoke` spares only `StatusFlags::INVULNERABLE | StatusFlags::UNTARGETABLE`,
/// omitting `StatusFlags::OUT_OF_GAME`. In `dotaoss_world::World::provoked`, `hostile_unseen`
/// excludes `stats.out_of_world`, so an out-of-game enemy standing nearby must not provoke
/// `AggroView::aggressive`.
#[test]
fn out_of_game_enemy_hero_does_not_provoke_aggressive_stance() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.attack_range = Some(670);
    demo.dire_hero.pos = (300.0, 0.0);
    demo.dire_hero.state64 = S2_OUT_OF_GAME;
    let banish_cls = demo.add_modifier_name("modifier_puck_phase_shift");
    demo.modifiers
        .push(ModSpec::new(Handle::new(11, 1).raw(), 0, banish_cls));

    let replay = convert_and_validate(demo.build());
    let snap = &replay.snapshots[0];
    let lina_id = snap.player(SlotId::of::<0>()).unwrap().unit.unwrap();
    let am_id = snap.player(SlotId::of::<5>()).unwrap().unit.unwrap();
    let am = snap.unit(am_id).unwrap();
    assert!(
        am.seen_by.is_some_and(|s| s.radiant),
        "banish-exempt enemy hero must remain seen_by Radiant"
    );
    assert_ne!(
        am.statuses.bits & StatusFlags::OUT_OF_GAME,
        0,
        "Dire hero must have StatusFlags::OUT_OF_GAME set"
    );
    assert_eq!(
        am.statuses.bits & (StatusFlags::INVULNERABLE | StatusFlags::UNTARGETABLE),
        0,
        "setup isolates OUT_OF_GAME without INVULNERABLE or UNTARGETABLE"
    );

    let lina_aggressive = snap
        .aggro
        .iter()
        .find(|a| a.unit == lina_id)
        .is_some_and(|a| a.aggressive);
    assert!(
        !lina_aggressive,
        "out-of-game enemy hero must not set AggroView::aggressive on Radiant hero; aggro={:?}",
        snap.aggro
    );
}

/// `dotaoss_world::World::engaged_on` returns `false` while a unit is in
/// `ActionState::CastAbility` or `ActionState::UseItem`. `AggroTracker::told` ignores
/// `UnitActionPhase::CastPoint` / `Channel` and keeps reporting `engaged: true` for the entire
/// `attack_time` after an attack launch.
#[test]
fn hero_casting_spell_between_attacks_is_not_reported_engaged() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.attack_range = Some(670);
    demo.dire_hero.pos = (300.0, 0.0);

    let ds_name = demo.add_entity_name("lina_dragon_slave");
    demo.abilities.push(AbilitySpec::new(20, ds_name, 1));
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());

    // Tick 3002: Lina launches an attack at AM -> sets `fight.struck = Some(tick)`.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(
                Handle::new(10, 1).raw(),
                Handle::new(11, 1).raw(),
                1000,
                true,
                None,
                77,
                3002,
            ),
        )],
    });
    // Tick 3004 (2 ticks later, well within attack_time): Lina starts casting Dragon Slave.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            20,
            vec![(&[6], Val::Bool(true)), (&[7], Val::F32(100.133_33))],
        )],
        msgs: vec![],
    });

    let replay = convert_and_validate(demo.build());
    let lina_id = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();

    // Sanity on tick 3002: Lina launched attack and is engaged.
    assert!(
        replay.snapshots[1]
            .aggro
            .iter()
            .any(|a| a.unit == lina_id && a.engaged),
        "Lina must be engaged on the attack launch tick"
    );

    // Sanity on tick 3004: Lina is actively in CastPoint.
    let cast_snap = &replay.snapshots[2];
    let lina_cast = cast_snap.unit(lina_id).unwrap();
    assert_eq!(
        lina_cast.action.map(|p| p.phase),
        Some(ActionPhase::CastPoint),
        "Lina must be in ActionPhase::CastPoint on tick 3004"
    );

    let engaged_during_cast = cast_snap
        .aggro
        .iter()
        .find(|a| a.unit == lina_id)
        .is_some_and(|a| a.engaged);
    assert!(
        !engaged_during_cast,
        "hero in CastPoint must report AggroView::engaged == false; aggro={:?}",
        cast_snap.aggro
    );
}

/// `is_opposing_actor` in `convert.rs` exempts `Team::Neutral` (`team != Team::Neutral && team !=
/// seat.team`). When a player clicks a wild neutral creep to inspect it and issues a move order,
/// the converter emits an illegal `RecordedOrder::Unit` commanding the wild neutral creep.
#[test]
fn wild_neutral_creep_selected_order_is_filtered_out() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    let mut neutral = NpcSpec::new(15, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (400.0, 0.0));
    neutral.unit_name_idx = Some(demo.add_unit_name("npc_dota_neutral_kobold"));
    demo.npcs.push(neutral);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_move_position(5, &[15], 600.0, 0.0),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let neutral_unit = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Neutral)
        .expect("wild neutral creep must be present in snapshot");
    assert_eq!(neutral_unit.owner, None);
    let neutral_id = neutral_unit.id;

    let neutral_orders: Vec<_> = replay
        .orders
        .iter()
        .filter(|so| {
            matches!(
                so.order,
                RecordedOrder::Unit {
                    unit: Some(uid),
                    ..
                } if uid == neutral_id
            )
        })
        .collect();
    assert!(
        neutral_orders.is_empty(),
        "wild Team::Neutral creep must never receive RecordedOrder::Unit; got {neutral_orders:?}"
    );
}

/// `item_slot_of_entity` falls back to `.or_else(|| it_map.get(&(slot, ent_idx)))` even when
/// `actor_src` is a different unit (such as a courier or summon). In a multi-unit selection
/// `[hero, courier]`, using a hero item fabricates an illegal duplicate `Order::Use` on the
/// courier even when the courier does not carry that item.
#[test]
fn multi_unit_selection_hero_item_use_does_not_fabricate_order_on_courier() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);

    let bkb_name = demo.add_entity_name("item_black_king_bar");
    demo.items.push(ItemSpec::new(20, bkb_name, 0));
    demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));

    let mut courier = NpcSpec::new(15, CLS_COURIER, TEAM_RADIANT, (150.0, 0.0));
    courier.player_id = 0;
    demo.npcs.push(courier);
    demo.rad_courier_handle = Some(Handle::new(15, 1).raw());

    // Tick 3002: player has both Lina (10) and empty Courier (15) selected and activates Lina's BKB (20).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_no_target_units(5, &[10, 15], 20),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let courier_id = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == dotaoss_proto::UnitKind::Courier)
        .expect("Radiant courier must be present")
        .id;
    assert!(
        replay.snapshots[0]
            .unit(courier_id)
            .unwrap()
            .items
            .iter()
            .all(Option::is_none),
        "courier inventory must be empty"
    );
    assert!(
        replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Use { .. },
                ..
            }
        )),
        "hero's own Order::Use must be emitted"
    );

    let courier_uses: Vec<_> = replay
        .orders
        .iter()
        .filter(|so| {
            matches!(
                so.order,
                RecordedOrder::Unit {
                    unit: Some(uid),
                    order: Order::Use { .. },
                    ..
                } if uid == courier_id
            )
        })
        .collect();
    assert!(
        courier_uses.is_empty(),
        "multi-unit selection hero item use must not fabricate Order::Use on courier; got {courier_uses:?}"
    );
}

/// Couriers and Spirit Bears can drag items out of their owner hero's stash (slots 9..=14)
/// into their own inventory via `MOVE_ITEM`, while hero main inventory/backpack items must never
/// leak to non-hero actors and `Use` orders on stash or inventory items must still be blocked.
#[test]
fn courier_and_spirit_bear_move_item_from_owner_stash_preserves_swap() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    let hero_h = Handle::new(demo.rad_hero.idx, 1).raw();

    let bkb_name = demo.add_entity_name("item_black_king_bar");
    let branch_name = demo.add_entity_name("item_branches");
    let tango_name = demo.add_entity_name("item_tango");
    demo.items.push(ItemSpec::new(20, bkb_name, 0));
    demo.items.push(ItemSpec::new(21, branch_name, 0));
    demo.items.push(ItemSpec::new(22, tango_name, 0));
    // Slot 0 = hero main inventory, slots 9 and 10 = hero stash.
    demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
    demo.rad_hero.items.push((9, Handle::new(21, 1).raw()));
    demo.rad_hero.items.push((10, Handle::new(22, 1).raw()));

    let mut courier = NpcSpec::new(15, CLS_COURIER, TEAM_RADIANT, (120.0, 0.0));
    courier.player_id = 0;
    demo.npcs.push(courier);
    demo.rad_courier_handle = Some(Handle::new(15, 1).raw());

    let mut bear = NpcSpec::new(16, CLS_SPIRIT_BEAR, TEAM_RADIANT, (160.0, 0.0));
    bear.player_id = 0;
    bear.owner_handle = hero_h;
    demo.npcs.push(bear);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            // Legal: courier moves stash slot 9 (entity 21) into courier bag slot 0.
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_move_item(5, 15, 21, 0),
            ),
            // Legal: Spirit Bear moves stash slot 10 (entity 22) into bear bag slot 0.
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_move_item(5, 16, 22, 0),
            ),
            // Illegal: courier trying to move hero main-inventory slot 0 (entity 20).
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_move_item(5, 15, 20, 1),
            ),
            // Illegal: courier trying to activate hero stash item (entity 21) or main item (20).
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_no_target_units(5, &[15], 21),
            ),
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_no_target_units(5, &[15], 20),
            ),
        ],
    });

    let replay = convert_and_validate(demo.build());
    let courier_id = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 15)
        .expect("Radiant courier must be present")
        .id;
    let bear_id = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 16)
        .expect("Radiant Spirit Bear must be present")
        .id;

    assert!(
        replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: Some(uid),
                order: Order::Swap { from, to },
                ..
            } if uid == courier_id && from.index() == 9 && to.index() == 0
        )),
        "courier MOVE_ITEM from hero stash slot 9 -> 0 must emit Order::Swap; got {:?}",
        replay.orders
    );
    assert!(
        replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: Some(uid),
                order: Order::Swap { from, to },
                ..
            } if uid == bear_id && from.index() == 10 && to.index() == 0
        )),
        "Spirit Bear MOVE_ITEM from hero stash slot 10 -> 0 must emit Order::Swap; got {:?}",
        replay.orders
    );
    assert!(
        !replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: Some(uid),
                order: Order::Swap { from, .. },
                ..
            } if uid == courier_id && from.index() == 0
        )),
        "courier MOVE_ITEM must never expose hero main inventory slot 0; got {:?}",
        replay.orders
    );
    assert!(
        !replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: Some(uid),
                order: Order::Use { .. },
                ..
            } if uid == courier_id
        )),
        "courier must never fabricate Order::Use on hero inventory or stash items; got {:?}",
        replay.orders
    );
}

/// `resolve_unit_ability_slot` falls back to `.or_else(|| ab_map.get(&(slot, ent_idx)))` even when
/// `actor_src` is a different unit (such as a courier or summon). In a multi-unit selection
/// `[hero, courier]`, casting a hero spell fabricates an illegal duplicate `Order::Cast` on the
/// courier.
#[test]
fn multi_unit_selection_hero_ability_cast_does_not_fabricate_order_on_courier() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);

    let ds_name = demo.add_entity_name("lina_dragon_slave");
    demo.abilities.push(AbilitySpec::new(20, ds_name, 1));
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());

    let mut courier = NpcSpec::new(15, CLS_COURIER, TEAM_RADIANT, (150.0, 0.0));
    courier.player_id = 0;
    demo.npcs.push(courier);
    demo.rad_courier_handle = Some(Handle::new(15, 1).raw());

    // Tick 3002: player has both Lina (10) and Courier (15) selected and casts Lina's Dragon Slave (20).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_position_units(5, &[10, 15], 20, 400.0, 0.0),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let courier_id = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == dotaoss_proto::UnitKind::Courier)
        .expect("Radiant courier must be present")
        .id;
    assert!(
        replay.orders.iter().any(|so| matches!(
            so.order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast { .. },
                ..
            }
        )),
        "hero's own Order::Cast must be emitted"
    );

    let courier_casts: Vec<_> = replay
        .orders
        .iter()
        .filter(|so| {
            matches!(
                so.order,
                RecordedOrder::Unit {
                    unit: Some(uid),
                    order: Order::Cast { .. },
                    ..
                } if uid == courier_id
            )
        })
        .collect();
    assert!(
        courier_casts.is_empty(),
        "multi-unit selection hero ability cast must not fabricate Order::Cast on courier; got {courier_casts:?}"
    );
}

/// `HAND_LISTED` in `derived_stats/scripted_modifiers.rs` intercepts
/// `modifier_ringmaster_the_box_buff` before `add_tabled` and only sets `self.unslowable = true`.
/// That shadows `dotaoss_core::heroes::ringmaster::stats::escape_act`, which grants
/// `move_speed_bp: [0, 8, 16, 24]%` and `magic_resist_pct: [50, 60, 70, 80]%` to the boxed ally.
#[test]
fn ringmaster_escape_act_box_grants_move_speed_and_magic_resistance() {
    let run = |with_box: bool| -> (Fixed, Fixed) {
        let mut demo = SyntheticDemo::new(HERO_RINGMASTER, HERO_ANTIMAGE);
        demo.rad_hero.intelligence = 0.0;
        demo.rad_hero.move_speed = 300;
        let box_ab = demo.give_rad_ability(20, "ringmaster_the_box", 4);
        if with_box {
            let box_cls = demo.add_modifier_name("modifier_ringmaster_the_box_buff");
            let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, box_cls);
            m.ability_level = 4;
            m.duration = 4.0;
            m.caster_handle = Some(Handle::new(10, 1).raw());
            m.ability_handle = Some(box_ab);
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        let id = replay.snapshots[0]
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .unwrap();
        let u = replay.snapshots[0].unit(id).unwrap();
        if with_box {
            assert!(
                u.effects
                    .iter()
                    .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT),
                "sanity: Escape Act effect must be projected on Ringmaster"
            );
        }
        (u.move_speed, u.magic_resist)
    };

    let (base_ms, base_mr) = run(false);
    let (boxed_ms, boxed_mr) = run(true);
    // Sanity: base Ringmaster (0 INT) has 310 MS and 25% MR.
    assert_eq!(base_ms, Fixed::from_int(310));
    assert_eq!(base_mr, Fixed::from_ratio(25, 100));
    // Level 4 Escape Act adds +24% MS (310 -> 384.4) and +80% MR (1 - 0.75 * 0.20 = 85%).
    assert!(
        boxed_ms >= Fixed::from_int(380) && boxed_mr >= Fixed::from_ratio(80, 100),
        "level-4 Escape Act must apply +24% move speed and +80% magic resistance; \
         base=({base_ms:?}, {base_mr:?}), boxed=({boxed_ms:?}, {boxed_mr:?})"
    );
}

/// `derived_stats::ActiveStats::apply_range_passives` evaluates `TAKE_AIM_PASSIVE_RANGE_VALUE`
/// with `Lv::talented(rank - 1, ...)` instead of `talented_at_rank` / `edda_value`. When
/// Eldwurm's Edda raises Sniper's Take Aim to rank 5, `dotaoss_world` extrapolates `+450` attack
/// range (`550 + 450 = 1000`), whereas the converter clamps to rank 4 (`+400`, total `950`).
#[test]
fn eldwurms_edda_rank_five_take_aim_extrapolates_passive_attack_range() {
    let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_ANTIMAGE);
    demo.rad_hero.attack_range = Some(550);

    let take_aim = demo.add_entity_name("sniper_take_aim");
    demo.abilities.push(AbilitySpec::new(20, take_aim, 5));
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());

    let edda_cls = demo.add_modifier_name("modifier_item_eldwurms_edda");
    let mut edda = ModSpec::new(Handle::new(10, 1).raw(), 0, edda_cls);
    edda.ability_handle = Some(Handle::new(20, 1).raw());
    edda.duration = -1.0;
    demo.modifiers.push(edda);

    let replay = convert_and_validate(demo.build());
    let sniper_id = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let sniper = replay.snapshots[0].unit(sniper_id).unwrap();
    let ta = sniper
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::TAKE_AIM)
        .expect("Take Aim must be on Sniper's ability bar");
    assert_eq!(ta.level, Some(5), "Edda-boosted Take Aim must be level 5");
    assert_eq!(ta.max_level, 5, "Edda-boosted Take Aim max_level must be 5");

    // Take Aim passive range ranks 1..4 are [160, 240, 320, 400]; Edda rank 5 half-step is +440.
    assert_eq!(
        sniper.attack_range,
        Fixed::from_int(990),
        "Edda rank-5 Take Aim must extrapolate +440 passive range (550 + 440 = 990), not clamp to 950"
    );
}
