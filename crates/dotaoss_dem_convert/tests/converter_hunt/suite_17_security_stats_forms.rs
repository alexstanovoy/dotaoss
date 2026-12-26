//! synthetic failing contracts (`DC-186`..`DC-198`): hostile-input
//! ClientSession/stream integrity, form-switching and unbreakable passives,
//! barracks armor, Armlet health drain, Break of Dawn vision, and Escape Act deny.

use std::io::{Cursor, Read};

use crate::support::*;
use dotadem::Handle;
use dotaoss_client::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::projection::SideProjector;
use dotaoss_dem_convert::{ConvertOptions, convert_reader_buffered};
use dotaoss_proto::{
    AbilityId, DenyEligibility, EffectId, Fixed, FrameReader, GameSpan, HeroId, ReplayRecord,
    ServerMsg, SlotId, Team, UnitKind,
};
use dotaoss_replay::reader::UnpackedReplay;

fn ingest_both_seats(drp: Vec<u8>) -> Result<usize, String> {
    let mut unpacked = UnpackedReplay::new(Cursor::new(drp));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut rad_proj = SideProjector::for_replay(Team::Radiant);
    let mut dire_proj = SideProjector::for_replay(Team::Dire);
    let mut sessions: Option<[ClientSession; 2]> = None;
    let mut snapshots = 0usize;

    loop {
        let rec = match reader.next_message::<ReplayRecord>() {
            Ok(Some(rec)) => rec,
            Ok(None) => {
                let limit = chunk.len().min(reader.remaining_room());
                let n = unpacked
                    .read(&mut chunk[..limit])
                    .map_err(|e| format!("unpacked read: {e}"))?;
                if n == 0 {
                    break;
                }
                reader
                    .push(&chunk[..n])
                    .map_err(|e| format!("frame push: {e}"))?;
                continue;
            }
            Err(e) => return Err(format!("frame decode: {e}")),
        };
        if let Some(msg) = rad_proj.project_record(&rec)
            && let Some(s) = sessions.as_mut()
        {
            s[0].ingest(msg, &mut ())
                .map_err(|e| format!("radiant seat ingest: {e:?}"))?;
        }
        if let Some(msg) = dire_proj.project_record(&rec)
            && let Some(s) = sessions.as_mut()
        {
            s[1].ingest(msg, &mut ())
                .map_err(|e| format!("dire seat ingest: {e:?}"))?;
        }
        if let ReplayRecord::Msg(ref msg) = rec {
            match msg {
                ServerMsg::MatchStart { info } => {
                    let st = MatchStatic::new(info).map_err(|e| format!("MatchStatic: {e:?}"))?;
                    let rad_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Radiant)
                        .expect("radiant seat")
                        .slot;
                    let dire_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Dire)
                        .expect("dire seat")
                        .slot;
                    sessions = Some([
                        ClientSession::seat(st.clone(), rad_slot, None, SessionOptions::default())
                            .map_err(|e| format!("radiant seat init: {e:?}"))?,
                        ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                            .map_err(|e| format!("dire seat init: {e:?}"))?,
                    ]);
                }
                ServerMsg::Spectate(_) => snapshots += 1,
                _ => {}
            }
        }
    }
    Ok(snapshots)
}

#[test]
#[ignore = "pv3 RED: non-finite primary hero position drops hero from WorldView::units and fails ClientSession::ingest with MissingOwnHero"]
fn primary_hero_with_non_finite_position_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (f32::NAN, 0.0);
    let bytes = demo.build();
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    if let Ok((_, drp)) = convert_reader_buffered(Cursor::new(bytes), &opts) {
        let res = ingest_both_seats(drp);
        assert!(
            res.is_ok(),
            "replay emitted with Ok must pass ClientSession::seat ingest, got {res:?}"
        );
    }
}

#[test]
#[ignore = "pv3 RED: candidate_units.truncate(MAX_VIEW_UNITS) evicts high-index primary heroes behind creeps and fails ClientSession::ingest with MissingOwnHero"]
fn view_unit_truncation_prioritizes_primary_heroes_over_creeps() {
    let cap = dotaoss_proto::limits::MAX_VIEW_UNITS as u32;
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.idx = cap + 50;
    demo.dire_hero.idx = cap + 51;
    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    for i in 0..(cap + 10) {
        let mut creep = NpcSpec::new(
            10 + i,
            CLS_CREEP_LANE,
            TEAM_RADIANT,
            ((i % 32) as f32 * 50.0, (i / 32) as f32 * 50.0),
        );
        creep.unit_name_idx = Some(creep_name);
        demo.npcs.push(creep);
    }
    let bytes = demo.build();
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let (_, drp) = convert_reader_buffered(Cursor::new(bytes), &opts).expect("convert succeeds");
    let res = ingest_both_seats(drp);
    assert!(
        res.is_ok(),
        "primary heroes must outrank lane creeps under MAX_VIEW_UNITS truncation, got {res:?}"
    );
}

