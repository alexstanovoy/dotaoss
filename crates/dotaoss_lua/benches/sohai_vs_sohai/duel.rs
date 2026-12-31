//! The matches: what is played, how one is timed, and how each must end.

use std::process::ExitCode;

use dotaoss_lua::native::load_modules;
use dotaoss_lua::{ModuleBank, aot_enabled};
use dotaoss_proto::{OutgoingOrder, Team};

use crate::pack::{DIRECTORY_OPTION, DIRECTORY_VARIABLE, Pack};
use crate::speedup::{self, Bench, Bots, End, Options, Played};
use crate::workshop::{
    Duel, FNV_OFFSET, MatchPinConfig, RandomKeysPin, default_match_cfg, fold_tick_orders,
    ingest_step_streams, open_duel, submit_team_turn_orders, think_both,
};

const BENCH: Bench = Bench {
    name: "sohai_vs_sohai",
    about: "SOHAI against itself, five a side, until an Ancient falls",
    seeds: &[1, 2, 3],
    // An hour and a half of play.
    max_ticks: 162_000,
    own_options: &[DIRECTORY_OPTION],
    pins: &PINS,
};

const PINS: [(u64, End); 3] = [
    (
        1,
        fallen(
            71_954,
            Team::Radiant,
            0x4203_d1ef_ef3d_1a10,
            153_642,
            0xd6cf_bf03_375b_cba3,
        ),
    ),
    (
        2,
        fallen(
            106_573,
            Team::Dire,
            0xa320_5794_ae1d_5344,
            251_681,
            0xe30b_4eb1_d7a4_ac01,
        ),
    ),
    (
        3,
        fallen(
            121_320,
            Team::Dire,
            0x4bff_b82c_e70b_2b9e,
            272_331,
            0x6ed5_7483_c28b_75dd,
        ),
    ),
];

/// Ticks of the match that `--test` plays: the bots have crossed the river and met.
const CHECKED_TICKS: u32 = 1_500;

/// The script of that match: every bot walks to the enemy's Ancient and fights what it meets.
const MARCH: &[u8] = b"function Think()
    GetBot():Action_AttackMove(GetAncient(GetOpposingTeam()):GetLocation())
end";

/// The end of a match in which no callback failed.
const fn fallen(ticks: u32, winner: Team, world_hash: u64, orders: u64, orders_hash: u64) -> End {
    End {
        ticks,
        winner: Some(winner),
        world_hash,
        bots: Some(Bots {
            orders,
            callback_failures: 0,
            orders_hash,
        }),
    }
}

pub fn main() -> ExitCode {
    speedup::main(&BENCH, check, measure)
}

fn measure(options: &Options) -> Result<(), String> {
    let pack = Pack::pinned()?;
    let variable = std::env::var_os(DIRECTORY_VARIABLE);
    let directory = pack.directory(options.own(DIRECTORY_OPTION), variable)?;
    // Read once, right after they were checked: every match plays the same scripts, whatever happens to the directory.
    let limits = default_match_cfg(options.max_ticks).limits();
    let scripts = load_modules(&directory, None, limits)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let engine = if aot_enabled() { "aot" } else { "interp" };
    let setting = [("engine", engine.to_owned()), ("pack", pack.label())];
    speedup::report(&BENCH, options, &setting, |seed| {
        let config = config(seed, options.max_ticks);
        let duel = open_duel([scripts.clone(), scripts.clone()], &config)?;
        if duel
            .teams
            .iter()
            .any(|team| team.is_aot_compiled() != aot_enabled())
        {
            return Err(format!(
                "this build has the aot feature and no compiled program of these scripts: build it with DOTAOSS_AOT_PACKS={}",
                directory.display()
            ));
        }
        play(seed, duel, options.max_ticks)
    })
}

/// Plays the short match twice: its bots must act, none of their callbacks may fail, and both must end the same.
fn check() -> Result<(), String> {
    Pack::pinned()?;
    let config = config(1, CHECKED_TICKS);
    let mut march = ModuleBank::new(config.limits());
    march.prepare_workshop();
    march
        .insert("bot_generic", MARCH)
        .map_err(|error| error.to_string())?;
    let once = || {
        let duel = open_duel([march.clone(), march.clone()], &config)?;
        play(1, duel, CHECKED_TICKS).map(|played| played.end)
    };
    let (first, second) = (once()?, once()?);
    let acted = first
        .bots
        .is_some_and(|bots| bots.orders > 0 && bots.callback_failures == 0);
    if first.ticks != CHECKED_TICKS || !acted {
        return Err(format!("the short match went wrong: {first}"));
    }
    if first != second {
        return Err(format!(
            "one match ended in two ways:\n  {first}\n  {second}"
        ));
    }
    Ok(())
}

/// The match of a seed, which decides the world's chances and those of either side's scripts.
fn config(seed: u64, max_ticks: u32) -> MatchPinConfig {
    let base = default_match_cfg(max_ticks);
    MatchPinConfig {
        seed,
        random_keys: RandomKeysPin {
            radiant_random: base.random_keys.radiant_random.wrapping_add(seed),
            dire_random: base.random_keys.dire_random.wrapping_add(seed),
            ..base.random_keys
        },
        ..base
    }
}

/// Plays a drafted match to its end and times its ticks: both teams think, their orders are sent, the world advances and
/// every seat is told.
fn play(seed: u64, duel: Duel, max_ticks: u32) -> Result<Played, String> {
    let Duel {
        mut teams,
        picks,
        mut local,
        mut sessions,
    } = duel;
    let side_seats = picks.len() / 2;
    let mut sent: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); picks.len()];
    let mut bots = Bots {
        orders: 0,
        callback_failures: 0,
        orders_hash: FNV_OFFSET,
    };
    let (ended, wall) = speedup::timed(|| -> Result<(), String> {
        while local.victor().is_none() && local.tick() < max_ticks {
            let turns = think_both(&mut teams, &sessions[0], &sessions[side_seats])?;
            for (side, (turn, failures)) in turns.into_iter().enumerate() {
                bots.callback_failures += failures;
                bots.orders +=
                    submit_team_turn_orders(&mut sessions, side * side_seats, turn, &mut sent)?;
            }
            fold_tick_orders(&mut bots.orders_hash, local.tick() + 1, &sent);
            let orders: Vec<&[OutgoingOrder]> = sent.iter().map(Vec::as_slice).collect();
            let step = local
                .step_shared(&orders, &[])
                .map_err(|error| error.to_string())?;
            ingest_step_streams(&mut sessions, &step.streams);
            local.recycle_streams(step.streams);
        }
        Ok(())
    });
    ended.map_err(|error| format!("seed {seed}, tick {}: {error}", local.tick()))?;
    let end = End {
        ticks: local.tick(),
        winner: local.victor(),
        world_hash: local.hash(),
        bots: Some(bots),
    };
    Played::new(seed, end, wall)
}
