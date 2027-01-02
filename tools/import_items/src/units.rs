//! Generated base [`UnitDef`] tables and objective/item-summon ability [`ScriptData`] rows
//! imported directly from `scripts/npc/npc_units.txt`, `scripts/npc/npc_abilities.txt`,
//! `scripts/npc/items.txt`, and `scripts/npc/heroes/npc_dota_hero_target_dummy.txt`.

use std::fmt::Write as _;

use heatel::keyvalues::Kv;

use crate::install::MainPackage;
use crate::nav_hulls::{self, NavHulls};

/// Maximum `include_keys_from` hops followed within `DOTAUnits`.
const MAX_INCLUDE_DEPTH: usize = 8;

/// Base defaults block inherited by every unit block in `scripts/npc/npc_units.txt`.
pub const BASE_UNIT: &str = "npc_dota_units_base";

/// Map objective and item-summon abilities read from `scripts/npc/npc_abilities.txt` into
/// `ScriptData` rows.
const ABILITY_ROWS: &[(&str, &str)] = &[
    ("ABILITY_CAPTURE", "ability_capture"),
    ("ABILITY_LAMP_USE", "ability_lamp_use"),
    ("ABILITY_XP_FOUNTAIN", "ability_xp_fountain"),
    ("ABILITY_LOTUS_POOL", "ability_lotus_pool"),
    ("TWIN_GATE_PORTAL_WARP", "twin_gate_portal_warp"),
    ("NECRONOMICON_ARCHER_AOE", "necronomicon_archer_aoe"),
    ("NECRONOMICON_WARRIOR_SIGHT", "necronomicon_warrior_sight"),
];

