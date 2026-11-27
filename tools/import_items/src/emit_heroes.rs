//! The committed hero table, as Rust source: one `HeroData` const a hero, then one
//! `AbilityData` const an ability, in slot order, then each generic talent's.

use std::fmt::Write;

use crate::ability::{Ability, Bonus, Kind, Value};
use crate::dec::Milli;
use crate::emit::{BUILD_LINE, decimal};
use crate::emit_values;
use crate::hero::{self, Hero};
use crate::install::HeroSource;
use crate::overrides::PATCH;

/// Per-hero generated data files plus the deduplicated shared generic talent table.
pub struct HeroTables {
    /// `(hero_key, source)` for each hero's `heroes/<mod>/data.rs`.
    pub heroes: Vec<(String, String)>,
    /// Source of `crates/bota_core/src/heroes/shared_talents_data.rs`.
    pub shared_talents: String,
}

/// Generates each hero's `data.rs` and the shared generic talents file for `source`.
pub fn tables(source: &HeroSource) -> Result<HeroTables, String> {
    let mut heroes: Vec<Hero> = source
        .keys()
        .map(|key| hero::read(source, key))
        .collect::<Result<_, _>>()?;
    if source.build.starts_with("client 6989 ") {
        apply_largo_patch(&mut heroes)?;
    }
    let mut hero_files = Vec::with_capacity(heroes.len());
    for hero in &heroes {
        hero_files.push((hero.key.clone(), hero_file(&source.build, hero)?));
    }
    let shared_talents = shared_talents_file(source, &heroes)?;
    Ok(HeroTables {
        heroes: hero_files,
        shared_talents,
    })
}

fn apply_largo_patch(heroes: &mut [Hero]) -> Result<(), String> {
    let Some(largo) = heroes
        .iter_mut()
        .find(|hero| hero.key == "npc_dota_hero_largo")
    else {
        return Ok(());
    };
    let stacks = largo
        .abilities
        .iter_mut()
        .find(|ability| ability.key == "largo_amphibian_rhapsody")
        .and_then(|ability| {
            ability
                .values
                .iter_mut()
                .find(|value| value.name == "max_stacks")
        })
        .ok_or("client 6989 Largo has no max_stacks")?;
    if stacks.levels != [5000] {
        return Err("client 6989 Largo max_stacks must be 5".into());
    }
    stacks.levels = vec![4000, 5000, 6000];
    Ok(())
}

fn hero_file(build: &str, hero: &Hero) -> Result<String, String> {
    let mut body = String::new();
    write_hero(&mut body, hero)?;
    for ability in &hero.abilities {
        write_ability(&mut body, ability)?;
        emit_values::write(&mut body, ability, &hero.talents)?;
    }
    let rows: String = hero
        .abilities
        .iter()
        .map(|a| format!("&{}", a.key.to_uppercase()))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = write!(
        body,
        "\n/// Every slotted ability row for `{key}`.\npub(crate) const ABILITY_ROWS: &[&AbilityData] = &[{rows}];\n",
        key = hero.key,
    );
    let mut out = hero_header(build, hero, &body);
    out.push_str(&body);
    Ok(out)
}

fn shared_talents_file(source: &HeroSource, heroes: &[Hero]) -> Result<String, String> {
    let mut out = String::new();
    let mut written: Vec<&str> = Vec::new();
    for hero in heroes {
        for ability in &hero.shared_talents {
            if written.contains(&ability.key.as_str()) {
                continue;
            }
            written.push(&ability.key);
            write_ability(&mut out, ability)?;
            emit_values::write(&mut out, ability, &[])?;
        }
    }
    // Centaur's new shared talent is available before Centaur joins the roster.
    let centaur_regen = "special_bonus_hp_regen_4_5";
    if !written.contains(&centaur_regen)
        && let Some(block) = source.shared_ability(centaur_regen)
    {
        let ability = crate::ability::read(centaur_regen, block, &[])?;
        write_ability(&mut out, &ability)?;
        emit_values::write(&mut out, &ability, &[])?;
        written.push(centaur_regen);
    }
    let rows: String = written
        .iter()
        .map(|key| format!("&{}", key.to_uppercase()))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = write!(
        out,
        "\n/// Every shared generic talent row above.\npub(crate) const SHARED_TALENT_ROWS: &[&AbilityData] = &[{rows}];\n",
    );
    Ok(shared_header(&source.build, &out) + &out)
}

