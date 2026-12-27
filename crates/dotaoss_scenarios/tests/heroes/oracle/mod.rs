//! Comprehensive black-box E2E tests for Oracle (`npc_dota_hero_oracle`),
//! verified against live Dota `7.42a` (`build 7029`).

mod dotaoss_only;
mod false_promise;
mod fates_edict;
mod fortunes_end;
mod purifying_flames;
mod rain_of_destiny;
mod stats_and_prognosticate;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn duel(oracle: Seat, foe: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([oracle, foe]).passive().build()
}

pub(super) fn trio(oracle: Seat, ally: Seat, foe: Seat) -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([oracle, ally, foe]).passive().build()
}

pub(super) fn oracle_base(level: u8) -> Seat {
    Seat::rad(HeroId::ORACLE).level(level).no_auto_attack()
}

pub(super) fn lina_foe(east: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(east).no_auto_attack()
}

pub(super) fn sven_ally(east: i32) -> Seat {
    Seat::rad(HeroId::SVEN).east(east).no_auto_attack()
}
