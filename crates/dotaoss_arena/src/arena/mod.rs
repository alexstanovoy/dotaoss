//! Runs two filtered Lua hosts and the authoritative lockstep world in one process.

use dotaoss_world::LocalLobbyKits as _;
use std::{
    ffi::OsString,
    io::{self, Write},
    sync::mpsc::sync_channel,
    thread,
    time::Instant,
};

use dotaoss_bot_sdk::{Bot, BotError, BotRng, BotSession, Commands, Turn};
use dotaoss_gym::{LocalLobby, Match, Privileged, seat_seed};
use dotaoss_proto::{EventKind, SlotId, Team, Tick, UnitKind};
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

use options::Options;
use summary::{ArenaTeamStats, Measurements, Summary};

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
    let (mut game, info) = Match::<Privileged>::from_lobby(lobby, options.seed, options.max_ticks)?;
    let [left, right] = packs;
    let teams = [
        Measured::new(left.gameplay(options)?),
        Measured::new(right.gameplay(options)?),
    ];
    let mut metrics = Measurements::new(draft_stats, cm_summary);
    let stack_size = dotaoss_lua::required_stack_size(&options.limits);
    let totals = play_arena_teams(
        &mut game,
        teams,
        options.seed,
        options.max_ticks,
        options.parallel,
        stack_size,
        |teams| metrics.record(teams),
    )?;
    Ok(metrics.finish(&game, &info, options, totals))
}

struct DireJob {
    bot: Box<Measured>,
    rng: BotRng,
    commands: Commands,
    sessions: Vec<BotSession>,
}

fn think_team(
    bot: &mut Measured,
    rng: &mut BotRng,
    commands: &mut Commands,
    sessions: &[&BotSession],
    tick: u32,
) -> std::result::Result<(), BotError> {
    commands.clear();
    bot.think(
        Turn {
            tick: Tick::new(tick),
            sessions,
            rng,
        },
        commands,
    )
}

fn play_arena_teams(
    game: &mut Match<Privileged>,
    [mut radiant, dire]: [Box<Measured>; 2],
    seed: u64,
    max_ticks: u32,
    parallel: bool,
    stack_size: usize,
    mut observe: impl FnMut([&Measured; 2]),
) -> Result<[ArenaTeamStats; 2]> {
    let rad_slots: Vec<SlotId> = radiant.seats().to_vec();
    let dir_slots: Vec<SlotId> = dire.seats().to_vec();
    let mut rad_rng = BotRng::new(seat_seed(seed, usize::from(rad_slots[0].index())));
    let mut dir_rng = BotRng::new(seat_seed(seed, usize::from(dir_slots[0].index())));
    let mut rad_cmds = Commands::for_seats(&rad_slots)?;
    let mut dir_cmds = Commands::for_seats(&dir_slots)?;
    let split = rad_slots.len();

    thread::scope(|scope| {
        let (dispatch, jobs) = sync_channel::<DireJob>(1);
        let (results, receive) = sync_channel(1);
        if parallel {
            thread::Builder::new()
                .name("arena-dire".into())
                .stack_size(stack_size)
                .spawn_scoped(scope, move || {
                    let mut anchored = false;
                    for mut job in jobs {
                        if !anchored {
                            job.bot.set_stack_bytes(stack_size);
                            anchored = true;
                        }
                        let tick = job.sessions[0].current().expect("seated turn").tick.index();
                        let refs: Vec<&BotSession> = job.sessions.iter().collect();
                        let result = think_team(
                            job.bot.as_mut(),
                            &mut job.rng,
                            &mut job.commands,
                            &refs,
                            tick,
                        );
                        if results.send((job, result)).is_err() {
                            break;
                        }
                    }
                })?;
        }

        let mut totals = [ArenaTeamStats::default(); 2];
        let mut dire = Some(dire);

        loop {
            let tick = game.tick();
            if game.is_over() {
                break;
            }
            let at_limit = tick >= max_ticks;
            let rad_sessions: Vec<&BotSession> = rad_slots
                .iter()
                .map(|&slot| game.session(slot))
                .collect::<std::result::Result<_, _>>()?;
            if parallel {
                let dir_sessions: Vec<BotSession> = dir_slots
                    .iter()
                    .map(|&slot| game.session(slot).cloned())
                    .collect::<std::result::Result<_, _>>()?;
                let job = DireJob {
                    bot: dire.take().expect("one pending dire bot"),
                    rng: dir_rng.clone(),
                    commands: Commands::for_seats(&dir_slots)?,
                    sessions: dir_sessions,
                };
                dispatch.send(job).map_err(|_| "arena worker stopped")?;
                let left = think_team(
                    radiant.as_mut(),
                    &mut rad_rng,
                    &mut rad_cmds,
                    &rad_sessions,
                    tick,
                );
                let (job, right) = receive.recv().map_err(|_| "arena worker stopped")?;
                dir_rng = job.rng;
                dir_cmds = job.commands;
                dire = Some(job.bot);
                left?;
                right?;
            } else {
                let dir_sessions: Vec<&BotSession> = dir_slots
                    .iter()
                    .map(|&slot| game.session(slot))
                    .collect::<std::result::Result<_, _>>()?;
                think_team(
                    radiant.as_mut(),
                    &mut rad_rng,
                    &mut rad_cmds,
                    &rad_sessions,
                    tick,
                )?;
                think_team(
                    dire.as_deref_mut().expect("dire bot"),
                    &mut dir_rng,
                    &mut dir_cmds,
                    &dir_sessions,
                    tick,
                )?;
            }

            observe([&radiant, dire.as_deref().expect("joined dire bot")]);

            if at_limit {
                break;
            }

            totals[0].issued += count_deliverable(game, &rad_cmds)?;
            totals[1].issued += count_deliverable(game, &dir_cmds)?;
            game.give(&rad_cmds)?;
            game.give(&dir_cmds)?;
            if game.is_paused() {
                let _ = game.advance(1)?;
                break;
            }
            let progress = game.advance_with_facts(1, |released, events, rejected| {
                for command in released {
                    totals[usize::from(dir_slots.contains(&command.slot))].released += 1;
                }
                for (seat, &count) in rejected.iter().enumerate() {
                    totals[usize::from(seat >= split)].rejected += count as u64;
                }
                for event in events {
                    if let dotaoss_world::Event::Fact {
                        kind:
                            EventKind::StructureDestroyed {
                                team,
                                kind: UnitKind::Tower,
                                ..
                            },
                        ..
                    } = event
                        && let Some(loser) = dotaoss_core::side_index(*team)
                    {
                        totals[1 - loser].towers += 1;
                    }
                }
            })?;
            if progress.winner().is_some() || progress.paused {
                break;
            }
        }
        Ok(totals)
    })
}

fn count_deliverable(game: &Match<Privileged>, commands: &Commands) -> Result<u64> {
    use dotaoss_bot_sdk::orders::{Delivery, delivery};
    let mut count = 0u64;
    for (slot, order) in commands.iter() {
        let session = game.session(slot)?;
        if delivery(session, order.clone()) == Delivery::Send {
            count += 1;
        }
    }
    Ok(count)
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
    fn seats(&self) -> &[SlotId] {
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
