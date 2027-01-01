//! What the client is told about Monkey King: the reach of his abilities and his effect rows.
//! `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, `GetStackCount`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

#[test]
fn wukongs_command_reach_is_625() {
    let (s, [mk, _]) = duel(
        Seat::rad(Hero::MONKEY_KING)
            .level(6)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .learn(Ab::BOUNDLESS_STRIKE, 1),
        dire(Hero::SVEN, 600),
    );
    // Control: the reach of Boundless Strike is told.
    assert_eq!(s.view(mk).ability_range(Ab::BOUNDLESS_STRIKE), 1100);
    assert_eq!(s.view(mk).ability_range(Ab::WUKONGS_COMMAND), 625);
}

#[test]
fn jingu_mastery_buff_counts_its_four_attacks() {
    let (mut s, [mk, foe]) = arena_of([
        Seat::rad(Hero::MONKEY_KING)
            .level(20)
            .learn(Ab::JINGU_MASTERY, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 200).level(20).held().no_auto_attack(),
    ]);
    s.hero(mk).attack(foe);
    // Control: the hits on the way there are counted.
    s.wait_effect(foe, Ef::JINGU_MASTERY_COUNTER);
    assert_eq!(
        s.view(foe).effect_stacks(Ef::JINGU_MASTERY_COUNTER),
        Some(1)
    );
    s.wait_for_effect(mk, Ef::JINGU_MASTERY_BUFF, 10.s());
    assert_eq!(s.view(mk).effect_stacks(Ef::JINGU_MASTERY_BUFF), Some(4));
}

/// Live: 14 Monkey Kings stand in the ring, 10 of them in an enemy's sight.
#[test]
#[ignore = "pv3 RED: the soldiers of Wukong's Command are bodies both sides see (dotaoss tells of none)"]
fn wukongs_command_soldiers_are_told_to_both_sides() {
    let king_template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_monkey_king");
    let (mut s, [king, foe]) = TestServer::arena([
        Seat::rad(Hero::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3),
        Seat::dire(Hero::PUDGE).east(500).level(18),
    ])
    .passive()
    .build();
    s.hero(king)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(200))
        .until_cast();
    s.advance(3.s());
    for viewer in [king, foe] {
        let told = s
            .view_of(viewer)
            .as_view()
            .units
            .iter()
            .filter(|unit| unit.team == Team::Radiant && unit.template == king_template)
            .count();
        assert!(told > 10, "the king and his soldiers, got {told}");
    }
}
