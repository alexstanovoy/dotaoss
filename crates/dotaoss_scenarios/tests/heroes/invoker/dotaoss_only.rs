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

/// The orbs a client is told of, in the order of the buff bar.
fn told_orbs(s: &TestServer, invoker: SeatHandle) -> Vec<Ef> {
    let orbs = ORBS.map(effect);
    let view = s.view(invoker);
    let rows = view.effects.iter().map(|row| row.id);
    rows.filter(|id| orbs.contains(id)).collect()
}

const ORBS: [&str; 3] = [
    "modifier_invoker_quas_instance",
    "modifier_invoker_wex_instance",
    "modifier_invoker_exort_instance",
];

#[test]
#[ignore = "pv3 RED: Invoker is told one row of each orb he has learned, not of the three he holds (live: QQQ, then QQE; dotaoss: QWE both times)"]
fn invoker_is_told_one_row_for_each_orb_he_holds_oldest_first() {
    // Live he wears a `..._instance` for each of the three, and the oldest goes as a fourth
    // comes: Quas Quas Quas, then Quas Quas Exort. dotaoss tells Quas, Wex, Exort throughout.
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
        [vec![quas, quas, quas], vec![quas, quas, exort]]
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
