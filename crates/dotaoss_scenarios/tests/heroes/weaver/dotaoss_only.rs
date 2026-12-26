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

#[test]
#[ignore = "pv3 RED: established Threads of Fate shows modifier_weaver_threads_of_fate with 10 stacks per thread on Weaver on live 7029 (Some(10)); dotaoss has no such modifier row (None)"]
fn weaver_threads_of_fate_shows_a_buff_row_with_ten_stacks_per_thread_on_weaver() {
    // Live Dota 7029: each established Threads of Fate link displays `modifier_weaver_threads_of_fate`
    // on Weaver with `GetStackCount() == 10` per thread (+10% damage per link).
    let (mut s, [weaver, foe]) = arena_facing([
        Seat::rad(Hero::WEAVER).level(10).held().no_auto_attack(),
        dire(Hero::LINA, 400).item("item_heart").passive(),
    ]);
    s.hero(weaver).attack(foe).until_hit_on(foe);
    s.hero(weaver).stop();
    s.advance(1.5.s());
    // Control: the enemy debuff and Weaver's +10% attack damage are active in both engines.
    assert!(s.view(foe).has_effect(Ef::THREADS_OF_FATE_ESTABLISHED));
    assert_eq!(s.view(weaver).attack_damage, 94);
    let stacks = dotaoss_core::EFFECTS
        .iter()
        .find(|def| !def.retired && def.key == "modifier_weaver_threads_of_fate")
        .and_then(|def| s.view(weaver).effect(def.id))
        .and_then(|row| row.stacks);
    assert_eq!(stacks, Some(10));
}

#[test]
fn weaver_time_lapse_ally_is_hidden_until_weaver_holds_a_scepter() {
    // Live Dota 7029: `weaver_time_lapse_ally` is hidden (`IsHidden() == true`) without Aghanim's
    // Scepter, and becomes visible (`IsHidden() == false`) once Scepter is acquired.
    let (mut s, [weaver, _]) = arena_of([
        Seat::rad(Hero::WEAVER)
            .level(18)
            .learn(Ab::TIME_LAPSE, 3)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 800).held().no_auto_attack(),
    ]);
    s.advance(100.ms());
    let ally_visible = |s: &TestServer| {
        s.view(weaver)
            .as_view()
            .abilities
            .iter()
            .any(|a| a.id == Ab::TIME_LAPSE_ALLY && a.visible())
    };
    assert!(
        !ally_visible(&s),
        "Time Lapse Ally should be hidden before Scepter"
    );
    // Control: after acquiring Scepter, Time Lapse Ally is visible in both engines.
    s.hero(weaver).scepter();
    s.advance(100.ms());
    assert!(ally_visible(&s));
}
