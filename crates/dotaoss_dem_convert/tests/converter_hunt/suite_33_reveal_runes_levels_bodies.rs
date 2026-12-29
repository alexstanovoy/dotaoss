//! converter parity RED tests (DC-338..DC-347):
//! reveal modifiers, DOT status flags, rune attack targets, multi-level jumps,
//! flying-for-pathing activity, tower aura owner tier lookup, Thunderhide recap kind,
//! Radigull egg level preservation, and non-Scepter Ensnare debuff-immunity gating.

use crate::support::{
    CLS_ADDITIVE, CLS_SUMMON, CLS_TOWER, DOTA_UM_COMBAT_LOG_DATA_HLTV, DOTA_UM_TE_PROJECTILE,
    DeltaEnt, ExtraTick, HERO_BATRIDER, HERO_LINA, HERO_NAGA_SIREN, HERO_RIKI, HeroClass, ModSpec,
    NpcSpec, S2_DEBUFF_IMMUNE, S2_DISARMED, S2_FLYING_FOR_PATHING, S2_INVISIBLE, S2_INVULNERABLE,
    S2_ROOTED, S2_STUNNED, SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val,
    convert_and_validate, encode_combat_log_damage_with_source, encode_tracking_projectile, pb_f32,
    pb_i32, pb_msg, pb_varint,
};
use dotadem::Handle;
use dotadem::kinds::combat_log;
use dotaoss_proto::{
    ActivityFlags, EffectId, EventKind, Fixed, RecapAttacker, StatusFlags, Team, UnitKind,
    UnitTemplateId,
};

const HERO_BEASTMASTER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Beastmaster",
    valve_id: 38,
};

const HERO_EARTH_SPIRIT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_EarthSpirit",
    valve_id: 107,
};

fn add_cl_name(demo: &mut SyntheticDemo, name: &'static str) -> u32 {
    if let Some(pos) = demo.combat_log_names.iter().position(|&n| n == name) {
        return pos as u32;
    }
    let idx = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push(name);
    idx
}

fn encode_combat_log_hero_levelup(hero_name_idx: u32, level: i32, timestamp: f32) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, combat_log::HERO_LEVELUP),
        pb_varint(2, u64::from(hero_name_idx)),
        pb_varint(3, u64::from(hero_name_idx)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, level as u64),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
    ])
}

fn encode_combat_log_summon_kills_hero(
    attacker_name_idx: u32,
    damage_source_name_idx: u32,
    target_name_idx: u32,
    attacker_team: u32,
    target_team: u32,
    timestamp: f32,
) -> Vec<u8> {
    pb_msg(&[
        pb_i32(1, combat_log::DEATH),
        pb_varint(2, u64::from(target_name_idx)),
        pb_varint(4, u64::from(attacker_name_idx)),
        pb_varint(5, u64::from(damage_source_name_idx)),
        pb_varint(8, 0),
        pb_varint(10, 1),
        pb_f32(15, timestamp),
        pb_f32(24, timestamp),
        pb_varint(28, u64::from(attacker_team)),
        pb_varint(29, u64::from(target_team)),
    ])
}

/// DC-338: `modifier_item_essence_distiller_damage` must both reveal an invisible
/// enemy to the caster's team and set `StatusFlags::DOT`, matching
/// `ModifierKind::SoulDamage { true_sight_and_vision: true }` in `dotaoss_core`.
#[test]
fn essence_distiller_reveals_invisible_enemy_and_sets_dot_status() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);
    demo.dire_hero.state64 = S2_INVISIBLE;

    let mod_cls = demo.add_modifier_name("modifier_item_essence_distiller_damage");
    let mut debuff = ModSpec::new(Handle::new(11, 1).raw(), 0, mod_cls);
    debuff.caster_handle = Some(Handle::new(10, 1).raw());
    debuff.creation_time = 99.0;
    debuff.duration = 8.0;
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let riki = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .expect("Dire hero");

    assert!(
        riki.effects
            .iter()
            .any(|e| e.id == EffectId::ESSENCE_DISTILLER_DAMAGE),
        "sanity: ESSENCE_DISTILLER_DAMAGE must project onto the target"
    );
    let seen = riki.seen_by.expect("seen_by populated");
    assert!(
        seen.radiant,
        "Essence Distiller must reveal an invisible enemy to the caster's team (seen_by={seen:?})"
    );
    assert_ne!(
        riki.statuses.bits & StatusFlags::DOT,
        0,
        "Essence Distiller must set StatusFlags::DOT (statuses={:#x})",
        riki.statuses.bits
    );
}

