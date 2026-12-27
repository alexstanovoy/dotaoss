//! What a client is told of Lion (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, effect};

/// How high a client is told that a hero is carried, if it is told that it is carried at all.
fn told_height(s: &TestServer, hero: SeatHandle) -> Option<i32> {
    s.view(hero).forced.map(|flight| flight.height.to_int())
}

#[test]
#[ignore = "pv3 RED: who is thrown up by Earth Spike is told as standing on the ground (live: up to 350 units; dotaoss: no motion told)"]
fn earth_spike_tells_how_high_it_throws_its_victim() {
    // Live, its victim is carried up for half a second, to 350 units at the top.
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7).learn(Ab::EARTH_SPIKE, 4),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(600))
        .until_cast();
    s.wait_until(1.s(), "the spikes to arrive", |s| s.view(sven).is_stunned());
    s.advance(250.ms());
    // Control: he is stunned, as live.
    s.observe(sven).stunned.assert_true();
    let height = told_height(&s, sven);
    assert!(height > Some(200), "told at {height:?}");
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 575/600/625/650; dotaoss: 575 at each)"]
fn hex_told_reach_grows_with_its_rank() {
    // Live, `lion_voodoo`: 575 / 600 / 625 / 650. dotaoss casts it that far and tells 575 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::HEX, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::HEX).range()
    });
    assert_eq!(told, [575, 600, 625, 650].map(Some));
}

#[test]
#[ignore = "pv3 RED: Mana Drain is told without its five seconds, on its victim and on Lion (live: 5 s; dotaoss: no clock)"]
fn mana_drain_is_told_with_its_length() {
    // Live, `modifier_lion_mana_drain` on the victim and `modifier_lion_mana_drain_immunity` on
    // Lion: GetDuration 5.0 both. dotaoss tells both without a clock.
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(7)
            .learn(Ab::MANA_DRAIN, 4)
            .shard(),
        Seat::dire(HeroId::SVEN).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(lion).cast_on(Ab::MANA_DRAIN, sven).until_cast();
    s.advance(100.ms());
    let drained = effect("modifier_lion_mana_drain");
    let immune = effect("modifier_lion_mana_drain_immunity");
    // Control: both effects are there.
    assert!(s.view(sven).has_effect(drained));
    assert!(s.view(lion).has_effect(immune));
    assert_eq!(
        [
            s.view(sven).effect_duration(drained),
            s.view(lion).effect_duration(immune),
        ],
        [Some(5.s()); 2]
    );
}

#[test]
#[ignore = "pv3 RED: Lion ability bar omits non-hidden innate TO_HELL_AND_BACK at index 3 before FINGER_OF_DEATH (live 7029 shows 5 visible slots, dotaoss shows 4)"]
fn lion_ability_bar_places_to_hell_and_back_before_finger_of_death() {
    let (s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)]).build();
    let bar: Vec<Ab> = s
        .view(lion)
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::EARTH_SPIKE,
            Ab::HEX,
            Ab::MANA_DRAIN,
            Ab::TO_HELL_AND_BACK,
            Ab::FINGER_OF_DEATH,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: EffectId::LION_MANA_DRAIN has no effect_stat row for its movement slow tooltip (live 7029 -15/-20/-25/-30%, dotaoss [None; 4])"]
fn lion_mana_drain_slow_has_a_stat_row_for_its_tooltip() {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::EffectId as Ef;
    // Control: Overwhelming Odds slow is told via effect_stat.
    assert!(effect_stat(Ef::OVERWHELMING_ODDS_SLOW, &Laying::unbonused(0)).is_some());
    // Live 7029: Mana Drain slows enemies by 15 / 20 / 25 / 30% across ranks 1..=4.
    let slows = [0, 1, 2, 3].map(|rank| {
        effect_stat(Ef::LION_MANA_DRAIN, &Laying::unbonused(rank))
            .map(|stat| stat.delta.move_speed_bp)
    });
    assert_eq!(slows, [-1500, -2000, -2500, -3000].map(Some));
}
