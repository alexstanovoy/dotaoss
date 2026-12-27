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
    let result = thread::scope(|scope| {
        thread::Builder::new()
            .name("dotaoss-arena".to_owned())
            .stack_size(dotaoss_lua::native::WORKER_STACK_SIZE)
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
    let totals = game.play_teams(teams, options.parallel, |teams| {
        metrics.record(teams);
    })?;
    Ok(metrics.finish(&game, &info, options, totals))
}

/// Script diagnostics belong to the caller. The gym runs these like any other bots.
struct Measured {
    lua: dotaoss_lua::LuaTeam,
    fuel: u64,
    exhaustions: u64,
    exhaustions_by_class: dotaoss_lua::FuelExhaustionsByClass,
    failures: u64,
    cpu_ns: u64,
}

impl Measured {
    fn new(lua: dotaoss_lua::LuaTeam) -> Box<Self> {
        Box::new(Self {
            lua,
            fuel: 0,
            exhaustions: 0,
            exhaustions_by_class: Default::default(),
            failures: 0,
            cpu_ns: 0,
        })
    }
}

impl Bot for Measured {
    fn seats(&self) -> &[dotaoss_proto::SlotId] {
        self.lua.seats()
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
        Ok(())
    }
}

fn binding(error: BindingError) -> io::Error {
    io::Error::other(error.to_string())
}
