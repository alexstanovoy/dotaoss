//! synthetic failing contracts (`DC-232`..`DC-239`): shared Tango expiration
//! countdowns, Spirit Bear active item channels, item-channel `CHANNELLING` status flag,
//! expired item channel timestamp clearing, `land_attacks` non-Physical damage isolation,
//! point-targeted tracking spell `Landed` events, and off-the-bar hero/courier Twin Gate
//! channel projection.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, ActionPhase, DamageKind, EventKind, FlightEnd, Inflictor, ItemId, ItemSlot,
    StatusFlags, Team, UnitKind,
};

fn encode_point_tracking_projectile(
    source: u32,
    target_loc: (f32, f32),
    move_speed: i32,
    ability: u32,
    handle: i32,
    launch_tick: i32,
) -> Vec<u8> {
    let loc = pb_msg(&[
        pb_f32(1, target_loc.0),
        pb_f32(2, target_loc.1),
        pb_f32(3, 128.0),
    ]);
    pb_msg(&[
        pb_varint(1, u64::from(source)),
        pb_i32(3, move_speed),
        pb_varint(6, 0),
        pb_varint(7, 0),
        pb_i32(12, launch_tick),
        pb_i32(13, handle),
        pb_bytes(14, &loc),
        pb_varint(18, u64::from(ability)),
    ])
}

/// Shared Tango (`item_tango_single`) carries `lifetime = duration_to_use` (40s = 1200 ticks)
/// in `dotaoss_core`, and `dotaoss_world` projects `ItemView::expires_in = Some(Ticks(life))`.
/// `read_item_view_in` only computes `expires_in` for `ItemId::AEGIS`, leaving shared Tangos
/// with `expires_in: None`.
#[test]
#[ignore = "pv3 RED: read_item_view_in omits ItemView::expires_in for ItemId::TANGO_SINGLE"]
fn shared_tango_reports_expires_in_countdown() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    let name_idx = demo.add_entity_name("item_tango_single");
    let mut item = ItemSpec::new(60, name_idx, 0);
    item.current_charges = 1;
    item.purchase_time = 100.0;
    item.sellable = false;
    item.purchased_price = 0;
    demo.items.push(item);
    demo.rad_hero.items.push((0, Handle::new(60, 1).raw()));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030, // now_secs = 101.0 (1s elapsed of 40s lifetime)
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let snap = out
        .snapshots
        .last()
        .expect("sanity: converted replay must have a snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("sanity: Radiant hero must exist");
    let tango = lina
        .items
        .first()
        .and_then(|s| s.as_ref())
        .expect("sanity: slot 0 must hold shared Tango");
    let tango_single =
        dotaoss_core::item_by_key("item_tango_single").expect("item_tango_single in core");
    assert_eq!(
        tango.id, tango_single,
        "sanity: slot 0 item must resolve to item_tango_single"
    );
    assert_eq!(
        tango.charges,
        Some(1),
        "sanity: shared Tango must report 1 charge"
    );
    let lifetime = dotaoss_core::item_def(tango_single)
        .expect("TANGO_SINGLE def")
        .lifetime;
    assert!(
        lifetime > 0,
        "sanity: TANGO_SINGLE must have positive lifetime in dotaoss_core"
    );
    let expires = tango.expires_in.expect(
        "ItemId::TANGO_SINGLE must report remaining ItemView::expires_in countdown, not None",
    );
    assert!(
        expires.count() > 0 && expires.count() <= lifetime,
        "shared Tango expires_in ({}) must lie within (0, {lifetime}]",
        expires.count()
    );
}

