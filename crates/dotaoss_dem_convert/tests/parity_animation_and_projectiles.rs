//! Action timing and projectile reconstruction through replay playback.

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_proto::{
    ActionPhase, Beat, EventKind, Fixed, FlightEnd, HeroId, Inflictor, ItemId, ProjectileModel,
    Team,
};
use parity_support::*;

const ATTACK_ACTIVITY: i32 = 1503;

fn tick(server_tick: u32, ops: Vec<DeltaEnt>, msgs: Vec<(u32, Vec<u8>)>) -> ExtraTick {
    ExtraTick {
        server_tick,
        ops,
        msgs,
    }
}

fn tracking_attack(source: Handle, target: Handle, launch_tick: i32) -> (u32, Vec<u8>) {
    (
        DOTA_UM_TE_PROJECTILE,
        pb_msg(&[
            pb_varint(1, u64::from(source.raw())),
            pb_varint(2, u64::from(target.raw())),
            pb_i32(3, 900),
            pb_varint(7, 1),
            pb_i32(12, launch_tick),
            pb_i32(13, 701),
        ]),
    )
}

fn linear_projectile(
    speed: (f32, f32),
    acceleration: Option<(f32, f32)>,
    distance: f32,
) -> (u32, Vec<u8>) {
    let vector = |(x, y)| pb_msg(&[pb_f32(1, x), pb_f32(2, y)]);
    let mut fields = vec![
        pb_bytes(1, &vector((0.0, 0.0))),
        pb_bytes(2, &vector(speed)),
        pb_i32(4, 10),
        pb_i32(6, 751),
        pb_f32(11, distance),
    ];
    if let Some(acceleration) = acceleration {
        fields.push(pb_bytes(7, &vector(acceleration)));
    }
    (DOTA_UM_CREATE_LINEAR_PROJECTILE, pb_msg(&fields))
}

#[test]
fn attack_windup_uses_animation_beats_at_the_units_attack_speed() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.rad_hero.network_activity = ATTACK_ACTIVITY;
    let replay = convert_and_validate(demo.build());

    let view = &replay.snapshots[1];
    let unit = view
        .units
        .iter()
        .find(|unit| unit.id.index() == 10)
        .unwrap();
    let phase = unit.action.expect("second sample of the attack windup");
    assert_eq!(phase.phase, ActionPhase::AttackWindup);
    let clock_beats = Beat::at(view.tick)
        .get()
        .saturating_sub(phase.phase_zero.get());
    assert_eq!(clock_beats, 2 * Beat::PER_TICK);
    let gain = u64::from(dotaoss_core::attack_gain(unit.attack_speed));
    assert_eq!(clock_beats * gain / Beat::PER_TICK, 2 * gain);
}

#[test]
fn recycled_units_start_a_fresh_attack_windup() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let creep = NpcSpec::new(15, CLS_CREEP_LANE, TEAM_DIRE, (400.0, 0.0));
    let mut fields = creep.fields();
    fields.iter_mut().find(|(path, _)| *path == [9]).unwrap().1 = Val::I32(ATTACK_ACTIVITY);
    demo.extra_ticks.push(tick(
        3002,
        vec![DeltaEnt::Create(15, CLS_CREEP_LANE, fields.clone())],
        vec![],
    ));
    demo.extra_ticks.push(tick(
        3004,
        vec![DeltaEnt::CreateWithSerial(15, CLS_CREEP_LANE, 2, fields)],
        vec![],
    ));
    let replay = convert_and_validate(demo.build());

    let before = replay.snapshots[1]
        .units
        .iter()
        .find(|u| u.id.index() == 15)
        .unwrap();
    let after = replay.snapshots[2]
        .units
        .iter()
        .find(|u| u.id.index() == 15)
        .unwrap();
    assert_ne!(before.id, after.id);
    assert_eq!(
        after.action.unwrap().phase_zero,
        Beat::at(replay.snapshots[2].tick)
    );
}

#[test]
fn an_ability_cannot_channel_before_its_source_start_time() {
    let mut demo = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_ANTIMAGE);
    let name = demo.add_entity_name("pudge_dismember");
    let mut dismember = AbilitySpec::new(20, name, 1);
    dismember.channel_start = 101.0;
    demo.abilities.push(dismember);
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());
    demo.extra_ticks.push(tick(3032, vec![], vec![]));
    let replay = convert_and_validate(demo.build());

    let caster = |idx: usize| {
        replay.snapshots[idx]
            .units
            .iter()
            .find(|u| u.id.index() == 10)
            .unwrap()
    };
    assert!(
        !caster(0)
            .action
            .is_some_and(|a| a.phase == ActionPhase::Channel)
    );
    let action = caster(1).action.expect("channel after its start time");
    assert_eq!(action.phase, ActionPhase::Channel);
    assert_eq!(
        action.inflictor,
        Some(Inflictor::Ability(dotaoss_proto::AbilityId::DISMEMBER))
    );
    assert!(Beat::at(replay.snapshots[1].tick).get() >= action.phase_zero.get());
}

