//! What the client is told about Monkey King: the reach of his abilities and his effect rows.
//! `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, `GetStackCount`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Wukong's Command tells no reach: live 625, Rust 0"]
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
#[ignore = "pv3 RED: the buff of Jingu Mastery does not tell how many empowered attacks are left: \
            live stack count 4, Rust None"]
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