/// `read_controllable_unit_kit` reads Spirit Bear's items (including Town Portal Scroll in slot
/// 15 and inventory items in `0..9`), but never inspects `m_bInAbilityPhase` or
/// `m_flChannelStartTime`, and `UnitKitSnapshot` / `tick_passes` omit `active_item` and
/// `item_channel_elapsed`. When Spirit Bear channels a Town Portal Scroll, `UnitView::active_item`
/// and `UnitView::action_phase` are dropped to `None`.
#[test]
#[ignore = "pv3 RED: Spirit Bear item channel drops UnitView::active_item and UnitActionPhase::Channel"]
fn spirit_bear_item_channel_projects_active_item_and_action_phase() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LINA);
    let tp_name = demo.add_entity_name("item_tpscroll");
    let mut tp = ItemSpec::new(60, tp_name, 0);
    tp.current_charges = 1;
    tp.purchased_price = 100;
    demo.items.push(tp);

    let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_RADIANT, (100.0, 0.0));
    bear.owner_handle = Handle::new(10, 1).raw();
    bear.player_id = 0;
    bear.hp = 1500;
    bear.max_hp = 1500;
    bear.level = Some(4);
    bear.items.push((15, Handle::new(60, 1).raw()));
    demo.npcs.push(bear);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(60, vec![(&[13], Val::F32(100.0))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030, // now_secs = 101.0 (1.0s into 3.0s TP channel)
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let bears: Vec<_> = out
        .snapshots
        .iter()
        .filter_map(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::CreepHero && u.team == Team::Radiant)
        })
        .collect();
    assert!(
        !bears.is_empty(),
        "sanity: Spirit Bear must be projected as UnitKind::CreepHero"
    );
    let last_bear = bears.last().expect("bear snapshot");
    assert_eq!(
        last_bear.town_portal.as_ref().map(|it| it.id),
        Some(ItemId::TOWN_PORTAL_SCROLL),
        "sanity: Spirit Bear must carry Town Portal Scroll in town_portal slot"
    );
    assert_eq!(
        last_bear.active_item(),
        Some(ItemSlot::TOWN_PORTAL),
        "Spirit Bear channeling Town Portal Scroll must project active_item = Some(ItemSlot::TOWN_PORTAL)"
    );
    assert_eq!(
        last_bear.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "Spirit Bear channeling Town Portal Scroll must project ActionPhase::Channel"
    );
}

/// `dotaoss_world` sets `StatusFlags::CHANNELLING` via `World::is_channelling`, which is true for
/// both ability channels and item channels (`ActionState::UseItem { phase: During }`).
/// `tick_passes` passes only `channel.is_some()` (omitting `item_channel_elapsed.is_some()`), so
/// a hero channeling Meteor Hammer or Town Portal Scroll has `UnitActionPhase::Channel` and
/// `active_item` set while `StatusFlags::CHANNELLING` remains unset.
#[test]
fn hero_item_channel_sets_channelling_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    demo.give_rad_item(60, 0, "item_meteor_hammer");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(60, vec![(&[13], Val::F32(100.0))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3016, // now_secs = 100.53s (0.53s into 2.0s Meteor Hammer channel)
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let lina = out
        .snapshots
        .iter()
        .filter_map(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        })
        .find(|u| u.active_item() == Some(ItemSlot::of::<0>()))
        .expect(
            "sanity: Lina must report active_item = Some(slot 0) while channeling Meteor Hammer",
        );
    assert_eq!(
        lina.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "sanity: Lina must project ActionPhase::Channel while channeling Meteor Hammer"
    );
    assert_ne!(
        lina.statuses.bits & StatusFlags::CHANNELLING,
        0,
        "hero channeling an item must set StatusFlags::CHANNELLING (statuses={:#x})",
        lina.statuses.bits
    );
}

/// Unlike `channel_in_progress` for abilities (which bounds elapsed ticks by `max_channel_ticks`),
/// `read_hero_kit` reads `m_flChannelStartTime` on items without checking `item_channel_time` or
/// clamping against the item's channel duration. A stale `m_flChannelStartTime` on Meteor Hammer
/// 15 seconds after a 2-second channel began keeps `active_item` and `UnitActionPhase::Channel`
/// permanently stuck.
#[test]
#[ignore = "pv3 RED: read_hero_kit does not bound item channel_start by item_channel_time"]
fn expired_item_channel_timestamp_does_not_stick_active_item_and_channel_phase() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    demo.give_rad_item(60, 0, "item_meteor_hammer");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(60, vec![(&[13], Val::F32(100.0))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3016, // now_secs ~ 100.53s: inside 2.0s Meteor Hammer channel
        ops: vec![],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3450, // now_secs = 115.0s: 13s past the end of the 2.0s channel
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    assert!(
        out.snapshots.len() >= 4,
        "sanity: must have snapshots both during and after Meteor Hammer channel (got {})",
        out.snapshots.len()
    );
    let during = out.snapshots[2]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("sanity: must have snapshot during Meteor Hammer channel");
    assert_eq!(
        during.active_item(),
        Some(ItemSlot::of::<0>()),
        "sanity: Meteor Hammer must be active_item during its 2.0s channel window"
    );
    assert_eq!(
        during.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "sanity: Meteor Hammer must be in Channel phase during its 2.0s channel window"
    );

    let after = out
        .snapshots
        .last()
        .and_then(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        })
        .expect("sanity: must have late snapshot after channel expired");
    assert_eq!(
        after.active_item(),
        None,
        "stale m_flChannelStartTime 15s after Meteor Hammer channel started must not leave active_item set"
    );
    assert_ne!(
        after.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "stale m_flChannelStartTime past item_channel_time must not leave hero stuck in Channel phase"
    );
}