fn hero_header(build: &str, hero: &Hero, body: &str) -> String {
    let mut proto_imports = Vec::new();
    if body.contains("Attribute::") {
        proto_imports.push("Attribute");
    }
    if body.contains("DamageKind::") {
        proto_imports.push("DamageKind");
    }
    let mut crate_imports = vec!["AbilityData", "AbilityValue as V"];
    if body.contains("B::") {
        crate_imports.push("Behavior as B");
    }
    if body.contains("Bonus::") {
        crate_imports.push("Bonus");
    }
    if body.contains("R::") {
        crate_imports.push("BonusRef as R");
    }
    crate_imports.push("Dec as D");
    if body.contains("Dispel::") {
        crate_imports.push("Dispel");
    }
    crate_imports.push("HeroData");
    if body.contains("LevelKey::") {
        crate_imports.push("LevelKey");
    }
    if body.contains("Lv::") {
        crate_imports.push("Lv");
    }
    crate_imports.push("Ms");
    if body.contains("F::") {
        crate_imports.push("TargetFlags as F");
    }
    if body.contains("TargetTeam::") {
        crate_imports.push("TargetTeam");
    }
    if body.contains("T::") {
        crate_imports.push("UnitTargets as T");
    }
    let patch = if hero.key == "npc_dota_hero_largo" && build.starts_with("client 6989 ") {
        "\n//! Amphibian Rhapsody max stacks use Dota 7.42a (client 6997)."
    } else {
        ""
    };
    format!(
        "//! `{key}` as Dota's `scripts/npc/heroes/` has it, over `npc_dota_hero_base`,\n//! with \
         its slotted abilities at Dota {PATCH}'s numbers: Dota's internal names and numbers \
         only.\n//! Generated by `tools/import_items`; do not edit, run the tool.\n//!\n\
         {BUILD_LINE}{build}.{patch}\n\nuse bota_proto::{{{proto}}};\n\nuse crate::{{{krate}}};\n",
        key = hero.key,
        proto = proto_imports.join(", "),
        krate = crate_imports.join(", "),
    )
}

fn shared_header(build: &str, body: &str) -> String {
    let typed = if body.contains("Lv::") { ", Lv" } else { "" };
    format!(
        "//! Generic talent rows of `scripts/npc/npc_abilities.txt` used by imported heroes,\n//! \
         at Dota {PATCH}'s numbers: Dota's internal names and numbers only. Generated by\n//! \
         `tools/import_items`; do not edit, run the tool.\n//!\n{BUILD_LINE}{build}.\n\nuse \
         crate::{{AbilityData, AbilityValue as V, Behavior as B, Dec as D{typed}}};\n",
    )
}

