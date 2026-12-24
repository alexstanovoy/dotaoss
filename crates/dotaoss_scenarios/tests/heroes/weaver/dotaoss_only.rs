//! What the client is told about Weaver: his effect rows. `observe()` does not see them, so every
//! value below was read off live Dota 7029 (`GetStackCount`, `GetDuration`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the debuff of The Swarm tells a stack count and a timer: live stack count 0 and \
            duration -1 (none), Rust 1 stack and 16 s"]
fn the_swarm_debuff_row_has_neither_a_count_nor_a_timer() {
    let (mut s, [weaver, foe]) = arena_of([
        Seat::rad(Hero::WEAVER)
            .level(7)
            .learn(Ab::THE_SWARM, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 400).level(20).held().no_auto_attack(),
    ]);
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(400))
        .until_cast();
    s.wait_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    let row = s.view(foe).effect(Ef::WEAVER_SWARM_DEBUFF).expect("on");
    assert_eq!((row.stacks, row.ticks_left), (None, None));
}