/// Every non-hero, non-neutral unit whose base `UnitDef` is generated directly from
/// `scripts/npc/npc_units.txt` (inheriting `npc_dota_units_base` and any `include_keys_from`
/// ancestors).
const UNIT_DEFS: &[(&str, &str)] = &[
    // Buildings, map objectives, wards, courier, remnants, bosses, item summons.
    ("FOUNTAIN_DEF", "dota_fountain"),
    ("COURIER_DEF", "npc_dota_courier"),
    ("OBSERVER_WARD_DEF", "npc_dota_observer_wards"),
    ("SENTRY_WARD_DEF", "npc_dota_sentry_wards"),
    ("EARTH_SPIRIT_STONE_DEF", "npc_dota_earth_spirit_stone"),
    ("EMBER_SPIRIT_REMNANT_DEF", "npc_dota_ember_spirit_remnant"),
    (
        "WITCH_DOCTOR_DEATH_WARD_DEF",
        "npc_dota_witch_doctor_death_ward",
    ),
    ("RADIGULL_EGG_DEF", "npc_dota_radigull_egg"),
    (
        "NECRONOMICON_WARRIOR_3_DEF",
        "npc_dota_necronomicon_warrior_3",
    ),
    (
        "NECRONOMICON_ARCHER_3_DEF",
        "npc_dota_necronomicon_archer_3",
    ),
    ("WATCH_TOWER_DEF", "npc_dota_watch_tower"),
    ("LANTERN_DEF", "npc_dota_lantern"),
    ("XP_FOUNTAIN_DEF", "npc_dota_xp_fountain"),
    ("TWIN_GATE_DEF", "npc_dota_unit_twin_gate"),
    ("LOTUS_POOL_DEF", "npc_dota_lotus_pool"),
    ("MINIBOSS_DEF", "npc_dota_miniboss"),
    ("ROSHAN_DEF", "npc_dota_roshan"),
    ("ROSHANS_BANNER_DEF", "npc_dota_unit_roshans_banner"),
    // Hero summons, wards, traps, and portals.
    ("BEASTMASTER_BOAR_DEF", "npc_dota_beastmaster_boar"),
    ("BEASTMASTER_HAWK_DEF", "npc_dota_beastmaster_hawk"),
    (
        "BEASTMASTER_THUNDERHIDE_DEF",
        "npc_dota_beastmaster_thunderhide",
    ),
    ("BEX_COSMIC_HORROR_DEF", "npc_dota_bex_cosmic_horror"),
    (
        "BEX_COSMIC_HORROR_LESSER_DEF",
        "npc_dota_bex_cosmic_horror_lesser",
    ),
    ("BEX_TENDRIL_DEF", "npc_dota_bex_tendril"),
    ("BREWMASTER_EARTH_1_DEF", "npc_dota_brewmaster_earth_1"),
    ("BREWMASTER_EARTH_2_DEF", "npc_dota_brewmaster_earth_2"),
    ("BREWMASTER_EARTH_3_DEF", "npc_dota_brewmaster_earth_3"),
    ("BREWMASTER_EARTH_4_DEF", "npc_dota_brewmaster_earth_4"),
    ("BREWMASTER_STORM_1_DEF", "npc_dota_brewmaster_storm_1"),
    ("BREWMASTER_STORM_2_DEF", "npc_dota_brewmaster_storm_2"),
    ("BREWMASTER_STORM_3_DEF", "npc_dota_brewmaster_storm_3"),
    ("BREWMASTER_STORM_4_DEF", "npc_dota_brewmaster_storm_4"),
    ("BREWMASTER_FIRE_1_DEF", "npc_dota_brewmaster_fire_1"),
    ("BREWMASTER_FIRE_2_DEF", "npc_dota_brewmaster_fire_2"),
    ("BREWMASTER_FIRE_3_DEF", "npc_dota_brewmaster_fire_3"),
    ("BREWMASTER_FIRE_4_DEF", "npc_dota_brewmaster_fire_4"),
    (
        "BROODMOTHER_SPIDERLING_DEF",
        "npc_dota_broodmother_spiderling",
    ),
    (
        "BROODMOTHER_SPIDERITE_DEF",
        "npc_dota_broodmother_spiderite",
    ),
    ("BROODMOTHER_WEB_DEF", "npc_dota_broodmother_web"),
    ("CHEN_ZEALOT_DEF", "npc_dota_chen_zealot"),
    (
        "CLINKZ_SKELETON_ARCHER_DEF",
        "npc_dota_clinkz_skeleton_archer",
    ),
    (
        "ELDER_TITAN_ANCESTRAL_SPIRIT_DEF",
        "npc_dota_elder_titan_ancestral_spirit",
    ),
    ("LESSER_EIDOLON_DEF", "npc_dota_lesser_eidolon"),
    ("EIDOLON_DEF", "npc_dota_eidolon"),
    ("GREATER_EIDOLON_DEF", "npc_dota_greater_eidolon"),
    ("DIRE_EIDOLON_DEF", "npc_dota_dire_eidolon"),
    ("FURION_TREANT_DEF", "npc_dota_furion_treant"),
    (
        "GRIMSTROKE_INK_CREATURE_DEF",
        "npc_dota_grimstroke_ink_creature",
    ),
    (
        "GYROCOPTER_HOMING_MISSILE_DEF",
        "npc_dota_gyrocopter_homing_missile",
    ),
    (
        "INVOKER_FORGED_SPIRIT_DEF",
        "npc_dota_invoker_forged_spirit",
    ),
    (
        "JUGGERNAUT_HEALING_WARD_DEF",
        "npc_dota_juggernaut_healing_ward",
    ),
    ("IGNIS_FATUUS_DEF", "npc_dota_ignis_fatuus"),
    ("LICH_ICE_SPIRE_DEF", "npc_dota_lich_ice_spire"),
    ("LONE_DRUID_BEAR_1_DEF", "npc_dota_lone_druid_bear1"),
    ("LYCAN_WOLF_1_DEF", "npc_dota_lycan_wolf1"),
    ("LYCAN_WOLF_2_DEF", "npc_dota_lycan_wolf2"),
    ("LYCAN_WOLF_3_DEF", "npc_dota_lycan_wolf3"),
    ("LYCAN_WOLF_4_DEF", "npc_dota_lycan_wolf4"),
    ("PHOENIX_SUN_DEF", "npc_dota_phoenix_sun"),
    ("PUGNA_NETHER_WARD_DEF", "npc_dota_pugna_nether_ward"),
    ("RATTLETRAP_COG_DEF", "npc_dota_rattletrap_cog"),
    ("SHADOW_SHAMAN_WARD_1_DEF", "npc_dota_shadow_shaman_ward_1"),
    ("TECHIES_LAND_MINE_DEF", "npc_dota_techies_land_mine"),
    ("TECHIES_INNATE_MINE_DEF", "npc_dota_techies_innate_mine"),
    (
        "TEMPLAR_ASSASSIN_PSIONIC_TRAP_DEF",
        "npc_dota_templar_assassin_psionic_trap",
    ),
    ("TIDEHUNTER_ANCHOR_DEF", "npc_dota_unit_tidehunter_anchor"),
    ("TINKER_TURRET_1_DEF", "npc_dota_tinker_turret1"),
    ("TINKER_TURRET_2_DEF", "npc_dota_tinker_turret2"),
    ("TINKER_TURRET_3_DEF", "npc_dota_tinker_turret3"),
    ("TINKER_TURRET_4_DEF", "npc_dota_tinker_turret4"),
    ("TREANT_EYES_DEF", "npc_dota_treant_eyes"),
    ("UNDERLORD_PORTAL_DEF", "npc_dota_unit_underlord_portal"),
    ("UNDYING_TOMBSTONE_1_DEF", "npc_dota_unit_tombstone1"),
    ("UNDYING_TOMBSTONE_2_DEF", "npc_dota_unit_tombstone2"),
    ("UNDYING_TOMBSTONE_3_DEF", "npc_dota_unit_tombstone3"),
    ("UNDYING_TOMBSTONE_4_DEF", "npc_dota_unit_tombstone4"),
    (
        "UNDYING_TOMBSTONE_ZOMBIE_DEF",
        "npc_dota_unit_undying_zombie",
    ),
    (
        "VENOMANCER_PLAGUE_WARD_DEF",
        "npc_dota_venomancer_plague_ward",
    ),
    ("VISAGE_FAMILIAR_1_DEF", "npc_dota_visage_familiar1"),
    ("VISAGE_FAMILIAR_2_DEF", "npc_dota_visage_familiar2"),
    ("VISAGE_FAMILIAR_3_DEF", "npc_dota_visage_familiar3"),
    ("WARLOCK_GOLEM_DEF", "npc_dota_warlock_golem"),
    ("WARLOCK_MINOR_IMP_DEF", "npc_dota_warlock_minor_imp"),
    ("WEAVER_SWARM_DEF", "npc_dota_weaver_swarm"),
    (
        "WRAITH_KING_SKELETON_WARRIOR_DEF",
        "npc_dota_wraith_king_skeleton_warrior",
    ),
    ("ZEUS_CLOUD_DEF", "npc_dota_zeus_cloud"),
];

