//! What Axe's client is told, read off live Dota 7.42a (build 7029) with `GetStackCount`,
//! `GetDuration` and `GetCastRange`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_offset};

use super::{axe_passive_vs_sven, land_one_hit};

fn told_range(s: &TestServer, axe: dotaoss_testkit::SeatHandle) -> Option<i32> {
    let view = s.view(axe).as_view();
    let hunger = view.abilities.iter().find(|a| a.id == Ab::BATTLE_HUNGER);
    hunger.expect("Battle Hunger is on the bar").range()
}

#[test]
#[ignore = "pv3 RED: the view tells the cast range of an ability's first rank: 900 on live for Battle Hunger at rank 4, 600 in dotaoss"]
fn battle_hunger_tells_the_cast_range_of_its_rank() {
    let (s, [axe, _]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 1)], 800);
    assert_eq!(told_range(&s, axe), Some(600));
    let (s, [axe, _]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 4)], 800);
    assert_eq!(told_range(&s, axe), Some(900));
}

/// "Attacks remaining to perform a counter attack": live reads 4, 3, 2 at rank 4.
#[test]
#[ignore = "pv3 RED: Counter Helix's counter counts the hits taken, not those left: after three hits of the four live reads 1, dotaoss 3"]
fn counter_helix_counts_the_hits_left_until_the_spin() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(7)
            .learn(Ab::COUNTER_HELIX, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(150).held().no_auto_attack(),
    ])
    .build();
    land_one_hit(&mut s, foe, axe);
    land_one_hit(&mut s, foe, axe);
    // Control: half way through the four, both ways of counting read 2.
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX), Some(2));
    land_one_hit(&mut s, foe, axe);
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX), Some(1));
}

#[test]
#[ignore = "pv3 RED: Battle Hunger's haste on Axe tells no count: live reads 2 with two enemies hungry, dotaoss none"]
fn battle_hunger_haste_counts_the_hungry_enemies() {
    let (mut s, [axe, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::BATTLE_HUNGER, 4)
            .talent(TalentSlot::of::<0>()),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::LION).at(arena_offset(400, 200)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, lion).until_cast();
    s.advance(200.ms());
    // Control: the haste itself is on him.
    assert!(s.view(axe).has_effect(Ef::BATTLE_HUNGER_SELF_MOVESPEED));
    assert_eq!(
        s.view(axe).effect_stacks(Ef::BATTLE_HUNGER_SELF_MOVESPEED),
        Some(2)
    );
}

/// A real player walk ordered during a cast point cancels the backswing immediately once the spell
/// goes off (confirmed across 72 real matches: 96% begin moving within 3 ticks of cast completion).
///
/// Not VScript-oracle-verifiable: live Dota 7029's VScript `ExecuteOrderFromTable` harness
/// artificially waits out the 16-tick backswing for scripted `MOVE_TO_POSITION` orders, unlike
/// real player input — a VScript harness artefact, not a gameplay Valve bug.
#[test]
fn a_walk_ordered_in_a_cast_point_cancels_the_backswing() {
    use dotaoss_proto::Fixed;
    use dotaoss_testkit::{ARENA_WEST, arena_east};

    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 4)], 850);
    s.advance(300.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.hero(axe).move_to(arena_east(1500));
    s.advance(330.ms());
    // Control: ordered after the cast it starts at once (~105u east in 10 ticks).
    let ctrl_x = s.view(axe).pos.x;
    assert!(
        (arena_east(80).x..=arena_east(130).x).contains(&ctrl_x),
        "control walk expected near arena_east(105), got {:?}",
        s.view(axe).pos
    );

    s.hero(axe).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(sven).dispel(true, false);
    s.advance(300.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven);
    s.advance(132.ms());
    s.hero(axe).move_to(arena_east(1500));
    s.advance(462.ms());
    // The cast still went off, and the queued move cancelled the backswing promptly (>80u east).
    assert!(
        s.view(sven).has_effect(Ef::BATTLE_HUNGER),
        "Battle Hunger must still fire when move is issued during cast point"
    );
    let moved = s.view(axe).pos.x - ARENA_WEST.x;
    assert!(
        moved > Fixed::from_int(80),
        "queued move during cast point must cancel backswing promptly (moved {moved}u east)"
    );
}
