//! What the client is told about Treant Protector: his armor's counter and the reach of his casts.

use dotaoss_scenarios::helpers::prelude::*;

use super::me;

#[test]
#[ignore = "pv3 RED: Living Armor tells no count of the block it has left: live 120 at rank 4, dotaoss none"]
fn living_armor_counts_the_block_it_has_left() {
    let (mut s, [treant]) = arena_of([me().level(12).learn(Ab::LIVING_ARMOR, 4)]);
    s.hero(treant)
        .cast_on(Ab::LIVING_ARMOR, treant)
        .until_cast();
    s.advance(300.ms());
    let armor = s.view(treant).effect(Ef::LIVING_ARMOR).expect("armored");
    assert_eq!(s.view(treant).effect_duration(armor.id), Some(12.s()));
    assert_eq!(armor.stacks, Some(120));
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1700 with an Aether Lens, dotaoss 1500"]
fn natures_grasp_reach_includes_an_aether_lens() {
    let (mut s, [treant]) = arena_of([me().level(12).learn(Ab::NATURES_GRASP, 1)]);
    let reach = |s: &TestServer| s.view(treant).ability(Ab::NATURES_GRASP).range();
    assert_eq!(reach(&s), Some(1500));
    s.hero(treant).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1700));
}