/// Resolves `npc_dota_units_base`, any `include_keys_from` ancestors, and `key` in `root`,
/// returned base-first so later blocks override earlier ones.
pub fn unit_chain<'a>(root: &'a Kv, key: &'a str) -> Result<Vec<&'a Kv>, String> {
    let base = root
        .get(BASE_UNIT)
        .ok_or_else(|| format!("npc_units.txt: no {BASE_UNIT}"))?;
    let mut visited: Vec<&'a str> = Vec::new();
    let mut chain: Vec<&'a Kv> = Vec::new();
    let mut current = key;
    for _ in 0..=MAX_INCLUDE_DEPTH {
        if visited.contains(&current) {
            return Err(format!(
                "npc_units.txt: include_keys_from cycle at {current}"
            ));
        }
        visited.push(current);
        let unit = root
            .get(current)
            .ok_or_else(|| format!("npc_units.txt: no {current}"))?;
        chain.push(unit);
        let Some(parent) = unit.nonempty("include_keys_from") else {
            if !visited.contains(&BASE_UNIT) {
                chain.push(base);
            }
            chain.reverse();
            return Ok(chain);
        };
        current = parent;
    }
    Err(format!(
        "npc_units.txt: include_keys_from chain for {key} exceeds depth {MAX_INCLUDE_DEPTH}"
    ))
}

fn chain_text<'a>(chain: &[&'a Kv], field: &str) -> Option<&'a str> {
    chain.iter().rev().find_map(|block| block.nonempty(field))
}

fn chain_milli(chain: &[&Kv], key: &str, field: &str) -> Result<Option<i64>, String> {
    let Some(raw) = chain_text(chain, field) else {
        return Ok(None);
    };
    let milli = crate::dec::milli(raw).map_err(|err| format!("{key}.{field} = {raw:?}: {err}"))?;
    Ok(Some(milli))
}

/// Parses a whole-integer KV field strictly, refusing non-integer fractional values instead of
/// silently truncating them.
fn chain_int(chain: &[&Kv], key: &str, field: &str) -> Result<Option<i32>, String> {
    let Some(m) = chain_milli(chain, key, field)? else {
        return Ok(None);
    };
    if m % 1000 != 0 {
        return Err(format!(
            "{key}.{field}: expected whole integer, got fractional milli value {m}"
        ));
    }
    let whole = i32::try_from(m / 1000)
        .map_err(|_| format!("{key}.{field}: integer value out of range ({m})"))?;
    Ok(Some(whole))
}

