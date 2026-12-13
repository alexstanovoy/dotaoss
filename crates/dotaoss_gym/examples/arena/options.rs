use std::{ffi::OsString, path::PathBuf};

use dotaoss_proto::{HeroId, MapId, RulePreset};

use super::Result;
use dotaoss_lua::{
    Limits, SCRIPT_LIMITS,
    native::{HeroSelection, cli},
};

pub(super) const HELP: &str = "dotaoss_arena --radiant-scripts DIR --dire-scripts DIR [OPTIONS]
  --selection pack|fixed        Both teams' policy (default pack)
  --radiant-hero KEY            Fixed pick or draft fallback (default Shadow Fiend)
  --dire-hero KEY               Fixed pick or draft fallback (default Shadow Fiend)
  --seed N                      World and Lua RNG seed (default 1)
  --radiant-hash-keys A,B       Lua hash keys (default 17,19)
  --dire-hash-keys A,B          Lua hash keys (default 17,19)
  --map dota|demo               Map geometry (default dota)
  --rules default|solo_mid|captains_mode
                                Match rule preset (default default)
  --max-ticks N                 Final simulation tick including pregame (default 83700)
  --no-duplicate-heroes        Enforce unique picks across the lobby
  --fuel-per-call N             Callback fuel (default and max 100000000)
  --fuel-per-tick N             Per-team turn fuel (default and max 600000000)
  --init-fuel N                 Script initialization fuel (default 4000000, max 10000000)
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
            map: dotaoss_core::DOTA_ID,
            rules: RulePreset::Default,
            seed: 1,
            max_ticks: 83_700,
            same_heroes: true,
            selection: HeroSelection::Pack,
            limits: SCRIPT_LIMITS,
            initialization_fuel: dotaoss_lua::native::DEFAULT_INITIALIZATION_FUEL,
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
            "--selection" => self.selection = cli::parse_selection(value)?,
            "--map" => self.map = cli::parse_map(value)?,
            "--rules" => self.rules = cli::parse_rules(value, false)?,
            "--seed" => self.seed = value.parse()?,
            "--max-ticks" => {
                self.max_ticks = cli::parse_bounded(flag, value, u64::from(u32::MAX))? as u32;
            }
            "--radiant-hero" => self.heroes[0] = cli::parse_hero(value)?,
            "--dire-hero" => self.heroes[1] = cli::parse_hero(value)?,
            "--radiant-hash-keys" => self.hash[0] = cli::parse_hash_keys(value)?,
            "--dire-hash-keys" => self.hash[1] = cli::parse_hash_keys(value)?,
            "--fuel-per-call" => {
                self.limits.fuel_per_call =
                    cli::parse_bounded(flag, value, SCRIPT_LIMITS.fuel_per_call)?;
            }
            "--fuel-per-tick" => {
                self.limits.fuel_per_tick =
                    cli::parse_bounded(flag, value, SCRIPT_LIMITS.fuel_per_tick)?;
            }
            "--init-fuel" => {
                self.initialization_fuel =
                    cli::parse_bounded(flag, value, dotaoss_lua::MAX_INITIALIZATION_FUEL)?;
            }
            _ => return Err(format!("unknown option {flag}").into()),
        }
        Ok(())
    }
}
