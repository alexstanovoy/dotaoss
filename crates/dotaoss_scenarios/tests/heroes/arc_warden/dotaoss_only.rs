//! What a client is told of Arc Warden (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor, RuneKind};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Runic Infusion is told without the power runes it counts (live: counts 1, 2; dotaoss: none)"]
fn runic_infusion_counts_its_power_runes() {
    // Live, `modifier_arc_warden_runic_infusion`: GetStackCount 1 and 2 after the first and the
    // second power rune. dotaoss tells the row with no count.
    let (mut s, [warden, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let infusion = Inflictor::Ability(Ab::RUNIC_INFUSION);
    let mut told = Vec::new();
    for (kind, health) in [(RuneKind::Haste, 840), (RuneKind::Arcane, 880)] {
        s.grant_rune(warden, kind);
        s.advance(100.ms());
        // Control: each gives 1.5 of every attribute, as live.
        s.observe(warden).max_hp.assert_eq(health);
        let row = s.view(warden).effect_from(infusion);
        told.push(row.expect("the infusion is told").stacks);
    }
    assert_eq!(told, [Some(1), Some(2)]);
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 625/700/775/850; dotaoss: 625 at each)"]
fn flux_told_reach_grows_with_its_rank() {
    // Live, `arc_warden_flux`: 625 / 700 / 775 / 850. dotaoss casts it that far and tells 625 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::FLUX, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::FLUX).range
    });
    assert_eq!(told, [625, 700, 775, 850].map(Some));
}