fn write_hero(out: &mut String, hero: &Hero) -> Result<(), String> {
    let number = |name: &str| -> Milli {
        hero.numbers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, n)| *n)
            .expect("every number of hero::NUMBERS is read")
    };
    let dec = |name: &str| format!("D::of(\"{}\")", decimal(number(name)));
    let secs = |name: &str| format!("Ms::secs(\"{}\")", decimal(number(name)));
    let whole = |name: &str| -> Result<String, String> {
        let n = number(name);
        if n % 1000 != 0 {
            return Err(format!("{}: {name} is no whole number", hero.key));
        }
        Ok((n / 1000).to_string())
    };
    let primary = match hero.primary {
        "STRENGTH" => "Some(Attribute::Strength)",
        "AGILITY" => "Some(Attribute::Agility)",
        "INTELLECT" => "Some(Attribute::Intelligence)",
        "ALL" => "None",
        other => return Err(format!("{}: AttributePrimary {other}", hero.key)),
    };
    let quoted = |keys: &mut dyn Iterator<Item = &str>| -> String {
        keys.map(|k| format!("\"{k}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let bas = if hero.base_attack_speed % 1000 != 0 {
        return Err(format!("{}: BaseAttackSpeed is no whole number", hero.key));
    } else {
        (hero.base_attack_speed / 1000).to_string()
    };
    let _ = write!(
        out,
        "\npub const {name}: HeroData = HeroData {{\n    key: \"{key}\",\n    \
         primary: {primary},\n    strength: {str},\n    strength_gain: {str_gain},\n    \
         agility: {agi},\n    agility_gain: {agi_gain},\n    intelligence: {int},\n    \
         intelligence_gain: {int_gain},\n    armor: {armor},\n    magic_resist: {resist},\n    \
         melee: {melee},\n    damage_min: {dmin},\n    damage_max: {dmax},\n    \
         attack_rate: {rate},\n    base_attack_speed: {bas},\n    attack_point: {point},\n    attack_range: {range},\n    \
         acquisition: {acq},\n    projectile_speed: {proj},\n    health: {hp},\n    \
         health_regen: {hp_regen},\n    mana: {mana},\n    mana_regen: {mana_regen},\n    \
         move_speed: {speed},\n    turn_rate: {turn},\n    day_vision: {day},\n    \
         night_vision: {night},\n    abilities: &[{abilities}],\n    talents: [{talents}],\n}};\n",
        name = hero.key.to_uppercase(),
        key = hero.key,
        str = dec("AttributeBaseStrength"),
        str_gain = dec("AttributeStrengthGain"),
        agi = dec("AttributeBaseAgility"),
        agi_gain = dec("AttributeAgilityGain"),
        int = dec("AttributeBaseIntelligence"),
        int_gain = dec("AttributeIntelligenceGain"),
        armor = dec("ArmorPhysical"),
        resist = dec("MagicalResistance"),
        melee = hero.melee,
        dmin = whole("AttackDamageMin")?,
        dmax = whole("AttackDamageMax")?,
        rate = secs("AttackRate"),
        point = secs("AttackAnimationPoint"),
        range = whole("AttackRange")?,
        acq = whole("AttackAcquisitionRange")?,
        proj = whole("ProjectileSpeed")?,
        hp = whole("StatusHealth")?,
        hp_regen = dec("StatusHealthRegen"),
        mana = whole("StatusMana")?,
        mana_regen = dec("StatusManaRegen"),
        speed = whole("MovementSpeed")?,
        turn = dec("MovementTurnRate"),
        day = whole("VisionDaytimeRange")?,
        night = whole("VisionNighttimeRange")?,
        abilities = quoted(&mut hero.abilities.iter().map(|a| a.key.as_str())),
        talents = quoted(&mut hero.talents.iter().map(String::as_str)),
    );
    Ok(())
}

fn write_ability(out: &mut String, ability: &Ability) -> Result<(), String> {
    let _ = writeln!(
        out,
        "\npub const {}: AbilityData = AbilityData {{\n    key: \"{}\",",
        ability.key.to_uppercase(),
        ability.key,
    );
    write_cost_fields(out, ability)?;
    write_targeting_fields(out, ability);
    if !ability.values.is_empty() {
        out.push_str("    values: &[\n");
        for value in &ability.values {
            write_value(out, value);
        }
        out.push_str("    ],\n");
    }
    // Written as a format string: its `}}` closes the `{{` of the header.
    let _ = writeln!(out, "    ..AbilityData::DEFAULT\n}};");
    Ok(())
}

/// A flag set as `first.and(second)...`, or `none` for an empty one.
fn flag_chain(names: &[&str], prefix: &str, none: &str) -> String {
    match names.split_first() {
        None => none.to_owned(),
        Some((first, rest)) => {
            let rest: String = rest
                .iter()
                .map(|f| format!(".and({prefix}::{f})"))
                .collect();
            format!("{prefix}::{first}{rest}")
        }
    }
}

fn decimals(levels: &[Milli]) -> String {
    let all: Vec<String> = levels
        .iter()
        .map(|v| format!("D::of(\"{}\")", decimal(*v)))
        .collect();
    format!("&[{}]", all.join(", "))
}

fn spans(levels: &[Milli]) -> String {
    let all: Vec<String> = levels
        .iter()
        .map(|v| format!("Ms::secs(\"{}\")", decimal(*v)))
        .collect();
    format!("&[{}]", all.join(", "))
}

fn whole_levels(ability: &Ability, name: &str, levels: &[Milli]) -> Result<String, String> {
    let all = levels
        .iter()
        .map(|v| {
            (v % 1000 == 0)
                .then(|| (v / 1000).to_string())
                .ok_or_else(|| format!("{}: {name} is no whole number", ability.key))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("&[{}]", all.join(", ")))
}

/// The fields from `behavior` to `mana`, each left out at its default.
fn write_cost_fields(out: &mut String, ability: &Ability) -> Result<(), String> {
    if !ability.behavior.is_empty() {
        let _ = writeln!(
            out,
            "    behavior: {},",
            flag_chain(&ability.behavior, "B", "B::NONE")
        );
    }
    if ability.kind == Kind::Ultimate {
        out.push_str("    ultimate: true,\n");
    }
    if ability.innate {
        out.push_str("    innate: true,\n");
    }
    if ability.max_level != 4 {
        let _ = writeln!(out, "    max_level: {},", ability.max_level);
    }
    if ability.cast_point != [0] {
        let _ = writeln!(out, "    cast_point: {},", spans(&ability.cast_point));
    }
    if ability.cast_range != [0] {
        let _ = writeln!(
            out,
            "    cast_range: {},",
            whole_levels(ability, "AbilityCastRange", &ability.cast_range)?
        );
    }
    if ability.channel != [0] {
        let _ = writeln!(out, "    channel: {},", spans(&ability.channel));
    }
    if ability.cooldown != [0] {
        let _ = writeln!(out, "    cooldown: {},", spans(&ability.cooldown));
    }
    if ability.mana != [0] {
        let _ = writeln!(
            out,
            "    mana: {},",
            whole_levels(ability, "AbilityManaCost", &ability.mana)?
        );
    }
    Ok(())
}

/// The fields from `damage` to `breakable`, each left out at its default.
fn write_targeting_fields(out: &mut String, ability: &Ability) {
    let damage = ability.damage.map(|d| match d {
        "MAGICAL" => "DamageKind::Magical",
        "PHYSICAL" => "DamageKind::Physical",
        _ => "DamageKind::Pure",
    });
    let dispel = match ability.dispel {
        None => "Dispel::Unstated",
        Some("NO") => "Dispel::No",
        Some("YES") => "Dispel::Basic",
        Some(_) => "Dispel::Strong",
    };
    let team = ability.target_team.map(|t| match t {
        "ENEMY" => "TargetTeam::Enemy",
        "FRIENDLY" => "TargetTeam::Friendly",
        "CUSTOM" => "TargetTeam::Custom",
        _ => "TargetTeam::Both",
    });
    if let Some(damage) = damage {
        let _ = writeln!(out, "    damage: Some({damage}),");
    }
    if let Some(pierces) = ability.pierces_immunity {
        let _ = writeln!(out, "    pierces_immunity: Some({pierces}),");
    }
    if dispel != "Dispel::Unstated" {
        let _ = writeln!(out, "    dispel: {dispel},");
    }
    if let Some(team) = team {
        let _ = writeln!(out, "    target_team: Some({team}),");
    }
    if !ability.target_types.is_empty() {
        let _ = writeln!(
            out,
            "    target_types: {},",
            flag_chain(&ability.target_types, "T", "T::NONE")
        );
    }
    if !ability.target_flags.is_empty() {
        let _ = writeln!(
            out,
            "    target_flags: {},",
            flag_chain(&ability.target_flags, "F", "F::NONE")
        );
    }
    if let Some(linked) = &ability.linked {
        let _ = writeln!(out, "    linked: Some(\"{linked}\"),");
    }
    if let Some(breakable) = ability.breakable {
        let _ = writeln!(out, "    breakable: Some({breakable}),");
    }
}

/// One entry of an ability's `values` list.
fn write_value(out: &mut String, value: &Value) {
    if value.bonuses.is_empty() {
        let ctor = if value.aoe { "plain_aoe" } else { "plain" };
        let _ = writeln!(
            out,
            "        V::{ctor}(\"{}\", {}){},",
            value.name,
            decimals(&value.levels),
            keyed(value.level_key)
        );
        return;
    }
    let ctor = if value.aoe { "with_aoe" } else { "with" };
    let bonuses: Vec<String> = value
        .bonuses
        .iter()
        .map(|(key, bonus)| format!("(\"{key}\", {})", bonus_expression(bonus)))
        .collect();
    let _ = writeln!(
        out,
        "        V::{ctor}(\"{}\", {}, &[{}]){},",
        value.name,
        decimals(&value.levels),
        bonuses.join(", "),
        keyed(value.level_key)
    );
}

fn bonus_expression(bonus: &Bonus) -> String {
    match bonus {
        Bonus::Add(levels) => format!("Bonus::Add({})", decimals(levels)),
        Bonus::Times(factor) => format!("Bonus::Times(D::of(\"{}\"))", decimal(*factor)),
        Bonus::Set(levels) => format!("Bonus::Set({})", decimals(levels)),
        Bonus::Percent(pct) => format!("Bonus::Percent(D::of(\"{}\"))", decimal(*pct)),
        Bonus::PercentLevels(levels) => format!("Bonus::PercentLevels({})", decimals(levels)),
        Bonus::HeroLevels { add, every } => format!(
            "Bonus::HeroLevels {{ add: D::of(\"{}\"), every: {every} }}",
            decimal(*add)
        ),
    }
}

/// The builder call that indexes a value by an Invoker orb's level, if its script names one.
fn keyed(level_key: Option<&str>) -> String {
    level_key.map_or_else(String::new, |orb| format!(".keyed(LevelKey::{orb})"))
}
