//! Matches, bots and digests the gym's end-to-end tests share.

#![allow(
    dead_code,
    reason = "each test binary uses its own part of the support"
)]

use std::hash::{DefaultHasher, Hash, Hasher};

use dotaoss_bot_sdk::{Commands, attack};
use dotaoss_client_sdk::ClientSession;
use dotaoss_core::{DOTA_ID, map_of, rules_for};
use dotaoss_gym::{Access, GameId, Match, MatchSpec, derive_seed};
use dotaoss_proto::{AttackTarget, HeroId, Pick, RulePreset, SlotId, Team, Vec2};

pub const MATCH_DOMAIN: u64 = u64::from_le_bytes(*b"testgame");
const BOT_DOMAIN: u64 = u64::from_le_bytes(*b"test_bot");
pub const RUN_SEED: u64 = 20_261_113;

/// Pudge against Shadow Fiend on the mid-only map.
pub fn picks() -> Vec<Pick> {
    let pick = |slot, team, hero| Pick {
        slot: SlotId::new(slot).expect("slot"),
        team,
        hero,
    };
    vec![
        pick(0, Team::Radiant, HeroId::PUDGE),
        pick(1, Team::Dire, HeroId::SHADOW_FIEND),
    ]
}

/// The tick `seconds` of game time after the horn.
pub fn after_horn(seconds: u32) -> u32 {
    rules_for(DOTA_ID, RulePreset::SoloMid)
        .pregame_ticks
        .count()
        + seconds * 30
}

/// A duel of `seed`, cut `seconds` after the horn.
pub fn duel(seed: u64, seconds: u32) -> MatchSpec {
    MatchSpec::solo_mid(picks(), seed, after_horn(seconds))
}

/// A bot that reads only each seat's [`SeatView`]: on a seeded tenth of decisions it attack-moves
/// to a seeded spot between the fountains. Its draws depend on the game, seat and tick alone.
pub fn random_orders<A: Access>(game: &Match<A>, id: GameId) -> Commands {
    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let mut cmds = game.commands();
    for (seat_idx, seat) in game.seats().enumerate() {
        if seat.hero().is_none() {
            continue;
        }
        let stream = id.key().expect("a key") * 16 + seat_idx as u64;
        let draw = derive_seed(
            derive_seed(RUN_SEED, stream, BOT_DOMAIN),
            u64::from(seat.tick().index()),
            0,
        );
        if draw.is_multiple_of(10) {
            let along = (draw >> 8) % 1001;
            cmds.push(
                seat.slot(),
                attack(AttackTarget::Pos(between(radiant, dire, along as i32))),
            )
            .expect("stage order");
        }
    }
    cmds
}

/// Every seat attack-moves to the middle of the map, again every ten seconds (a hero that fell
/// walks back): enough to farm and fight.
pub fn to_the_middle<A: Access>(game: &Match<A>) -> Commands {
    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let mut cmds = game.commands();
    for seat in game.seats() {
        if seat.tick().index() % 300 < 3 && seat.hero().is_some() {
            cmds.push(
                seat.slot(),
                attack(AttackTarget::Pos(between(radiant, dire, 500))),
            )
            .expect("stage order");
        }
    }
    cmds
}

pub fn between(from: Vec2, to: Vec2, along: i32) -> Vec2 {
    let at = |a: i32, b: i32| a + (b - a) * along / 1000;
    Vec2::from_ints(
        at(from.x.to_int(), to.x.to_int()),
        at(from.y.to_int(), to.y.to_int()),
    )
}

/// What a seat's client knows now, as one number.
pub fn digest(session: &ClientSession) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{:?}", session.current()).hash(&mut hasher);
    hasher.finish()
}
