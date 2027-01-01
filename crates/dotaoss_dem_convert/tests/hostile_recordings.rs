//! Recordings that no server writes: whatever numbers a `.dem` tells and however many things it
//! puts on a unit, the converter gives a clean error or a `.drp` that decodes, and never panics
//! (a release build checks its arithmetic too).

#![forbid(unsafe_code)]

mod parity_support;

use std::io::{Cursor, Read};

use dotadem::Handle;
use dotadem::kinds::{combat_log, dota_user_messages};
use dotaoss_core::rules;
use dotaoss_dem_convert::{
    ConvertError, ConvertOptions, ConvertStats, SUPPORTED_BUILD_NUM, convert_reader,
};
use dotaoss_proto::limits::MAX_EFFECTS_PER_UNIT;
use dotaoss_proto::{
    EffectId, EventKind, FrameReader, FullRecord, ReplayRecord, ServerMsg, Team, UnitView,
};
use dotaoss_replay::reader::UnpackedReplay;
use parity_support::*;

/// Converts a demo, returning all emitted snapshots alongside its conversion statistics.
fn convert_with_stats(
    name: &str,
    dem: Vec<u8>,
) -> Result<(Vec<FullRecord>, ConvertStats), ConvertError> {
    let out =
        std::env::temp_dir().join(format!("dotaoss-hostile-{name}-{}.drp", std::process::id()));
    let options = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let result = convert_reader(Cursor::new(dem), &out, &options);
    let written = std::fs::read(&out);
    if written.is_ok() {
        std::fs::remove_file(&out).expect("remove the replay");
    }
    let stats = result?;
    let mut unpacked = Vec::new();
    UnpackedReplay::new(Cursor::new(written.expect("a replay")))
        .read_to_end(&mut unpacked)
        .expect("decompress");
    let mut reader = FrameReader::new();
    let mut snapshots = Vec::new();
    for chunk in unpacked.chunks(64 * 1024) {
        reader.push(chunk).expect("room for a chunk");
        while let Some(record) = reader.next_message().expect("a record that decodes") {
            if let ReplayRecord::Msg(ServerMsg::Spectate(record)) = record {
                snapshots.push(*record);
            }
        }
    }
    assert_eq!(reader.buffered_len(), 0, "no record is cut short");
    Ok((snapshots, stats))
}

/// Converts a demo and reads every record of the replay back, as any reader of it has to.
fn converted(name: &str, dem: Vec<u8>) -> Result<Vec<FullRecord>, ConvertError> {
    convert_with_stats(name, dem).map(|(snapshots, _)| snapshots)
}

fn opened(name: &str, dem: Vec<u8>) -> Vec<FullRecord> {
    let snapshots = converted(name, dem).expect("the demo converts");
    assert!(!snapshots.is_empty(), "{name} shows nothing");
    snapshots
}

fn unit_of(record: &FullRecord, index: u32) -> &UnitView {
    let mut units = record.view.units.iter();
    units.find(|unit| unit.id.index() == index).expect("a unit")
}

/// The keys of every effect, which are the names of Source modifiers.
fn modifier_names() -> Vec<&'static str> {
    let named = |key: &&str| key.starts_with("modifier_");
    dotaoss_core::EFFECTS
        .iter()
        .map(|row| row.key)
        .filter(named)
        .collect()
}

// -------------------------------------------------------------------------------------------------
// The header
// -------------------------------------------------------------------------------------------------

/// Where the first frame of a demo begins: past its magic and its two offsets.
const FIRST_FRAME: usize = 16;

fn two_heroes() -> SyntheticMatch {
    SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA)
}

#[test]
fn a_recording_that_names_no_build_is_refused() {
    let mut dem = two_heroes().build();
    let header = dem_file_header(HEADER_BUILD);
    assert_eq!(dem[FIRST_FRAME..][..header.len()], header);
    dem.drain(FIRST_FRAME..FIRST_FRAME + header.len());
    let err = converted("no-header", dem).expect_err("missing header must fail");
    assert!(
        matches!(
            err,
            ConvertError::UnsupportedBuild {
                build: None,
                supported: SUPPORTED_BUILD_NUM,
            }
        ),
        "{err:?}"
    );
    let msg = err.to_string();
    assert!(
        msg.contains("missing") && msg.contains(&SUPPORTED_BUILD_NUM.to_string()),
        "missing-header error must name 'missing' and supported build {SUPPORTED_BUILD_NUM}: {msg}"
    );
}

