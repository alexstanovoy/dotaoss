//! What the client is told of Hoodwink beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible())
        .map(|button| button.id)
        .collect()
}

fn charging_sharpshooter() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [hood, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(hood)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(800))
        .until_cast();
    (s, [hood, axe])
}

#[test]
#[ignore = "pv3 RED: the button of Sharpshooter stays beside its release while it charges: live Dota 7029 shows [Acorn Shot, Bushwhack, Scurry, Release], dotaoss [Acorn Shot, Bushwhack, Scurry, Sharpshooter, Release]"]
fn the_release_takes_the_place_of_sharpshooter_while_it_charges() {
    let (mut s, [hood, _]) = charging_sharpshooter();
    s.advance(1.s());
    s.observe(hood)
        .has_effect(Ef::HOODWINK_SHARPSHOOTER_WINDUP)
        .assert_true();
    assert_eq!(
        bar(&s, hood),
        [
            Ab::HOODWINK_ACORN_SHOT,
            Ab::HOODWINK_BUSHWHACK,
            Ab::HOODWINK_SCURRY,
            Ab::HOODWINK_SHARPSHOOTER_RELEASE,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: the icon of a charging Sharpshooter does not say how far it is: a second in live Dota 7029 counts 52 or 53 of 100, dotaoss nothing"]
fn sharpshooter_tells_how_far_it_is_charged() {
    let (mut s, [hood, _]) = charging_sharpshooter();
    s.advance(1.s());
    s.observe(hood)
        .has_effect(Ef::HOODWINK_SHARPSHOOTER_WINDUP)
        .assert_true();
    // Live: 52 and 53 in two runs, a frame of the cast apart.
    let charged = s.view(hood).effect_stacks(Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    assert!(matches!(charged, Some(52..=53)), "{charged:?}");
}

#[test]
#[ignore = "pv3 RED: the mark of the Boomerang is told under a name no tooltip has: live Dota 7029 shows modifier_hoodwink_hunters_mark, dotaoss modifier_hoodwink_boomerang_mark"]
fn the_mark_of_the_boomerang_goes_by_the_name_its_tooltip_has() {
    let (mut s, [hood, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK).level(12).shard(),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(hood)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, arena_east(500))
        .until_cast();
    s.advance(700.ms());
    s.observe(axe).alive.assert_true();
    let marks: Vec<_> = s
        .view(axe)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("mark"))
        .collect();
    assert_eq!(marks, ["modifier_hoodwink_hunters_mark"]);
}

#[test]
#[ignore = "pv3 RED: Hunter's Boomerang mark has no stat row for its -25% move speed slow (live -2500 bp; dotaoss None)"]
fn hunters_boomerang_mark_has_a_stat_row_for_its_slow() {
    let row = dotaoss_core::effect_stat(
        Ef::HOODWINK_BOOMERANG_MARK,
        &dotaoss_core::Laying::unbonused(0),
    );
    assert_eq!(row.map(|s| s.delta.move_speed_bp), Some(-2500));
}
