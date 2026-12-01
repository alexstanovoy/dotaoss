use std::{ffi::OsString, path::PathBuf};

use bota_proto::{HeroId, MapId, RulePreset};

use super::Result;
use crate::{Limits, SCRIPT_LIMITS, native::HeroSelection};

pub(super) const HELP: &str = "bota_arena --radiant-scripts DIR --dire-scripts DIR [OPTIONS]
  --selection pack|fixed        Both teams' policy (default pack)
  --radiant-hero KEY            Fixed pick or draft fallback (default Shadow Fiend)
  --dire-hero KEY               Fixed pick or draft fallback (default Shadow Fiend)
  --seed N                      World and Lua RNG seed (default 1)
  --radiant-hash-keys A,B       Lua hash keys (default 17,19)
  --dire-hash-keys A,B          Lua hash keys (default 17,19)
  --map dota|demo               Map geometry (default dota)
  --rules default|solo_mid      Match rule preset (default default)
  --max-ticks N                 Final simulation tick including pregame (default 83700)
  --no-duplicate-heroes        Enforce unique picks across the lobby
  --fuel-per-call N             Callback fuel (default 250000, max 4000000)
  --fuel-per-tick N             Per-team turn fuel (default 2000000, max 12800000)
  --init-fuel N                 Script initialization fuel (default 4000000, max 16000000)
  --parallel-teams              Run both Lua teams on dedicated workers
  --summary-json PATH           Write JSON atomically (default stdout)
";

pub(super) struct Options {
    pub scripts: [PathBuf; 2],
    pub heroes: [HeroId; 2],
    pub hash: [[u64; 2]; 2],
    pub map: MapId,
    pub rules: RulePreset,
    pub seed: u64,
    pub max_ticks: u32,
    pub same_heroes: bool,
    pub selection: HeroSelection,
    pub limits: Limits,
    pub initialization_fuel: u64,
    pub parallel: bool,
    pub summary: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scripts: Default::default(),
            heroes: [HeroId::SHADOW_FIEND; 2],
            hash: [[17, 19]; 2],
            map: bota_core::DOTA_ID,
            rules: RulePreset::Default,
            seed: 1,
            max_ticks: 83_700,
            same_heroes: true,
            selection: HeroSelection::Pack,
            limits: SCRIPT_LIMITS
                .with_fuel_per_call(250_000)
                .with_fuel_per_tick(2_000_000),
            initialization_fuel: crate::native::DEFAULT_INITIALIZATION_FUEL,
            parallel: false,
            summary: None,
        }
    }
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut options = Self::default();
        while let Some(flag) = args.next() {
            let flag = flag.to_str().ok_or("invalid option name")?;
            match flag {
                "--parallel-teams" => options.parallel = true,
                "--no-duplicate-heroes" => options.same_heroes = false,
                _ => {
                    let value = args
                        .next()
                        .ok_or_else(|| format!("{flag} requires a value"))?;
                    options.value(flag, value)?;
                }
            }
        }
        if options
            .scripts
            .iter()
            .any(|path| path.as_os_str().is_empty())
        {
            return Err("--radiant-scripts and --dire-scripts are required (see --help)".into());
        }
        Ok(options)
    }

    fn value(&mut self, flag: &str, value: OsString) -> Result<()> {
        match flag {
            "--radiant-scripts" => self.scripts[0] = value.into(),
            "--dire-scripts" => self.scripts[1] = value.into(),
            "--summary-json" => self.summary = Some(value.into()),
            _ => self.text_value(flag, value.to_str().ok_or("invalid option value")?)?,
        }
        Ok(())
    }

    fn text_value(&mut self, flag: &str, value: &str) -> Result<()> {
        match flag {
            "--selection" => {
                self.selection = match value {
                    "pack" => HeroSelection::Pack,
                    "fixed" => HeroSelection::Fixed,
                    _ => return Err("--selection must be pack or fixed".into()),
                }
            }
            "--map" => {
                self.map = bota_core::parse_map_name(value)
                    .map_err(|err| format!("invalid --map {value:?}: {err}"))?;
            }
            "--rules" => {
                let preset = RulePreset::parse(value).map_err(|_| {
                    format!(
                        "unknown --rules {value:?}; supported presets: default, solo_mid (hero_demo requires cheats)"
                    )
                })?;
                if preset == RulePreset::HeroDemo {
                    return Err(
                        "bota_arena supports --rules default or solo_mid (hero_demo requires cheats)"
                            .into(),
                    );
                }
                self.rules = preset;
            }
            "--seed" => self.seed = value.parse()?,
            "--max-ticks" => self.max_ticks = bounded(flag, value, u64::from(u32::MAX))? as u32,
            "--radiant-hero" => self.heroes[0] = hero(value)?,
            "--dire-hero" => self.heroes[1] = hero(value)?,
            "--radiant-hash-keys" => self.hash[0] = keys(value)?,
            "--dire-hash-keys" => self.hash[1] = keys(value)?,
            "--fuel-per-call" => self.limits.fuel_per_call = bounded(flag, value, 4_000_000)?,
            "--fuel-per-tick" => self.limits.fuel_per_tick = bounded(flag, value, 12_800_000)?,
            "--init-fuel" => self.initialization_fuel = bounded(flag, value, 16_000_000)?,
            _ => return Err(format!("unknown option {flag}").into()),
        }
        Ok(())
    }
}

fn hero(value: &str) -> Result<HeroId> {
    bota_core::hero_by_key(value).ok_or_else(|| format!("unknown hero {value:?}").into())
}

fn keys(value: &str) -> Result<[u64; 2]> {
    let (first, second) = value.split_once(',').ok_or("hash keys must be A,B")?;
    Ok([first.parse()?, second.parse()?])
}

fn bounded(flag: &str, value: &str, max: u64) -> Result<u64> {
    match value.parse() {
        Ok(value) if (1..=max).contains(&value) => Ok(value),
        _ => Err(format!("{flag} must be an integer in 1..={max}").into()),
    }
}