#[test]
fn a_header_without_build_num_is_refused() {
    let mut dem = two_heroes().build();
    let header = dem_file_header(HEADER_BUILD);
    assert_eq!(dem[FIRST_FRAME..][..header.len()], header);
    dem.splice(
        FIRST_FRAME..FIRST_FRAME + header.len(),
        dem_file_header_opt(None),
    );
    let err =
        converted("header-no-build-num", dem).expect_err("header without build_num must fail");
    assert!(
        matches!(
            err,
            ConvertError::UnsupportedBuild {
                build: None,
                supported: SUPPORTED_BUILD_NUM,
            }
        ),
        "{err:?}"
    );
    let msg = err.to_string();
    assert!(
        msg.contains("missing") && msg.contains(&SUPPORTED_BUILD_NUM.to_string()),
        "missing-build error must name 'missing' and supported build {SUPPORTED_BUILD_NUM}: {msg}"
    );
}

#[test]
fn only_the_supported_build_converts_and_other_builds_are_refused() {
    let supported = two_heroes().build();
    let _ = opened("supported-build", supported.clone());

    let header = dem_file_header(HEADER_BUILD);
    assert_eq!(supported[FIRST_FRAME..][..header.len()], header);
    for build in [-1, 0, HEADER_BUILD - 1, HEADER_BUILD + 1] {
        let mut dem = supported.clone();
        dem.splice(
            FIRST_FRAME..FIRST_FRAME + header.len(),
            dem_file_header(build),
        );
        let err = converted(&format!("unsupported-build-{build}"), dem)
            .expect_err("unsupported build must fail");
        assert!(
            matches!(
                err,
                ConvertError::UnsupportedBuild {
                    build: Some(found),
                    supported: SUPPORTED_BUILD_NUM,
                } if found == build
            ),
            "{build}: {err:?}"
        );
        let msg = err.to_string();
        assert!(
            msg.contains(&build.to_string()) && msg.contains(&SUPPORTED_BUILD_NUM.to_string()),
            "error message must name rejected build {build} and supported build {SUPPORTED_BUILD_NUM}: {msg}"
        );
    }
}

#[test]
fn a_second_header_is_refused_before_the_match_and_in_the_middle_of_it() {
    let header = dem_file_header(HEADER_BUILD);
    let after_the_first = FIRST_FRAME + header.len();
    let whole = two_heroes().build();
    let stop = dem_frame(DEM_STOP, 7, &[]);
    assert!(whole.ends_with(&stop));
    // The same build and an unsupported build.
    for build in [HEADER_BUILD, HEADER_BUILD - 1] {
        for at in [after_the_first, whole.len() - stop.len()] {
            let mut dem = whole.clone();
            dem.splice(at..at, dem_file_header(build));
            let refused = converted("two-headers", dem);
            assert!(
                matches!(refused, Err(ConvertError::RepeatedHeader)),
                "{build} at {at}: {refused:?}"
            );
        }
    }
}

// -------------------------------------------------------------------------------------------------
// The numbers
// -------------------------------------------------------------------------------------------------

/// What a modifier tells of itself at one end of what its fields hold.
#[derive(Clone, Copy)]
struct Told {
    whole: i32,
    number: f32,
    created: f32,
    aura: bool,
}

const EXTREMES: [Told; 5] = [
    Told {
        whole: i32::MAX,
        number: f32::MAX,
        created: 0.0,
        aura: false,
    },
    Told {
        whole: i32::MIN,
        number: f32::MIN,
        created: 99.0,
        aura: false,
    },
    Told {
        whole: i32::MAX,
        number: 1.0,
        created: f32::MIN,
        aura: true,
    },
    // As many stacks as a table counts, on something that lasts for years.
    Told {
        whole: 65_535,
        number: 143_165_570.0,
        created: 60.0,
        aura: false,
    },
    Told {
        whole: 40_000,
        number: f32::NAN,
        created: f32::NAN,
        aura: true,
    },
];