#[allow(clippy::too_many_arguments)]
fn write_unit_def(
    out: &mut String,
    constant: &str,
    key: &str,
    template_expr: Option<&str>,
    is_hero_template: bool,
    chain: &[&Kv],
    nav_hulls: &NavHulls,
) -> Result<(), String> {
    let level_raw = chain_int(chain, key, "Level")?.unwrap_or(1);
    let base_level = u8::try_from(level_raw)
        .map_err(|_| format!("{key}.Level: negative or overflow ({level_raw})"))?;
    let max_hp = chain_int(chain, key, "StatusHealth")?.unwrap_or(0);
    let hp_regen_milli = chain_milli(chain, key, "StatusHealthRegen")?.unwrap_or(0);
    let max_mana = chain_int(chain, key, "StatusMana")?.unwrap_or(0);
    let mana_regen_milli = chain_milli(chain, key, "StatusManaRegen")?.unwrap_or(0);

    let attack_cap = chain_text(chain, "AttackCapabilities").unwrap_or("DOTA_UNIT_CAP_NO_ATTACK");
    let attacks = matches!(
        attack_cap,
        "DOTA_UNIT_CAP_MELEE_ATTACK" | "DOTA_UNIT_CAP_RANGED_ATTACK"
    );
    let ranged = attack_cap == "DOTA_UNIT_CAP_RANGED_ATTACK";

    let (
        damage,
        damage_spread,
        attack_range,
        acquisition,
        attack_time,
        attack_speed,
        attack_point,
        projectile_speed,
    ) = if attacks {
        let dmin = chain_int(chain, key, "AttackDamageMin")?.unwrap_or(0);
        let dmax = chain_int(chain, key, "AttackDamageMax")?.unwrap_or(dmin);
        let range = chain_int(chain, key, "AttackRange")?.unwrap_or(0);
        let acq = chain_int(chain, key, "AttackAcquisitionRange")?.unwrap_or(0);
        let rate_ms = chain_milli(chain, key, "AttackRate")?.unwrap_or(0).max(0) as u32;
        let base_as = chain_int(chain, key, "BaseAttackSpeed")?.unwrap_or(100);
        let point_ms = chain_milli(chain, key, "AttackAnimationPoint")?
            .unwrap_or(0)
            .max(0) as u32;
        let proj = if ranged {
            let speed = chain_int(chain, key, "ProjectileSpeed")?.unwrap_or(0);
            (speed > 0).then_some(speed)
        } else {
            None
        };
        (
            dmin,
            (dmax - dmin).max(0),
            range,
            acq,
            rate_ms,
            base_as,
            point_ms,
            proj,
        )
    } else {
        (0, 0, 0, 0, 0, 100, 0, None)
    };

    let armor = chain_int(chain, key, "ArmorPhysical")?.unwrap_or(0);
    let magic_resist_pct = chain_int(chain, key, "MagicalResistance")?.unwrap_or(0);

    let move_cap = chain_text(chain, "MovementCapabilities").unwrap_or("DOTA_UNIT_CAP_MOVE_NONE");
    let moves = move_cap != "DOTA_UNIT_CAP_MOVE_NONE";
    let flies = move_cap == "DOTA_UNIT_CAP_MOVE_FLY";
    let move_speed = if moves {
        chain_int(chain, key, "MovementSpeed")?.unwrap_or(0)
    } else {
        0
    };

    let turn_rate_expr: Option<String> = if moves || attacks {
        match chain_milli(chain, key, "MovementTurnRate")? {
            Some(m) if m > 0 => Some(format!("crate::turn_rate_brads(Dec({m}))")),
            _ => None,
        }
    } else {
        None
    };

    let day_vision = chain_int(chain, key, "VisionDaytimeRange")?.unwrap_or(0);
    let night_vision = chain_int(chain, key, "VisionNighttimeRange")?.unwrap_or(0);

    let hull_name = chain_text(chain, "BoundsHullName")
        .ok_or_else(|| format!("{key}: missing BoundsHullName even after base inheritance"))?;
    let (collision_expr, bound_expr) = nav_hulls::hull_expr(key, hull_name, nav_hulls)?;

    let ancient = chain_int(chain, key, "IsAncient")?.unwrap_or(0) != 0;
    let creep_hero = chain_int(chain, key, "ConsideredHero")?.unwrap_or(0) != 0;
    let can_be_dominated = chain_int(chain, key, "CanBeDominated")?.unwrap_or(1) != 0;
    let is_summoned = chain_int(chain, key, "IsSummoned")?.unwrap_or(0) != 0;
    let gold_min = chain_int(chain, key, "BountyGoldMin")?.unwrap_or(0);
    let gold_max = chain_int(chain, key, "BountyGoldMax")?.unwrap_or(gold_min);
    let bounty_xp = chain_int(chain, key, "BountyXP")?.unwrap_or(0);

    // Emit only fields that differ from `RawUnitData::DEFAULT`.
    let _ = writeln!(out, "pub const {constant}: RawUnitData = RawUnitData {{");
    if let Some(tpl) = template_expr {
        let _ = writeln!(out, "    template: {tpl},");
    }
    if base_level != 1 {
        let _ = writeln!(out, "    base_level: {base_level},");
    }
    // Non-hero `npc_units.txt` blocks inherit `AttributePrimary = DOTA_ATTRIBUTE_STRENGTH` from
    // `npc_dota_units_base`, which Dota ignores on non-heroes; only hero templates carry hero
    // attributes and a primary attribute.
    if is_hero_template {
        let strength = chain_int(chain, key, "AttributeBaseStrength")?.unwrap_or(0);
        let agility = chain_int(chain, key, "AttributeBaseAgility")?.unwrap_or(0);
        let intelligence = chain_int(chain, key, "AttributeBaseIntelligence")?.unwrap_or(0);
        if strength != 0 || agility != 0 || intelligence != 0 {
            let _ = writeln!(out, "    strength: Dec({}),", strength * 1000);
            let _ = writeln!(out, "    agility: Dec({}),", agility * 1000);
            let _ = writeln!(out, "    intelligence: Dec({}),", intelligence * 1000);
        }
        let primary_expr = match chain_text(chain, "AttributePrimary") {
            Some("DOTA_ATTRIBUTE_STRENGTH") => Some("Some(dotaoss_proto::Attribute::Strength)"),
            Some("DOTA_ATTRIBUTE_AGILITY") => Some("Some(dotaoss_proto::Attribute::Agility)"),
            Some("DOTA_ATTRIBUTE_INTELLECT") => {
                Some("Some(dotaoss_proto::Attribute::Intelligence)")
            }
            _ => None,
        };
        if let Some(primary) = primary_expr {
            let _ = writeln!(out, "    primary: {primary},");
        }
    }
    if max_hp != 0 {
        let _ = writeln!(out, "    max_hp: {max_hp},");
    }
    if max_mana != 0 {
        let _ = writeln!(out, "    max_mana: {max_mana},");
    }
    if hp_regen_milli != 0 {
        let _ = writeln!(
            out,
            "    hp_regen: PerSecond::from_milli({hp_regen_milli}),"
        );
    }
    if mana_regen_milli != 0 {
        let _ = writeln!(
            out,
            "    mana_regen: PerSecond::from_milli({mana_regen_milli}),"
        );
    }
    if damage != 0 {
        let _ = writeln!(out, "    damage: {damage},");
    }
    if damage_spread != 0 {
        let _ = writeln!(out, "    damage_spread: {damage_spread},");
    }
    if attack_range != 0 {
        let _ = writeln!(out, "    attack_range: {attack_range},");
    }
    if acquisition != 0 {
        let _ = writeln!(out, "    acquisition: {acquisition},");
    }
    if attack_time != 0 {
        let _ = writeln!(out, "    attack_time: {attack_time},");
    }
    if attack_speed != 100 {
        let _ = writeln!(out, "    attack_speed: {attack_speed},");
    }
    if attack_point != 0 {
        let _ = writeln!(out, "    attack_point: {attack_point},");
    }
    if let Some(proj) = projectile_speed {
        let _ = writeln!(out, "    projectile_speed: Some({proj}),");
    }
    if armor != 0 {
        let _ = writeln!(out, "    armor: {armor},");
    }
    if magic_resist_pct != 0 {
        let _ = writeln!(out, "    magic_resist_pct: {magic_resist_pct},");
    }
    if move_speed != 0 {
        let _ = writeln!(out, "    move_speed: {move_speed},");
    }
    if let Some(turn_rate) = turn_rate_expr {
        let _ = writeln!(out, "    turn_rate: {turn_rate},");
    }
    if day_vision != 0 {
        let _ = writeln!(out, "    day_vision: {day_vision},");
    }
    if night_vision != 0 {
        let _ = writeln!(out, "    night_vision: {night_vision},");
    }
    if flies {
        let _ = writeln!(out, "    flies: true,");
    }
    let _ = writeln!(out, "    collision: {collision_expr},");
    let _ = writeln!(out, "    bound: {bound_expr},");
    if ancient {
        let _ = writeln!(out, "    ancient: true,");
    }
    if creep_hero {
        let _ = writeln!(out, "    creep_hero: true,");
    }
    if !can_be_dominated {
        let _ = writeln!(out, "    can_be_dominated: false,");
    }
    if is_summoned {
        let _ = writeln!(out, "    is_summoned: true,");
    }
    if gold_min != 0 || gold_max != 0 {
        let _ = writeln!(out, "    bounty_gold: ({gold_min}, {gold_max}),");
    }
    if bounty_xp != 0 {
        let _ = writeln!(out, "    bounty_xp: {bounty_xp},");
    }
    out.push_str("    ..RawUnitData::DEFAULT\n};\n");
    Ok(())
}