/// `ProjectileTracker::land_attacks` matches `EventKind::Damaged { inflictor: None, .. }` without
/// requiring `kind == DamageKind::Physical` (and `!removal`). When a ranged hero has two attack
/// missiles in flight and missile #1 lands with both a Physical attack hit and a same-tick
/// Magical `inflictor: None` bonus proc (e.g. Javelin/MKB pierce) while missile #2 is within
/// `BLOW_GAP` (`400u`), `land_attacks` prematurely destroys missile #2 and fabricates a second
/// `ProjectileEnded { reason: Impact }`.
#[test]
fn land_attacks_ignores_non_physical_damage_so_second_missile_survives() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (450.0, 0.0);
    demo.combat_log_names = vec!["npc_dota_hero_lina", "npc_dota_hero_sven"];

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();

    // Launch attack missile #1 at tick 3002 (speed 1000 u/s -> arrives near tick 3015).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(rad_h, dire_h, 1000, true, None, 501, 3002),
        )],
    });
    // Launch attack missile #2 at tick 3008 (at tick 3014 it has traveled 200u -> 250u from target,
    // inside BLOW_GAP = 400u yet still mid-flight).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(rad_h, dire_h, 1000, true, None, 502, 3008),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![],
        msgs: vec![],
    });
    // At tick 3014 (now_secs ~ 100.467s), missile #1 strikes for 60 Physical + 70 Magical bonus
    // damage (both with inflictor = None).
    let phys_hit = encode_combat_log_damage_ex(
        0,
        1,
        None,
        60,
        1, // DOTA_DAMAGE_TYPE_PHYSICAL
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.467,
    );
    let magic_proc = encode_combat_log_damage_ex(
        0,
        1,
        None,
        70,
        2, // DOTA_DAMAGE_TYPE_MAGICAL
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.467,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3014,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[phys_hit, magic_proc]),
        )],
    });

    let out = convert_and_validate(demo.build());
    let both_in_flight = out.snapshots.iter().any(|v| {
        v.projectiles
            .iter()
            .filter(|p| p.homing && p.inflictor.is_none())
            .count()
            == 2
    });
    assert!(
        both_in_flight,
        "sanity: both attack missiles must be simultaneously in flight before tick 3014"
    );

    let (hit_tick, hit_events) = out
        .events
        .iter()
        .find(|(_, evs)| {
            evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::Damaged {
                        kind: DamageKind::Physical,
                        inflictor: None,
                        ..
                    }
                )
            }) && evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::Damaged {
                        kind: DamageKind::Magical,
                        inflictor: None,
                        ..
                    }
                )
            })
        })
        .expect(
            "sanity: hit tick must emit both Physical and Magical inflictor=None Damaged events",
        );

    let ended_impacts = hit_events
        .iter()
        .filter(|ev| {
            matches!(
                ev,
                EventKind::ProjectileEnded {
                    reason: FlightEnd::Impact,
                    ..
                }
            )
        })
        .count();
    let hit_snap = out
        .snapshots
        .iter()
        .find(|v| v.tick.index() == *hit_tick)
        .expect("sanity: snapshot at hit tick must exist");
    let remaining_attacks = hit_snap
        .projectiles
        .iter()
        .filter(|p| p.homing && p.inflictor.is_none())
        .count();
    assert_eq!(
        ended_impacts, 1,
        "same-tick Magical inflictor=None proc must not end missile #2 alongside missile #1"
    );
    assert_eq!(
        remaining_attacks, 1,
        "second attack missile must remain in flight at hit tick after missile #1 lands"
    );
}