fn extreme_modifier(worn_by: u32, laid_by: u32, class: i32, serial: i32, told: Told) -> Vec<u8> {
    let whole = |field| pb_i32(field, told.whole);
    let number = |field| pb_f32(field, told.number);
    pb_msg(&[
        pb_varint(1, 1),
        pb_varint(2, u64::from(worn_by)),
        pb_i32(3, serial),
        pb_i32(4, serial),
        pb_i32(5, class),
        whole(6),
        whole(7),
        pb_f32(8, told.created),
        number(9),
        pb_varint(10, u64::from(laid_by)),
        whole(12),
        number(13),
        number(15),
        whole(22),
        pb_varint(23, u64::from(told.aura)),
        whole(24),
        whole(25),
        whole(36),
        number(40),
        number(45),
    ])
}

/// A match whose heroes and a lane creep all wear the modifiers `names`, laid by a foe and by
/// themselves.
fn wearing(names: &[&'static str], told: Told) -> SyntheticMatch {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut lane_creep = NpcSpec::new(30, CLS_CREEP_LANE, TEAM_RADIANT, (400.0, 0.0));
    lane_creep.unit_name_idx = Some(creep);
    demo.npcs.push(lane_creep);
    let [radiant, dire, creep] = [10, 11, 30].map(|index| Handle::new(index, 1).raw());
    let mut serial = 0;
    for &name in names {
        let class = demo.add_modifier_name(name);
        for (worn_by, laid_by) in [(radiant, dire), (dire, dire), (creep, dire)] {
            serial += 1;
            demo.raw_modifiers
                .push(extreme_modifier(worn_by, laid_by, class, serial, told));
        }
    }
    demo
}

#[test]
fn every_modifier_converts_whatever_it_tells() {
    let names = modifier_names();
    assert!(names.len() > 1_000, "only {} modifiers", names.len());
    for (case, told) in EXTREMES.into_iter().enumerate() {
        for some in names.chunks(60) {
            opened(&format!("told-{case}"), wearing(some, told).build());
        }
    }
}

/// The effects whose arithmetic a recording could once break, each alone and by name.
#[test]
fn stacks_slows_and_times_at_their_ends_do_not_overflow() {
    for name in [
        "modifier_warlock_upheaval",
        "modifier_alchemist_corrosive_weaponry_debuff",
        "modifier_gyrocopter_afterburner",
        "modifier_item_bloodslinger_debuff",
        "modifier_viper_poison_attack_slow",
        "modifier_queenofpain_shadow_strike",
        "modifier_bristleback_viscous_nasal_goo",
        "modifier_batrider_firefly",
        "modifier_shadow_demon_purge_slow",
        "modifier_templar_assassin_trap_slow",
        "modifier_faceless_void_time_dilation_slow",
        "modifier_rattletrap_junk_mail",
    ] {
        for (case, told) in EXTREMES.into_iter().enumerate() {
            opened(&format!("{name}-{case}"), wearing(&[name], told).build());
        }
    }
}

#[test]
fn a_thousand_of_one_modifier_add_up_to_no_overflow() {
    let told = Told {
        whole: 65_535,
        number: 60.0,
        created: 99.0,
        aura: false,
    };
    for name in [
        "modifier_gyrocopter_afterburner",
        "modifier_viper_poison_attack_slow",
        "modifier_alchemist_corrosive_weaponry_debuff",
    ] {
        let mut demo = two_heroes();
        let class = demo.add_modifier_name(name);
        let [radiant, dire] = [10, 11].map(|index| Handle::new(index, 1).raw());
        demo.raw_modifiers = (0..1_000)
            .map(|serial| extreme_modifier(radiant, dire, class, serial, told))
            .collect();
        opened(&format!("thousand-{name}"), demo.build());
    }
}

#[test]
fn units_items_and_gold_at_the_ends_of_their_fields_convert() {
    for (whole, number) in [
        (i32::MAX, f32::MAX),
        (i32::MIN, f32::MIN),
        (-1, f32::NAN),
        (i32::MAX, 0.0),
    ] {
        let mut demo = two_heroes();
        let spell = demo.add_entity_name("antimage_mana_void");
        let item = demo.add_entity_name("item_magic_wand");
        let mut ability = AbilitySpec::new(40, spell, whole);
        ability.cooldown = number;
        ability.mana_cost = whole;
        ability.in_phase = true;
        ability.cast_start = number;
        ability.override_cast_point = number;
        ability.channel_start = number;
        demo.abilities.push(ability);
        let mut wand = ItemSpec::new(41, item, 0);
        wand.charges = whole;
        wand.initial_charges = whole;
        wand.valueless_charges = whole;
        wand.purchased_price = whole;
        wand.purchase_time = number;
        wand.channel_start = number;
        demo.items.push(wand);
        demo.rad_gold = (whole, whole, whole);
        for hero in [&mut demo.rad_hero, &mut demo.dire_hero] {
            hero.hp = whole.max(1);
            hero.max_hp = whole;
            hero.move_speed = whole;
            hero.level = whole;
            hero.respawn_time = number;
            hero.respawn_penalty = whole;
            hero.last_attack_time = number;
            hero.network_activity = whole;
        }
        demo.rad_hero.abilities = vec![Handle::new(40, 1).raw()];
        demo.rad_hero.items = vec![(0, Handle::new(41, 1).raw())];
        let mut creep = NpcSpec::new(30, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (300.0, 0.0));
        creep.hp = whole.max(1);
        creep.max_hp = whole;
        creep.vision = Some((whole, whole));
        demo.npcs.push(creep);
        opened("fields", demo.build());
    }
}

/// A cooldown so long that the tick it ends on is past the last there is.
#[test]
fn a_cooldown_that_ends_past_the_last_tick_converts() {
    for server_tick in [3_000, 1 << 30, u32::MAX - 1_000] {
        for start in [90.0, 1.0] {
            let mut demo = two_heroes();
            demo.base_server_tick = server_tick;
            demo.game_start_time = start;
            let spell = demo.add_entity_name("antimage_mana_void");
            let mut ability = AbilitySpec::new(40, spell, 1);
            ability.cooldown = f32::MAX;
            demo.abilities.push(ability);
            demo.rad_hero.abilities = vec![Handle::new(40, 1).raw()];
            for step in 1..=3 {
                demo.extra_ticks.push(ExtraTick {
                    server_tick: server_tick + step * 2,
                    ops: vec![DeltaEnt::Update(
                        40,
                        vec![(&[2], Val::F32(1.0e9 - step as f32 * 1.0e7))],
                    )],
                    msgs: Vec::new(),
                });
            }
            opened("cooldown", demo.build());
        }
    }
}

/// Lines of the combat log about one of several creeps of a name, which the converter tells apart
/// by the health a line gives.
#[test]
fn a_line_of_the_log_converts_whatever_blow_and_health_it_tells() {
    let ends = [
        i32::MIN,
        i32::MIN + 1,
        -1,
        0,
        1,
        40_000,
        i32::MAX - 1,
        i32::MAX,
    ];
    // Damage, healing and death; with the value and the health a line tells.
    for kind in [0, 1, 4] {
        for value in [0, 1, 1 << 31, u32::MAX - 1, u32::MAX] {
            let mut demo = two_heroes();
            let creep = demo.add_unit_name("npc_dota_creep_badguys_melee");
            for (index, hp) in (30..).zip([1, 550, i32::MAX]) {
                let mut spec = NpcSpec::new(index, CLS_CREEP_LANE, TEAM_DIRE, (300.0, 0.0));
                spec.unit_name_idx = Some(creep);
                spec.hp = hp;
                spec.max_hp = hp;
                demo.npcs.push(spec);
            }
            let target = demo.add_combat_log_name("");
            assert_eq!(target, 0, "the log takes its first name for none");
            let target = demo.add_combat_log_name("npc_dota_creep_badguys_melee");
            let attacker = demo.add_combat_log_name("npc_dota_hero_antimage");
            let line = |health: i32| {
                let entry = pb_msg(&[
                    pb_varint(1, kind),
                    pb_varint(2, u64::from(target)),
                    pb_varint(3, u64::from(target)),
                    pb_varint(4, u64::from(attacker)),
                    pb_varint(5, u64::from(attacker)),
                    pb_varint(8, 1),
                    pb_varint(13, u64::from(value)),
                    pb_i32(14, health),
                    pb_f32(15, 100.0),
                    pb_varint(28, 2),
                    pb_varint(29, 3),
                ]);
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, entry)
            };
            demo.extra_ticks = (1..=4)
                .map(|step| ExtraTick {
                    server_tick: demo.base_server_tick + step * 2,
                    ops: Vec::new(),
                    msgs: ends.map(line).into(),
                })
                .collect();
            opened("log", demo.build());
        }
    }
}

