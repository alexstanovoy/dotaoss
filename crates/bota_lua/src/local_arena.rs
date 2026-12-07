//! Runs two filtered Lua hosts and the authoritative lockstep world in one process.

use std::{
    ffi::OsString,
    io::{self, Write},
    thread,
    time::Instant,
};

use bota_client_core::MatchStatic;
use bota_proto::{MatchInfo, ServerMsg, Team};
use bota_server::local::{LocalLobby, LocalMatch, LocalMessage};
use serde_json::json;

use crate::{
    BindingError, ModuleBank,
    native::{AtomicOutput, load_modules},
};

#[path = "local_arena/draft.rs"]
mod draft;
#[path = "local_arena/host.rs"]
mod host;
#[path = "local_arena/options.rs"]
mod options;
#[path = "local_arena/summary.rs"]
mod summary;
#[cfg(test)]
#[path = "local_arena/tests.rs"]
mod tests;

use host::{Input, Teams};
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
            .name("bota-arena".to_owned())
            .stack_size(super::WORKER_STACK_SIZE)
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

fn play_with_activity_profiles(options: &Options, modules: [ModuleBank; 2]) -> Result<Summary> {
    #[cfg(target_os = "linux")]
    let modules = {
        let mut modules = modules;
        let game = match std::env::var_os("BOTA_DOTA_PATH") {
            Some(path) => Some(heatel::locate::locate_game_dir(
                heatel_dota::locate::DOTA_GAME,
                Some(std::path::Path::new(&path)),
            )?),
            None => heatel_dota::locate::find_game_dir(None),
        };
        if let Some(game) = game {
            for bank in &mut modules {
                super::timing_profiles::populate(bank, Some(&game)).map_err(binding)?;
            }
        }
        modules
    };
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
    let (game, mut streams) = lobby.start()?;
    let info = start_info(&mut streams)?;
    let statics = MatchStatic::new(&info)?;
    thread::scope(|scope| {
        let mut teams = Teams::new(scope, options, packs, &info.picks, statics)?;
        let game = game.with_tick_limit(Some(options.max_ticks));
        drive(
            &mut teams,
            game,
            streams,
            &info,
            options,
            draft_stats,
            cm_summary,
        )
    })
}

fn start_info(streams: &mut [Vec<LocalMessage>]) -> Result<MatchInfo> {
    let mut first = None;
    for stream in streams {
        let Some(ServerMsg::MatchStart { info }) = stream.first().and_then(LocalMessage::as_wire)
        else {
            return Err("local opening stream omitted MatchStart".into());
        };
        if first.as_ref().is_some_and(|first| first != info) {
            return Err("local seats received different match terms".into());
        }
        if first.is_none() {
            first = Some(info.clone());
        }
        stream.remove(0);
    }
    first.ok_or_else(|| "local match opened without seats".into())
}

fn drive(
    teams: &mut Teams,
    mut game: LocalMatch,
    mut streams: Vec<Vec<LocalMessage>>,
    info: &MatchInfo,
    options: &Options,
    draft_stats: [draft::DraftStats; 2],
    cm_summary: Option<draft::CmDraftSummary>,
) -> Result<Summary> {
    let seats_per_side = info.picks.len() / TEAMS.len();
    let mut metrics = Measurements::new(draft_stats, cm_summary);
    loop {
        let tick = game.tick();
        let terminal = game.world().victor().is_some();
        let dire = streams.split_off(seats_per_side);
        let inputs = [streams, dire].map(|streams| Input { streams, terminal });
        let mut replies = teams
            .turn(inputs)
            .map_err(|error| format!("tick {tick}: {error}"))?;
        metrics.record(&replies, terminal);
        game.recycle_snapshots(
            replies
                .iter_mut()
                .map(|reply| reply.retired.take().map(LocalMessage::Snapshot)),
        );
        if terminal || game.is_limited() {
            return Ok(metrics.finish(&game, info, options));
        }
        let seats = replies.iter().flat_map(|reply| &reply.seats);
        let orders = seats
            .clone()
            .map(|seat| seat.orders.as_slice())
            .collect::<Vec<_>>();
        let lines = seats.map(|seat| seat.lines.as_slice()).collect::<Vec<_>>();
        let step = game.step_shared(&orders, &lines)?;
        metrics.record_step(&replies, &step, seats_per_side);
        streams = step.streams;
    }
}

fn binding(error: BindingError) -> io::Error {
    io::Error::other(error.to_string())
}