/// DC-339: Enemy Earth Spirit Enchant Remnant (`modifier_earth_spirit_petrify_enemy`)
/// sets `ModFlags::REVEALED` in `dotaoss_world`, revealing an invisible enemy to the
/// caster's team.
#[test]
fn earth_spirit_enemy_enchant_remnant_reveals_invisible_target() {
    let mut demo = SyntheticDemo::new(HERO_EARTH_SPIRIT, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);
    demo.dire_hero.state64 = S2_INVISIBLE | S2_STUNNED | S2_DISARMED | S2_INVULNERABLE;

    let mod_cls = demo.add_modifier_name("modifier_earth_spirit_petrify_enemy");
    let mut debuff = ModSpec::new(Handle::new(11, 1).raw(), 0, mod_cls);
    debuff.caster_handle = Some(Handle::new(10, 1).raw());
    debuff.creation_time = 99.0;
    debuff.duration = 3.0;
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let riki = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .expect("Dire hero");

    assert!(
        riki.effects
            .iter()
            .any(|e| e.id == EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY),
        "sanity: EARTH_SPIRIT_PETRIFIED_ENEMY must project onto the target"
    );
    assert_ne!(
        riki.statuses.bits & StatusFlags::STUNNED,
        0,
        "sanity: petrified target must report STUNNED"
    );
    let seen = riki.seen_by.expect("seen_by populated");
    assert!(
        seen.radiant,
        "enemy Enchant Remnant must reveal an invisible target to Radiant (seen_by={seen:?})"
    );
}

/// DC-340: Wildwing Ripper Tornado (`modifier_tornado_tempest_debuff`) deals periodic
/// damage (`Spell::Storm` sets `StatusFlags::DOT` in `dotaoss_core::modifier::spell_statuses`).
#[test]
fn wildwing_tornado_tempest_debuff_sets_dot_status() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);

    let mod_cls = demo.add_modifier_name("modifier_tornado_tempest_debuff");
    let mut debuff = ModSpec::new(Handle::new(10, 1).raw(), 0, mod_cls);
    debuff.creation_time = 99.0;
    debuff.duration = 5.0;
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("Radiant hero");

    let expected_effect = EffectId::from_key("modifier_tornado_tempest_debuff")
        .expect("modifier_tornado_tempest_debuff in registry");
    assert!(
        lina.effects.iter().any(|e| e.id == expected_effect),
        "sanity: modifier_tornado_tempest_debuff must project onto the hero"
    );
    assert_ne!(
        lina.statuses.bits & StatusFlags::DOT,
        0,
        "Wildwing Tornado debuff must set StatusFlags::DOT (statuses={:#x})",
        lina.statuses.bits
    );
}

/// DC-341: A ranged deny attack launched at a ground Rune (`CDOTA_Item_Rune`) must
/// keep `target = Some(rune_id)` on `EventKind::ProjectileLaunched` and
/// `EventKind::AttackLaunched`, while keeping `ProjectileView::target = None`
/// (`homing = true`) in parity with `dotaoss_sim::World::project_projectile`
/// (`carried` is unit-only) and `dotaoss_client_sdk::session::validate::projectiles`.
#[test]
fn ranged_attack_on_ground_rune_preserves_rune_target() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (2000.0, 2000.0);
    demo.runes.push((60, (400.0, 0.0), 0)); // Double Damage rune at (400, 0)

    let lina_h = Handle::new(10, 1).raw();
    let rune_h = Handle::new(60, 1).raw();
    let proj_msg = encode_tracking_projectile(lina_h, rune_h, 1000, true, None, 701, 3002);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_TE_PROJECTILE, proj_msg)],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot at tick 3002");
    let lina = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("Radiant hero");
    let rune = snap.runes.first().expect("sanity: ground rune projected");

    let proj = snap
        .projectiles
        .iter()
        .find(|p| p.source == Some(lina.id))
        .expect("sanity: tracking attack projectile must be active");
    let launched = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched {
                ref source,
                ref target,
                missile,
                ..
            } if source.as_deref() == Some(&lina.id) && missile == proj.id => {
                Some(target.as_deref().copied())
            }
            _ => None,
        })
        .expect("sanity: ProjectileLaunched emitted for Lina's attack");
    let attacked = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::AttackLaunched { attacker, target } if attacker == lina.id => Some(target),
            _ => None,
        })
        .expect("sanity: AttackLaunched emitted for Lina's attack");

    assert!(
        proj.homing && proj.target.is_none(),
        "ProjectileView keeps target=None with homing=true for ground rune targets, matching dotaoss_sim::World::project_projectile and client_sdk validation"
    );
    assert_eq!(
        launched,
        Some(rune.id),
        "EventKind::ProjectileLaunched::target must preserve ground rune EntityId"
    );
    assert_eq!(
        attacked,
        Some(rune.id),
        "EventKind::AttackLaunched::target must preserve ground rune EntityId"
    );
}