// -------------------------------------------------------------------------------------------------
// As much as a view may hold
// -------------------------------------------------------------------------------------------------

/// Puts on a unit as many effects as a view of it may tell, and more.
fn laden(demo: &mut SyntheticMatch, index: u32) {
    // A gate or a shrine is not told as rooted, which would leave room for one more.
    let left_out = |name: &&str| name.contains("illusion") || Some(*name) == EffectId::ROOTED.key();
    let shown = modifier_names().into_iter().filter(|name| !left_out(name));
    let worn_by = Handle::new(index, 1).raw();
    for (serial, name) in (1..).zip(shown.take(MAX_EFFECTS_PER_UNIT * 4)) {
        let modifier_class = demo.add_modifier_name(name);
        demo.modifiers.push(ModSpec {
            parent_handle: worn_by,
            index: serial,
            serial_num: serial,
            modifier_class,
            ability_level: 1,
            creation_time: 1.0,
            duration: -1.0,
            caster_handle: None,
            ability_handle: None,
        });
    }
}

#[test]
fn a_shrine_laden_with_effects_shows_no_more_of_them_for_holding_experience() {
    let mut demo = two_heroes();
    // Past the seventh minute the shrines hold their first experience.
    demo.base_server_tick = 520 * 30;
    demo.game_start_time = 90.0;
    let shrine = NpcSpec::new(30, CLS_SHRINE, TEAM_NEUTRAL, (500.0, 500.0));
    demo.npcs.push(shrine);
    let ready = |demo: SyntheticMatch| {
        let snapshots = opened("shrine", demo.build());
        let shrine = unit_of(snapshots.last().expect("a snapshot"), 30).clone();
        assert!(shrine.objective_ready.is_some_and(|ready| ready.radiant));
        shrine.effects
    };
    laden(&mut demo, 30);
    assert_eq!(ready(demo).len(), MAX_EFFECTS_PER_UNIT);
}

