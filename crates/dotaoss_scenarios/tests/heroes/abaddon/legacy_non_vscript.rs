//! Preserved DotaOSS-only legacy Abaddon tests exercising non-VScript features (`ResetHero` +
//! full wire `View` determinism, wire `Order::Learn` slot indexing, Roshan pit, enemy towers).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ObjectiveKind, ObjectiveSet, Order, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, Seat, TestServer, east};

use dotaoss_scenarios::helpers::{duel, pvs_pudge};

#[test]
fn abaddon_teardown_and_determinism() {
    let run = || {
        let (mut s, [a, foe]) = TestServer::arena([
            Seat::rad(HeroId::ABADDON).level(18).max_abilities(),
            Seat::dire(HeroId::PUDGE).east(350),
        ])
        .build();
        s.hero(a)
            .cast_on(Ab::APHOTIC_SHIELD, a)
            .until_effect(a, Ef::APHOTIC_SHIELD)
            .cast_on(Ab::MIST_COIL, foe)
            .until_hit();
        let snap = s.view_of(a).as_view().clone();
        s.hero(a).reset_hero();
        s.expect_no_effect(a, Ef::APHOTIC_SHIELD);
        assert!(s.view(a).barriers.is_empty());
        snap
    };
    assert_eq!(run(), run());
}

#[test]
fn abaddon_projected_view_slot_order_allows_learning_and_casting_borrowed_time() {
    let (mut s, [a, _]) = pvs_pudge(HeroId::ABADDON, 300, 6, &[]);
    let slot = s.view(a).try_ability_slot(Ab::BORROWED_TIME).unwrap();
    s.hero(a).order(Order::Learn { slot });
    assert_eq!(s.view(a).ability_level(Ab::BORROWED_TIME), Some(1));
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
}

#[test]
fn mist_coil_can_target_roshan_as_a_basic_enemy() {
    let (mut s, [a, _]) = TestServer::builder()
        .all_vision(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ABADDON).level(7).learn(Ab::MIST_COIL, 4),
            Seat::dire(HeroId::PUDGE).east(800),
        ])
        .build();
    let (roshan, pos) = s.find_roshan_in_pit(a);
    s.hero(a).at(east(pos, -200)).hold();
    let log = s.measure(a, |s| {
        s.hero(a).cast_on(Ab::MIST_COIL, roshan).until_cast();
    });
    assert_eq!(log.casts().by_seat(a).ability(Ab::MIST_COIL).count(), 1);
}

#[test]
fn abaddon_curse_of_avernus_applies_to_enemy_towers() {
    let (mut s, [a, _]) = duel(
        HeroId::ABADDON,
        HeroId::AXE,
        3000,
        1,
        &[(Ab::CURSE_OF_AVERNUS, 1)],
    );
    let tower = s.nearest_tower(a, Team::Dire, ARENA_WEST);
    let tpos = s.actor_view(tower).pos;
    s.hero(a).at(east(tpos, -140)).hold();
    s.hero(a).attack(tower).until_hit_on(tower);
    s.expect_effect(tower, Ef::CURSE_OF_AVERNUS_DEBUFF);
}