#[test]
fn land_attacks_settles_standalone_magical_attack_on_hit_tick() {
    let mut demo = SyntheticDemo::new(HERO_MUERTA, HERO_SVEN);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (450.0, 0.0);
    let veil_mod = demo.add_modifier_name("modifier_muerta_pierce_the_veil_buff");
    let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, veil_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.duration = 6.0;
    demo.modifiers.push(m);
    demo.combat_log_names = vec!["npc_dota_hero_muerta", "npc_dota_hero_sven"];

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_tracking_projectile(rad_h, dire_h, 1000, true, None, 503, 3002),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![],
        msgs: vec![],
    });
    // At tick 3012 (missile ~333u of 450u, within BLOW_GAP = 400u), Muerta's Pierce the Veil
    // magical attack lands with inflictor = None and no accompanying Physical hit.
    let magic_hit = encode_combat_log_damage_ex(
        0,
        1,
        None,
        140,
        2, // DOTA_DAMAGE_TYPE_MAGICAL
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.4,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3012,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[magic_hit]),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3020,
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let (hit_tick, hit_events) = out
        .events
        .iter()
        .find(|(_, evs)| {
            evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::Damaged {
                        kind: DamageKind::Magical,
                        inflictor: None,
                        amount: 140,
                        ..
                    }
                )
            })
        })
        .expect("sanity: magical attack Damaged event must be emitted");
    assert!(
        hit_events.iter().any(|ev| matches!(
            ev,
            EventKind::ProjectileEnded {
                reason: FlightEnd::Impact,
                ..
            }
        )),
        "standalone magical attack must land its missile on the hit tick (tick={hit_tick})"
    );
    let hit_snap = out
        .snapshots
        .iter()
        .find(|v| v.tick.index() == *hit_tick)
        .expect("snapshot at hit tick");
    assert!(
        hit_snap.projectiles.is_empty(),
        "landed magical attack missile must be removed from view.projectiles on the hit tick"
    );
}

/// `dotaoss_world/src/game/systems/tracking.rs` emits `EventKind::Landed` via
/// `emit_point_projectile_landed` when point-targeted tracking spells (`AbilityId::SILENCE`,
/// `AbilityId::FLAMEBREAK`) reach their ground destination. `ProjectileTracker::drain_events`
/// restricts `burst_on_the_ground` strictly to `UseSpec::Grenade | UseSpec::Bloodslinger` items,
/// so a Death Prophet `SILENCE` `TE_Projectile` with an explicit ability handle and resolved
/// `inflictor` emits `ProjectileEnded { reason: Impact }` without emitting `EventKind::Landed`.
#[test]
fn point_targeted_tracking_spell_emits_landed_on_ground_impact() {
    let mut demo = SyntheticDemo::new(HERO_DEATH_PROPHET, HERO_SVEN);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (800.0, 0.0);
    let silence_h = demo.give_rad_ability(40, "death_prophet_silence", 1);

    let rad_h = Handle::new(10, 1).raw();
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            encode_point_tracking_projectile(rad_h, (400.0, 0.0), 1200, silence_h, 77, 3002),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006, // mid-flight (~160u of 400u)
        ops: vec![],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3016, // arrived at (400, 0) -> Impact
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let saw_in_flight = out.snapshots.iter().any(|v| {
        v.projectiles.iter().any(|p| {
            !p.homing
                && p.target.is_none()
                && p.inflictor == Some(Inflictor::Ability(AbilityId::SILENCE))
        })
    });
    assert!(
        saw_in_flight,
        "sanity: TE_Projectile with explicit death_prophet_silence handle must project inflictor = AbilityId::SILENCE"
    );
    let saw_impact = out.events.iter().flat_map(|(_, evs)| evs.iter()).any(|ev| {
        matches!(
            ev,
            EventKind::ProjectileEnded {
                reason: FlightEnd::Impact,
                ..
            }
        )
    });
    assert!(
        saw_impact,
        "sanity: point-targeted Silence projectile must end with FlightEnd::Impact at target_loc"
    );
    let saw_landed = out.events.iter().flat_map(|(_, evs)| evs.iter()).any(|ev| {
        matches!(
            ev,
            EventKind::Landed {
                inflictor: Inflictor::Ability(AbilityId::SILENCE),
                ..
            }
        )
    });
    assert!(
        saw_landed,
        "point-targeted tracking spell Death Prophet Silence must emit EventKind::Landed on ground impact"
    );
}