fn raw_name(def_constant: &str) -> String {
    format!(
        "{}_RAW",
        def_constant.strip_suffix("_DEF").unwrap_or(def_constant)
    )
}

pub fn table(package: &MainPackage) -> Result<String, String> {
    let nav_hulls = nav_hulls::load(package)?;
    let units = package.kv("scripts/npc/npc_units.txt")?;
    let root = units
        .get("DOTAUnits")
        .ok_or("npc_units.txt: no DOTAUnits")?;
    let abilities = package.kv("scripts/npc/npc_abilities.txt")?;
    let ability_root = abilities
        .get("DOTAAbilities")
        .ok_or("npc_abilities.txt: no DOTAAbilities")?;
    let capture_ignores_silence = match ability_root
        .get("ability_capture")
        .and_then(|ab| ab.get("AbilityBehavior"))
    {
        Some(Kv::Text(text)) => text
            .split('|')
            .any(|part| part.trim() == "DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE"),
        _ => {
            return Err(
                "scripts/npc/npc_abilities.txt: ability_capture missing AbilityBehavior".into(),
            );
        }
    };

    let mut out = format!(
        "//! Generated by `tools/import_items` from the installed Dota scripts.\n\
         //! Internal keys and numeric values only. Run the importer to update.\n\
         //! Read from {}.\n\
         use crate::{{Dec, PerSecond, RawUnitData, ScriptData}};\n\n\
         /// Whether `ability_capture` carries `DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE`.\n\
         pub const OUTPOST_CAPTURE_IGNORES_SILENCE: bool = {capture_ignores_silence};\n",
        package.build
    );
    for &(constant, key) in ABILITY_ROWS {
        let row = ability_root
            .get(key)
            .ok_or_else(|| format!("npc_abilities.txt: no {key}"))?;
        crate::emit::script_row(&mut out, constant, key, row)?;
    }
    let items = package.kv("scripts/npc/items.txt")?;
    let key = "item_tidehunter_fish";
    let row = items
        .get("DOTAAbilities")
        .and_then(|root| root.get(key))
        .ok_or("items.txt: no item_tidehunter_fish")?;
    crate::emit::script_row(&mut out, "TIDEHUNTER_FISH_ITEM", key, row)?;
    for &(constant, key) in UNIT_DEFS {
        let chain = unit_chain(root, key)?;
        let template_expr = (key != "dota_fountain").then(|| format!("Some({key:?})"));
        let raw_const = raw_name(constant);
        write_unit_def(
            &mut out,
            &raw_const,
            key,
            template_expr.as_deref(),
            false,
            &chain,
            &nav_hulls,
        )?;
    }
    let hero_base_kv = package.kv("scripts/npc/heroes/npc_dota_hero_base.txt")?;
    let hero_base = hero_base_kv
        .get("DOTAHeroes")
        .and_then(|r| r.get("npc_dota_hero_base"))
        .ok_or("npc_dota_hero_base.txt: no npc_dota_hero_base")?;
    let dummy_kv = package.kv("scripts/npc/heroes/npc_dota_hero_target_dummy.txt")?;
    let dummy = dummy_kv
        .get("DOTAHeroes")
        .and_then(|r| r.get("npc_dota_hero_target_dummy"))
        .ok_or("npc_dota_hero_target_dummy.txt: no npc_dota_hero_target_dummy")?;
    write_unit_def(
        &mut out,
        "TARGET_DUMMY_RAW",
        "npc_dota_hero_target_dummy",
        None,
        true,
        &[hero_base, dummy],
        &nav_hulls,
    )?;
    Ok(out)
}

