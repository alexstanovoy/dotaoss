//! What the talent tree can tell of Faceless Void's talents.

use dotaoss_core::ability_data;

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
