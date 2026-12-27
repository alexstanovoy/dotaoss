//! Behavioral E2E tests for Keeper of the Light (`npc_dota_hero_keeper_of_the_light`, Dota 7.42a build 7029).
//!
//! Covers base stats & level growth, Bright Speed innate (+1 MS/3 INT, Break), Illuminate (all ranks,
//! partial channel, early release, stun interrupt, Spirit Form ghost heal + Shard + L25L + Holy Locket +
//! Skadi + owner death), Blinding Light (all ranks, knockback, miss rate, dispel, BKB, AoE),
//! Chakra Magic (all ranks, +30% self bonus, basic-only CDR, L25R Strong Dispel, BKB),
//! Spirit Form (all ranks, MS, cast range, L15R/L20R), Solar Bind (MR cut, distance slow, Shard charges,
//! Linken's/Lotus/dispel/BKB), Will-O-Wisp Scepter (5-pulse timeline, pull, 8-hit destroy, creeps, BKB,
//! owner death), and preserved legacy fog/tree/reset tests.

mod dotaoss_only;
mod illuminate_blinding;
mod legacy_non_vscript;
mod spirit_form_solar_wisp;
mod stats_innate_chakra;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const WISP_KEY: &str = "npc_dota_ignis_fatuus";

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn kotl_vs(
    foe: HeroId,
    dx: i32,
    level: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(level)
            .skills(skills),
        Seat::dire(foe).level(1).east(dx),
    ])
    .passive()
    .build()
}