/// Generates `crates/dotaoss_core/src/unit_data.rs`, converting `dotaoss_data::unit_data::*_RAW`
/// rows into `dotaoss_core::UnitDef` constants.
pub fn core_table(build: &str) -> String {
    let mut out = format!(
        "//! Generated by `tools/import_items` from the installed Dota scripts.\n\
         //! Internal keys and numeric values only. Run the importer to update.\n\
         //! Read from {build}.\n\n\
         use dotaoss_proto::Attributes;\n\n\
         use crate::{{GoldRange, Template, UnitDef, fixed}};\n\n\
         pub use dotaoss_data::unit_data::{{\n\
         \x20   ABILITY_CAPTURE, ABILITY_LAMP_USE, ABILITY_LOTUS_POOL, ABILITY_XP_FOUNTAIN,\n\
         \x20   NECRONOMICON_ARCHER_AOE, NECRONOMICON_WARRIOR_SIGHT, OUTPOST_CAPTURE_IGNORES_SILENCE,\n\
         \x20   TIDEHUNTER_FISH_ITEM, TWIN_GATE_PORTAL_WARP,\n\
         }};\n\n\
         const fn unit_def_from_raw(raw: &dotaoss_data::RawUnitData) -> UnitDef {{\n\
         \x20   UnitDef {{\n\
         \x20       template: match raw.template {{\n\
         \x20           Some(key) => Template::Unit(key),\n\
         \x20           None => Template::None,\n\
         \x20       }},\n\
         \x20       no_health_bar: match raw.template {{\n\
         \x20           Some(key) => crate::template_hides_health_bar(key),\n\
         \x20           None => false,\n\
         \x20       }},\n\
         \x20       base_level: raw.base_level,\n\
         \x20       attributes: Attributes {{\n\
         \x20           strength: fixed(raw.strength),\n\
         \x20           agility: fixed(raw.agility),\n\
         \x20           intelligence: fixed(raw.intelligence),\n\
         \x20       }},\n\
         \x20       primary: raw.primary,\n\
         \x20       max_hp: raw.max_hp,\n\
         \x20       max_mana: raw.max_mana,\n\
         \x20       hp_regen: raw.hp_regen.per_tick().fixed(),\n\
         \x20       mana_regen: raw.mana_regen.per_tick().fixed(),\n\
         \x20       damage: raw.damage,\n\
         \x20       damage_spread: raw.damage_spread,\n\
         \x20       attack_range: raw.attack_range,\n\
         \x20       acquisition: raw.acquisition,\n\
         \x20       attack_time: raw.attack_time,\n\
         \x20       attack_speed: raw.attack_speed,\n\
         \x20       attack_point: raw.attack_point,\n\
         \x20       projectile_speed: raw.projectile_speed,\n\
         \x20       armor: raw.armor,\n\
         \x20       magic_resist_pct: raw.magic_resist_pct,\n\
         \x20       move_speed: raw.move_speed,\n\
         \x20       turn_rate: raw.turn_rate,\n\
         \x20       day_vision: raw.day_vision,\n\
         \x20       night_vision: raw.night_vision,\n\
         \x20       flies: raw.flies,\n\
         \x20       collision: raw.collision,\n\
         \x20       bound: raw.bound,\n\
         \x20       ancient: raw.ancient,\n\
         \x20       creep_hero: raw.creep_hero,\n\
         \x20       can_be_dominated: raw.can_be_dominated,\n\
         \x20       is_summoned: raw.is_summoned,\n\
         \x20       bounty_gold: GoldRange::new(raw.bounty_gold.0, raw.bounty_gold.1),\n\
         \x20       bounty_xp: raw.bounty_xp,\n\
         \x20       ..crate::unit::BARE_UNIT\n\
         \x20   }}\n\
         }}\n\n"
    );
    for &(constant, _) in UNIT_DEFS {
        let raw_const = raw_name(constant);
        let _ = writeln!(
            out,
            "pub const {constant}: UnitDef = unit_def_from_raw(&dotaoss_data::unit_data::{raw_const});"
        );
    }
    out.push_str(
        "pub const TARGET_DUMMY_DEF: UnitDef = unit_def_from_raw(&dotaoss_data::unit_data::TARGET_DUMMY_RAW);\n",
    );
    out
}

