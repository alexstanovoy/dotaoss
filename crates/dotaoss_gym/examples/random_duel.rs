//! Random bots in concurrent mid-only duels: the smallest complete training-style loop.
//!
//! ```text
//! cargo run --release -p dotaoss_gym --example random_duel
//! cargo run --release -p dotaoss_gym --example random_duel -- --slots 32 --workers 8 --decisions 3000
//! ```
//!
//! Every place plays Pudge against Shadow Fiend, game after game; a game is cut after five game
//! minutes. Every decision each seat reads its own [`SeatView`](dotaoss_bot_sdk::SeatView) and
//! attack-moves to a random spot between the fountains, or keeps its current order.

use std::time::Instant;

use dotaoss_bot_sdk::attack;
use dotaoss_core::{DOTA_ID, map_of, rules_for};
use dotaoss_gym::{End, Envs, GameId, MatchSpec, Player, SplitMix64, WorkerConfig};
use dotaoss_proto::{AttackTarget, HeroId, Pick, RulePreset, SlotId, Team, Vec2};

/// Any distinct constant: the seed domain of matches.
const MATCH_DOMAIN: u64 = u64::from_le_bytes(*b"example!");
const POLICY_DOMAIN: u64 = u64::from_le_bytes(*b"policy!!");

fn main() {
    let (slots, workers, decisions, seed) = arguments();
    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let mut envs = Envs::<Player>::with_decision_ticks(
        WorkerConfig {
            threads: workers,
            queue: slots,
            cpus: None,
            name: "sim".to_owned(),
        },
        slots,
        3,
        move |game: GameId| {
            let picks = vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::PUDGE,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ];
            let five_minutes = rules_for(DOTA_ID, RulePreset::SoloMid)
                .pregame_ticks
                .count()
                + 5 * 60 * 30;
            let match_seed = game
                .seed(seed, MATCH_DOMAIN)
                .expect("a slot below MAX_SLOTS");
            MatchSpec::solo_mid(picks, match_seed, five_minutes)
        },
    )
    .expect("envs");
    let mut bots: Vec<SplitMix64> = (0..slots)
        .map(|slot| SplitMix64::new(dotaoss_gym::derive_seed(seed, slot as u64, POLICY_DOMAIN)))
        .collect();
    let started = Instant::now();
    let mut ticks = 0u64;
    for _ in 0..decisions {
        let orders: Vec<_> = envs
            .games()
            .iter()
            .zip(&mut bots)
            .map(|(game, bot)| {
                let mut cmds = game.commands();
                for seat in game.seats() {
                    if seat.hero().is_some() && bot.below(10).expect("a draw") == 0 {
                        let along = bot.below(1001).expect("a draw") as i32;
                        cmds.push(
                            seat.slot(),
                            attack(AttackTarget::Pos(between(radiant, dire, along))),
                        )
                        .expect("stage order");
                    }
                }
                cmds
            })
            .collect();
        ticks += 3 * slots as u64;
        for (game, report) in envs.step(&orders).expect("a step") {
            let scores: Vec<String> = report
                .stats
                .slots
                .iter()
                .map(|seat| {
                    format!(
                        "{}/{}/{} lh {} dn {} gold {}",
                        seat.kills,
                        seat.deaths,
                        seat.assists,
                        seat.last_hits,
                        seat.denies,
                        seat.net_worth
                    )
                })
                .collect();
            let outcome = match report.end {
                End::Won(winner) => format!("{winner:?} won"),
                End::Draw => "draw".to_owned(),
                End::Cut => "cut at the limit".to_owned(),
                End::Stopped => "stopped".to_owned(),
            };
            println!(
                "slot {} game {} ended at tick {} ({outcome}): {}",
                game.slot,
                game.game,
                report.ticks,
                scores.join(" | ")
            );
        }
    }
    let millis = started.elapsed().as_millis().max(1);
    println!(
        "{slots} slots, {workers} workers: {} decisions/s, {} ticks/s",
        (decisions * slots) as u128 * 1000 / millis,
        u128::from(ticks) * 1000 / millis
    );
}

/// The spot `along` thousandths of the way from `from` to `to`.
fn between(from: Vec2, to: Vec2, along: i32) -> Vec2 {
    let at = |a: i32, b: i32| a + (b - a) * along / 1000;
    Vec2::from_ints(
        at(from.x.to_int(), to.x.to_int()),
        at(from.y.to_int(), to.y.to_int()),
    )
}

fn arguments() -> (usize, usize, usize, u64) {
    let (mut slots, mut workers, mut decisions, mut seed) = (4, 2, 600, 1);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value: u64 = args
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| usage());
        match flag.as_str() {
            "--slots" => slots = value as usize,
            "--workers" => workers = value as usize,
            "--decisions" => decisions = value as usize,
            "--seed" => seed = value,
            _ => usage(),
        }
    }
    (slots, workers, decisions, seed)
}

fn usage() -> ! {
    eprintln!("usage: random_duel [--slots N] [--workers N] [--decisions N] [--seed N]");
    std::process::exit(2);
}
