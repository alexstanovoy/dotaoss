//! What the client is told about Undying: his effect rows. `observe()` does not see them, so every
//! value below was read off live Dota 7029 (`FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the slow of the zombies has the key of another effect: live \
            modifier_undying_tombstone_zombie_deathstrike_slow_counter, Rust \
            modifier_undying_tombstone_zombie_modifier"]
fn zombie_slow_is_told_as_the_deathstrike_slow_counter() {
    let (mut s, [undying, foe]) = arena_of([
        Seat::rad(Hero::UNDYING)
            .level(20)
            .learn(Ab::TOMBSTONE, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 300).level(20).held().no_auto_attack(),
    ]);
    s.hero(undying)
        .cast_on(Ab::TOMBSTONE, arena_east(500))
        .until_cast();
    s.wait_for_effect(foe, Ef::TOMBSTONE_ZOMBIE_DEATHLUST, 6.s());
    let row = s
        .view(foe)
        .effect(Ef::TOMBSTONE_ZOMBIE_DEATHLUST)
        .expect("on");
    // Control: the row counts the first hit.
    assert_eq!(row.stacks, Some(1));
    assert_eq!(
        row.id.key(),
        Some("modifier_undying_tombstone_zombie_deathstrike_slow_counter")
    );
}
