//! Non-hero combat facts, derived combat stats and pooled lane creeps.

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotadem::kinds::combat_log;
use dotaoss_proto::EventKind;
use parity_support::*;

const DIRE_MELEE: &str = "npc_dota_creep_badguys_melee";
const RADIANT_MELEE: &str = "npc_dota_creep_goodguys_melee";

fn events(replay: &DecodedReplay) -> impl Iterator<Item = &EventKind> {
    replay.events.iter().flat_map(|(_, events)| events)
}

fn combat_line(kind: i32, attacker: u32, target: u32, attacker_team: i32) -> Vec<Vec<u8>> {
    let target_team = if attacker_team == TEAM_RADIANT {
        TEAM_DIRE
    } else {
        TEAM_RADIANT
    };
    vec![
        pb_i32(1, kind),
        pb_varint(2, u64::from(target)),
        pb_varint(4, u64::from(attacker)),
        pb_i32(28, attacker_team),
        pb_i32(29, target_team),
    ]
}

/// Two Dire melee creeps of the same name in front of the Radiant hero: only the state of the
/// match tells which of them a combat log line speaks of.
fn two_dire_creeps(demo: &mut SyntheticMatch) {
    let name = demo.add_unit_name(DIRE_MELEE);
    for (idx, x) in [(25, 150.0), (26, 250.0)] {
        let mut creep = NpcSpec::new(idx, CLS_CREEP_LANE, TEAM_DIRE, (x, 0.0));
        creep.unit_name_idx = Some(name);
        demo.npcs.push(creep);
    }
}

#[test]
fn a_heroes_last_hit_on_a_lane_creep_reports_the_creeps_death() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    two_dire_creeps(&mut demo);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let creep = demo.add_combat_log_name(DIRE_MELEE);
    let mut death = combat_line(combat_log::DEATH, antimage, creep, TEAM_RADIANT);
    death.extend([pb_varint(8, 1), pb_i32(14, 0)]);
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Update(
                26,
                vec![(NPC_LIFE_STATE, Val::I32(1)), (NPC_HP, Val::I32(0))],
            )],
            msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&death))],
        },
        ExtraTick {
            server_tick: 3004,
            ops: vec![DeltaEnt::Delete(26)],
            msgs: vec![],
        },
    ]);
    let replay = convert_and_validate(demo.build());

    let deaths: Vec<_> = events(&replay)
        .filter(|event| matches!(event, EventKind::Died { .. }))
        .collect();
    assert!(
        deaths.iter().any(|event| matches!(event,
            EventKind::Died { unit, killer: Some(killer), denied: false, .. }
            if unit.index() == 26 && killer.index() == 10
        )),
        "the creep the hero last hit must fall as a `Died` with the hero as its killer, as \
         every unit's death does on the live server; got deaths {deaths:?}"
    );
}

#[test]
fn a_last_hits_gold_is_the_creep_deaths_bounty() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    two_dire_creeps(&mut demo);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let creep = demo.add_combat_log_name(DIRE_MELEE);
    let gold = pb_msg(&[
        pb_i32(1, combat_log::GOLD),
        pb_varint(2, u64::from(antimage)),
        pb_i32(13, 39),
        pb_f32(15, 100.05),
        pb_i32(23, 13),
    ]);
    let mut death = combat_line(combat_log::DEATH, antimage, creep, TEAM_RADIANT);
    death.extend([pb_varint(8, 1), pb_i32(14, 0), pb_f32(15, 100.05)]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            25,
            vec![(NPC_LIFE_STATE, Val::I32(1)), (NPC_HP, Val::I32(0))],
        )],
        msgs: vec![
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, gold),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&death)),
        ],
    });
    let replay = convert_and_validate(demo.build());

    let paid: Vec<_> = events(&replay)
        .filter(|event| matches!(event, EventKind::Paid { .. }))
        .collect();
    assert!(
        paid.iter().any(|event| matches!(event,
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount: 39, .. },
                from: Some(unit),
                ..
            } if unit.index() == 25
        )),
        "the 39 gold the last hit paid is reported on EventKind::Paid; got {paid:?}"
    );
}

#[test]
fn roshans_fall_names_its_physical_killer() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let roshan = demo.add_combat_log_name("npc_dota_roshan");
    let death = pb_msg(&[
        pb_i32(1, combat_log::DEATH),
        pb_varint(2, u64::from(roshan)),
        pb_varint(4, u64::from(antimage)),
        pb_i32(28, TEAM_RADIANT),
        pb_i32(29, TEAM_NEUTRAL),
        pb_varint(8, 1),
    ]);
    demo.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, death));
    let replay = convert_and_validate(demo.build());

    let falls: Vec<_> = events(&replay)
        .filter(|event| matches!(event, EventKind::BossFell { .. }))
        .collect();
    assert!(
        matches!(falls.as_slice(), [EventKind::BossFell { killer: Some(killer), .. }] if killer.index() == 10),
        "Roshan's fall names the hero that dealt the killing blow, as the live server does; got \
         {falls:?}"
    );
}

