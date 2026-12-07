use bota_proto::{EventKind, MatchInfo, Team, UnitKind};
use bota_server::local::{LocalMatch, LocalSharedStep};
use serde::Serialize;
use serde_json::{Number, Value, json};

use super::{
    TEAMS,
    draft::{CmDraftSummary, DraftStats, team_name},
    host::Reply,
    options::Options,
};
use crate::{FuelExhaustionsByClass, statistics::Histogram};

#[derive(Default, Serialize)]
struct TeamSummary {
    kills: u32,
    deaths: u32,
    towers: u32,
    net_worth: i64,
    orders: u64,
    orders_released: u64,
    orders_rejected: u64,
    callback_failures: u64,
    fuel_exhaustions: u64,
    fuel_exhaustions_by_class: FuelExhaustionsByClass,
    draft_failures: u64,
    draft_fuel_exhaustions: u64,
    draft_fallback: bool,
    turns_with_fuel_exhaustion: u32,
    fuel_per_turn: Histogram,
}

#[derive(Default)]
pub(super) struct Measurements {
    teams: [TeamSummary; 2],
    cpu: [Histogram; 2],
    fuel: Histogram,
    turns: u32,
    turns_without_fuel_exhaustion: u32,
    cm_summary: Option<CmDraftSummary>,
}

pub(super) struct Summary {
    pub deterministic: Value,
    pub tick: u32,
    pub cpu: [Histogram; 2],
}

impl Measurements {
    pub fn new(draft: [DraftStats; 2], cm_summary: Option<CmDraftSummary>) -> Self {
        let mut metrics = Self {
            cm_summary,
            ..Self::default()
        };
        for (team, stats) in metrics.teams.iter_mut().zip(draft) {
            team.draft_failures = stats.failures;
            team.draft_fuel_exhaustions = stats.fuel_exhaustions;
            team.draft_fallback = stats.fallback;
        }
        metrics
    }

    pub fn record(&mut self, replies: &[Reply; 2], terminal: bool) {
        for (index, (team, reply)) in self.teams.iter_mut().zip(replies).enumerate() {
            team.orders_rejected += reply.rejections;
            if !terminal {
                team.callback_failures += reply.failures;
                team.fuel_exhaustions += reply.exhaustions;
                team.fuel_exhaustions_by_class += reply.exhaustions_by_class;
                team.turns_with_fuel_exhaustion += u32::from(reply.exhaustions != 0);
                team.fuel_per_turn.record(reply.fuel);
                self.cpu[index].record(reply.cpu_ns);
            }
        }
        if !terminal {
            self.turns += 1;
            self.turns_without_fuel_exhaustion +=
                u32::from(replies.iter().all(|reply| reply.exhaustions == 0));
            self.fuel
                .record(replies.iter().map(|reply| reply.fuel).sum());
        }
    }

    pub fn record_step(
        &mut self,
        replies: &[Reply; 2],
        step: &LocalSharedStep,
        seats_per_side: usize,
    ) {
        for (team, reply) in self.teams.iter_mut().zip(replies) {
            team.orders += reply
                .seats
                .iter()
                .map(|seat| seat.orders.len() as u64)
                .sum::<u64>();
        }
        for command in &step.orders {
            self.teams[usize::from(command.slot.0) / seats_per_side].orders_released += 1;
        }
        for event in &step.events {
            if let bota_server::game::Event::Fact {
                kind:
                    EventKind::StructureDestroyed {
                        team,
                        kind: UnitKind::Tower,
                        ..
                    },
                ..
            } = event
                && let Some(loser) = bota_core::side_index(*team)
            {
                self.teams[1 - loser].towers += 1;
            }
        }
    }

    pub fn finish(mut self, game: &LocalMatch, info: &MatchInfo, options: &Options) -> Summary {
        let world = game.world();
        let stats = world.match_stats();
        for (index, side) in TEAMS.into_iter().enumerate() {
            let team = &mut self.teams[index];
            for (pick, seat) in info
                .picks
                .iter()
                .zip(&stats.slots)
                .filter(|(pick, _)| pick.team == side)
            {
                assert_eq!(pick.slot, seat.slot);
                team.kills += u32::from(seat.kills);
                team.deaths += u32::from(seat.deaths);
                team.net_worth += i64::from(seat.current_net_worth);
            }
        }
        let tick = game.tick();
        let ticks_per_minute = u128::from(info.tick_rate) * 60;
        let status = self.terminal_status(world.victor(), &info.rules);
        let mut deterministic = json!({
            "status": status,
            "final_tick": tick,
            "game_minutes": ratio(u128::from(tick.saturating_sub(info.rules.pregame_ticks)), ticks_per_minute),
            "simulation_minutes": ratio(u128::from(tick), ticks_per_minute),
            "winner": world.victor().map(team_name),
            "world_fingerprint": format!("{:016x}", world.hash()),
            "map": info.map.0,
            "seed": options.seed,
            "radiant_hash_keys": options.hash[0],
            "dire_hash_keys": options.hash[1],
            "picks": info.picks,
            "fuel_per_call": options.limits.fuel_per_call,
            "fuel_per_tick": options.limits.fuel_per_tick,
            "init_fuel": options.initialization_fuel,
            "turns": self.turns,
            "ticks_without_fuel_exhaustion": self.turns_without_fuel_exhaustion,
            "fuel_per_turn_both_teams": self.fuel,
            "radiant": self.teams[0],
            "dire": self.teams[1],
        });
        if let Some(cm) = self.cm_summary
            && let Some(object) = deterministic.as_object_mut()
        {
            object.insert("captains_mode".to_owned(), json!(cm));
        }
        Summary {
            deterministic,
            tick,
            cpu: self.cpu,
        }
    }

    fn terminal_status(
        &self,
        winner: Option<Team>,
        rules: &bota_proto::MatchRules,
    ) -> &'static str {
        let Some(winner) = winner else {
            return "tick_cap";
        };
        let losers: &[usize] = match winner {
            Team::Radiant => &[1],
            Team::Dire => &[0],
            Team::Neutral | Team::Demo => &[0, 1],
        };
        let tower_trigger =
            rules.tower_ends_it && losers.iter().any(|&loser| self.teams[1 - loser].towers > 0);
        let death_trigger = rules.death_limit > 0
            && losers
                .iter()
                .any(|&loser| self.teams[loser].deaths >= u32::from(rules.death_limit));
        if tower_trigger {
            "tower"
        } else if death_trigger {
            "hero_deaths"
        } else {
            "ancient"
        }
    }
}

pub(super) fn ratio(numerator: u128, denominator: u128) -> Number {
    let scaled = numerator
        .saturating_mul(1000)
        .checked_div(denominator)
        .unwrap_or(0);
    format!("{}.{:03}", scaled / 1000, scaled % 1000)
        .parse()
        .expect("JSON decimal")
}
