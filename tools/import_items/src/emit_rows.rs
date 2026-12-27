//! An ability's row as Rust source: an `ability_row!` of `dotaoss_core`, one line a field its
//! script sets and one line a value, each value with what every talent and upgrade makes of it.

use std::fmt::Write;

use crate::ability::{Ability, Bonus, HERO_LEVELUP, Kind, Value};
use crate::dec::Milli;
use crate::emit::decimal;

/// The widest line written: rustfmt leaves the inside of a braced macro as it finds it.
const LINE_WIDTH: usize = 100;

/// The key of the Scepter's bonus of a value.
pub const SCEPTER: &str = "special_bonus_scepter";
/// The key of the Shard's bonus of a value.
pub const SHARD: &str = "special_bonus_shard";

/// Words Rust keeps for itself: a value named one gets a trailing `_`.
const KEYWORDS: [&str; 52] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "union", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// The field a value's key is read under: the key in snake case (`AbilityCooldown` is
/// `ability_cooldown`), a keyword or a leading digit given a `_` that keeps it an identifier.
pub fn field_name(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let mut out = String::with_capacity(key.len() + 4);
    for (at, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let previous = at.checked_sub(1).map(|p| chars[p]);
            let next = chars.get(at + 1).copied();
            let after_lower =
                previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit());
            let ends_acronym = previous.is_some_and(|p| p.is_ascii_uppercase())
                && next.is_some_and(|n| n.is_ascii_lowercase());
            if after_lower || ends_acronym {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if KEYWORDS.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

/// The struct of a row's values: its key in camel case with `Values` after it.
pub fn struct_name(row_key: &str) -> String {
    let mut out: String = row_key
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect();
    out.push_str("Values");
    out
}

/// The const holding a row's values: the row's const with `_V` after it.
pub fn const_name(row_key: &str) -> String {
    format!("{}_V", row_key.to_uppercase())
}

/// Which bonus of the upgrade whose bonus key is `upgrade` the key `key` is: 0 for that key
/// itself, `n` for its numbered option (`special_bonus_scepter_2`, Invoker's `ScepterUpgradeID`),
/// of which a body plays only the one it chose.
pub fn upgrade_option(key: &str, upgrade: &str) -> Option<u8> {
    let rest = key.strip_prefix(upgrade)?;
    if rest.is_empty() {
        return Some(0);
    }
    let digits = rest.strip_prefix('_')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&option| option != 0)
}

/// What grants the bonus `key` of a value of an ability of the hero whose tree is `talents`.
fn grantor(key: &str, talents: &[String]) -> String {
    match (upgrade_option(key, SCEPTER), upgrade_option(key, SHARD)) {
        (Some(0), _) => "scepter".to_owned(),
        (Some(option), _) => format!("scepter({option})"),
        (_, Some(0)) => "shard".to_owned(),
        (_, Some(option)) => format!("shard({option})"),
        _ => match talents.iter().position(|held| held == key) {
            Some(slot) => format!("talent({slot}, \"{key}\")"),
            None => format!("talent(\"{key}\")"),
        },
    }
}

/// Writes the row of `ability`, of the hero whose tree is `talents` (none for a generic
/// talent's row).
pub fn write(out: &mut String, ability: &Ability, talents: &[String]) -> Result<(), String> {
    let row = ability.key.to_uppercase();
    let _ = writeln!(out, "\nability_row! {{\n    {row} = \"{}\" {{", ability.key);
    for (field, setting) in cost_fields(ability)?
        .into_iter()
        .chain(targeting_fields(ability))
    {
        write_filled(out, &format!("        {field}: "), &setting);
    }
    out.push_str("    }\n");
    write_values(out, ability, talents)?;
    out.push_str("}\n");
    write_raw_values(out, ability);
    Ok(())
}

/// The values of the row: under its const and struct, or under `values` when no rule may read
/// one of them.
fn write_values(out: &mut String, ability: &Ability, talents: &[String]) -> Result<(), String> {
    if ability.values.is_empty() {
        return Ok(());
    }
    if ability.values.iter().any(|value| value.typed) {
        let (constant, structure) = (const_name(&ability.key), struct_name(&ability.key));
        let _ = writeln!(out, "    {constant}: {structure} {{");
    } else {
        out.push_str("    values {\n");
    }
    let mut fields: Vec<String> = Vec::with_capacity(ability.values.len());
    for value in &ability.values {
        let field = field_name(&value.name);
        if fields.contains(&field) {
            return Err(format!(
                "{}: two values read under the field {field}",
                ability.key
            ));
        }
        let parts = value_parts(ability, value, &field, talents)?;
        let name = if value.typed { &field } else { "_" };
        write_filled(out, &format!("        {name} = "), &parts);
        fields.push(field);
    }
    out.push_str("    }\n");
    Ok(())
}

/// Between the brackets of a value: its key where the field does not say it, its numbers and
/// each of its bonuses, in pieces a line may break between.
fn value_parts(
    ability: &Ability,
    value: &Value,
    field: &str,
    talents: &[String],
) -> Result<Vec<String>, String> {
    let mut head = String::from("[");
    if !value.typed || field != value.name {
        let _ = write!(head, "\"{}\": ", value.name);
    }
    if let Some(orb) = value.level_key {
        let _ = write!(head, "{} ", orb.to_ascii_lowercase());
    }
    if value.aoe {
        head.push_str("aoe ");
    }
    if let Some(display) = value.display_type {
        let _ = write!(head, "display({display}) ");
    }
    if let Some(damage_tooltip) = value.damage_type_tooltip {
        let _ = write!(head, "damage_tooltip({damage_tooltip}) ");
    }
    let mut parts: Vec<String> = value
        .levels
        .iter()
        .map(|level| format!("{},", decimal(*level)))
        .collect();
    let first = parts
        .first_mut()
        .ok_or_else(|| format!("{}: {} has no number", ability.key, value.name))?;
    first.insert_str(0, &head);
    for (key, bonus) in &value.bonuses {
        end_piece(&mut parts, ";");
        parts.push(format!("{},", bonus_text(key, bonus, talents)?));
    }
    end_piece(&mut parts, "]");
    Ok(parts)
}

/// Ends the last piece with `mark` in place of its comma.
fn end_piece(parts: &mut [String], mark: &str) {
    if let Some(last) = parts.last_mut() {
        last.pop();
        last.push_str(mark);
    }
}

/// A bonus as its row writes it: what grants it, then what it makes of the value.
fn bonus_text(key: &str, bonus: &Bonus, talents: &[String]) -> Result<String, String> {
    let (kind, by) = match bonus {
        Bonus::HeroLevels { add, every } => {
            return Ok(format!("hero_levels({every}) add {}", decimal(*add)));
        }
        _ if key == HERO_LEVELUP => {
            return Err(format!("{key} grants {bonus:?}, which no hero level does"));
        }
        Bonus::Add(levels) => ("add", decimals(levels)),
        Bonus::Times(factor) => ("times", decimal(*factor)),
        Bonus::Set(levels) => ("set", decimals(levels)),
        Bonus::Percent(percent) => ("percent", decimal(*percent)),
        Bonus::PercentLevels(levels) => ("percents", decimals(levels)),
    };
    Ok(format!("{} {kind} {by}", grantor(key, talents)))
}

/// Writes `head` and `parts` as one entry of a row, broken before a part that would pass
/// [`LINE_WIDTH`] onto a line indented under it.
pub fn write_filled(out: &mut String, head: &str, parts: &[String]) {
    let indent = " ".repeat(head.len() - head.trim_start().len() + 4);
    let mut line = head.to_owned();
    for (at, part) in parts.iter().enumerate() {
        let end = if at + 1 == parts.len() { "," } else { "" };
        if at > 0 && line.len() + 1 + part.len() + end.len() > LINE_WIDTH {
            let _ = writeln!(out, "{line}");
            line = format!("{indent}{part}{end}");
        } else {
            let space = if at > 0 { " " } else { "" };
            let _ = write!(line, "{space}{part}{end}");
        }
    }
    let _ = writeln!(out, "{line}");
}

/// The exact text of a value finer than a thousandth, which its number rounds.
fn write_raw_values(out: &mut String, ability: &Ability) {
    for value in ability.values.iter().filter(|value| value.typed) {
        if let Some(raw) = &value.raw_precise {
            let _ = writeln!(
                out,
                "/// Exact unrounded script value of `{}.{}` (preserves >3 fractional digits).\n\
                 pub const {}_{}_RAW: &str = {raw:?};",
                ability.key,
                value.name,
                ability.key.to_uppercase(),
                field_name(&value.name).to_uppercase(),
            );
        }
    }
}

fn decimals(levels: &[Milli]) -> String {
    let all: Vec<String> = levels.iter().map(|level| decimal(*level)).collect();
    all.join(", ")
}

fn numbers(levels: &[Milli]) -> Vec<String> {
    list(levels.iter().map(|level| decimal(*level)))
}

fn flags(names: &[&str]) -> Vec<String> {
    list(names.iter().map(|&name| name.to_owned()))
}

fn whole_levels(ability: &Ability, name: &str, levels: &[Milli]) -> Result<Vec<String>, String> {
    if levels.iter().any(|level| level % 1000 != 0) {
        return Err(format!("{}: {name} is no whole number", ability.key));
    }
    Ok(numbers(levels))
}

/// `items` in brackets, in pieces a line may break between.
pub fn list(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut parts: Vec<String> = items.map(|item| format!("{item},")).collect();
    match parts.first_mut() {
        Some(first) => first.insert(0, '['),
        None => parts.push("[,".to_owned()),
    }
    end_piece(&mut parts, "]");
    parts
}

/// A field of a row and what it is set to, in pieces a line may break between.
type Field = (&'static str, Vec<String>);

/// The fields from `behavior` to `mana`, each left out at its default.
fn cost_fields(ability: &Ability) -> Result<Vec<Field>, String> {
    let mut fields = Vec::new();
    if !ability.behavior.is_empty() {
        fields.push(("behavior", flags(&ability.behavior)));
    }
    for (field, set) in [
        ("ultimate", ability.kind == Kind::Ultimate),
        ("innate", ability.innate),
        ("granted_by_scepter", ability.granted_by_scepter),
        ("granted_by_shard", ability.granted_by_shard),
    ] {
        if set {
            fields.push((field, vec!["true".to_owned()]));
        }
    }
    // Keep Divided We Stand's explicit script cap in the generated declaration.
    if ability.max_level != 4 || ability.key == "meepo_divided_we_stand" {
        fields.push(("max_level", vec![ability.max_level.to_string()]));
    }
    if ability.cast_point != [0] {
        fields.push(("cast_point", numbers(&ability.cast_point)));
    }
    if ability.cast_range != [0] {
        let range = whole_levels(ability, "AbilityCastRange", &ability.cast_range)?;
        fields.push(("cast_range", range));
    }
    if ability.cast_range_buffer != 0 {
        fields.push((
            "cast_range_buffer",
            vec![ability.cast_range_buffer.to_string()],
        ));
    }
    if ability.channel != [0] {
        fields.push(("channel", numbers(&ability.channel)));
    }
    if ability.cooldown != [0] {
        fields.push(("cooldown", numbers(&ability.cooldown)));
    }
    if ability.mana != [0] {
        let mana = whole_levels(ability, "AbilityManaCost", &ability.mana)?;
        fields.push(("mana", mana));
    }
    if ability.health_cost != [0] {
        let health_cost = whole_levels(ability, "AbilityHealthCost", &ability.health_cost)?;
        fields.push(("health_cost", health_cost));
    }
    Ok(fields)
}

/// The fields from `damage` to `breakable`, each left out at its default.
fn targeting_fields(ability: &Ability) -> Vec<Field> {
    let mut fields = Vec::new();
    if let Some(damage) = ability.damage {
        let kind = match damage {
            "MAGICAL" => "Magical",
            "PHYSICAL" => "Physical",
            _ => "Pure",
        };
        fields.push(("damage", vec![kind.to_owned()]));
    }
    if let Some(pierces) = ability.pierces_immunity {
        fields.push(("pierces_immunity", vec![pierces.to_string()]));
    }
    if let Some(dispel) = ability.dispel {
        let dispel = match dispel {
            "NO" => "No",
            "YES" => "Basic",
            _ => "Strong",
        };
        fields.push(("dispel", vec![dispel.to_owned()]));
    }
    if let Some(team) = ability.target_team {
        let team = match team {
            "ENEMY" => "Enemy",
            "FRIENDLY" => "Friendly",
            "CUSTOM" => "Custom",
            _ => "Both",
        };
        fields.push(("target_team", vec![team.to_owned()]));
    }
    if !ability.target_types.is_empty() {
        fields.push(("target_types", flags(&ability.target_types)));
    }
    if !ability.target_flags.is_empty() {
        fields.push(("target_flags", flags(&ability.target_flags)));
    }
    if let Some(linked) = &ability.linked {
        fields.push(("linked", vec![format!("\"{linked}\"")]));
    }
    if let Some(shared_cooldown) = &ability.shared_cooldown {
        fields.push(("shared_cooldown", vec![format!("\"{shared_cooldown}\"")]));
    }
    if let Some(breakable) = ability.breakable {
        fields.push(("breakable", vec![breakable.to_string()]));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bonus_reads_as_its_grantor_and_what_it_makes_of_the_value() {
        let tree = vec!["special_bonus_unique_x_1".to_owned()];
        let text = |key: &str, bonus: &Bonus| bonus_text(key, bonus, &tree);
        for (key, bonus, expected) in [
            (
                "special_bonus_unique_x_1",
                Bonus::Add(vec![-10_000, 2_500]),
                "talent(0, \"special_bonus_unique_x_1\") add -10, 2.5",
            ),
            (SCEPTER, Bonus::Set(vec![80_000]), "scepter set 80"),
            (SHARD, Bonus::Times(1_500), "shard times 1.5"),
            (SHARD, Bonus::Percent(15_000), "shard percent 15"),
            (
                SCEPTER,
                Bonus::PercentLevels(vec![10_000, 15_000]),
                "scepter percents 10, 15",
            ),
            (
                HERO_LEVELUP,
                Bonus::HeroLevels { add: 800, every: 6 },
                "hero_levels(6) add 0.8",
            ),
        ] {
            assert_eq!(text(key, &bonus).as_deref(), Ok(expected));
        }
        assert_eq!(
            text(HERO_LEVELUP, &Bonus::Times(2_000)),
            Err("hero_levelup grants Times(2000), which no hero level does".to_owned())
        );
    }

    #[test]
    fn an_entry_breaks_only_before_a_part_that_would_pass_the_width() {
        let written = |parts: &[String]| {
            let mut out = String::new();
            write_filled(&mut out, "        speed = ", parts);
            out
        };
        let short = ["[6;".to_owned(), "scepter add 3]".to_owned()];
        assert_eq!(written(&short), "        speed = [6; scepter add 3],\n");
        let long = [
            "[6;".to_owned(),
            format!("{}]", "x".repeat(LINE_WIDTH - 20)),
        ];
        let lines = written(&long);
        let widths: Vec<usize> = lines.lines().map(str::len).collect();
        assert_eq!(widths, [19, 12 + LINE_WIDTH - 20 + 2]);
    }

    #[test]
    fn value_keys_become_snake_case_fields() {
        assert_eq!(field_name("AbilityCooldown"), "ability_cooldown");
        assert_eq!(field_name("AbilityManacost"), "ability_manacost");
        assert_eq!(field_name("bolt_damage"), "bolt_damage");
        assert_eq!(field_name("damage_HP"), "damage_hp");
        assert_eq!(field_name("type"), "type_");
        assert_eq!(field_name("2nd_hit"), "_2nd_hit");
    }

    #[test]
    fn rows_name_their_struct_and_const() {
        assert_eq!(
            struct_name("skywrath_mage_arcane_bolt"),
            "SkywrathMageArcaneBoltValues"
        );
        assert_eq!(
            const_name("skywrath_mage_arcane_bolt"),
            "SKYWRATH_MAGE_ARCANE_BOLT_V"
        );
    }

    #[test]
    fn a_talent_outside_the_tree_has_no_slot() {
        let tree = vec!["special_bonus_unique_x_1".to_owned()];
        assert_eq!(
            grantor("special_bonus_unique_x_1", &tree),
            "talent(0, \"special_bonus_unique_x_1\")"
        );
        assert_eq!(
            grantor("special_bonus_unique_x_9", &tree),
            "talent(\"special_bonus_unique_x_9\")"
        );
        assert_eq!(grantor(SHARD, &tree), "shard");
        assert_eq!(grantor(SCEPTER, &tree), "scepter");
        assert_eq!(grantor("special_bonus_scepter_2", &tree), "scepter(2)");
        assert_eq!(grantor("special_bonus_shard_1", &tree), "shard(1)");
        assert_eq!(
            grantor("special_bonus_shard_x", &tree),
            "talent(\"special_bonus_shard_x\")"
        );
    }
}
