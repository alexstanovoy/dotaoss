//! What Rubick's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden` and `FindAllModifiers`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_offset};

fn shown_bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    let bar = s.view(seat).as_view().abilities.iter();
    bar.filter(|a| a.visible()).map(|a| a.id).collect()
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
#[ignore = "pv3 RED: the two slots for stolen spells are told as not shown: live shows six slots, dotaoss four"]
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
#[ignore = "pv3 RED: Rubick is told nothing of when a stolen spell runs out: live counts it down on an effect from Spell Steal, dotaoss shows none"]
fn a_stolen_spell_counts_down_on_rubick() {
    let (s, rubick) = rubick_with_a_stolen_spell();
    let theft = s
        .view(rubick)
        .effect_from(Inflictor::Ability(Ab::SPELL_STEAL));
    assert!(theft.is_some_and(|e| e.ticks_left.is_some()));
}

/// Curiosity grants +1 attack damage per stack (and +2 AoE, +0.3% modifier duration amp).
#[test]
#[ignore = "pv3 RED: effect_stat has no row for Rubick's Curiosity innate bonuses: live +1 dmg per stack, dotaoss None"]
fn curiosity_has_a_stat_row_for_its_bonuses() {
    let laying = Laying::unbonused(0).with_stacks(5);
    let dmg = effect_stat(Ef::CURIOSITY, &laying).map(|st| st.delta.damage);
    assert_eq!(dmg, Some(5));
}