/// DC-342: When a hero gains multiple levels in a single tick (e.g. level 1 -> 3),
/// `EventKind::LevelUp` must be emitted for every gained level (`[2, 3]`), not only
/// the final level.
#[test]
#[ignore = "pv3 RED: observe_hero_level emits only the final level and dedup drops intermediate combat-log HERO_LEVELUP events"]
fn multi_level_hero_jump_emits_all_intermediate_level_up_events() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
    demo.rad_hero.level = 1;
    let cl_lina = add_cl_name(&mut demo, "npc_dota_hero_lina");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, vec![(&[14], Val::I32(3))])],
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_hero_levelup(cl_lina, 2, 100.066),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_hero_levelup(cl_lina, 3, 100.066),
            ),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot at tick 3002");
    let lina = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("Radiant hero");
    assert_eq!(lina.level, 3, "sanity: Lina's level must reach 3");

    let levels: Vec<u8> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::LevelUp { unit, level } if unit == lina.id => Some(level),
            _ => None,
        })
        .collect();
    assert!(
        levels.contains(&3),
        "sanity: LevelUp(3) must be emitted (got {levels:?})"
    );
    assert_eq!(
        levels,
        vec![2, 3],
        "multi-level jump 1 -> 3 must emit intermediate LevelUp(2) as well as LevelUp(3)"
    );
}

/// DC-343 (refuted by live Dota replays): Source 2 `unit_state::FLYING_FOR_PATHING` is
/// unobstructed ground pathing (Broodmother spiderlings on webs, Wukong's Command soldiers,
/// Duel/Nightmare), NOT visual flight. `derive_unit_activity` must NOT set `ActivityFlags::FLYING`
/// from `FLYING_FOR_PATHING` alone, while genuine visual flight effects (such as Batrider Firefly)
/// must still set `ActivityFlags::FLYING`.
#[test]
fn flying_for_pathing_alone_does_not_set_flying_activity_flag_while_firefly_does() {
    let run = |with_firefly: bool| {
        let mut demo = SyntheticDemo::new(HERO_BATRIDER, HERO_RIKI);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.rad_hero.state64 = S2_FLYING_FOR_PATHING;
        if with_firefly {
            let ff_ab = demo.give_rad_ability(30, "batrider_firefly", 4);
            let ff_name = demo.add_modifier_name("modifier_batrider_firefly");
            let mut m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, ff_name);
            m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
            m.ability_handle = Some(ff_ab);
            m.ability_level = 4;
            m.duration = 15.0;
            m.creation_time = 99.0;
            demo.modifiers.push(m);
        }

        // Also include a Broodmother spiderling on a web with only FLYING_FOR_PATHING.
        let spider_cls = demo.register_npc_class("CDOTA_Unit_Broodmother_Spiderling");
        let spider_name = demo.add_unit_name("npc_dota_broodmother_spiderling");
        let mut spider = NpcSpec::new(50, spider_cls, TEAM_RADIANT, (120.0, 0.0));
        spider.unit_name_idx = Some(spider_name);
        spider.state64 = S2_FLYING_FOR_PATHING;
        demo.npcs.push(spider);

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("snapshot");
        let batrider = snap
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
            .expect("Radiant Batrider");
        let spider_u = snap
            .units
            .iter()
            .find(|u| u.id.index() == 50)
            .expect("Broodmother Spiderling");
        assert_ne!(
            batrider.statuses.bits & StatusFlags::FLYING_MOVEMENT,
            0,
            "sanity: FLYING_FOR_PATHING keeps StatusFlags::FLYING_MOVEMENT"
        );
        assert_eq!(
            spider_u.activity.modifiers.bits & ActivityFlags::FLYING,
            0,
            "ground spiderling with FLYING_FOR_PATHING alone must not set ActivityFlags::FLYING"
        );
        batrider.activity.modifiers.bits & ActivityFlags::FLYING != 0
    };

    assert!(
        !run(false),
        "FLYING_FOR_PATHING alone without a visual flight effect must not set ActivityFlags::FLYING"
    );
    assert!(
        run(true),
        "Batrider wearing modifier_batrider_firefly must set ActivityFlags::FLYING"
    );
}

