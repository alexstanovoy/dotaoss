//! Phantom Assassin (`npc_dota_hero_phantom_assassin`) comprehensive Dota 7.42a (`build 7029`) scenarios.
//!
//! Submodules:
//! - [`stats_immaterial`]: L1–L30 base stats, fractional attribute growth, Immaterial evasion ranks,
//!   L15R talent, Butterfly multiplicative stacking, MKB True Strike, and Break.
//! - [`stifling_dagger`]: Stifling Dagger ranks, exact damage/slow/CD/range/L10L/L15L/L25L Triple
//!   Strike, evasion, Ethereal, disjoint, Linken's, Lotus, and BKB dormancy.
//! - [`phantom_strike`]: Phantom Strike ranks, 2 charges + restore + Octarine + dead recharge,
//!   AS/duration/range talents, ally vs enemy blink, collision hull landing, BKB/Linken's/Lotus/Root.
//! - [`blur_fan_of_knives`]: Blur innate MS scaling, disjoint, vanish buffer, break triggers, Shard
//!   60% max-CD kill refund (incl. Aegis kill & Break), and Scepter Fan of Knives exact physical %
//!   max-HP damage, Kaya, radius/Gleipnir, Ethereal, BKB, undispellable Break, and Scepter backpack.
//! - [`coup_de_grace`]: Coup de Grace Deadly Focus (`MARK_OF_DEATH`) proc, exact 450% crit on melee
//!   & Stifling Dagger, Break preservation, undispellable, duration expiry, and Aegis death.
//! - [`legacy_non_vscript`]: Non-VScript fog/Gem `can_see`, camp neutral Blur survival, `reset_hero`,
//!   Ability Draft pool, and `attack_time` `UnitView` checks.

mod blur_fan_of_knives;
mod coup_de_grace;
mod dotaoss_only;
mod legacy_non_vscript;
mod phantom_strike;
mod stats_immaterial;
mod stifling_dagger;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn pa_passive_vs(
    foe: HeroId,
    east: i32,
    level: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut pa = Seat::rad(HeroId::PHANTOM_ASSASSIN)
        .level(level)
        .held()
        .no_auto_attack();
    for &(ab, rank) in skills {
        pa = pa.learn(ab, rank);
    }
    TestServer::arena([pa, Seat::dire(foe).east(east).held().no_auto_attack()]).build()
}
