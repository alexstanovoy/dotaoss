//! What a client is told of Viper (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, effect};

/// How high a client is told that a hero is carried, if it is told that it is carried at all.
fn told_height(s: &TestServer, hero: SeatHandle) -> Option<i32> {
    s.view(hero).forced.map(|flight| flight.height.to_int())
}

#[test]
#[ignore = "pv3 RED: Viper in his Nose Dive is told as standing on the ground (live: up to 200 units; dotaoss: no motion told)"]
fn nose_dive_is_told_as_a_flight() {
    // Live, he is under horizontal and vertical motion for the whole dive, 200 units up at first.
    let (mut s, [viper, _]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).level(7).scepter(),
        Seat::dire(HeroId::LION).east(1500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    let start = s.view(viper).pos;
    s.hero(viper)
        .cast_on(Ab::NOSE_DIVE, arena_east(600))
        .until_cast();
    s.wait_until(1.s(), "the dive to begin", |s| s.view(viper).pos != start);
    s.advance(100.ms());
    // Control: he is on his way.
    assert!(s.view(viper).dist_to(start) > 50.0);
    assert!(told_height(&s, viper) > Some(0), "told as grounded");
}

/// The numbers the stock tooltips of these effects print come from `effect_stat`: a client has no
/// other place to read them from.
#[test]
fn viper_debuffs_tell_their_numbers() {
    // Stock `AbilityValues` at the last rank:
    //   Corrosive Skin: bonus_attack_speed 36, shown as a debuff
    //   Nethertoxin: attack_slow 60
    let expected = [
        (
            "modifier_viper_corrosive_skin_slow",
            StatDelta {
                attack_speed: -36,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_viper_nethertoxin",
            StatDelta {
                attack_speed: -60,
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
/// Live Dota 7029: Viper's innate `viper_predator` sits before `viper_viper_strike` on the bar,
/// and Scepter `viper_nose_dive` is hidden without Aghanim's Scepter.
#[test]
#[ignore = "pv3 RED: Viper's innate viper_predator is missing from his visible ability bar: live shows viper_predator before viper_viper_strike, dotaoss omits it"]
fn viper_predator_stands_before_viper_strike_on_the_bar() {
    let (s, [viper, _]) =
        TestServer::arena([Seat::rad(HeroId::VIPER), Seat::dire(HeroId::LION).east(600)])
            .passive()
            .build();
    let shown: Vec<&'static str> = s
        .view(viper)
        .as_view()
        .abilities
        .iter()
        .filter(|button| button.visible())
        .filter_map(|button| button.id.key())
        .collect();
    assert_eq!(
        shown,
        [
            "viper_poison_attack",
            "viper_nethertoxin",
            "viper_corrosive_skin",
            "viper_predator",
            "viper_viper_strike",
        ]
    );
}