/// DC-344: Tower Protection Aura (`modifier_tower_aura_bonus`) from a Tier-2 tower
/// delivered via `aura_owner` (with `caster_handle == None`) must grant Tier-2 armor
/// (`+5`), not fall back to Tier-1 armor (`+3`).
#[test]
fn tower_aura_bonus_resolves_tier_from_aura_owner_handle() {
    let build_demo = |with_aura: bool| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.rad_hero.agility = 0.0;
        demo.dire_hero.pos = (2000.0, 2000.0);

        let tower_en = demo.add_entity_name("npc_dota_goodguys_tower2_mid");
        let tower_un = demo.add_unit_name("npc_dota_goodguys_tower2_mid");
        let mut tower = NpcSpec::new(60, CLS_TOWER, TEAM_RADIANT, (150.0, 0.0));
        tower.hp = 2500;
        tower.max_hp = 2500;
        tower.entity_name_idx = Some(tower_en);
        tower.unit_name_idx = Some(tower_un);
        demo.npcs.push(tower);

        if with_aura {
            let mod_cls = demo.add_modifier_name("modifier_tower_aura_bonus");
            let mut aura = ModSpec::new(Handle::new(10, 1).raw(), 0, mod_cls);
            aura.aura = true;
            aura.caster_handle = None;
            aura.aura_owner = Some(Handle::new(60, 1).raw());
            aura.duration = -1.0;
            demo.modifiers.push(aura);
        }
        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("snapshot");
        snap.units
            .iter()
            .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
            .expect("Radiant Lina")
            .armor
    };

    let base_armor = build_demo(false);
    let aura_armor = build_demo(true);
    let delta = aura_armor - base_armor;

    assert!(
        delta >= Fixed::from_int(3),
        "sanity: modifier_tower_aura_bonus must add at least Tier-1 armor (+3); got delta={delta:?}"
    );
    assert_eq!(
        delta,
        Fixed::from_int(5),
        "Tier-2 tower protection aura via aura_owner must grant +5 armor, got delta={delta:?}"
    );
}

/// DC-345: Beastmaster's Thunderhide (`npc_dota_beastmaster_thunderhide`) projects as
/// `UnitKind::Summon` on live units and in `dotaoss_world`, so its `DeathRecap` attacker
/// kind must also be `UnitKind::Summon` rather than `UnitKind::CreepHero`.
#[test]
fn beastmaster_thunderhide_death_recap_reports_summon_kind() {
    let mut demo = SyntheticDemo::new(HERO_BEASTMASTER, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);

    let th_en = demo.add_entity_name("npc_dota_beastmaster_thunderhide");
    let th_un = demo.add_unit_name("npc_dota_beastmaster_thunderhide");
    let mut th = NpcSpec::new(60, CLS_SUMMON, TEAM_RADIANT, (150.0, 0.0));
    th.hp = 1200;
    th.max_hp = 1200;
    th.entity_name_idx = Some(th_en);
    th.unit_name_idx = Some(th_un);
    th.owner_handle = Handle::new(10, 1).raw();
    demo.npcs.push(th);

    let cl_th = add_cl_name(&mut demo, "npc_dota_beastmaster_thunderhide");
    let cl_bm = add_cl_name(&mut demo, "npc_dota_hero_beastmaster");
    let cl_lina = add_cl_name(&mut demo, "npc_dota_hero_lina");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            11,
            vec![
                (&[5], Val::I32(2)),      // life_state = dead
                (&[6], Val::I32(0)),      // hp = 0
                (&[20], Val::F32(120.0)), // respawn_time > now
            ],
        )],
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_damage_with_source(
                    cl_th,
                    cl_bm,
                    cl_lina,
                    None,
                    600,
                    1,
                    false,
                    true,
                    TEAM_RADIANT as u32,
                    TEAM_DIRE as u32,
                    100.066,
                ),
            ),
            (
                DOTA_UM_COMBAT_LOG_DATA_HLTV,
                encode_combat_log_summon_kills_hero(
                    cl_th,
                    cl_bm,
                    cl_lina,
                    TEAM_RADIANT as u32,
                    TEAM_DIRE as u32,
                    100.066,
                ),
            ),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot at tick 3002");
    let live_th = snap
        .units
        .iter()
        .find(|u| u.template == UnitTemplateId::of_key("npc_dota_beastmaster_thunderhide"))
        .expect("sanity: Thunderhide must be projected in view.units");
    assert_eq!(
        live_th.kind,
        UnitKind::Summon,
        "sanity: live Thunderhide UnitView::kind is UnitKind::Summon"
    );

    let dire_player = snap
        .players
        .iter()
        .find(|p| p.team == Team::Dire)
        .expect("Dire player");
    let recap = dire_player
        .kit()
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: dead Dire hero must have DeathRecap populated");
    assert_eq!(recap.total, 600, "sanity: recap must include 600 damage");

    let expected_attacker = RecapAttacker::Unit {
        kind: UnitKind::Summon,
        neutral: None,
        tier: None,
    };
    assert_eq!(
        recap.killer.attacker, expected_attacker,
        "Thunderhide killer in DeathRecap must report UnitKind::Summon"
    );
    assert_eq!(
        recap.rows[0].attacker, expected_attacker,
        "Thunderhide row in DeathRecap must report UnitKind::Summon"
    );
}