#[test]
fn a_heroes_attack_on_a_lane_creep_reports_the_damage() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    two_dire_creeps(&mut demo);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let creep = demo.add_combat_log_name(DIRE_MELEE);
    let mut damage = combat_line(combat_log::DAMAGE, antimage, creep, TEAM_RADIANT);
    damage.extend([pb_varint(8, 1), pb_i32(13, 60), pb_i32(14, 490)]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(26, vec![(NPC_HP, Val::I32(490))])],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&damage))],
    });
    let replay = convert_and_validate(demo.build());

    let damaged: Vec<_> = events(&replay)
        .filter(|event| matches!(event, EventKind::Damaged { .. }))
        .collect();
    assert!(
        damaged.iter().any(|event| matches!(event,
            EventKind::Damaged { source: Some(source), target, amount: 60, .. }
            if source.index() == 10 && target.index() == 26
        )),
        "the creep whose health fell to the line's 490 took the hero's 60 damage; got {damaged:?}"
    );
}

#[test]
fn a_lane_creeps_attack_on_a_hero_names_the_creep_as_its_source() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let name = demo.add_unit_name(DIRE_MELEE);
    let mut creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_DIRE, (150.0, 0.0));
    creep.unit_name_idx = Some(name);
    demo.npcs.push(creep);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let creep = demo.add_combat_log_name(DIRE_MELEE);
    let mut damage = combat_line(combat_log::DAMAGE, creep, antimage, TEAM_DIRE);
    damage.extend([pb_varint(10, 1), pb_i32(13, 20), pb_i32(14, 980)]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, vec![(HERO_HP, Val::I32(980))])],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&damage))],
    });
    let replay = convert_and_validate(demo.build());

    let damaged: Vec<_> = events(&replay)
        .filter(|event| matches!(event, EventKind::Damaged { target, .. } if target.index() == 10))
        .collect();
    assert!(
        damaged.iter().any(|event| matches!(event,
            EventKind::Damaged { source: Some(source), amount: 20, .. } if source.index() == 25
        )),
        "the only creep of that name hit the hero, so the damage must name it as its source; \
         got {damaged:?}"
    );
}

/// The Radiant hero's unit on the first snapshot, wearing `modifier` at level 1 when given one.
fn antimage_wearing(modifier: Option<&'static str>) -> dotaoss_proto::UnitView {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    if let Some(name) = modifier {
        let class = demo.add_modifier_name(name);
        demo.modifiers.push(ModSpec {
            parent_handle: Handle::new(10, 1).raw(),
            index: 0,
            serial_num: 1,
            modifier_class: class,
            ability_level: 1,
            creation_time: 99.0,
            duration: 3.0,
            caster_handle: None,
            ability_handle: None,
        });
    }
    let replay = convert_and_validate(demo.build());
    replay.snapshots[0]
        .units
        .iter()
        .find(|unit| unit.id.index() == 10)
        .expect("the Radiant hero stands")
        .clone()
}

#[test]
fn curse_of_avernus_attack_speed_counts_in_an_allied_attackers_attack_speed() {
    let plain = antimage_wearing(None).attack_speed;
    let cursed = antimage_wearing(Some("modifier_abaddon_frostmourne_buff")).attack_speed;
    let bonus = dotaoss_core::heroes::abaddon::data::ABADDON_FROSTMOURNE_V
        .curse_attack_speed
        .first()
        .int();

    assert_eq!(
        cursed - plain,
        dotaoss_proto::Fixed::from_int(bonus),
        "an ally attacking a cursed target gains Curse of Avernus's level-1 attack speed, as the \
         live server's buff grants it (plain {plain}, cursed {cursed})"
    );
}

#[test]
fn an_earthshock_slow_lowers_the_victims_move_speed() {
    let plain = antimage_wearing(None).move_speed;
    let slowed = antimage_wearing(Some("modifier_ursa_earthshock")).move_speed;
    let slow_pct = dotaoss_core::heroes::ursa::data::URSA_EARTHSHOCK_V
        .movement_slow
        .first()
        .int();
    let expected = plain.raw as i64 * i64::from(100 + slow_pct) / 100;

    assert!(
        (i64::from(slowed.raw) - expected).abs() <= i64::from(dotaoss_proto::Fixed::ONE.raw),
        "a level-1 Earthshock slows its victim by {}%, as the live server's slow does: \
         plain {plain:?}, slowed {slowed:?}",
        -slow_pct
    );
}

