//! Shared CLI argument parsers and diagnostic escaping for native bot binaries.

use dotaoss_proto::{HeroId, MapId, RulePreset};

use super::HeroSelection;

pub fn escape_diagnostic(error: &dyn std::error::Error) -> String {
    error.to_string().escape_debug().to_string()
}

pub fn parse_selection(value: &str) -> Result<HeroSelection, &'static str> {
    match value {
        "pack" => Ok(HeroSelection::Pack),
        "fixed" => Ok(HeroSelection::Fixed),
        _ => Err("--selection must be pack or fixed"),
    }
}

pub fn parse_hash_keys(value: &str) -> Result<[u64; 2], String> {
    let (first, second) = value.split_once(',').ok_or("hash keys must be A,B")?;
    Ok([
        first.parse().map_err(|err| format!("{err}"))?,
        second.parse().map_err(|err| format!("{err}"))?,
    ])
}

pub fn parse_hero(value: &str) -> Result<HeroId, String> {
    dotaoss_core::hero_by_key(value).ok_or_else(|| format!("unknown hero {value:?}"))
}

pub fn parse_map(value: &str) -> Result<MapId, String> {
    dotaoss_core::parse_map_name(value).map_err(|err| format!("invalid --map {value:?}: {err}"))
}

pub fn parse_rules(value: &str, allow_hero_demo: bool) -> Result<RulePreset, String> {
    let preset = RulePreset::parse(value).map_err(|err| {
        if allow_hero_demo {
            format!("invalid --rules {value:?}: {err}")
        } else {
            format!(
                "unknown --rules {value:?}; supported presets: default, solo_mid, captains_mode (hero_demo requires cheats)"
            )
        }
    })?;
    if !allow_hero_demo && preset == RulePreset::HeroDemo {
        return Err(
            "dotaoss_arena supports --rules default, solo_mid, or captains_mode (hero_demo requires cheats)"
                .to_owned(),
        );
    }
    Ok(preset)
}

pub fn parse_bounded(flag: &str, value: &str, max: u64) -> Result<u64, String> {
    match value.parse() {
        Ok(value) if (1..=max).contains(&value) => Ok(value),
        _ => Err(format!("{flag} must be an integer in 1..={max}")),
    }
}
