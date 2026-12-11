//! Newly discovered Valve Dota `7.42a` (build `6997`) engine bugs surfaced during the differential
//! fuzzing audit, where `bota` intentionally enforces the clean intended rule (per
//! `ai/memory/parity-not-bugs.md`).
//!
//! Every test in this file is a normal passing `#[test]` in `bota` asserting `bota`'s intended
//! behavior (NEVER Dota's bug), tagged with `.expect_dota_bug(...)`:
//! - In `bota` (`cargo test -p bota_e2e --test verified_dota_bugs`): every test **MUST PASS**.
//! - In live headless Dota `7.42a` (`tools/vscript_oracle.py`): failing the marked assertion is
//!   classified as `xfail` (confirmed Valve bug), and passing as `xpass` if Valve later fixes it.

use bota_core::hero_by_key;
use bota_proto::{AbilityId, HeroId, Vec2};
use bota_testkit::vscript::catalog;
use bota_testkit::{Seat, TestServer, secs};

fn hero(key: &str) -> HeroId {
    hero_by_key(key).unwrap_or_else(|| panic!("unknown hero key: {key}"))
}

fn ab(key: &str) -> AbilityId {
    catalog::resolve_ability_key(key).unwrap_or_else(|| panic!("unknown ability key: {key}"))
}

/// Known Valve Dota `7.42a` bug (`C0053`, 350+ hits across Fuzz Swarm Run #1 & Run #2):
/// When Mars casts Arena of Blood (`radius = 550`, `spear_distance_from_wall = 160`) centered at
/// the **exact `(x, y)` coordinate** (`dist == 0.00u`, 550u from the wall) of an enemy hero, live
/// Dota `7.42a` erroneously triggers `modifier_mars_arena_of_blood_spear` on that center hero
/// every 1.0s (`1400 -> 1293`, `-107` net HP), whereas an identical enemy hero standing `11u..100u`
/// off-center (closer to the wall!) takes `0` damage (`1400 -> 1400`).
///
/// Root cause in Valve Dota `7.42a`: zero-vector `(enemy_pos - arena_center) == (0, 0, 0)` edge
/// case in Arena of Blood's wall-spear distance check. `bota` enforces the intended rule: an
/// enemy standing at the dead center of a 550u-radius Arena of Blood takes `0` wall-spear damage.
#[test]
fn dota_bug_mars_arena_of_blood_exact_center_takes_zero_wall_spear_damage() {
    let (mut s, [mars, doom]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_mars"))
            .at(Vec2::from_ints(11500, 2500))
            .level(20)
            .learn(ab("mars_arena_of_blood"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_doom_bringer"))
            .at(Vec2::from_ints(11820, 2500))
            .level(11)
            .disarmed(),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-mars-arena-center-zero-vec-spear",
        "Enemy at exact 0u center of 550u Arena of Blood takes 0 wall-spear damage (Dota 7.42a zero-vector bug deals wall-spear damage at dist==0u)",
    )
    .build();

    s.advance(secs(0.2));
    let center = s.observe(doom).pos.into_inner();
    let hp0 = s.observe(doom).hp;
    s.hero(mars).cast_on(ab("mars_arena_of_blood"), center);
    s.advance(secs(1.5));

    (hp0 - s.observe(doom).hp)
        .expect_dota_bug(
            "dota-742a-mars-arena-center-zero-vec-spear",
            "Enemy at exact 0u center of 550u Arena of Blood takes 0 wall-spear damage (Dota 7.42a zero-vector bug deals ~107 dmg)",
        )
        .assert_eq(0);
}
