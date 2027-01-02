//! What a client is told of Invoker (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

use super::{E, Q, W};

fn invoker() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build()
}

/// The orbs a client is told of, with their folded stack counts, in the order of the buff bar.
fn told_orbs(s: &TestServer, invoker: SeatHandle) -> Vec<(Ef, Option<u32>)> {
    let orbs = ORBS.map(effect);
    let view = s.view(invoker);
    view.effects
        .iter()
        .filter(|row| orbs.contains(&row.id))
        .map(|row| (row.id, row.stacks))
        .collect()
}

const ORBS: [&str; 3] = [
    "modifier_invoker_quas_instance",
    "modifier_invoker_wex_instance",
    "modifier_invoker_exort_instance",
];

#[test]
fn invoker_is_told_one_row_for_each_orb_he_holds_oldest_first() {
    // Active orb instances fold per orb kind with `stacks` (1..=3) while preserving oldest-first
    // eviction: Quas Quas Quas -> (Quas, 3), then pressing Exort -> (Quas, 2), (Exort, 1).
    let [quas, _, exort] = ORBS.map(effect);
    let (mut s, [inv, _]) = invoker();
    let press = |s: &mut TestServer, orb: Ab| {
        s.hero(inv).cast(orb);
        s.advance(100.ms());
    };
    for _ in 0..3 {
        press(&mut s, Q);
    }
    let three_quas = told_orbs(&s, inv);
    press(&mut s, E);
    let with_exort = told_orbs(&s, inv);
    assert_eq!(
        [three_quas, with_exort],
        [
            vec![(quas, Some(3))],
            vec![(quas, Some(2)), (exort, Some(1))]
        ]
    );
}

#[test]
fn deafening_blast_forced_motion_ends_when_knockback_duration_expires_while_walking() {
    // Quas 7 Deafening Blast knockback lasts 1.7 s. Walking back toward Invoker (away from the
    // push destination) must not keep `UnitView.forced` stuck in `ForcedPhase::Pushed` after the
    // knockback duration elapses.
    use dotaoss_proto::{ForcedPhase, ItemId};
    use dotaoss_testkit::{arena_east, arena_offset};

    let (mut s, [inv, lion]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    for orb in [Q, W, E, Ab::INVOKE] {
        s.hero(inv).cast(orb);
        s.advance(100.ms());
    }
    s.hero(lion).move_to(arena_offset(-1500, 0));
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(900))
        .until_damage_on(lion);
    // Control: Lion is struck, disarmed, and actively pushed right after impact.
    assert!(s.view(lion).has_effect(Ef::DEAFENING_BLAST_DISARM));
    assert_eq!(
        s.view(lion).forced.map(|f| f.phase),
        Some(ForcedPhase::Pushed)
    );
    // Well past the 1.7 s knockback duration, forced motion must have ended even while walking.
    s.advance(3.s());
    assert_eq!(s.view(lion).forced, None);
}

#[test]
fn ghost_walk_separates_invoker_from_overlapped_enemy_when_broken_and_on_expiry() {
    use dotaoss_testkit::{arena_east, dist_units};

    let (mut s, [inv, lion]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::LION).east(200),
    ])
    .passive()
    .build();

    let enter_ghost_walk_on_lion = |s: &mut TestServer| {
        for orb in [Q, Q, W, Ab::INVOKE] {
            s.hero(inv).cast(orb);
            s.advance(100.ms());
        }
        s.hero(inv)
            .cast(Ab::GHOST_WALK)
            .until_effect(inv, Ef::GHOST_WALK);
        s.observe(inv).phased.assert_true();
        s.hero(inv).move_to(arena_east(200));
        s.wait_until(3.s(), "Invoker walks directly onto Lion", |s| {
            dist_units(s.view(inv).pos, s.view(lion).pos) < 10
        });
        s.hero(inv).hold();
    };

    // 1. Breaking Ghost Walk via attack while overlapping Lion separates Invoker cleanly.
    enter_ghost_walk_on_lion(&mut s);
    s.hero(inv).attack(lion).until_hit_on(lion);
    s.hero(inv).hold();
    s.advance(100.ms());
    assert!(!s.view(inv).has_effect(Ef::GHOST_WALK));
    s.observe(inv).phased.assert_false();
    let clear_after_break = dist_units(s.view(inv).pos, s.view(lion).pos);
    assert!(
        clear_after_break >= 48,
        "Invoker stayed overlapped after breaking Ghost Walk (distance={clear_after_break}u)"
    );

    // 2. Natural Ghost Walk expiration while overlapping Lion also separates Invoker cleanly.
    s.hero(inv).refresh_hero(true, true);
    enter_ghost_walk_on_lion(&mut s);
    s.wait_for_effect_end(inv, Ef::GHOST_WALK, 55.s());
    s.advance(100.ms());
    assert!(!s.view(inv).has_effect(Ef::GHOST_WALK));
    s.observe(inv).phased.assert_false();
    let clear_after_expiry = dist_units(s.view(inv).pos, s.view(lion).pos);
    assert!(
        clear_after_expiry >= 48,
        "Invoker stayed overlapped after Ghost Walk expired (distance={clear_after_expiry}u)"
    );
}