#[test]
fn a_twin_gate_laden_with_effects_shows_no_more_of_them_while_someone_warps() {
    let mut demo = two_heroes();
    demo.npcs = vec![
        NpcSpec::new(35, CLS_TWIN_GATE, TEAM_NEUTRAL, (-6000.0, 6000.0)),
        NpcSpec::new(36, CLS_TWIN_GATE, TEAM_NEUTRAL, (6000.0, -6000.0)),
    ];
    laden(&mut demo, 35);
    let warp = demo.add_modifier_name("modifier_twin_gate_warp_channel");
    demo.modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 900,
        serial_num: 900,
        modifier_class: warp,
        ability_level: 1,
        creation_time: 99.0,
        duration: 4.0,
        caster_handle: None,
        ability_handle: None,
    });
    let snapshots = opened("gate", demo.build());
    let last = snapshots.last().expect("a snapshot");
    let glows = |index| {
        let effects = &unit_of(last, index).effects;
        effects
            .iter()
            .any(|worn| worn.id == EffectId::TWIN_GATE_ACTIVE)
    };
    assert!(glows(36), "the other gate, with nothing on it, does");
    assert_eq!(unit_of(last, 35).effects.len(), MAX_EFFECTS_PER_UNIT);
}

#[test]
fn a_creep_laden_with_effects_hurries_out_with_no_more_of_them() {
    let horn = 90.0;
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let at = dotaoss_core::creep_spawn_pos(map, Team::Radiant, rules::LANE_BOT);
    let in_source = |coordinate: dotaoss_proto::Fixed| (coordinate.to_int() - 9_216) as f32;
    let hurried = |load: bool| {
        let mut demo = two_heroes();
        demo.game_start_time = horn;
        demo.base_server_tick = 90 * 30;
        let name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
        let pos = (in_source(at.x), in_source(at.y));
        let mut creep = NpcSpec::new(30, CLS_CREEP_LANE, TEAM_RADIANT, pos);
        creep.unit_name_idx = Some(name);
        demo.npcs.push(creep);
        if load {
            laden(&mut demo, 30);
        }
        let snapshots = opened("creep", demo.build());
        unit_of(&snapshots[0], 30).effects.clone()
    };
    let hastened = hurried(false);
    assert!(hastened.iter().any(|worn| worn.id == EffectId::CREEP_HASTE));
    assert_eq!(hurried(true).len(), MAX_EFFECTS_PER_UNIT);
}

