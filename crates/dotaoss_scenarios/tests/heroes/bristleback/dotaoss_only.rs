//! What a client is told of Bristleback's stacking effects (Dota 7.42a, build 7029).
//!
//! The rows of a unit's buff bar are read through `.view()`, which the VScript export has no word
//! for. Every expected row is the one a dedicated build 7029 server holds at the same moment of
//! the same scenario: `GetStackCount`, `GetDuration` and `GetDieTime` of `FindAllModifiers`.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// The rows one effect takes in the buff bar: the count and the full length each shows.
fn told_rows(s: &TestServer, bearer: SeatHandle, id: Ef) -> Vec<(Option<u32>, Option<Duration>)> {
    let view = s.view(bearer);
    let length = view.effect_duration(id);
    let rows = view.effects.iter().filter(|row| row.id == id);
    rows.map(|row| (row.stacks, length)).collect()
}

fn quilled_lion() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)]),
        Seat::dire(HeroId::LION).east(200).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build()
}

/// One Quill Spray on Lion; answers the damage it dealt him.
fn spray(s: &mut TestServer, bristleback: SeatHandle, lion: SeatHandle) -> i32 {
    s.hero(bristleback).refresh_hero(true, true);
    s.measure(bristleback, |s| {
        s.hero(bristleback).cast(Ab::QUILL_SPRAY).until_cast();
        s.advance(150.ms());
    })
    .damaged(lion)
    .by(Ab::QUILL_SPRAY)
    .total()
}

#[test]
#[ignore = "pv3 RED: Quill Spray stacks are told as one uncounted row each, not as one row with their count (live: one row counting 1, 2, 3; dotaoss: 1, 2, 3 rows without a count)"]
fn quill_spray_is_told_as_one_row_that_counts_its_stacks() {
    // Live, `modifier_bristleback_quill_spray` on Lion after sprays 1, 2, 3: one row, its
    // GetStackCount 1, 2, 3, its GetDuration 14.0. dotaoss tells 1, 2, 3 rows with no count.
    let (mut s, [bristleback, lion]) = quilled_lion();
    let mut dealt = Vec::new();
    let mut told = Vec::new();
    for _ in 0..3 {
        dealt.push(spray(&mut s, bristleback, lion));
        told.push(told_rows(&s, lion, Ef::BRISTLEBACK_QUILL_SPRAY));
        s.advance(1.s());
    }
    // Control: the stacks are held and count in full, 73 + 25 for each one before.
    assert_eq!(dealt, [73, 98, 123]);

    let counted = |stacks| vec![(Some(stacks), Some(14.s()))];
    assert_eq!(told, [counted(1), counted(2), counted(3)]);
}

#[test]
#[ignore = "pv3 RED: the clock of Warpath restarts at the time its younger stack has left, not at 16 s (live: 16 s; dotaoss: 6.03 s)"]
fn warpath_clock_keeps_its_full_length_when_the_older_stack_ends() {
    // Live, `modifier_bristleback_warpath` with a stack from 0 s and one from 6 s: at 17 s its
    // GetStackCount is 1, its GetDuration still 16.0 and 5 s of it are left. dotaoss tells the
    // same count and the same 5 s, out of a length of 6.03 s: the sweep of the icon jumps back
    // to nearly full.
    let (mut s, [bristleback, _]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .skills(&[(Ab::QUILL_SPRAY, 1), (Ab::WARPATH, 1)]),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let warpath = effect("modifier_bristleback_warpath");

    s.hero(bristleback).cast(Ab::QUILL_SPRAY).until_cast();
    // Control: one stack alone is told as it is live.
    assert_eq!(
        told_rows(&s, bristleback, warpath),
        [(Some(1), Some(16.s()))]
    );
    s.advance(6.s());
    s.hero(bristleback).cast(Ab::QUILL_SPRAY).until_cast();
    assert_eq!(
        told_rows(&s, bristleback, warpath),
        [(Some(2), Some(16.s()))]
    );

    s.advance(11.s());
    assert_eq!(
        told_rows(&s, bristleback, warpath),
        [(Some(1), Some(16.s()))]
    );
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability leaves out the cast range its owner's talent adds (live: 900; dotaoss: 650)"]
fn nasal_goo_told_reach_includes_its_talent() {
    // Live, `bristleback_viscous_nasal_goo`: 650, and 900 with `special_bonus_unique_bristleback_5`.
    // dotaoss casts it that far and tells 650 for both.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .learn(Ab::VISCOUS_NASAL_GOO, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    assert_eq!(
        s.view(hero).ability(Ab::VISCOUS_NASAL_GOO).range(),
        Some(650)
    );
    s.hero(hero).talent("special_bonus_unique_bristleback_5");
    s.advance(100.ms());
    assert_eq!(
        s.view(hero).ability(Ab::VISCOUS_NASAL_GOO).range(),
        Some(900)
    );
}

#[test]
#[ignore = "pv3 RED: Bristleback's Scepter active buff goes by an invented name (live: modifier_bristleback_active_conical_quill_spray; dotaoss: modifier_bristleback_bristleback_active)"]
fn bristleback_scepter_active_wears_the_name_of_dota() {
    let (mut s, [bb, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .scepter(),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(bb)
        .cast_on(Ab::BRISTLEBACK, dotaoss_testkit::arena_east(300))
        .until_cast();
    s.advance(300.ms());
    // Control: Bristleback is actively disarmed by the barrage.
    assert!(s.view(bb).is_disarmed());
    let keys: Vec<_> = s
        .view(bb)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("conical") || key.contains("bristleback_active"))
        .collect();
    assert_eq!(keys, ["modifier_bristleback_active_conical_quill_spray"]);
    let _ = foe;
}

#[test]
#[ignore = "pv3 RED: Viscous Nasal Goo's effect_stat omits base_armor and base_move_slow (live R4 1 stack: -8 armor and -24% move speed; dotaoss effect_stat: -4 armor and -12% move speed)"]
fn viscous_nasal_goo_effect_stat_includes_base_armor_and_base_slow() {
    use dotaoss_core::{Laying, effect_stat};
    let stat = effect_stat(
        Ef::BRISTLEBACK_VISCOUS_NASAL_GOO,
        &Laying::unbonused(3).with_stacks(1),
    )
    .expect("Viscous Nasal Goo has a stat table");
    assert_eq!(stat.delta.armor_tenths, -80);
    assert_eq!(stat.delta.move_speed_bp, -2400);
}

#[test]
#[ignore = "pv3 RED: Hairball's told reach leaves out an Aether Lens (live: 750 -> 950; dotaoss: 750 -> 750)"]
fn hairball_told_reach_includes_an_aether_lens() {
    let (mut s, [bb, _]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .shard()
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)]),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    assert_eq!(s.view(bb).ability(Ab::HAIRBALL).range(), Some(750));
    s.hero(bb).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(bb).ability(Ab::HAIRBALL).range(), Some(950));
}
