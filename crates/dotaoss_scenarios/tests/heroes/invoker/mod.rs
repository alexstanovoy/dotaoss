//! Behavioral E2E tests for Invoker (`npc_dota_hero_invoker`, Dota 7.42a build 7029).
//!
//! Covers base stats & level growth, Quas/Wex/Exort orbs (passive attributes, active ring, L20R
//! double passives, death/Break), Invoke (CD formula, slot rotation, free re-invoke, Octarine),
//! all 10 invoked spells across ranks & all 8 talents, stacking/BKB/dispel/Linken's/Lotus/Status
//! Resist/owner-death interactions, and preserved legacy non-VScript tests (3-option Scepter/Shard
//! `ChooseUpgrade`, Ability Draft, HUD slot parity, `-wtf`).

mod dotaoss_only;
mod legacy_non_vscript;
mod orbs_invoke;
mod spells_exort;
mod spells_quas_wex;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

pub(super) const Q: Ab = Ab::QUAS;
pub(super) const W: Ab = Ab::WEX;
pub(super) const E: Ab = Ab::EXORT;
pub(super) const FORGED_SPIRIT_KEY: &str = "npc_dota_invoker_forged_spirit";

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn invoker_passive_vs(
    foe: HeroId,
    dx: i32,
    level: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(level).skills(skills),
        Seat::dire(foe).level(1).east(dx),
    ])
    .passive()
    .build()
}

pub(super) fn press_orb(s: &mut TestServer, inv: SeatHandle, orb: Ab) {
    // Orbs are 0-cast-point, 0-CD, 0-mana instant casts; advance 100ms instead of `until_cast()`
    // so live Dota VScript does not wait on a phase/CD/mana transition that never fires.
    s.hero(inv).cast(orb);
    s.advance(100.ms());
}

pub(super) fn press_invoke(s: &mut TestServer, inv: SeatHandle) {
    s.hero(inv).cast(Ab::INVOKE);
    s.advance(100.ms());
}

pub(super) fn invoke_orbs(s: &mut TestServer, inv: SeatHandle, orbs: [Ab; 3]) {
    for orb in orbs {
        press_orb(s, inv, orb);
    }
    s.hero(inv).refresh_hero(true, true);
    press_invoke(s, inv);
}
