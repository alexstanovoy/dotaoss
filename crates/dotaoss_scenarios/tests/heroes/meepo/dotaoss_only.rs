//! What the client is told about Meepo: his bar while he carries someone and the reach of his casts.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Seat, SeatHandle, TestServer, UnitHandle, UnitSnap, arena_east,
};

use super::MEEPO_CLONE_KEY;

#[test]
fn fling_takes_the_slot_of_divided_we_stand_while_carrying() {
    let (mut s, [meepo]) = TestServer::arena([Seat::rad(HeroId::MEEPO)
        .level(24)
        .learn(Ab::DIVIDED_WE_STAND, 1)
        .shard()
        .passive()])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(meepo);
        let shown = hero.visible_abilities();
        shown.map(|a| a.id).collect()
    };
    let ending = |last| [Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, last];
    assert_eq!(bar(&s), ending(Ab::DIVIDED_WE_STAND));

    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), ending(Ab::FLING_RELEASE));
}

#[test]
fn earthbind_reach_grows_with_its_rank() {
    let (mut s, [meepo]) = TestServer::arena([Seat::rad(HeroId::MEEPO).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(meepo).learn(Ab::EARTHBIND, 1);
        s.advance(100.ms());
        told.push(s.view(meepo).ability(Ab::EARTHBIND).range());
    }
    assert_eq!(told[0], Some(750), "rank 1 is told right");
    assert_eq!(told, [750, 900, 1050, 1200].map(Some));
}

/// The name Dota's clients know `effect` by, as the row of it that `unit` wears tells.
fn told_name(unit: UnitSnap<'_>, effect: Ef) -> Option<&'static str> {
    let row = unit.effect(effect)?;
    effect_def(row.id).map(|def| def.key)
}

/// Meepo with a clone of his in his hands, and how far he could throw it: 600 at rank 1.
fn meepo_holding_a_clone(lens: bool) -> (TestServer, SeatHandle, UnitHandle) {
    let mut seat = Seat::rad(HeroId::MEEPO)
        .level(4)
        .learn(Ab::DIVIDED_WE_STAND, 1)
        .shard();
    if lens {
        seat = seat.item("item_aether_lens");
    }
    let (mut s, [meepo, _foe]) =
        TestServer::arena([seat, Seat::dire(HeroId::SVEN).offset(0, 1500)])
            .passive()
            .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.unit(clone).at(arena_east(-120)).hold();
    s.advance(100.ms());
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.advance(100.ms());
    // Control: the clone is held.
    s.observe(clone).stunned.assert_true();
    (s, meepo, clone)
}

#[test]
#[ignore = "pv3 RED: The marks of Fling go by names Dota does not know"]
fn fling_marks_have_the_names_of_dota() {
    let (mut s, meepo, clone) = meepo_holding_a_clone(false);
    assert_eq!(
        (
            told_name(*s.view(meepo), Ef::FLING_CARRIER),
            told_name(s.unit_view(clone), Ef::FLING_CARRIED),
        ),
        (
            Some("modifier_meepo_fling_held_caster"),
            Some("modifier_meepo_fling_held"),
        )
    );
    s.hero(meepo).stop();
}