#[test]
#[ignore = "pv3 RED: ReplayWriter::close_at_cap_flushed appends ZSTD_EMPTY_LAST_BLOCK after preamble with no zstd frame header when max_drp_bytes truncates MatchStart"]
fn small_max_drp_bytes_cap_produces_readable_replay_stream() {
    let bytes = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE).build();
    let opts = ConvertOptions {
        max_drp_bytes: Some(16_384),
        trailer: false,
        ..ConvertOptions::default()
    };
    if let Ok((stats, drp)) = convert_reader_buffered(Cursor::new(bytes), &opts) {
        assert!(stats.truncated, "sanity: cap truncated output");
        assert!(
            drp.len() <= 16_384,
            "sanity: output stays within max_drp_bytes"
        );
        let mut unpacked = UnpackedReplay::new(Cursor::new(drp));
        let mut sink = Vec::new();
        let read_res = unpacked.read_to_end(&mut sink);
        assert!(
            read_res.is_ok(),
            "truncated .drp returned with Ok must still open as a valid zstd stream, got {read_res:?}"
        );
    }
}

#[test]
#[ignore = "pv3 RED: ActiveStats::apply_passives returns early on context.broken before TINY_GROW, stripping unbreakable Grow armor, speed, and AS penalty"]
fn tiny_grow_bonuses_and_attack_speed_penalty_persist_through_break() {
    let base_ms = dotaoss_core::hero_def(HeroId::TINY)
        .expect("tiny def")
        .unit
        .move_speed;
    let build_tiny = |broken: bool| {
        let mut demo = SyntheticDemo::new(HERO_TINY, HERO_ANTIMAGE);
        demo.rad_hero.level = 18;
        demo.rad_hero.agility = 0.0;
        demo.rad_hero.move_speed = base_ms;
        if broken {
            demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
        }
        demo.give_rad_ability(30, "tiny_grow", 3);
        let replay = convert_and_validate(demo.build());
        let view = replay.snapshots.last().expect("snapshot");
        view.units
            .iter()
            .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
            .cloned()
            .expect("Tiny hero")
    };

    let grow_ms = dotaoss_core::heroes::tiny::data::TINY_GROW_V
        .move_speed
        .value
        .at(2)
        .int();
    let unbroken = build_tiny(false);
    assert_eq!(
        unbroken.armor,
        Fixed::from_int(15),
        "sanity: unbroken Grow lvl 3 adds +15 armor"
    );
    assert_eq!(
        unbroken.move_speed,
        Fixed::from_int(base_ms + grow_ms),
        "sanity: unbroken Grow lvl 3 adds +{grow_ms} move speed"
    );
    assert_eq!(
        unbroken.attack_speed, 55,
        "sanity: unbroken Grow applies -35% attack speed (Tiny 85 base AS * 0.65 = 55)"
    );

    let broken = build_tiny(true);
    assert_eq!(
        broken.armor, unbroken.armor,
        "Tiny Grow is unbreakable in Dota 7.42a and must retain +15 armor under Break"
    );
    assert_eq!(
        broken.move_speed, unbroken.move_speed,
        "Tiny Grow is unbreakable in Dota 7.42a and must retain +20 move speed under Break"
    );
    assert_eq!(
        broken.attack_speed, unbroken.attack_speed,
        "Tiny Grow is unbreakable in Dota 7.42a and must retain its -35% attack speed penalty under Break"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats hardcodes Vengeful Spirit Power Treads melee speed without checking Break or applying melee forms to other items"]
fn vengeful_spirit_retribution_applies_melee_items_and_stops_under_break() {
    // Case A: unbroken Vengeful Spirit carrying Phase Boots gets melee +50 MS (not ranged +45).
    let mut unbroken_demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_ANTIMAGE);
    let base_ms = dotaoss_core::hero_def(HeroId::VENGEFUL_SPIRIT)
        .expect("vengeful def")
        .unit
        .move_speed;
    unbroken_demo.rad_hero.move_speed = base_ms;
    unbroken_demo.give_rad_ability(30, "vengefulspirit_retribution", 1);
    unbroken_demo.give_rad_item(40, 0, "item_phase_boots");
    let replay = convert_and_validate(unbroken_demo.build());
    let unbroken = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Vengeful Spirit");

    // Case B: broken Vengeful Spirit carrying Power Treads loses Retribution melee bonus (+45 ranged, not +55 melee).
    let mut broken_demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_ANTIMAGE);
    broken_demo.rad_hero.move_speed = base_ms;
    broken_demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
    broken_demo.give_rad_ability(30, "vengefulspirit_retribution", 1);
    broken_demo.give_rad_item(40, 0, "item_power_treads");
    let replay_b = convert_and_validate(broken_demo.build());
    let broken = replay_b
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("broken Vengeful Spirit");

    assert_eq!(
        unbroken.move_speed,
        Fixed::from_int(base_ms + 50),
        "unbroken Retribution must grant melee Phase Boots (+50 MS), not ranged (+45 MS)"
    );
    assert_eq!(
        broken.move_speed,
        Fixed::from_int(base_ms + 45),
        "broken Vengeful Spirit must lose Retribution melee Power Treads (+55 -> +45 ranged MS)"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats omits modifier_lone_druid_true_form melee form switch, keeping ranged Dragon Lance range and ranged Power Treads speed"]
fn lone_druid_true_form_switches_to_melee_range_and_melee_items() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_ANTIMAGE);
    let base_ms = dotaoss_core::hero_def(HeroId::LONE_DRUID)
        .expect("lone druid def")
        .unit
        .move_speed;
    demo.rad_hero.move_speed = base_ms;
    demo.rad_hero.attack_range = Some(550);
    demo.give_rad_ability(30, "lone_druid_true_form", 1);
    demo.give_rad_item(40, 0, "item_power_treads");
    demo.give_rad_item(41, 1, "item_dragon_lance");
    let tf_cls = demo.add_modifier_name("modifier_lone_druid_true_form");
    let mut tf = ModSpec::new(Handle::new(10, 1).raw(), 1, tf_cls);
    tf.caster_handle = Some(Handle::new(10, 1).raw());
    tf.ability_level = 1;
    tf.duration = 40.0;
    demo.modifiers.push(tf);

    let replay = convert_and_validate(demo.build());
    let druid = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Lone Druid");
    assert!(
        druid
            .effects
            .iter()
            .any(|e| e.id == EffectId::LONE_DRUID_TRUE_FORM),
        "sanity: LONE_DRUID_TRUE_FORM effect active"
    );
    assert_eq!(
        druid.attack_range,
        Fixed::from_int(150),
        "Lone Druid True Form must switch to melee range (150) without ranged Dragon Lance bonus"
    );
    assert_eq!(
        druid.move_speed,
        Fixed::from_int(base_ms + 55),
        "Lone Druid True Form must receive melee Power Treads (+55 MS), not ranged (+45 MS)"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats omits modifier_undying_bite melee conversion (150 attack range) on bitten enemy ranged heroes"]
fn undying_bite_converts_enemy_ranged_hero_to_melee_range() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_UNDYING);
    demo.rad_hero.move_speed = 290;
    demo.rad_hero.attack_range = Some(670);
    demo.give_rad_item(40, 0, "item_dragon_lance");
    let bite_cls = demo.add_modifier_name("modifier_undying_bite");
    let mut bite = ModSpec::new(Handle::new(10, 1).raw(), 1, bite_cls);
    bite.caster_handle = Some(Handle::new(11, 1).raw());
    bite.ability_level = 1;
    bite.duration = 10.0;
    demo.modifiers.push(bite);

    let replay = convert_and_validate(demo.build());
    let lina = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Lina");
    assert!(
        lina.effects.iter().any(|e| e.id == EffectId::UNDYING_BITE),
        "sanity: UNDYING_BITE effect active on Lina"
    );
    assert!(
        lina.move_speed < Fixed::from_int(290),
        "sanity: UNDYING_BITE move slow already applies ({})",
        lina.move_speed
    );
    assert_eq!(
        lina.attack_range,
        Fixed::from_int(150),
        "Undying Bite must convert non-debuff-immune ranged victims to 150 melee attack range"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats omits Ancient Apparition Chilling Touch autocast bonus attack range (+60..+240)"]
fn ancient_apparition_chilling_touch_autocast_adds_bonus_attack_range() {
    let mut demo = SyntheticDemo::new(HERO_ANCIENT_APPARITION, HERO_ANTIMAGE);
    demo.rad_hero.attack_range = Some(675);
    demo.rad_hero.mana = (500.0, 500.0);
    let ct_name = demo.add_entity_name("ancient_apparition_chilling_touch");
    let mut ct = AbilitySpec::new(30, ct_name, 4);
    ct.mana_cost = 70;
    ct.autocast = true;
    demo.abilities.push(ct);
    demo.rad_hero.abilities.push(Handle::new(30, 1).raw());

    let replay = convert_and_validate(demo.build());
    let aa = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Ancient Apparition");
    let ct_view = aa
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::CHILLING_TOUCH)
        .expect("CHILLING_TOUCH ability present");
    assert_eq!(ct_view.level, Some(4), "sanity: Chilling Touch lvl 4");
    assert!(ct_view.on, "sanity: Chilling Touch autocast is ON");
    assert_eq!(
        aa.attack_range,
        Fixed::from_int(675 + 240),
        "ready autocast Chilling Touch rank 4 must add +240 attack range (675 -> 915)"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats omits Lycan level-25 talent special_bonus_unique_lycan_2 (-25% BAT) on summoned wolves"]
fn lycan_level_25_talent_reduces_summoned_wolf_base_attack_time() {
    let mut demo = SyntheticDemo::new(HERO_LYCAN, HERO_ANTIMAGE);
    demo.rad_hero.level = 25;
    demo.give_rad_ability(30, "lycan_summon_wolves", 4);
    demo.give_rad_hidden_ability(31, "special_bonus_unique_lycan_2", 1);

    let wolf_unit = demo.add_unit_name("npc_dota_lycan_wolf4");
    let mut wolf = NpcSpec::new(50, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (100.0, 0.0));
    wolf.unit_name_idx = Some(wolf_unit);
    wolf.owner_handle = Handle::new(10, 1).raw();
    wolf.player_id = 0;
    demo.npcs.push(wolf);

    let wolf_mod_cls = demo.add_modifier_name("modifier_lycan_summon_wolves_health");
    let mut wolf_mod = ModSpec::new(Handle::new(50, 1).raw(), 1, wolf_mod_cls);
    wolf_mod.caster_handle = Some(Handle::new(10, 1).raw());
    wolf_mod.ability_level = 4;
    wolf_mod.duration = 50.0;
    demo.modifiers.push(wolf_mod);

    let replay = convert_and_validate(demo.build());
    let wolf_view = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.effects.iter().any(|e| e.id == EffectId::LYCAN_WOLF))
        .expect("summoned Lycan wolf");
    assert_eq!(wolf_view.attack_speed, 100, "sanity: wolf at 100 AS");
    assert_eq!(
        wolf_view.attack_time,
        GameSpan::from_millis(675),
        "Lycan lvl-25 talent special_bonus_unique_lycan_2 must reduce lvl-4 wolf BAT by 25% (900ms -> 675ms)"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats ignores Tier 4 tower Barracks Reinforcement (+4 armor per standing allied barracks)"]
fn tier_4_tower_adds_four_armor_per_standing_allied_barracks() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    // Exact Radiant Tier 4 top tower map coordinates converted to Source 2 space (`map - 9216`).
    let t4_name = demo.add_entity_name("dota_goodguys_tower4_top");
    let mut t4 = NpcSpec::new(
        50,
        CLS_TOWER,
        TEAM_RADIANT,
        (3504.0 - 9216.0, 4352.0 - 9216.0),
    );
    t4.entity_name_idx = Some(t4_name);
    t4.hp = 2600;
    t4.max_hp = 2600;
    t4.physical_armor = Some(21.0);
    demo.npcs.push(t4);

    let apb_cls = demo.add_modifier_name("modifier_armor_per_barracks");
    let mut apb = ModSpec::new(Handle::new(50, 1).raw(), 1, apb_cls);
    apb.duration = -1.0;
    demo.modifiers.push(apb);

    // Stand up two allied barracks so Barracks Reinforcement adds +8 armor (21 -> 29).
    for (idx, pos) in [
        (51, (2800.0 - 9216.0, 4600.0 - 9216.0)),
        (52, (3100.0 - 9216.0, 4600.0 - 9216.0)),
    ] {
        let mut rax = NpcSpec::new(idx, CLS_BARRACKS, TEAM_RADIANT, pos);
        rax.hp = 2200;
        rax.max_hp = 2200;
        demo.npcs.push(rax);
    }

    let replay = convert_and_validate(demo.build());
    let view = replay.snapshots.last().expect("snapshot");
    let rax_count = view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Barracks && u.team == Team::Radiant && u.hp > 0)
        .count();
    assert_eq!(rax_count, 2, "sanity: 2 standing Radiant barracks");
    let tower = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Radiant)
        .expect("Radiant T4 tower");
    assert_eq!(tower.max_hp, 2600, "sanity: T4 tower max HP is 2600");
    assert_eq!(
        tower.armor,
        Fixed::from_int(29),
        "Tier 4 tower with 2 standing allied barracks must report 21 + 8 = 29 armor"
    );
}

#[test]
#[ignore = "pv3 RED: converter passes raw m_flHealthThinkRegen through during Armlet Unholy Strength without subtracting 45 HP/s health drain"]
fn armlet_unholy_strength_subtracts_health_drain_from_hp_regen() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.hp_regen = Some(60.0);
    demo.give_rad_item(40, 0, "item_armlet");
    let arm_cls = demo.add_modifier_name("modifier_item_armlet_unholy_strength");
    let mut arm = ModSpec::new(Handle::new(10, 1).raw(), 1, arm_cls);
    arm.caster_handle = Some(Handle::new(10, 1).raw());
    arm.ability_handle = Some(Handle::new(40, 1).raw());
    arm.duration = -1.0;
    demo.modifiers.push(arm);

    let replay = convert_and_validate(demo.build());
    let hero = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Armlet bearer");
    assert!(
        hero.effects
            .iter()
            .any(|e| e.id == EffectId::UNHOLY_STRENGTH),
        "sanity: UNHOLY_STRENGTH effect active"
    );
    assert_eq!(
        hero.hp_regen,
        Fixed::from_int(15),
        "active Armlet Unholy Strength must subtract 45 HP/s drain from m_flHealthThinkRegen (60 - 45 = 15)"
    );
}

