//! Host-side generation of Rust ID constants, shared with the rules fingerprint.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub const REGISTRY: &str = "registry/ids.txt";
pub const RUST_NAMES: &str = "registry/rust-names.txt";
pub const TYPES: [&str; 4] = ["HeroId", "AbilityId", "ItemId", "EffectId"];

pub struct Id {
    pub number: u16,
    pub key: String,
    pub symbol: String,
}

pub type Ids = [Vec<Id>; TYPES.len()];

const SPACES: [&str; 6] = ["hero", "ability", "item", "effect", "neutral", "unit"];

#[derive(Default)]
struct Names<'a> {
    aliases: BTreeMap<&'a str, Option<&'a str>>,
    strip: Vec<&'a str>,
    keep: Vec<&'a str>,
    before: Vec<(&'a str, &'a str)>,
}

fn rows(source: &str) -> impl Iterator<Item = Vec<&str>> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_ascii_whitespace().collect())
}

fn names(source: &str) -> Result<[Names<'_>; TYPES.len()], String> {
    let mut names: [Names<'_>; TYPES.len()] = Default::default();
    for row in rows(source) {
        let Some(space) = SPACES[..TYPES.len()]
            .iter()
            .position(|&space| space == row[0])
        else {
            return Err(format!("{RUST_NAMES}: unknown space in {row:?}"));
        };
        let space_names = &mut names[space];
        let (key, symbol) = match row.as_slice() {
            [_, "strip", prefix] => {
                space_names.strip.push(prefix);
                continue;
            }
            [_, "keep", prefix] => {
                space_names.keep.push(prefix);
                continue;
            }
            [_, "before", key, anchor] => {
                space_names.before.push((key, anchor));
                continue;
            }
            [_, key, "-"] => (*key, None),
            [_, key, symbol] => (*key, Some(*symbol)),
            ["item", key] => (*key, Some(key.strip_prefix("item_").unwrap_or(key))),
            _ => return Err(format!("{RUST_NAMES}: invalid naming rule {row:?}")),
        };
        if space_names.aliases.insert(key, symbol).is_some() {
            return Err(format!("{RUST_NAMES}: duplicate name rule for {key}"));
        }
    }
    Ok(names)
}

pub fn parse(registry: &str, naming: &str) -> Result<Ids, String> {
    let mut names = names(naming)?;
    let mut ids: Ids = Default::default();
    let mut entries: [BTreeMap<u16, (&str, bool)>; SPACES.len()] = Default::default();
    for row in rows(registry) {
        let [space, number, status @ ("live" | "retired"), key] = row.as_slice() else {
            return Err(format!("{REGISTRY}: invalid row {row:?}"));
        };
        let space = SPACES.iter().position(|name| name == space);
        let (Some(space), Ok(number)) = (space, number.parse()) else {
            return Err(format!("{REGISTRY}: invalid space or number in {row:?}"));
        };
        if entries[space]
            .insert(number, (key, *status == "live"))
            .is_some()
        {
            return Err(format!("{REGISTRY}: duplicate number in {row:?}"));
        }
    }
    // A decoder takes every number below the count of a space for a registered one.
    for (space, entries) in SPACES.iter().zip(&entries) {
        let gap = (0_u16..)
            .zip(entries.keys())
            .find(|(next, number)| next != *number);
        if let Some((missing, _)) = gap {
            return Err(format!("{REGISTRY}: {space} {missing} is missing"));
        }
    }
    let mut owners: Vec<_> = entries[0]
        .values()
        .filter_map(|(key, _)| key.strip_prefix("npc_dota_hero_"))
        .chain(["courier", "ability", "sandking"])
        .map(|owner| format!("{owner}_"))
        .collect();
    owners.sort_by_key(|owner| std::cmp::Reverse(owner.len()));

    for (space, names) in names.iter_mut().enumerate() {
        let mut symbols = BTreeSet::new();
        for (&number, &(key, live)) in &entries[space] {
            if !live {
                continue;
            }
            let symbol = match names.aliases.remove(key) {
                Some(None) => continue,
                Some(Some(alias)) => alias,
                None if SPACES[space] == "item" => continue,
                None => default_name(space, key, names, &owners),
            };
            let symbol = symbol.to_ascii_uppercase();
            if !valid_symbol(&symbol) || !symbols.insert(symbol.clone()) {
                return Err(format!(
                    "{RUST_NAMES}: invalid or duplicate {symbol} for {key}"
                ));
            }
            ids[space].push(Id {
                number,
                key: key.to_owned(),
                symbol,
            });
        }
        if let Some(key) = names.aliases.keys().next() {
            return Err(format!(
                "{RUST_NAMES}: {key} has no live {} row",
                SPACES[space]
            ));
        }
        for (key, before) in &names.before {
            let find = |key: &str| ids[space].iter().position(|id| id.key == key);
            let Some(at) = find(key) else {
                return Err(format!("{RUST_NAMES}: no Rust declaration for {key}"));
            };
            let moved = ids[space].remove(at);
            let Some(anchor) = ids[space].iter().position(|id| id.key == *before) else {
                return Err(format!("{RUST_NAMES}: no Rust declaration for {before}"));
            };
            ids[space].insert(anchor, moved);
        }
    }
    Ok(ids)
}

fn default_name<'a>(space: usize, key: &'a str, names: &Names<'_>, owners: &[String]) -> &'a str {
    if !names.keep.iter().any(|prefix| key.starts_with(*prefix)) {
        let stripped = names
            .strip
            .iter()
            .filter_map(|prefix| key.strip_prefix(*prefix))
            .min_by_key(|suffix| suffix.len());
        if let Some(suffix) = stripped {
            return suffix;
        }
        if SPACES[space] == "ability" {
            return owners
                .iter()
                .find_map(|prefix| key.strip_prefix(prefix))
                .unwrap_or(key);
        }
    }
    match SPACES[space] {
        "hero" => key.strip_prefix("npc_dota_hero_").unwrap_or(key),
        "effect" => key
            .strip_prefix("modifier_")
            .or_else(|| key.strip_prefix("bota_"))
            .unwrap_or(key),
        _ => key,
    }
}

fn valid_symbol(symbol: &str) -> bool {
    symbol
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_uppercase())
        && symbol
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

pub fn declarations(ty: &str, ids: &[Id]) -> String {
    let mut code =
        format!("// Generated from registry/ids.txt and registry/rust-names.txt.\nimpl {ty} {{\n");
    if ty == "AbilityId" {
        code.push_str(
            "    /// An unused ability slot. This sentinel is outside the registry.\n    pub const EMPTY: AbilityId = AbilityId(u16::MAX);\n",
        );
    }
    for Id {
        number,
        key,
        symbol,
    } in ids
    {
        writeln!(
            code,
            "    /// `{key}`.\n    pub const {symbol}: {ty} = {ty}({number});"
        )
        .expect("writing to String is infallible");
    }
    code.push_str("}\n");
    code
}