#[test]
fn repeated_death_lines_in_one_packet_emit_one_fall() {
    let mut demo = two_heroes();
    let tower_name = demo.add_entity_name("npc_dota_badguys_tower1_mid");
    let mut tower = NpcSpec::new(30, CLS_TOWER, TEAM_DIRE, (400.0, 0.0));
    tower.name_idx = Some(tower_name);
    tower.hp = 1800;
    tower.max_hp = 1800;
    demo.npcs.push(tower);
    let _empty = demo.add_combat_log_name("");
    let hero = demo.add_combat_log_name("npc_dota_hero_antimage");
    let target = demo.add_combat_log_name("npc_dota_badguys_tower1_mid");
    let death = pb_msg(&[
        pb_i32(1, combat_log::DEATH),
        pb_varint(2, u64::from(target)),
        pb_varint(4, u64::from(hero)),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_RADIANT as u64),
        pb_varint(29, TEAM_DIRE as u64),
        pb_varint(37, 1),
    ]);
    let bounty = pb_msg(&[
        pb_i32(1, combat_log::GOLD),
        pb_varint(2, u64::from(hero)),
        pb_varint(13, 90),
        pb_f32(15, 100.0),
        pb_varint(23, 11),
    ]);
    let mut msgs = Vec::with_capacity(501);
    msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, bounty));
    for _ in 0..500 {
        msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, death.clone()));
    }
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            30,
            vec![(NPC_LIFE_STATE, Val::I32(2)), (NPC_HP, Val::I32(0))],
        )],
        msgs,
    });
    let snapshots = opened("death-flood", demo.build());
    let events: Vec<&EventKind> = snapshots.iter().flat_map(|record| &record.events).collect();
    let deaths = events
        .iter()
        .filter(|event| matches!(event, EventKind::Died { unit, .. } if unit.index() == 30))
        .count();
    let destroyed = events
        .iter()
        .filter(|event| matches!(event, EventKind::StructureDestroyed { .. }))
        .count();
    let bounties = events
        .iter()
        .filter(
            |event| matches!(event, EventKind::Paid { from: Some(from), .. } if from.index() == 30),
        )
        .count();
    assert_eq!((deaths, destroyed, bounties), (1, 1, 1));
}

#[test]
fn forged_team_kills_saturate_scoreboard_without_panicking() {
    let mut demo = two_heroes();
    demo.dire_ally = Some(HeroSpec::new(12, CLS_HERO_PUDGE, TEAM_DIRE, 2));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            2,
            vec![
                (&[1, 1, 5], Val::I32(i32::from(u16::MAX))),
                (&[1, 2, 5], Val::I32(i32::from(u16::MAX))),
            ],
        )],
        msgs: Vec::new(),
    });
    let snapshots = opened("forged-kills", demo.build());
    let last = snapshots.last().expect("a snapshot");
    assert_eq!(last.view.scores, [0, u16::MAX]);
}

