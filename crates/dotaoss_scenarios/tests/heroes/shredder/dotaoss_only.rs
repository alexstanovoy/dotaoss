//! What a player is told of how far Timbersaw's spells reach.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a spell's told reach stays that of rank 1, where Dota's grows with its rank (live act 750, 900, 1050, 1200; dotaoss 750 four times)"]
fn timber_chain_tells_the_reach_of_its_rank() {
    // Dota 7029: `GetCastRange` 750, 900, 1050 and 1200. The game itself casts it that far here
    // too: only the number a player sees, and the ring drawn from it, are wrong.
    let (mut s, [timber, _]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER).level(20),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();
    let mut told = Vec::new();
    for _ in 1..=4 {
        s.hero(timber).learn(Ab::TIMBER_CHAIN, 1);
        s.advance(100.ms());
        told.push(s.view(timber).ability(Ab::TIMBER_CHAIN).range());
    }
    assert_eq!(told, [Some(750), Some(900), Some(1050), Some(1200)]);
}

#[test]
#[ignore = "pv3 RED: Scepter Reactive Armor Bomb reports barrier remaining as modifier stacks (live GetStackCount=0; dotaoss view stacks=Some(160))"]
fn reactive_armor_scepter_bomb_shows_no_count_beside_its_barrier() {
    use dotaoss_proto::EffectId as Ef;

    // Live Dota 7029: `modifier_shredder_reactive_armor_bomb:GetStackCount()` is 0; barrier is
    // displayed on the health bar alone, whereas dotaoss leaks barrier remaining as modifier stacks.
    let (mut s, [timber, _]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .level(10)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::AXE).east(1000),
    ])
    .passive()
    .build();
    s.hero(timber).cast(Ab::REACTIVE_ARMOR).until_cast();
    s.advance(100.ms());
    s.observe(timber)
        .has_effect(Ef::REACTIVE_ARMOR_BOMB)
        .assert_true();
    // Control: barrier is active (>= 150).
    assert!(s.view(timber).barrier_remaining(Ef::REACTIVE_ARMOR_BOMB) >= 150);
    assert_eq!(
        s.view(timber)
            .effect(Ef::REACTIVE_ARMOR_BOMB)
            .unwrap()
            .stacks,
        None
    );
}

#[test]
#[ignore = "pv3 RED: Timber Chain pull is told without forced motion (live IsCurrentlyHorizontalMotionControlled=true; dotaoss view.forced=None)"]
fn timber_chain_pull_is_told_as_forced_motion() {
    use dotaoss_testkit::{ARENA_WEST, arena_east};

    // Live Dota 7029: IsCurrentlyHorizontalMotionControlled() == true during Timber Chain pull.
    let (mut s, [timber, _]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .level(10)
            .learn(Ab::TIMBER_CHAIN, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    let tree_pos = arena_east(1000);
    s.plant_tree(timber, tree_pos);
    s.advance(100.ms());
    s.hero(timber)
        .cast_on(Ab::TIMBER_CHAIN, tree_pos)
        .until_cast();
    s.wait_until(1.s(), "Timber Chain begins pulling", |s| {
        s.view(timber).dist_to(ARENA_WEST) > 50.0
    });
    assert!(s.view(timber).forced.is_some());
}
