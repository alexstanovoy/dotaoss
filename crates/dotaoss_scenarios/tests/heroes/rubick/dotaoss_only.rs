//! What Rubick's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden` and `FindAllModifiers`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, SeatSpec, TestServer, arena_offset};

fn shown_bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat).visible_abilities().map(|a| a.id).collect()
}

/// Rubick beside a Lina whose Light Strike Array he has just stolen.
fn rubick_with_a_stolen_spell() -> (TestServer, SeatHandle) {
    let (mut s, [rubick, lina]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(7)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 4),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_offset(400, 700))
        .until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, lina).until_cast();
    s.wait_until(3.s(), "Rubick holds the spell", |s| {
        shown_bar(s, rubick).contains(&Ab::LIGHT_STRIKE_ARRAY)
    });
    (s, rubick)
}

/// Live holds `rubick_empty1` and `rubick_empty2` on the bar from the first level on.
#[test]
fn rubick_shows_both_empty_slots_before_he_steals() {
    let (mut s, [rubick, _]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let native = [Ab::TELEKINESIS, Ab::FADE_BOLT, Ab::ARCANE_SUPREMACY];
    // Control: what is in no doubt stands in its place.
    assert_eq!(shown_bar(&s, rubick)[..3], native);
    let [q, w, e] = native;
    assert_eq!(
        shown_bar(&s, rubick),
        [q, w, e, Ab::EMPTY, Ab::EMPTY, Ab::SPELL_STEAL]
    );
}

/// Live holds `modifier_rubick_spell_steal`, "Has stolen a spell", with the time that is left
/// of it: 327.9 s after this theft.
#[test]
fn a_stolen_spell_counts_down_on_rubick() {
    let (s, rubick) = rubick_with_a_stolen_spell();
    let theft = s
        .view(rubick)
        .effect_from(Inflictor::Ability(Ab::SPELL_STEAL));
    assert!(theft.is_some_and(|e| e.time.is_some()));
}

/// Curiosity grants +1 attack damage per stack (and +2 AoE, +0.3% modifier duration amp).
#[test]
fn curiosity_has_a_stat_row_for_its_bonuses() {
    let laying = Laying::unbonused(0).with_stacks(5);
    let dmg = effect_stat(Ef::CURIOSITY, &laying).map(|st| st.delta.damage);
    assert_eq!(dmg, Some(5));
}

/// A Rubick at level 10 who watches `foe`, and the attack damage its act earns him: Curiosity
/// gives 2 for each spell he sees cast.
fn curiosity_earned(foe: SeatSpec, act: impl FnOnce(&mut TestServer, [SeatHandle; 2])) -> i32 {
    let (mut s, seats) =
        TestServer::arena([Seat::rad(HeroId::RUBICK).level(10), foe.east(500).level(10)])
            .passive()
            .build();
    s.advance(300.ms());
    let before = s.observe(seats[0]).attack_damage.value();
    act(&mut s, seats);
    s.advance(1500.ms());
    s.observe(seats[0]).attack_damage.value() - before
}

/// Switching a toggle is no cast: it charges no Magic Stick and teaches Rubick nothing.
#[test]
#[ignore = "pv3 RED: Curiosity learns nothing from a toggle (live 0 on Rot; dotaoss 2)"]
fn curiosity_learns_nothing_from_a_toggle() {
    let slave = ab("lina_dragon_slave");
    let seen = curiosity_earned(Seat::dire(HeroId::LINA).learn(slave, 1), |s, [_, lina]| {
        s.hero(lina)
            .cast_on(slave, arena_offset(500, 600))
            .until_cast();
    });
    assert_eq!(seen, 2, "control: a spell cast is worth 2");
    let rot = ab("pudge_rot");
    let seen = curiosity_earned(Seat::dire(HeroId::PUDGE).learn(rot, 1), |s, [_, pudge]| {
        s.hero(pudge).cast(rot);
    });
    assert_eq!(seen, 0, "Rot switched on");
}

/// Nor is an orb called up, an Invoke, or an arrow frosted by hand.
#[test]
#[ignore = "pv3 RED: Curiosity learns nothing from orbs, Invoke or a Frost Arrow (live 0; dotaoss 2 each)"]
fn curiosity_learns_nothing_from_orbs_invoke_or_a_frost_arrow() {
    let (quas, invoke) = (ab("invoker_quas"), ab("invoker_invoke"));
    let frost = ab("drow_ranger_frost_arrows");
    let orb = curiosity_earned(Seat::dire(HeroId::INVOKER).learn(quas, 1), |s, [_, foe]| {
        s.hero(foe).cast(quas);
    });
    let invoked = curiosity_earned(Seat::dire(HeroId::INVOKER).learn(quas, 1), |s, [_, foe]| {
        s.hero(foe).cast(invoke);
    });
    let arrow = curiosity_earned(
        Seat::dire(HeroId::DROW_RANGER).learn(frost, 1),
        |s, [rubick, foe]| {
            s.hero(foe).cast_on(frost, rubick);
        },
    );
    assert_eq!(
        [orb, invoked, arrow],
        [0, 0, 0],
        "Quas, Invoke, Frost Arrows"
    );
}
