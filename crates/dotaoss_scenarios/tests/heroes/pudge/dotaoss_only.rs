//! What the client is told about Pudge: his effect rows. `observe()` does not see them, so every
//! value below was read off live Dota 7029 (`FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: a hooked unit shows a bare stun: live modifier_pudge_meat_hook with no \
            duration, Rust modifier_stunned renewed for 0.07 s"]
fn hooked_unit_shows_the_row_of_meat_hook() {
    let (mut s, [pudge, foe]) = arena_of([
        Seat::rad(Hero::PUDGE)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::SVEN, 1200).held().no_auto_attack(),
    ]);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1250))
        .until_cast();
    // Control: he is on the hook, on his way to Pudge.
    s.wait_until(2.s(), "the hook takes him along", |s| {
        s.view(foe).as_view().pos.x < arena_east(1150).x
    });
    let rows: Vec<_> = s
        .view(foe)
        .as_view()
        .effects
        .iter()
        .map(|row| (row.id.key(), row.time.map(|t| t.left)))
        .collect();
    assert_eq!(rows, [(Some("modifier_pudge_meat_hook"), None)]);
}

#[test]
#[ignore = "pv3 RED: Dismember lays an extra generic modifier_stunned row alongside modifier_pudge_dismember: live Dota 7029 shows only [\"modifier_pudge_dismember\"], Rust shows both"]
fn dismembered_unit_shows_only_modifier_pudge_dismember() {
    let (mut s, [pudge, foe]) = arena_of([
        Seat::rad(Hero::PUDGE)
            .level(6)
            .learn(Ab::DISMEMBER, 1)
            .held()
            .no_auto_attack(),
        dire(Hero::AXE, 150)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ]);
    s.hero(pudge).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(100.ms());
    // Control: the victim is stunned and wears modifier_pudge_dismember.
    assert!(s.view(foe).has_effect(Ef::DISMEMBERED));
    assert!(
        !s.view(foe).has_effect(Ef::STUNNED),
        "Dismember must not add a duplicate modifier_stunned row"
    );
}