#[test]
fn a_tracking_launch_does_not_borrow_a_recycled_sources_identity() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.dire_hero.pos = (900.0, 0.0);
    demo.tick1_msgs.push(tracking_attack(
        Handle::new(10, 2),
        Handle::new(11, 1),
        3000,
    ));
    let replay = convert_and_validate(demo.build());

    assert!(
        replay
            .snapshots
            .iter()
            .all(|view| view.projectiles.is_empty())
    );
    assert!(
        !replay
            .events
            .iter()
            .flat_map(|(_, events)| events)
            .any(|event| { matches!(event, EventKind::ProjectileLaunched { .. }) })
    );
}

#[test]
fn the_old_tracking_flight_ends_when_its_targets_slot_is_recycled() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let creep = NpcSpec::new(15, CLS_CREEP_LANE, TEAM_DIRE, (900.0, 0.0));
    demo.npcs.push(creep);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![tracking_attack(
            Handle::new(10, 1),
            Handle::new(15, 1),
            3002,
        )],
    ));
    let replacement = NpcSpec::new(15, CLS_CREEP_LANE, TEAM_DIRE, (0.0, 900.0));
    demo.extra_ticks.push(tick(
        3004,
        vec![DeltaEnt::CreateWithSerial(
            15,
            CLS_CREEP_LANE,
            2,
            replacement.fields(),
        )],
        vec![],
    ));
    let replay = convert_and_validate(demo.build());

    let launch = &replay.snapshots[1].projectiles[0];
    assert_eq!(launch.target.unwrap().index(), 15);
    assert!(replay.snapshots[2].projectiles.is_empty());
    assert!(
        replay
            .events
            .iter()
            .flat_map(|(_, events)| events)
            .any(|event| {
                matches!(event, EventKind::ProjectileEnded {
            missile, target: None, reason: FlightEnd::Expired, ..
        } if *missile == launch.id)
            })
    );
}

#[test]
fn an_attack_missile_keeps_its_launch_model_after_the_attacker_dies() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.dire_hero.pos = (900.0, 0.0);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![tracking_attack(
            Handle::new(10, 1),
            Handle::new(11, 1),
            3002,
        )],
    ));
    demo.extra_ticks.push(tick(
        3004,
        vec![DeltaEnt::Update(
            10,
            vec![(HERO_LIFE_STATE, Val::I32(2)), (HERO_HP, Val::I32(0))],
        )],
        vec![],
    ));
    let replay = convert_and_validate(demo.build());

    let missile = &replay.snapshots[2].projectiles[0];
    assert_eq!(missile.source, None);
    assert_eq!(missile.model, Some(ProjectileModel::Hero(HeroId::LINA)));
}

#[test]
fn a_dominated_neutral_creep_keeps_its_neutral_attack_model() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.dire_hero.pos = (900.0, 0.0);
    let name = demo.add_unit_name("npc_dota_neutral_satyr_soulstealer");
    let mut creep = NpcSpec::new(15, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (100.0, 0.0));
    creep.unit_name_idx = Some(name);
    creep.owner_handle = Handle::new(10, 1).raw();
    demo.npcs.push(creep);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![tracking_attack(
            Handle::new(15, 1),
            Handle::new(11, 1),
            3002,
        )],
    ));
    let replay = convert_and_validate(demo.build());

    let view = &replay.team_snapshots[0][1];
    let projectile = &view.projectiles[0];
    let source = view.unit(projectile.source.unwrap()).unwrap();
    assert_eq!(projectile.team, Team::Radiant);
    assert_eq!(
        projectile.model,
        Some(ProjectileModel::Neutral(source.neutral_creep.unwrap()))
    );
}

#[test]
fn a_tracking_launch_starts_at_the_source_when_its_packet_is_sampled() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.dire_hero.pos = (900.0, 0.0);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![tracking_attack(
            Handle::new(10, 1),
            Handle::new(11, 1),
            3002,
        )],
    ));
    let replay = convert_and_validate(demo.build());

    let view = &replay.snapshots[1];
    let projectile = &view.projectiles[0];
    assert_eq!(
        projectile.pos,
        view.unit(projectile.source.unwrap()).unwrap().pos
    );
    assert_ne!(replay.snapshots[2].projectiles[0].pos, projectile.pos);
}

#[test]
fn a_projectile_in_the_first_playable_packet_uses_the_current_clock() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.dire_hero.pos = (900.0, 0.0);
    demo.tick1_msgs.push(tracking_attack(
        Handle::new(10, 1),
        Handle::new(11, 1),
        3000,
    ));
    let replay = convert_and_validate(demo.build());

    assert_eq!(replay.snapshots[0].projectiles.len(), 1);
    assert_eq!(
        replay.snapshots[1].projectiles[0].id,
        replay.snapshots[0].projectiles[0].id
    );
}

