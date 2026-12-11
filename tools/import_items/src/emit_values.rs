//! The typed values of an ability row, as Rust source: one struct a row with one `Lv` field a
//! value, named for its key, and one const holding them, so a rule names a value by a field the
//! compiler checks rather than by a key matched while the game runs.

use std::fmt::Write;

use crate::ability::{Ability, HERO_LEVELUP};

/// The key of the Scepter's bonus of a value.
const SCEPTER: &str = "special_bonus_scepter";
/// The key of the Shard's bonus of a value.
const SHARD: &str = "special_bonus_shard";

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

/// The fields of a row's values, one a key: [`field_name`] of each, a second key that comes to
/// the name of an earlier one (`MaxLevel` beside `max_level`) taking `_2` after it.
pub fn field_names<'a>(keys: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for key in keys {
        let mut name = field_name(key);
        let mut count = 1;
        while names.contains(&name) {
            count += 1;
            name = format!("{}_{count}", field_name(key));
        }
        names.push(name);
    }
    names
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
fn upgrade_option(key: &str, upgrade: &str) -> Option<u8> {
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
        (Some(0), _) => "R::Scepter".to_owned(),
        (Some(option), _) => format!("R::scepter_choice({option})"),
        (_, Some(0)) => "R::Shard".to_owned(),
        (_, Some(option)) => format!("R::shard_choice({option})"),
        _ if key == HERO_LEVELUP => "R::HeroLevel".to_owned(),
        _ => {
            let slot = talents
                .iter()
                .position(|held| held == key)
                .map_or_else(|| "R::NO_SLOT".to_owned(), |slot| slot.to_string());
            format!("R::talent({slot}, \"{key}\")")
        }
    }
}

/// Writes the values struct and const of `ability`, a row of the hero whose tree is `talents`
/// (none for a generic talent's row). A row without typed values gets none; a value the
/// policy leaves out stays in the row, untyped, so no rule can read it.
pub fn write(out: &mut String, ability: &Ability, talents: &[String]) -> Result<(), String> {
    if ability.values.iter().all(|value| !value.typed) {
        return Ok(());
    }
    let row = ability.key.to_uppercase();
    let name = struct_name(&ability.key);
    let mut fields: Vec<String> = Vec::with_capacity(ability.values.len());
    for value in &ability.values {
        let field = field_name(&value.name);
        if fields.contains(&field) {
            return Err(format!(
                "{}: two values read under the field {field}",
                ability.key
            ));
        }
        fields.push(field);
    }
    let _ = writeln!(
        out,
        "\n/// The values of [`{row}`], one field a key.\n#[derive(Clone, Copy, Debug)]\npub struct {name} {{"
    );
    for (field, value) in fields.iter().zip(&ability.values).filter(|(_, v)| v.typed) {
        let _ = writeln!(out, "    /// `{}`.\n    pub {field}: Lv,", value.name);
    }
    let _ = writeln!(
        out,
        "}}\n\n/// The values of [`{row}`].\npub const {}: {name} = {name} {{",
        const_name(&ability.key)
    );
    let typed = |(_, (_, value)): &(usize, (&String, &crate::ability::Value))| value.typed;
    for (at, (field, value)) in fields.iter().zip(&ability.values).enumerate().filter(typed) {
        if value.bonuses.is_empty() {
            let _ = writeln!(out, "    {field}: Lv::plain(&{row}.values[{at}]),");
        } else {
            let grantors: Vec<String> = value
                .bonuses
                .iter()
                .map(|(key, _)| grantor(key, talents))
                .collect();
            let _ = writeln!(
                out,
                "    {field}: Lv::new(&{row}.values[{at}], &[{}]),",
                grantors.join(", ")
            );
        }
    }
    out.push_str("};\n");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "R::talent(0, \"special_bonus_unique_x_1\")"
        );
        assert_eq!(
            grantor("special_bonus_unique_x_9", &tree),
            "R::talent(R::NO_SLOT, \"special_bonus_unique_x_9\")"
        );
        assert_eq!(grantor(SHARD, &tree), "R::Shard");
        assert_eq!(grantor(SCEPTER, &tree), "R::Scepter");
        assert_eq!(
            grantor("special_bonus_scepter_2", &tree),
            "R::scepter_choice(2)"
        );
        assert_eq!(
            grantor("special_bonus_shard_1", &tree),
            "R::shard_choice(1)"
        );
        assert_eq!(
            grantor("special_bonus_shard_x", &tree),
            "R::talent(R::NO_SLOT, \"special_bonus_shard_x\")"
        );
    }
}
