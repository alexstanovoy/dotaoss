//! Monkey King (`npc_dota_hero_monkey_king`) comprehensive Dota 7.42a (`build 7029`) scenarios.
//!
//! Submodules:
//! - [`stats_mischief`]: L1–L30 base stats, fractional attribute growth, and Mischief / Untransform.
//! - [`boundless_strike`]: Boundless Strike ranks, exact flat+crit formula, hull width, Gleipnir,
//!   True Strike, BKB, Ethereal, Shard, Jingu synergy, and TP Scroll interrupt.
//! - [`tree_dance_primal_spring`]: Tree Dance perch/range/CD/damage-CD/cut-tree stun/interrupts
//!   and Primal Spring full/early channel, AoE, L15R zero CD, BKB, dispel, and Kaya.
//! - [`jingu_mastery`]: Jingu Mastery ranks, exact lifesteal & creep penalty, per-target counters,
//!   BKB pierce, talents (L15L/L20R/L25R), Break, dispel, 35s duration, and Aegis death.
//! - [`wukongs_command`]: Wukong's Command ranks, armor, duration, leave-ring, soldier delay,
//!   Jingu isolation, L25L 3rd ring, Scepter periodic soldiers + backpack, Aegis, and Transfiguration.
//! - [`legacy_non_vscript`]: Non-VScript engine/wire scenarios (Ability Draft pool, Shard alt-cast
//!   toggle, `server_admission` bare-ground refusal, `reset_hero` determinism, `UnitView` Mischief
//!   disguise + replay fog projection, 15:00 Tormentor clock, raw `Order::Cast` slot checks).

mod boundless_strike;
mod dotaoss_only;
mod jingu_mastery;
mod legacy_non_vscript;
mod stats_mischief;
mod tree_dance_primal_spring;
mod wukongs_command;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, Seat, SeatHandle, TestServer};

/// Dire fountain position for Dire TP Scroll channel tests.
pub(super) const DIRE_FOUNTAIN_POS: Vec2 = Vec2::from_ints(16_368, 15_808);

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn mk_passive_vs(
    foe: HeroId,
    east: i32,
    level: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut mk = Seat::rad(HeroId::MONKEY_KING)
        .level(level)
        .held()
        .no_auto_attack();
    for &(ab, rank) in skills {
        mk = mk.learn(ab, rank);
    }
    TestServer::arena([mk, Seat::dire(foe).east(east).held().no_auto_attack()]).build()
}

pub(super) fn mk_tree(dx: i32, dy: i32) -> Vec2 {
    ARENA_WEST + Vec2::from_ints(dx, dy)
}
