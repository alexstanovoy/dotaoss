//! Shadow Demon (`npc_dota_hero_shadow_demon`) Dota 7.42a comprehensive scenario suite.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_testkit::Seat;

mod disruption_disseminate;
mod dotaoss_only;
mod legacy_non_vscript;
mod poison_purge;
mod stats_menace;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn demon(ability: Ab, rank: u8) -> Seat {
    Seat::rad(HeroId::SHADOW_DEMON)
        .level(25)
        .learn(ability, rank)
}
