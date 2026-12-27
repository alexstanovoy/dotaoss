//! What a client is told of Crystal Maiden's spells (Dota 7.42a, build 7029): the rows of her
//! barrier, the bursts of Freezing Field and the reach of Frostbite.
//!
//! All of it is read through `.view()` and the event log, which the VScript export has no word
//! for. The expected values are those of a dedicated build 7029 server and its stock data.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, dist, effect,
};

fn maiden_and_sven() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).level(18).skills(&[
            (Ab::CRYSTAL_NOVA, 4),
            (Ab::FROSTBITE, 4),
            (Ab::FREEZING_FIELD, 1),
        ]),
        Seat::dire(HeroId::SVEN).east(500).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build()
}

#[test]
#[ignore = "pv3 RED: Glacial Guard's row shows its barrier points as a stack count (live: count 0; dotaoss: 115)"]
fn glacial_guard_row_has_no_stack_count() {
    // Live, `modifier_crystal_maiden_crystal_nova_barrier` after one Crystal Nova: GetStackCount
    // 0, GetDuration 8.0. dotaoss tells a count, the points of the barrier.
    let (mut s, [maiden, _]) = maiden_and_sven();
    s.hero(maiden)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    let view = s.view(maiden);
    let row = view.effect(Ef::CRYSTAL_NOVA_BARRIER).expect("a barrier");
    // Control: the clock is the one of live, and the points have a place of their own.
    assert_eq!(view.effect_duration(Ef::CRYSTAL_NOVA_BARRIER), Some(8.s()));
    assert!(view.barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) > 0);
    assert_eq!(row.stacks, None);
}

#[test]
#[ignore = "pv3 RED: each spell adds a row of Glacial Guard instead of renewing the one (live: 1 row; dotaoss: 2)"]
fn glacial_guard_stays_one_row_through_two_spells() {
    // Live, Frostbite and then Crystal Nova within 8 s: one
    // `modifier_crystal_maiden_crystal_nova_barrier` throughout, its GetDieTime moved on by the
    // second spell. dotaoss tells two.
    let (mut s, [maiden, sven]) = maiden_and_sven();
    s.hero(maiden).cast_on(Ab::FROSTBITE, sven).until_cast();
    assert_eq!(s.view(maiden).effect_count(Ef::CRYSTAL_NOVA_BARRIER), 1);
    s.advance(2.s());
    s.hero(maiden)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    assert_eq!(s.view(maiden).effect_count(Ef::CRYSTAL_NOVA_BARRIER), 1);
}

#[test]
#[ignore = "pv3 RED: a burst of Freezing Field that hits nobody is told to no client (stock: 30 bursts in 3 s; dotaoss: 0)"]
fn freezing_field_tells_every_burst_even_over_empty_ground() {
    // Stock data: 100 explosions over the 10 s of the channel, 195 to 785 units from Crystal
    // Maiden. Live draws each on the ground, whether or not somebody stands there. dotaoss tells
    // a client nothing at all of a field with nobody in it.
    let (mut s, [maiden, sven]) = maiden_and_sven();
    s.hero(sven).at(arena_east(3000));
    s.hero(maiden).cast(Ab::FREEZING_FIELD).until_cast();
    let field = Inflictor::Ability(Ab::FREEZING_FIELD);
    let start = s.checkpoint();
    s.advance(3.05.s());
    // Control: the field is up for all of the three seconds.
    assert!(s.view(maiden).has_effect(Ef::FREEZING_FIELD));

    let log = s.events_for(maiden).since(start);
    let bursts = log
        .raw()
        .iter()
        .filter_map(|told| match told.kind {
            EventKind::Landed { inflictor, at, .. } if inflictor == field => Some(at),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(bursts.len(), 30, "ten bursts a second, told at {bursts:?}");
    for at in bursts {
        let away = dist(ARENA_WEST, at);
        assert!((195.0..=785.0).contains(&away), "a burst {away} away");
    }
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability leaves out the cast range its owner's talent adds (live: 700; dotaoss: 600)"]
fn frostbite_told_reach_includes_its_talent() {
    // Live, `GetEffectiveCastRange` of `crystal_maiden_frostbite` with
    // `special_bonus_unique_crystal_maiden_frostbite_castrange`: 700. dotaoss casts it that far
    // and tells 600.
    let (mut s, [maiden, _]) = maiden_and_sven();
    assert_eq!(s.view(maiden).ability(Ab::FROSTBITE).range(), Some(600));
    s.hero(maiden)
        .talent("special_bonus_unique_crystal_maiden_frostbite_castrange");
    s.advance(100.ms());
    assert_eq!(s.view(maiden).ability(Ab::FROSTBITE).range(), Some(700));
}

/// The numbers the stock tooltips of these effects print come from `effect_stat`: a client has no
/// other place to read them from.
#[test]
fn crystal_maiden_slows_tell_their_numbers() {
    // Stock `AbilityValues` at the last rank:
    //   Crystal Nova: movespeed_slow -50, attackspeed_slow -75
    //   Freezing Field: movespeed_slow -40, attack_slow -160
    let expected = [
        (
            "modifier_crystal_maiden_crystal_nova",
            StatDelta {
                move_speed_bp: -5000,
                attack_speed: -75,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_crystal_maiden_freezing_field_slow",
            StatDelta {
                move_speed_bp: -4000,
                attack_speed: -160,
                ..StatDelta::ZERO
            },
        ),
    ];
    let told = expected.map(|(key, _)| {
        let laying = Laying::unbonused(3);
        (
            key,
            effect_stat(effect(key), &laying).map(|stat| stat.delta),
        )
    });
    assert_eq!(told, expected.map(|(key, delta)| (key, Some(delta))));
}
#[test]
#[ignore = "pv3 RED: Arcane Aura effect has no effect_stat row for its mana regen: stock 1.0 mana/s at rank 4 (100 hundredths), dotaoss None"]
fn arcane_aura_effect_tells_its_mana_regen() {
    // Stock `AbilityValues` at rank 4: `mana_regen = 1.0` (2x for allies/self in base tooltip = 100..200 hundredths).
    let laying = Laying::unbonused(3);
    let told = effect_stat(Ef::BRILLIANCE_AURA_EFFECT, &laying)
        .map(|stat| stat.delta.mana_regen_hundredths);
    assert_eq!(told, Some(100));
}