/// DC-346: `npc_dota_radigull_egg` carries the Eggstremism cast rank (`1..=4`) in
/// `dotaoss_world`, so `unit_bodies::settle` must preserve its `m_iCurrentLevel`
/// instead of zeroing it to `RADIGULL_EGG_DEF.base_level` (`0`).
#[test]
fn radigull_egg_preserves_current_level_through_unit_bodies_settle() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);

    let egg_en = demo.add_entity_name("npc_dota_radigull_egg");
    let egg_un = demo.add_unit_name("npc_dota_radigull_egg");
    let mut egg = NpcSpec::new(60, CLS_ADDITIVE, TEAM_NEUTRAL, (200.0, 0.0));
    egg.hp = 4;
    egg.max_hp = 4;
    egg.level = Some(3);
    egg.entity_name_idx = Some(egg_en);
    egg.unit_name_idx = Some(egg_un);
    demo.npcs.push(egg);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let egg_view = snap
        .units
        .iter()
        .find(|u| u.template == UnitTemplateId::of_key("npc_dota_radigull_egg"))
        .expect("sanity: Radigull egg must be projected");

    assert_eq!(
        egg_view.kind,
        UnitKind::WardCombat,
        "sanity: Radigull egg must classify as WardCombat"
    );
    assert_eq!(
        egg_view.level, 3,
        "Radigull egg must preserve m_iCurrentLevel=3 instead of being wiped to 0"
    );
}

/// DC-347: Without Aghanim's Scepter, Naga Siren's Ensnare (`EffectId::ENSNARE`) does
/// not pierce Debuff Immunity (`ImmunityPolicy::HeldOff`), so on a debuff-immune unit
/// also rooted by a BKB-piercing root (Overgrowth), `ENSNARE` must report
/// `effective_controls == 0` while `OVERGROWTH` reports `StatusFlags::ROOTED`.
#[test]
fn non_scepter_naga_ensnare_suppressed_by_debuff_immunity_in_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_NAGA_SIREN, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);
    demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_ROOTED;

    let ensnare_ab_h = demo.give_rad_ability(20, "naga_siren_ensnare", 4);
    let mod_ensnare = demo.add_modifier_name("modifier_naga_siren_ensnare");
    let mod_overgrowth = demo.add_modifier_name("modifier_treant_overgrowth");

    let mut ensnare = ModSpec::new(Handle::new(11, 1).raw(), 0, mod_ensnare);
    ensnare.caster_handle = Some(Handle::new(10, 1).raw());
    ensnare.ability_handle = Some(ensnare_ab_h);
    ensnare.has_scepter = false;
    ensnare.creation_time = 99.0;
    ensnare.duration = 5.0;
    demo.modifiers.push(ensnare);

    let mut overgrowth = ModSpec::new(Handle::new(11, 1).raw(), 1, mod_overgrowth);
    overgrowth.creation_time = 99.0;
    overgrowth.duration = 4.0;
    demo.modifiers.push(overgrowth);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .expect("Dire hero");

    assert_eq!(
        lina.statuses.bits & (StatusFlags::DEBUFF_IMMUNE | StatusFlags::ROOTED),
        StatusFlags::DEBUFF_IMMUNE | StatusFlags::ROOTED,
        "sanity: target must be both DEBUFF_IMMUNE and ROOTED"
    );
    let overgrowth_eff = lina
        .effects
        .iter()
        .find(|e| e.id == EffectId::OVERGROWTH)
        .expect("sanity: OVERGROWTH projected");
    assert_ne!(
        overgrowth_eff.effective_controls & StatusFlags::ROOTED,
        0,
        "sanity: BKB-piercing OVERGROWTH must claim StatusFlags::ROOTED"
    );
    let ensnare_eff = lina
        .effects
        .iter()
        .find(|e| e.id == EffectId::ENSNARE)
        .expect("sanity: ENSNARE projected");
    assert_eq!(
        ensnare_eff.effective_controls, 0,
        "non-Scepter Ensnare must be suppressed by Debuff Immunity (effective_controls={:#x})",
        ensnare_eff.effective_controls
    );
}
