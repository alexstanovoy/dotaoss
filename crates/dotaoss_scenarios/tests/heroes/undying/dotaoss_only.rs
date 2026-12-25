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

#[test]
#[ignore = "pv3 RED: destroying Tombstone leaves spawned zombies alive: live 0 zombies / 0 post-death damage, Rust 73 post-death damage"]
fn destroying_tombstone_immediately_kills_all_its_zombies() {
    // Live Dota 7029: when Tombstone is killed early, every zombie it spawned dies immediately
    // (`zombies_alive_after_tomb_killed == 0`, 0 further zombie damage). Lives in `dotaoss_only`
    // because the VScript recorder does not lower unit-targeted attacks onto dynamically bound
    // ward summons.
    let (mut s, [und, foe]) = arena_of([
        Seat::rad(Hero::UNDYING)
            .level(10)
            .learn(Ab::TOMBSTONE, 1) // 5 hero hits to kill
            .held()
            .no_auto_attack(),
        dire(Hero::SVEN, 150)
            .level(25)
            .items([
                Item::HEART,
                Item::HEART,
                dotaoss_testkit::item("item_hyperstone"),
                dotaoss_testkit::item("item_hyperstone"),
                dotaoss_testkit::item("item_hyperstone"),
            ])
            .held()
            .no_auto_attack(),
    ]);

    let m_alive = s.checkpoint();
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(60))
        .until_cast();
    let tomb = s.wait_summons(und, Ab::TOMBSTONE, 1)[0];
    s.advance(3.5.s());
    // Control: while Tombstone lives, its zombies attack Sven.
    s.observe_damage_since(m_alive, foe)
        .total()
        .assert_in(dotaoss_testkit::Interval::data(
            "Control: zombies hit Sven while Tombstone lives",
            1..=1500,
        ));

    // Kill the 5-hit R1 Tombstone directly.
    s.hero(foe).attack(tomb);
    s.wait_until(4.s(), "Tombstone destroyed by Sven", |s| {
        s.find_units(und, |u| u.id == tomb.id() && u.hp > 0)
            .is_empty()
    });
    s.hero(foe).hold();
    s.advance(100.ms());

    // After Tombstone dies, zero zombies survive to hit Sven over the next 4 seconds.
    let m_dead = s.checkpoint();
    s.advance(4.0.s());
    s.observe_damage_since(m_dead, foe).total().assert_eq(0);
}