#[test]
fn a_linear_projectile_uses_the_packet_acceleration() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![linear_projectile((900.0, 0.0), Some((0.0, 900.0)), 900.0)],
    ));
    demo.extra_ticks.push(tick(3008, vec![], vec![]));
    let replay = convert_and_validate(demo.build());

    let origin = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .unwrap()
        .pos;
    let displacement = replay.snapshots[2].projectiles[0].pos.y.raw - origin.y.raw;
    let expected = Fixed::from_int(18).raw;
    // 0.5 * 900 * (6 / 30)^2, with the same precision as the source timestamps.
    assert!(
        displacement.abs_diff(expected) < 128,
        "vertical displacement was {displacement}"
    );
}

#[test]
fn a_linear_projectile_expires_at_its_range_limit() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.extra_ticks.push(tick(
        3002,
        vec![],
        vec![linear_projectile((1200.0, 0.0), None, 100.0)],
    ));
    demo.extra_ticks.push(tick(3006, vec![], vec![]));
    let replay = convert_and_validate(demo.build());

    let from = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .unwrap()
        .pos;
    let impact = replay
        .events
        .iter()
        .flat_map(|(_, events)| events)
        .find_map(|event| match event {
            EventKind::ProjectileEnded {
                at,
                reason: FlightEnd::Expired,
                ..
            } => Some(*at),
            _ => None,
        })
        .unwrap();
    assert_eq!(impact.x.raw - from.x.raw, Fixed::from_int(100).raw);
    assert_eq!(impact.y, from.y);
}

#[test]
fn an_identified_grenade_flight_emits_its_point_landing() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let name = demo.add_entity_name("item_blood_grenade");
    demo.items.push(ItemSpec::new(20, name, 0));
    let target = pb_msg(&[pb_f32(1, 90.0), pb_f32(2, 0.0)]);
    let launch = pb_msg(&[
        pb_varint(1, u64::from(Handle::new(10, 1).raw())),
        pb_i32(3, 900),
        pb_i32(12, 3000),
        pb_i32(13, 750),
        pb_bytes(14, &target),
        pb_varint(18, u64::from(Handle::new(20, 1).raw())),
    ]);
    demo.tick1_msgs.push((DOTA_UM_TE_PROJECTILE, launch));
    demo.extra_ticks.push(tick(3006, vec![], vec![]));

    let replay = convert_and_validate(demo.build());
    let arc = &replay.snapshots[0].projectiles[0];
    let inflictor = Inflictor::Item(ItemId::BLOOD_GRENADE);
    assert_eq!(arc.inflictor, Some(inflictor));
    assert!(replay.events.iter().flat_map(|(_, events)| events).any(|event| {
        matches!(event, EventKind::Landed { caster: Some(caster), missile: Some(missile), inflictor: with, at }
            if caster.index() == 10 && *missile == arc.id && *with == inflictor
                && at.x - arc.pos.x == Fixed::from_int(90) && at.y == arc.pos.y)
    }));
}

fn hook_demo(hidden_caster: bool, include_linear_packet: bool) -> SyntheticMatch {
    let mut demo = SyntheticMatch::new(CLS_HERO_PUDGE, CLS_HERO_SVEN);
    demo.rad_hero.state64 = if hidden_caster { 1 << 7 } else { 0 }; // Invisible
    demo.dire_hero.pos = (700.0, 0.0);
    let ability = demo.add_entity_name("pudge_meat_hook");
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());
    demo.abilities.push(AbilitySpec::new(20, ability, 4));
    let caster = demo.add_combat_log_name("npc_dota_hero_pudge");
    let hook = demo.add_combat_log_name("pudge_meat_hook");
    let mut messages = vec![
        (
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_pos(5, 10, 20, 700.0, 0.0),
        ),
        (
            DOTA_UM_COMBAT_LOG_DATA_HLTV,
            encode_combat_log_ability(caster, None, hook, TEAM_RADIANT as u32, false, 100.07),
        ),
    ];
    if include_linear_packet {
        messages.push(linear_projectile((1600.0, 0.0), None, 1300.0));
    }
    demo.extra_ticks.push(tick(3002, vec![], messages));
    demo.extra_ticks.push(tick(3004, vec![], vec![]));
    demo
}

#[test]
fn a_hook_reported_by_a_linear_packet_and_a_cast_has_one_tether_per_viewer() {
    let replay = convert_and_validate(hook_demo(false, true).build());

    for view in &replay.team_snapshots[0][1..] {
        assert_eq!(view.tethers.len(), 1);
        assert_eq!(
            view.tethers[0].id,
            replay.team_snapshots[0][1].tethers[0].id
        );
    }
}

#[test]
fn a_hook_span_does_not_reveal_a_hidden_caster_position() {
    let replay = convert_and_validate(hook_demo(true, false).build());

    let full = &replay.snapshots[2];
    let caster = full.units.iter().find(|u| u.id.index() == 10).unwrap();
    assert!(!caster.seen_by.unwrap().dire);
    let enemy = &replay.team_snapshots[1][2];
    let tether = enemy
        .tethers
        .first()
        .expect("visible head of the enemy hook");
    assert!(tether.head.is_some());
    assert!(tether.source.is_none());
    assert!(tether.spans.iter().all(|span| span.start != caster.pos));
}