/// `read_hero_kit` skips `cast_in_progress` and `channel_in_progress` whenever `off_the_bar` is
/// true (`!shown_on_bar && sub_parent.is_none()`). Hidden utility abilities such as
/// `AbilityId::TWIN_GATE_WARP` (`twin_gate_portal_warp`) live in `UnitView::hidden_abilities`,
/// so channeling a Twin Gate drops `UnitView::channel`, `UnitActionPhase::Channel`, and
/// `StatusFlags::CHANNELLING` (despite `dotaoss_world` projecting them and `dotaoss_client_sdk`
/// accepting `max_channel_ticks(TWIN_GATE_WARP) > 0`).
#[test]
#[ignore = "pv3 RED: read_hero_kit skips channel_in_progress for off-the-bar utility abilities like Twin Gate Warp"]
fn hero_off_bar_utility_channel_projects_channel_view_and_action_phase() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    demo.give_rad_hidden_ability(40, "twin_gate_portal_warp", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(40, vec![(&[9], Val::F32(100.0))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030, // now_secs = 101.0 (1.0s into 3.0s Twin Gate warp)
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let lina = out
        .snapshots
        .last()
        .and_then(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        })
        .expect("sanity: Radiant Lina must exist");
    assert!(
        lina.hidden_abilities()
            .iter()
            .any(|ab| ab.id == AbilityId::TWIN_GATE_WARP),
        "sanity: twin_gate_portal_warp must appear in hero.hidden_abilities"
    );
    assert_eq!(
        lina.action.and_then(|a| a.inflictor),
        Some(Inflictor::Ability(AbilityId::TWIN_GATE_WARP)),
        "hero channeling off-the-bar Twin Gate Warp must project UnitView::action inflictor"
    );
    assert_eq!(
        lina.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "hero channeling off-the-bar Twin Gate Warp must project ActionPhase::Channel"
    );
}

/// `read_courier_kit` skips abilities outside `COURIER_ABILITIES` (such as
/// `twin_gate_portal_warp`), hardcodes `active_cast: None, active_channel: None`, and
/// `tick_passes` ignores `ckit.active_channel`. When a courier channels Twin Gate Warp
/// (which `dotaoss_world` grants via `every_units_interactions` and `read_courier_kit` itself
/// exposes in `hidden_abilities`), `UnitView::channel` and `UnitActionPhase::Channel` are dropped.
#[test]
#[ignore = "pv3 RED: read_courier_kit ignores off-bar ability channels and hardcodes active_channel=None"]
fn courier_twin_gate_warp_channel_projects_channel_view_and_action_phase() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SVEN);
    let warp_name = demo.add_entity_name("twin_gate_portal_warp");
    let mut warp_ab = AbilitySpec::new(50, warp_name, 1);
    warp_ab.hidden = true;
    demo.abilities.push(warp_ab);

    let mut courier = NpcSpec::new(25, CLS_COURIER, TEAM_RADIANT, (100.0, 0.0));
    courier.owner_handle = Handle::new(10, 1).raw();
    courier.player_id = 0;
    courier.hp = 150;
    courier.max_hp = 150;
    courier.abilities.push(Handle::new(50, 1).raw());
    demo.npcs.push(courier);
    demo.rad_courier_handle = Some(Handle::new(25, 1).raw());

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(50, vec![(&[9], Val::F32(100.0))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030, // now_secs = 101.0 (1.0s into 3.0s Twin Gate warp)
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    let courier_view = out
        .snapshots
        .last()
        .and_then(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Courier && u.team == Team::Radiant)
        })
        .expect("sanity: Radiant courier must exist");
    assert!(
        courier_view
            .hidden_abilities()
            .iter()
            .any(|ab| ab.id == AbilityId::TWIN_GATE_WARP),
        "sanity: courier must expose TWIN_GATE_WARP in hidden_abilities"
    );
    assert_eq!(
        courier_view.action.and_then(|a| a.inflictor),
        Some(Inflictor::Ability(AbilityId::TWIN_GATE_WARP)),
        "courier channeling Twin Gate Warp must project UnitView::action inflictor"
    );
    assert_eq!(
        courier_view.action.map(|p| p.phase),
        Some(ActionPhase::Channel),
        "courier channeling Twin Gate Warp must project ActionPhase::Channel"
    );
}
