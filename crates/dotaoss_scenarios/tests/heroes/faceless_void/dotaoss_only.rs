//! What the talent tree and unit views tell of Faceless Void.

use dotaoss_core::ability_data;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the level 25 Backtrack talent has no data row, so nothing tells its 20% (live act 20; dotaoss None)"]
fn backtrack_talent_tells_its_chance() {
    // Dota 7029: `special_bonus_unique_faceless_void_4` has `dodge_chance_pct` 20 in its own row,
    // and the tree reads "+20% Backtrack Chance".
    // Control: a spell's row tells its chance.
    let lock = ability_data("faceless_void_time_lock").unwrap();
    assert_eq!(lock.find("chance_pct").unwrap().at(3).int(), 24);
    let chance = ability_data("special_bonus_unique_faceless_void_4")
        .and_then(|talent| talent.find("dodge_chance_pct"))
        .map(|chance| chance.at(0).int());
    assert_eq!(chance, Some(20));
}

#[test]
#[ignore = "pv3 RED: Time Dilation slow and Shard self-buff rows report no stack count on UnitView: live stacks=1, dotaoss None"]
fn time_dilation_slow_counts_its_stacks() {
    // Dota 7029: `modifier_faceless_void_time_dilation_slow` reports `GetStackCount() == 1` with no
    // spells on cooldown (and increments per frozen cooldown), and Shard's
    // `modifier_faceless_void_time_dilation_selfbuff` likewise reports `GetStackCount() == 1`.
    let (mut s, [void, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(20)
            .learn(Ab::TIME_DILATION, 4)
            .shard(),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .passive()
    .build();
    s.hero(void)
        .cast(Ab::TIME_DILATION)
        .until_effect(foe, Ef::TIME_DILATION_SLOW);
    s.advance(100.ms());
    // Control: both effects are active on the view.
    assert!(s.view(foe).has_effect(Ef::TIME_DILATION_SLOW));
    assert!(s.view(void).has_effect(Ef::TIME_DILATION_SELFBUFF));
    assert_eq!(s.view(foe).effect_stacks(Ef::TIME_DILATION_SLOW), Some(1));
    assert_eq!(
        s.view(void).effect_stacks(Ef::TIME_DILATION_SELFBUFF),
        Some(1)
    );
}
