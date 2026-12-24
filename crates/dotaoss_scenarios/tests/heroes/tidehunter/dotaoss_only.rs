//! What a client is told of Tidehunter (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// How high a client is told that a hero is carried, if it is told that it is carried at all.
fn told_height(s: &TestServer, hero: SeatHandle) -> Option<i32> {
    s.view(hero).forced.map(|flight| flight.height.to_int())
}

#[test]
#[ignore = "pv3 RED: who is thrown up by Ravage is told as standing on the ground (live: up to 350 units; dotaoss: no motion told)"]
fn ravage_tells_how_high_it_throws_its_victims() {
    // Live, every victim is carried up for half a second, to 350 units at the top.
    let (mut s, [tide, sven]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(7).learn(Ab::RAVAGE, 1),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.wait_until(1.s(), "the wave to arrive", |s| s.view(sven).is_stunned());
    s.advance(250.ms());
    // Control: he is stunned, as live.
    s.observe(sven).stunned.assert_true();
    let height = told_height(&s, sven);
    assert!(height > Some(200), "told at {height:?}");
}

/// The numbers the stock tooltips of these effects print come from `effect_stat`: a client has no
/// other place to read them from.
#[test]
#[ignore = "pv3 RED: effects whose tooltip prints a stat have no row that tells it (stock: -40 % and -6 armor, -40 %; dotaoss: no row)"]
fn tidehunter_debuffs_tell_their_numbers() {
    // Stock `AbilityValues` at the last rank:
    //   Gush: movement_speed -40, negative_armor 6
    //   Kraken Shell: active_move_speed_penalty_pct 40
    let expected = [
        (
            "modifier_tidehunter_gush",
            StatDelta {
                move_speed_bp: -4000,
                armor_tenths: -60,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_tidehunter_kraken_shell_boost",
            StatDelta {
                move_speed_bp: -4000,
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
