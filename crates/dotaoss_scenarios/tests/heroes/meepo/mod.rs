//! Meepo (`npc_dota_hero_meepo`) Dota 7.42a (`build 7029`) comprehensive E2E suite.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

mod clones_scepter_shard;
mod dotaoss_only;
mod earthbind_poof_ransack;
mod legacy_non_vscript;
mod stats_innate_talents;

pub(super) const MEEPO_CLONE_KEY: &str = "npc_dota_hero_meepo";

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn meepo_vs(
    level: u8,
    skills: &[(Ab, u8)],
    foe_hero: HeroId,
    foe_dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::MEEPO).level(level).skills(skills),
        Seat::dire(foe_hero).level(1).east(foe_dx),
    ])
    .passive()
    .build()
}
