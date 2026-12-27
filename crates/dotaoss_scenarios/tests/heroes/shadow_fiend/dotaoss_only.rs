//! What the client is told about Shadow Fiend beside live Dota 7.42a (`build 7029`):
//! effect stat rows used by tooltips and ability-bar metadata.

use dotaoss_core::{Laying, effect_def, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Necromastery has no stat row for its soul bonus damage (live +6 damage at 6 souls L1; dotaoss None)"]
fn necromastery_has_a_stat_row_for_its_soul_damage() {
    let mut laying = Laying::unbonused(0);
    laying.stacks = 6;
    let row = effect_stat(Ef::SOULS, &laying);
    assert_eq!(row.map(|s| s.delta.damage), Some(6));
}

#[test]
#[ignore = "pv3 RED: Presence of the Dark Lord debuff has no stat row for its -7 armor cut at rank 4 (live -70 tenths; dotaoss None)"]
fn presence_of_the_dark_lord_has_a_stat_row_for_its_armor_cut() {
    let id = Ef(12);
    assert_eq!(
        effect_def(id).map(|d| d.key),
        Some("modifier_nevermore_presence")
    );
    let row = effect_stat(id, &Laying::unbonused(3));
    assert_eq!(row.map(|s| s.delta.armor_tenths), Some(-70));
}

#[test]
fn shadow_fiend_presence_told_reach_is_1200() {
    // Live Dota 7029 (`GetEffectiveCastRange` on `nevermore_dark_lord` R4): 1200.
    let (s, [sf, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(Ab::PRESENCE, 4),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    assert_eq!(s.view(sf).ability(Ab::PRESENCE).range(), Some(1200));
}