/// A Radiant melee creep Source creates undrawn on tick 3002 and first draws on tick 3006.
fn pooled_creep_replay() -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let name = demo.add_unit_name(RADIANT_MELEE);
    let mut creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_RADIANT, (-2000.0, -2000.0));
    creep.unit_name_idx = Some(name);
    let mut pooled = creep.fields();
    pooled.push((NPC_EFFECTS, Val::U32(S2_EF_NODRAW)));
    let mut drawn = pos_updates(-1500.0, -1700.0);
    drawn.push((NPC_EFFECTS, Val::U32(0)));
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Create(25, CLS_CREEP_LANE, pooled)],
            msgs: vec![],
        },
        ExtraTick {
            server_tick: 3004,
            ops: vec![],
            msgs: vec![],
        },
        ExtraTick {
            server_tick: 3006,
            ops: vec![DeltaEnt::Update(25, drawn)],
            msgs: vec![],
        },
    ]);
    convert_and_validate(demo.build())
}

#[test]
fn a_pooled_lane_creep_is_in_no_view_before_it_is_drawn() {
    let replay = pooled_creep_replay();

    let views = replay
        .snapshots
        .iter()
        .chain(replay.team_snapshots.iter().flatten());
    let early: Vec<_> = views
        .filter(|view| view.tick < dotaoss_proto::Tick::new(3006))
        .filter(|view| {
            view.units
                .iter()
                .any(|unit| unit.kind == dotaoss_proto::UnitKind::CreepMelee)
        })
        .map(|view| (view.tick, view.viewer))
        .collect();
    assert!(
        early.is_empty(),
        "a creep Source has not drawn yet has not spawned and belongs to no view; held by {early:?}"
    );
}

/// Dota keeps Elder Titan's spirit beside him between two casts, and a Death Ward for the shots
/// still under way once its channel is over: alive, and undrawn.
#[test]
fn a_summon_put_away_is_in_no_view_until_it_is_drawn_again() {
    for (class, key) in [
        (CLS_ASTRAL_SPIRIT, "npc_dota_elder_titan_ancestral_spirit"),
        (CLS_DEATH_WARD, "npc_dota_witch_doctor_death_ward"),
    ] {
        let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
        let name = demo.add_unit_name(key);
        let mut summon = NpcSpec::new(25, class, TEAM_RADIANT, (-2000.0, -2000.0));
        summon.unit_name_idx = Some(name);
        let effects = |bits| vec![(NPC_EFFECTS, Val::U32(bits))];
        let ticks = [
            (3002, DeltaEnt::Create(25, class, summon.fields())),
            (3004, DeltaEnt::Update(25, effects(S2_EF_NODRAW))),
            (3006, DeltaEnt::Update(25, effects(0))),
        ];
        demo.extra_ticks
            .extend(ticks.map(|(server_tick, op)| ExtraTick {
                server_tick,
                ops: vec![op],
                msgs: vec![],
            }));
        let replay = convert_and_validate(demo.build());
        let told = [3002, 3004, 3006].map(|tick| {
            let at = dotaoss_proto::Tick::new(tick);
            let view = replay.snapshots.iter().find(|view| view.tick == at);
            let view = view.expect("a view of each tick");
            view.units.iter().any(|unit| unit.id.index() == 25)
        });
        assert_eq!(told, [true, false, true], "{key}");
    }
}

#[cfg(feature = "viewer")]
#[test]
fn a_pooled_lane_creep_is_announced_where_and_when_it_is_drawn() {
    let replay = pooled_creep_replay();

    let (drawn_tick, spawn_point) = replay
        .snapshots
        .iter()
        .find_map(|view| {
            let unit = view.units.iter().find(|unit| {
                unit.id.index() == 25
                    && unit.statuses.bits & dotaoss_proto::StatusFlags::HIDDEN_BODY == 0
            })?;
            Some((view.tick, unit.pos))
        })
        .expect("the creep is drawn once it spawns");
    let spawns: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(tick, events)| events.iter().map(move |event| (*tick, event)))
        .filter(
            |(_, event)| matches!(event, EventKind::UnitSpawned { unit, .. } if unit.index() == 25),
        )
        .collect();
    assert!(
        matches!(spawns.as_slice(), [(tick, EventKind::UnitSpawned { at, .. })]
            if *tick == drawn_tick.index() && *at == spawn_point),
        "a creep Source pools out of sight must spawn once, on tick {drawn_tick:?} where it is \
         first drawn, at its spawn point; got {spawns:?}"
    );
}
