//! What a client is told of Legion Commander (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// The rows one effect takes in the buff bar: the count and the full length each shows.
fn told_rows(
    s: &TestServer,
    bearer: SeatHandle,
    key: &str,
) -> Vec<(Option<u32>, Option<Duration>)> {
    let view = s.view(bearer);
    let id = effect(key);
    let length = view.effect_duration(id);
    let rows = view.effects.iter().filter(|row| row.id == id);
    rows.map(|row| (row.stacks, length)).collect()
}

fn at_odds(enemies_near: i32) -> (TestServer, SeatHandle) {
    let (mut s, [legion, ..]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(18)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .shard(),
        Seat::dire(HeroId::LION).east(200).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(if enemies_near > 1 { 300 } else { 2500 })
            .item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(legion).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    (s, legion)
}

#[test]
#[ignore = "pv3 RED: the shield of Overwhelming Odds shows its points as a stack count (live: count 0; dotaoss: 94)"]
fn overwhelming_odds_shield_row_has_no_stack_count() {
    // Live, `modifier_legion_commander_overwhelming_odds_shield`: GetStackCount 0, GetDuration
    // 6.0. dotaoss tells the points of the shield as its count.
    let shield = "modifier_legion_commander_overwhelming_odds_shield";
    let (s, legion) = at_odds(1);
    let told = told_rows(&s, legion, shield);
    // Control: one row for the 6 s of live.
    assert_eq!(
        told.iter().map(|row| row.1).collect::<Vec<_>>(),
        [Some(6.s())]
    );
    assert_eq!(told, [(None, Some(6.s()))]);
}

#[test]
#[ignore = "pv3 RED: Moment of Courage tells the attacks taken, not the ones still to come (live: 6; dotaoss: 1)"]
fn moment_of_courage_counts_down_to_its_next_strike() {
    // Rank 1 strikes back at every seventh attack. Live, `modifier_legion_commander_moment_of_courage`
    // shows 7 as it is learned and 6 after one attack; dotaoss tells nothing, then 1.
    let (mut s, [legion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(7)
            .learn(Ab::MOMENT_OF_COURAGE, 1),
        Seat::dire(HeroId::AXE).east(130),
    ])
    .no_auto_attack()
    .with_spectator()
    .build();
    let courage = "modifier_legion_commander_moment_of_courage";
    s.hero(legion).attack(axe);
    s.hero(axe).attack(legion).until_hit_on(legion);
    s.hero(axe).stop();
    assert_eq!(told_rows(&s, legion, courage), [(Some(6), None)]);
}

#[test]
#[ignore = "pv3 RED: each spell adds an uncounted row of Outfight Them! instead of a count to the one (live: one row counting 1, 2; dotaoss: 1, 2 rows without a count)"]
fn outfight_them_is_told_as_one_row_that_counts_its_spells() {
    // Live, `modifier_legion_commander_outfight_them_buff` after one and two spells: one row,
    // GetStackCount 1 and 2, GetDuration 6.0. dotaoss tells one row and two, without a count.
    let (mut s, [legion, _]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(9)
            .skills(&[(Ab::OVERWHELMING_ODDS, 4), (Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::LION).east(200).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    let outfight = "modifier_legion_commander_outfight_them_buff";
    s.hero(legion).cast(Ab::OVERWHELMING_ODDS).until_cast();
    let after_one = told_rows(&s, legion, outfight);
    s.advance(1.s());
    s.hero(legion)
        .cast_on(Ab::PRESS_THE_ATTACK, legion)
        .until_cast();
    let after_two = told_rows(&s, legion, outfight);
    let counted = |spells| vec![(Some(spells), Some(6.s()))];
    assert_eq!([after_one, after_two], [counted(1), counted(2)]);
}

#[test]
#[ignore = "pv3 RED: Press the Attack AbilityView cast_range omits Aether Lens bonus (live 7029 GetEffectiveCastRange 900, dotaoss Some(700))"]
fn press_the_attack_reach_includes_an_aether_lens() {
    let (mut s, [legion]) = TestServer::arena([Seat::rad(HeroId::LEGION_COMMANDER)
        .level(7)
        .learn(Ab::PRESS_THE_ATTACK, 1)])
    .build();
    let reach = |s: &TestServer| s.view(legion).ability(Ab::PRESS_THE_ATTACK).range();
    assert_eq!(reach(&s), Some(700));
    s.hero(legion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(900));
}

#[test]
fn legion_commander_ability_bar_hides_outfight_them() {
    let (s, [legion]) = TestServer::arena([Seat::rad(HeroId::LEGION_COMMANDER).level(1)]).build();
    let bar: Vec<Ab> = s
        .view(legion)
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::OVERWHELMING_ODDS,
            Ab::PRESS_THE_ATTACK,
            Ab::MOMENT_OF_COURAGE,
            Ab::DUEL,
        ]
    );
}