/// Reads `npc_dota_courier`'s `MovementSpeedActivityModifiers` from `scripts/npc/npc_units.txt`.
pub fn courier_move_speed_modifiers(package: &MainPackage) -> Result<Vec<(String, i32)>, String> {
    let units = package.kv("scripts/npc/npc_units.txt")?;
    let courier = units
        .get("DOTAUnits")
        .and_then(|root| root.get("npc_dota_courier"))
        .ok_or("npc_units.txt: no npc_dota_courier")?;
    crate::hero::move_speed_modifiers_of(courier)
}

#[cfg(test)]
mod tests {
    use heatel::keyvalues::parse_kv;

    use crate::nav_hulls::NavHulls;

    #[test]
    fn unit_chain_inherits_npc_dota_units_base_and_applies_include_keys_from() {
        let kv = parse_kv(
            r#""DOTAUnits" {
                "npc_dota_units_base" {
                    "BoundsHullName" "DOTA_HULL_SIZE_HERO"
                    "AttributePrimary" "DOTA_ATTRIBUTE_STRENGTH"
                    "StatusHealth" "150"
                    "MovementCapabilities" "DOTA_UNIT_CAP_MOVE_NONE"
                    "MovementSpeed" "300"
                    "VisionDaytimeRange" "575"
                    "VisionNighttimeRange" "575"
                }
                "base_unit" {
                    "ArmorPhysical" "4"
                    "StatusHealth" "700"
                    "VisionNighttimeRange" "800"
                }
                "derived_unit" {
                    "include_keys_from" "base_unit"
                    "StatusHealth" "800"
                    "VisionDaytimeRange" "1500"
                }
            }"#,
        )
        .expect("kv");
        let root = kv.get("DOTAUnits").expect("root");
        let chain = super::unit_chain(root, "derived_unit").expect("chain");
        let mut out = String::new();
        super::write_unit_def(
            &mut out,
            "DERIVED_DEF",
            "derived_unit",
            Some("Template::Unit(\"derived_unit\")"),
            false,
            &chain,
            &NavHulls::default(),
        )
        .expect("emit");
        assert!(
            out.contains("collision: crate::engine_constants::HULL_HERO.0,"),
            "{out}"
        );
        assert!(
            out.contains("bound: crate::engine_constants::HULL_HERO.1,"),
            "{out}"
        );
        assert!(out.contains("max_hp: 800,"), "{out}");
        assert!(out.contains("armor: 4,"), "{out}");
        // Non-hero units must NOT leak `primary: Some(Strength)` from `npc_dota_units_base`.
        assert!(!out.contains("primary:"), "{out}");
        // Stationary units (`MOVE_NONE`) must NOT inherit base `move_speed: 300`.
        assert!(!out.contains("move_speed:"), "{out}");
        // Default fields are omitted over `..BARE_UNIT`.
        assert!(!out.contains("base_level:"), "{out}");
        assert!(!out.contains("attack_speed:"), "{out}");
    }

    #[test]
    fn write_unit_def_preserves_level_zero_and_rejects_fractional_ints() {
        let kv = parse_kv(
            r#""DOTAUnits" {
                "npc_dota_units_base" {
                    "BoundsHullName" "DOTA_HULL_SIZE_SMALL"
                }
                "zero_lvl" {
                    "Level" "0"
                    "StatusHealth" "8"
                }
                "frac_armor" {
                    "ArmorPhysical" "1.5"
                }
            }"#,
        )
        .expect("kv");
        let root = kv.get("DOTAUnits").expect("root");
        let chain = super::unit_chain(root, "zero_lvl").expect("chain");
        let mut out = String::new();
        super::write_unit_def(
            &mut out,
            "ZERO_DEF",
            "zero_lvl",
            None,
            false,
            &chain,
            &NavHulls::default(),
        )
        .expect("emit");
        assert!(out.contains("base_level: 0,"), "{out}");

        let frac_chain = super::unit_chain(root, "frac_armor").expect("chain");
        let err = super::write_unit_def(
            &mut String::new(),
            "FRAC_DEF",
            "frac_armor",
            None,
            false,
            &frac_chain,
            &NavHulls::default(),
        )
        .expect_err("fractional integer rejected");
        assert!(err.contains("expected whole integer"), "{err}");
    }

    #[test]
    fn include_keys_from_rejects_cycles() {
        let kv = parse_kv(
            r#""DOTAUnits" {
                "npc_dota_units_base" {}
                "a" { "include_keys_from" "b" }
                "b" { "include_keys_from" "a" }
            }"#,
        )
        .expect("kv");
        let root = kv.get("DOTAUnits").expect("root");
        let err = super::unit_chain(root, "a").expect_err("cycle");
        assert!(err.contains("cycle"), "{err}");
    }

    #[test]
    fn write_unit_def_emits_can_be_dominated_and_is_summoned() {
        let kv = parse_kv(
            r#""DOTAUnits" {
                "npc_dota_units_base" {
                    "BoundsHullName" "DOTA_HULL_SIZE_SMALL"
                }
                "plain_creep" {
                    "StatusHealth" "300"
                }
                "base_summon" {
                    "CanBeDominated" "0"
                    "IsSummoned" "1"
                }
                "derived_summon" {
                    "include_keys_from" "base_summon"
                    "StatusHealth" "400"
                }
            }"#,
        )
        .expect("kv");
        let root = kv.get("DOTAUnits").expect("root");

        let plain_chain = super::unit_chain(root, "plain_creep").expect("chain");
        let mut plain_out = String::new();
        super::write_unit_def(
            &mut plain_out,
            "PLAIN_RAW",
            "plain_creep",
            None,
            false,
            &plain_chain,
            &NavHulls::default(),
        )
        .expect("emit");
        assert!(!plain_out.contains("can_be_dominated:"), "{plain_out}");
        assert!(!plain_out.contains("is_summoned:"), "{plain_out}");

        let summon_chain = super::unit_chain(root, "derived_summon").expect("chain");
        let mut summon_out = String::new();
        super::write_unit_def(
            &mut summon_out,
            "SUMMON_RAW",
            "derived_summon",
            None,
            false,
            &summon_chain,
            &NavHulls::default(),
        )
        .expect("emit");
        assert!(
            summon_out.contains("can_be_dominated: false,"),
            "{summon_out}"
        );
        assert!(summon_out.contains("is_summoned: true,"), "{summon_out}");
    }
}
