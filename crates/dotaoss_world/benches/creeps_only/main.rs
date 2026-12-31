//! Whole matches on the Dota map with nobody in them: the lane creeps march until an Ancient falls. What the world costs
//! without a hero, a bot or a view: waves, walking, targeting, buildings and neutral camps.
//!
//! ```text
//! cargo bench -p dotaoss_world --bench creeps_only
//! cargo bench -p dotaoss_world --bench creeps_only -- --seeds 1,2 --json
//! cargo bench -p dotaoss_world --bench creeps_only -- --verify
//! ```
//!
//! `--verify` holds every match to its pin below, up to the tick in which the Ancient falls. `--test`, which the gate runs,
//! only holds the opening of two matches to theirs.

#![forbid(unsafe_code)]

#[path = "../support/speedup.rs"]
mod speedup;

use std::process::ExitCode;

use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{RulePreset, Team, TickMode};
use dotaoss_world::local::LocalMatch;
use dotaoss_world::{LocalMatchKits as _, MatchConfig, OrderDelay};
use speedup::{Bench, End, Played};

const BENCH: Bench = Bench {
    name: "creeps_only",
    about: "no heroes, lane creeps until an Ancient falls",
    seeds: &[1, 2, 3, 4, 5],
    // Two and a half hours of play, near twice what the longest pinned match takes.
    max_ticks: 270_000,
    own_options: &[],
    pins: &PINS,
};

const PINS: [(u64, End); 5] = [
    (1, fallen(145_254, Team::Dire, 0x4ebb_7f75_ca16_3eb9)),
    (2, fallen(135_610, Team::Radiant, 0x0f91_ea3c_c99f_178e)),
    (3, fallen(124_936, Team::Radiant, 0x9f47_e8f8_f7a4_b1c7)),
    (4, fallen(130_308, Team::Dire, 0x6a0a_af7c_837e_1794)),
    (5, fallen(117_664, Team::Dire, 0x58ee_76a5_969d_0454)),
];

/// Ticks of the openings that `--test` plays: the first waves have met, and the first camps have spawned.
const OPENING_TICKS: u32 = 6_000;

/// The seeds of those openings, and the world at their end.
const OPENINGS: [(u64, u64); 2] = [(1, 0x0c0c_a309_f0b4_6976), (2, 0x2e6a_ee61_d5cb_80a0)];

const fn fallen(ticks: u32, winner: Team, world_hash: u64) -> End {
    End {
        ticks,
        winner: Some(winner),
        world_hash,
        bots: None,
    }
}

const fn opening(world_hash: u64) -> End {
    End {
        ticks: OPENING_TICKS,
        winner: None,
        world_hash,
        bots: None,
    }
}

fn main() -> ExitCode {
    speedup::main(&BENCH, check_openings, |options| {
        speedup::report(&BENCH, options, &[], |seed| play(seed, options.max_ticks))
    })
}

fn play(seed: u64, max_ticks: u32) -> Result<Played, String> {
    let mut world = empty_match(seed)?;
    let (ended, wall) = speedup::timed(|| {
        while world.victor().is_none() && world.tick() < max_ticks {
            let step = world.step_shared(&[], &[])?;
            world.recycle_streams(step.streams);
        }
        Ok(())
    });
    ended.map_err(|error: dotaoss_world::local::LocalError| format!("seed {seed}: {error}"))?;
    let end = End {
        ticks: world.tick(),
        winner: world.victor(),
        world_hash: world.hash(),
        bots: None,
    };
    Played::new(seed, end, wall)
}

fn check_openings() -> Result<(), String> {
    let openings = OPENINGS.map(|(seed, world_hash)| (seed, opening(world_hash)));
    let played: Result<Vec<_>, _> = openings
        .iter()
        .map(|&(seed, _)| play(seed, OPENING_TICKS))
        .collect();
    speedup::verify(&openings, &played?)
}

/// A match with nobody seated, at its first tick.
fn empty_match(seed: u64) -> Result<LocalMatch, String> {
    let mut master_key = [0; 32];
    master_key[..8].copy_from_slice(&seed.to_le_bytes());
    let config = MatchConfig {
        match_id: seed,
        master_key,
        stream: 1,
        picks: Vec::new(),
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: true,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    LocalMatch::new(&config, &[OrderDelay::NONE])
        .map(|(world, _)| world)
        .map_err(|error| format!("seed {seed}: {error}"))
}
