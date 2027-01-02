//! Runs two filtered Lua hosts and the authoritative lockstep world in one process.

use dotaoss_world::LocalLobbyKits as _;
use std::{
    ffi::OsString,
    io::{self, Write},
    thread,
    time::Instant,
};

use dotaoss_gym::{LocalLobby, Privileged, Seated};
use dotaoss_proto::Team;
use serde_json::json;

use dotaoss_lua::{
    BindingError, ModuleBank,
    native::{AtomicOutput, load_modules},
};

mod draft;
mod options;
mod summary;
#[cfg(test)]
mod tests;

use dotaoss_bot_sdk::{Bot, BotError, Commands, Turn};
use options::Options;
use summary::{Measurements, Summary};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const TEAMS: [Team; 2] = [Team::Radiant, Team::Dire];

/// Runs the local arena command with arguments after the executable name.
pub fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let args = args.take(65).collect::<Vec<_>>();
    if args.as_slice() == ["--help"] {
        print!("{}", options::HELP);
        return Ok(());
    }
    if args.len() > 64 {
        return Err("too many arena options".into());
    }
    let options = Options::parse(args)?;
    let started = Instant::now();
    let stack_size = dotaoss_lua::required_stack_size(&options.limits);
    let result = thread::scope(|scope| {
        thread::Builder::new()
            .name("dotaoss-arena".to_owned())
            .stack_size(stack_size)
            .spawn_scoped(scope, || load_and_play(&options))?
            .join()
            .map_err(|_| "the arena match thread panicked")?
    })?;
    let wall_ns = started.elapsed().as_nanos();
    let output = json!({
        "match": result.deterministic,
        "performance": {
            "wall_ns": wall_ns,
            "ticks_per_second": summary::ratio(u128::from(result.tick) * 1_000_000_000, wall_ns),
            "radiant_cpu_ns_per_turn": result.cpu[0],
            "dire_cpu_ns_per_turn": result.cpu[1],
        },
        "aot": {
            "enabled": dotaoss_lua::aot_enabled(),
            "compiled_packs": dotaoss_lua::aot_pack_count(),
            "radiant_compiled": result.aot.compiled[0],
            "dire_compiled": result.aot.compiled[1],
            "radiant_deopts": result.aot.deopts[0],
            "dire_deopts": result.aot.deopts[1],
            "radiant_deopts_truncated": result.aot.truncated[0],
            "dire_deopts_truncated": result.aot.truncated[1],
            "truncated": result.aot.truncated[0] || result.aot.truncated[1],
        },
    });
    let write = |out: &mut dyn Write| -> io::Result<()> {
        serde_json::to_writer_pretty(&mut *out, &output)?;
        writeln!(out)
    };
    if let Some(path) = &options.summary {
        AtomicOutput::write_atomic(path, |out| write(out))?;
    } else {
        write(&mut io::stdout().lock())?;
    }
    Ok(())
}

fn load_and_play(options: &Options) -> Result<Summary> {
    let modules = [
        load_modules(&options.scripts[0], None, options.limits).map_err(binding)?,
        load_modules(&options.scripts[1], None, options.limits).map_err(binding)?,
    ];
    play_with_activity_profiles(options, modules)
}

fn play_with_activity_profiles(options: &Options, mut modules: [ModuleBank; 2]) -> Result<Summary> {
    dotaoss_lua::native::prepare_activity_profiles(&mut modules)?;
    play(options, modules)
}

fn play(options: &Options, modules: [ModuleBank; 2]) -> Result<Summary> {
    let mut lobby = LocalLobby::new(
        options.map,
        options.rules,
        options.seed,
        options.same_heroes,
    )?;
    let packs = draft::select(&mut lobby, options, modules)?;
    let cm_summary = draft::CmDraftSummary::from_lobby(&lobby);
    let draft_stats = [packs[0].draft_stats(), packs[1].draft_stats()];
    let (mut game, info) =
        Seated::<Privileged>::from_lobby(lobby, options.seed, options.max_ticks)?;
    let [left, right] = packs;
    let teams = [
        Measured::new(left.gameplay(options)?),
        Measured::new(right.gameplay(options)?),
    ];
    let mut metrics = Measurements::new(draft_stats, cm_summary);
    let stack_size = dotaoss_lua::required_stack_size(&options.limits);
    let totals = game.play_teams_with_stack(teams, options.parallel, stack_size, |teams| {
        metrics.record(teams);
    })?;
    Ok(metrics.finish(&game, &info, options, totals))
}

const MAX_AOT_DEOPTS: usize = 64;

/// Script diagnostics belong to the caller. The gym runs these like any other bots.
struct Measured {
    lua: dotaoss_lua::LuaTeam,
    fuel: u64,
    exhaustions: u64,
    exhaustions_by_class: dotaoss_lua::FuelExhaustionsByClass,
    failures: u64,
    cpu_ns: u64,
    aot_compiled: bool,
    aot_deopts: Vec<String>,
    aot_deopts_truncated: bool,
}

impl Measured {
    fn new(lua: dotaoss_lua::LuaTeam) -> Box<Self> {
        let aot_compiled = lua.is_aot_compiled();
        let mut measured = Box::new(Self {
            lua,
            fuel: 0,
            exhaustions: 0,
            exhaustions_by_class: Default::default(),
            failures: 0,
            cpu_ns: 0,
            aot_compiled,
            aot_deopts: Vec::new(),
            aot_deopts_truncated: false,
        });
        measured.drain_aot_deopts();
        measured
    }

    fn drain_aot_deopts(&mut self) {
        if self.aot_deopts_truncated {
            return;
        }
        let notes = self.lua.take_aot_explained();
        if record_deopt_notes(&mut self.aot_deopts, &mut self.aot_deopts_truncated, notes) {
            self.lua.set_aot_explain(false);
        }
    }
}

fn record_deopt_notes(deopts: &mut Vec<String>, truncated: &mut bool, notes: Vec<String>) -> bool {
    if *truncated || notes.is_empty() {
        return false;
    }
    let remaining = MAX_AOT_DEOPTS.saturating_sub(deopts.len());
    if notes.len() > remaining {
        deopts.extend(notes.into_iter().take(remaining));
        *truncated = true;
        true
    } else {
        deopts.extend(notes);
        false
    }
}

impl Bot for Measured {
    fn seats(&self) -> &[dotaoss_proto::SlotId] {
        self.lua.seats()
    }
    fn set_stack_bytes(&mut self, bytes: usize) {
        self.lua.set_stack_bytes(bytes);
    }
    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> std::result::Result<(), BotError> {
        use dotaoss_lua::statistics::cpu_now;
        let began = cpu_now();
        let (_, before) = self.lua.turn_fuel();
        let classes = self.lua.fuel_exhaustions();
        Bot::think(&mut self.lua, turn, out)?;
        let (fuel, total) = self.lua.turn_fuel();
        self.fuel = fuel;
        self.exhaustions = total - before;
        self.exhaustions_by_class = self.lua.fuel_exhaustions().saturating_sub(classes);
        self.failures = self.lua.last_turn().failure_count();
        self.cpu_ns = cpu_now() - began;
        self.drain_aot_deopts();
        Ok(())
    }
}

fn binding(error: BindingError) -> io::Error {
    io::Error::other(error.to_string())
}
