//! Quantization and shared setup/assertion helpers for black-box E2E scenario suites.

#![forbid(unsafe_code)]

pub mod helpers;

use std::time::Duration;

/// Recover an integral interval between observations on the 30 Hz grid. Each endpoint
/// was independently rounded to nanoseconds, so truncating the difference loses a frame.
#[must_use]
pub fn frames(elapsed: Duration) -> i32 {
    i32::try_from((elapsed.as_nanos() * 30 + 500_000_000) / 1_000_000_000)
        .expect("scenario interval fits in i32 frames")
}

/// Whole HP gained from one lifesteal event and constant regeneration. The damage
/// packet rounds up, so actual damage is in (packet - 1, packet]. Health snapshots
/// floor independently. Regeneration is reported in Q16.16 per second.
#[track_caller]
pub fn assert_lifesteal(gained: i32, packet: i32, percent: i32, regen_raw: i32, elapsed: Duration) {
    assert!(packet > 0);
    let unit = 1_i64 << 16;
    let regen = i64::from(regen_raw) * i64::from(frames(elapsed)) / 30;
    let high = i64::from(packet) * unit;
    let low = high - unit + 1;
    let total = |raw: i64| raw * i64::from(percent) / 100 + regen;
    let range = total(low) / unit..=(total(high) + unit - 1) / unit;
    assert!(
        range.contains(&i64::from(gained)),
        "{gained} HP outside {range:?} for {percent}% of {packet} damage over {elapsed:?}"
    );
}

/// Ends every scenario builder with the complete hero kit table from `dotaoss_world`.
pub trait Build {
    type Match;
    #[track_caller]
    fn build(self) -> Self::Match;
}

impl<const N: usize> Build for dotaoss_testkit::SeatedBuilder<N> {
    type Match = (
        dotaoss_testkit::TestServer,
        [dotaoss_testkit::SeatHandle; N],
    );
    #[track_caller]
    fn build(self) -> Self::Match {
        self.build_with(&dotaoss_world::KITS)
    }
}

impl Build for dotaoss_testkit::DynSeatedBuilder {
    type Match = (
        dotaoss_testkit::TestServer,
        Vec<dotaoss_testkit::SeatHandle>,
    );
    #[track_caller]
    fn build(self) -> Self::Match {
        self.build_with(&dotaoss_world::KITS)
    }
}

/// Convenience `TestServer` duel constructors bound to `dotaoss_world::KITS`.
pub trait ServerKits: Sized {
    #[track_caller]
    fn arena_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn fountain_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_at(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_facing(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_held(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_fog(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_trio(
        r0: dotaoss_proto::HeroId,
        r1: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]);
    #[track_caller]
    fn arena_vs_two(
        r0: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
        d1: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]);
}

impl ServerKits for dotaoss_testkit::TestServer {
    #[track_caller]
    fn arena_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_with(&dotaoss_world::KITS, radiant, dire)
    }
    #[track_caller]
    fn fountain_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::fountain_duel_with(&dotaoss_world::KITS, radiant, dire)
    }
    #[track_caller]
    fn arena_duel_at(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_at_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_facing(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_facing_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_held(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_held_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_fog(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_fog_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_trio(
        r0: dotaoss_proto::HeroId,
        r1: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]) {
        Self::arena_trio_with(&dotaoss_world::KITS, r0, r1, d0)
    }
    #[track_caller]
    fn arena_vs_two(
        r0: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
        d1: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]) {
        Self::arena_vs_two_with(&dotaoss_world::KITS, r0, d0, d1)
    }
}

#[track_caller]
#[must_use]
pub fn neutral_duel(
    radiant_hero: dotaoss_proto::HeroId,
    dire_hero: dotaoss_proto::HeroId,
    tier: u8,
    artifact: impl dotaoss_testkit::IntoItem,
    enchantment: Option<dotaoss_proto::ItemId>,
    with_dormant_curio: bool,
) -> (
    dotaoss_testkit::TestServer,
    [dotaoss_testkit::SeatHandle; 2],
) {
    dotaoss_testkit::neutral_duel_with(
        &dotaoss_world::KITS,
        radiant_hero,
        dire_hero,
        tier,
        artifact,
        enchantment,
        with_dormant_curio,
    )
}

pub fn run_in_dotaoss(
    scenario: &dotaoss_testkit::vscript::ScenarioIr,
) -> Result<dotaoss_testkit::vscript::DotaOSSRunResult, String> {
    dotaoss_testkit::vscript::run_in_dotaoss_with(&dotaoss_world::KITS, scenario)
}