#[test]
fn malformed_combat_log_entry_is_counted_without_dropping_siblings() {
    let mut demo = two_heroes();
    let _empty = demo.add_combat_log_name("");
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let damage_entry = |amount: i32| {
        pb_msg(&[
            pb_i32(1, combat_log::DAMAGE),
            pb_varint(2, u64::from(lina)),
            pb_varint(4, u64::from(antimage)),
            pb_i32(13, amount),
            pb_varint(28, TEAM_RADIANT as u64),
            pb_varint(29, TEAM_DIRE as u64),
        ])
    };
    let bulk = pb_msg(&[
        pb_bytes(1, &damage_entry(40)),
        pb_bytes(1, &[0x08, 0xff, 0xff]),
        pb_bytes(1, &damage_entry(55)),
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(dota_user_messages::COMBAT_LOG_BULK_DATA, bulk)],
    });
    let (snapshots, stats) =
        convert_with_stats("malformed-combat-log", demo.build()).expect("converts");
    assert_eq!(stats.combat_log_errors, 1);
    let amounts: Vec<i32> = snapshots
        .iter()
        .flat_map(|record| &record.events)
        .filter_map(|event| match *event {
            EventKind::Damaged { amount, .. } => Some(amount),
            _ => None,
        })
        .collect();
    assert!(amounts.contains(&40), "{amounts:?}");
    assert!(amounts.contains(&55), "{amounts:?}");
}

#[test]
fn empty_modifier_payload_ends_modifier_and_malformed_entry_is_counted() {
    let mut demo = two_heroes();
    let bkb = demo.add_modifier_name("modifier_black_king_bar_immune");
    let hero = Handle::new(10, 1).raw();
    demo.modifiers.push(ModSpec {
        parent_handle: hero,
        index: 0,
        serial_num: 1,
        modifier_class: bkb,
        ability_level: 1,
        creation_time: 99.0,
        duration: 10.0,
        caster_handle: Some(hero),
        ability_handle: None,
    });
    let update = update_string_table(
        ST_ACTIVE_MODIFIERS,
        &[(0, "0", Some(&[])), (1, "1", Some(&[0x08, 0xff, 0xff]))],
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(SVC_UPDATE_STRING_TABLE, update)],
    });
    let (snapshots, stats) =
        convert_with_stats("modifier-empty-and-malformed", demo.build()).expect("converts");
    let has_bkb = |snapshot: &FullRecord| {
        unit_of(snapshot, 10)
            .effects
            .iter()
            .any(|worn| worn.id.key() == Some("modifier_black_king_bar_immune"))
    };
    assert!(has_bkb(&snapshots[0]), "active on tick 1");
    assert!(
        !has_bkb(&snapshots[1]),
        "cleared by empty payload on tick 2"
    );
    assert_eq!(stats.modifier_errors, 1);
}

#[test]
fn class_info_before_server_info_is_an_error() {
    let flat = pb_msg(&[
        pb_bytes(1, &pb_msg(&[pb_varint(1, 0), pb_i32(2, 0)])),
        pb_text(2, "CDOTAGamerulesProxy"),
    ]);
    let mut inner = varint(flat.len() as u64);
    inner.extend_from_slice(&flat);
    let send_tables = pb_bytes(1, &inner);
    let class_info = pb_bytes(
        1,
        &pb_msg(&[pb_i32(1, 0), pb_text(2, "CDOTAGamerulesProxy")]),
    );
    let mut dem = Vec::new();
    dem.extend_from_slice(&dotadem::MAGIC);
    dem.extend_from_slice(&[0u8; 8]);
    dem.extend_from_slice(&dem_file_header(HEADER_BUILD));
    dem.extend_from_slice(&dem_frame(DEM_SEND_TABLES, NO_TICK, &send_tables));
    dem.extend_from_slice(&dem_frame(DEM_CLASS_INFO, NO_TICK, &class_info));
    dem.extend_from_slice(&dem_frame(DEM_STOP, 0, &[]));
    let err = converted("early-class-info", dem).expect_err("must reject early class info");
    assert!(
        matches!(err, ConvertError::Demo(ref msg) if msg.contains("the class info comes before the server info")),
        "{err:?}"
    );
}