#[test]
#[ignore = "pv3 RED: derived_stats omits Dawnbreaker Break of Dawn daytime vision bonus (+15% scaled across the day)"]
fn dawnbreaker_break_of_dawn_adds_daytime_vision_bonus() {
    let mut demo = SyntheticDemo::new(HERO_DAWNBREAKER, HERO_ANTIMAGE);
    demo.game_start_time = 90.0;
    demo.base_server_tick = 3000; // now_secs = 100.0 -> 0:10 into first daytime cycle
    demo.rad_hero.vision = Some((1800, 800));
    demo.give_rad_ability(30, "dawnbreaker_break_of_dawn", 1);
    let bod_cls = demo.add_modifier_name("modifier_dawnbreaker_break_of_dawn");
    let mut bod = ModSpec::new(Handle::new(10, 1).raw(), 1, bod_cls);
    bod.caster_handle = Some(Handle::new(10, 1).raw());
    bod.duration = -1.0;
    demo.modifiers.push(bod);

    let replay = convert_and_validate(demo.build());
    let dawn = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Dawnbreaker");
    assert!(
        dawn.effects.iter().any(|e| e.id == EffectId::BREAK_OF_DAWN),
        "sanity: BREAK_OF_DAWN effect active during day"
    );
    let vis = dawn.vision_radius().expect("vision_radius present");
    assert!(
        vis > Fixed::from_int(1800),
        "Dawnbreaker Break of Dawn must raise daytime vision above static 1800 (got {vis})"
    );
}

