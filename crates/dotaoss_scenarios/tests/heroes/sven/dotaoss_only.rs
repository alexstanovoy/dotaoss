//! What the client is told about Sven (Dota 7.42a, build 7029).
//!
//! Read through `.view()` and `effect_stat`, which `observe()` cannot inspect directly. Every
//! expected value below was read off live build 7029 (`GetEffectiveCastRange`, `FindAllModifiers`
//! with `GetStackCount` / `GetDuration`, and the stats each buff grants).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn storm_bolt_told_reach_grows_with_scepter() {
    // Live Dota 7029: `sven_storm_bolt` cast range is 600 bare and 780 (+30%) with Aghanim's
    // Scepter.
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(12).learn(Ab::STORM_BOLT, 4),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());
    // Control: bare told reach is 600 in both engines.
    assert_eq!(s.view(sven).ability(Ab::STORM_BOLT).range(), Some(600));
    s.hero(sven).scepter();
    s.advance(100.ms());
    assert_eq!(s.view(sven).ability(Ab::STORM_BOLT).range(), Some(780));
}

#[test]
#[ignore = "pv3 RED: modifier_sven_warcry_barrier has stack count 0 on live 7029 (None); dotaoss view reports remaining barrier points as stacks (Some(350))"]
fn warcry_shard_barrier_row_has_no_stack_count() {
    // Live Dota 7029: `modifier_sven_warcry_barrier` reports `GetStackCount() == 0` (None) and
    // `GetDuration() == 8.0`; dotaoss reports the remaining 350 barrier points as a stack count.
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(Ab::WARCRY, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven).cast(Ab::WARCRY).until_effect(sven, Ef::WARCRY);
    // Control: Warcry itself has no stack count and an 8 s clock in both engines.
    let warcry = s.view(sven).effect(Ef::WARCRY).expect("warcry on");
    assert_eq!(warcry.stacks, None);
    let barrier = s
        .view(sven)
        .effect(Ef::WARCRY_BARRIER)
        .expect("warcry barrier on");
    assert_eq!(barrier.stacks, None);
}

#[test]
#[ignore = "pv3 RED: Warcry (+14 armor, +15% MS) and God's Strength (+190% base dmg) tooltips carry stat values on live 7029 (Some((140, 1500)), Some(19000)); dotaoss effect_stat returns (None, None)"]
fn warcry_and_gods_strength_have_stat_rows_for_their_tooltips() {
    // Live Dota 7029: R4 Warcry gives +14 armor and +15% MS; R3 God's Strength gives +190% base
    // damage (`damage_bp = 19_000`).
    let warcry = effect_stat(Ef::WARCRY, &Laying::unbonused(3));
    let gs = effect_stat(Ef::GODS_STRENGTH, &Laying::unbonused(2));
    assert_eq!(
        (
            warcry.map(|s| (s.delta.armor_tenths, s.delta.move_speed_bp)),
            gs.map(|s| s.delta.damage_bp),
        ),
        (Some((140, 1500)), Some(19_000))
    );
}