#[test]
#[ignore = "pv3 RED: compute_deny_eligibility omits Ringmaster Escape Act box suppression and marks boxed Shadow-Struck allies as AnyAlly deniable"]
fn ringmaster_escape_act_boxed_ally_is_not_deniable() {
    let build_case = |boxed: bool| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_QUEEN_OF_PAIN);
        demo.rad_hero.hp = 200;
        demo.rad_hero.max_hp = 1000;
        let ss_cls = demo.add_modifier_name("modifier_queenofpain_shadow_strike");
        let mut ss = ModSpec::new(Handle::new(10, 1).raw(), 1, ss_cls);
        ss.caster_handle = Some(Handle::new(11, 1).raw());
        ss.duration = 15.0;
        demo.modifiers.push(ss);
        if boxed {
            let box_cls = demo.add_modifier_name("modifier_ringmaster_the_box_buff");
            let mut bx = ModSpec::new(Handle::new(10, 1).raw(), 2, box_cls);
            bx.ability_level = 4;
            bx.duration = 3.25;
            demo.modifiers.push(bx);
        }
        let replay = convert_and_validate(demo.build());
        replay
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
            .cloned()
            .expect("Lina")
    };

    let unboxed = build_case(false);
    assert_eq!(
        unboxed.deny(),
        Some(&DenyEligibility::AnyAlly),
        "sanity: 20% HP Shadow-Struck ally is deniable when unboxed"
    );

    let boxed = build_case(true);
    assert!(
        boxed
            .effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT),
        "sanity: RINGMASTER_ESCAPE_ACT effect active"
    );
    assert_eq!(
        boxed.deny(),
        None,
        "ally inside Ringmaster Escape Act box must not be deniable"
    );
}
