//! Swashbuckle (`pangolier_swashbuckle`) parity RED scenarios.

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId as Hero};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_offset};

const TICK: core::time::Duration = core::time::Duration::from_nanos(33_333_333);

/// Level 20 Pangolier with rank 4 Swashbuckle, and `foe` 300 units past the end of a 100 unit dash.
/// The dash points at the middle of the map, where the live oracle aims its slashes.
fn swashbuckle_at(foe: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(Hero::PANGOLIER)
            .level(20)
            .learn(Ab::SWASHBUCKLE, 4),
        foe.offset(-276, 289).level(20),
    ])
    .passive()
    .build()
}

fn swashbuckle(s: &mut TestServer, pangolier: SeatHandle) {
    s.hero(pangolier)
        .cast_on(Ab::SWASHBUCKLE, arena_offset(-69, 72))
        .until_cast();
}

/// The slashes are no attacks that can miss: Windrun's 100 % evasion stops none of the four.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle can be evaded"]
fn swashbuckle_slashes_through_evasion() {
    let (mut s, [pangolier, foe]) =
        swashbuckle_at(Seat::dire(Hero::WINDRUNNER).learn(Ab::WINDRUN, 4));
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Windranger's armor",
        240..=260,
    ));
}

/// Nor are they attacks to a damage block: 100 a slash meets Pudge's armor whole, where Crimson
/// Guard's block of more than 100 would leave nothing.
#[test]
#[ignore = "pv3 RED: a damage block stops the slashes of Swashbuckle"]
fn swashbuckle_slashes_through_crimson_guard() {
    let (mut s, [pangolier, foe]) =
        swashbuckle_at(Seat::dire(Hero::PUDGE).item("item_crimson_guard"));
    s.hero(foe).use_item("item_crimson_guard").until_cast();
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Pudge's armor with the Guard's",
        216..=232,
    ));
}

/// The line of the slashes is 155 units wide to either side, and an enemy's body counts: one whose
/// center is 165 off it is struck.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle pass by a body at their edge"]
fn swashbuckle_slashes_reach_a_body_at_the_edge_of_their_line() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    s.hero(foe).at(arena_offset(-395, 175));
    s.advance(200.ms());
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(1.s());
    s.observe_damage_since(mark, foe).assert_gt(0);
}

/// The damage is Swashbuckle's, and is told so.
#[test]
#[ignore = "pv3 RED: the damage of Swashbuckle is told as an attack's"]
fn swashbuckle_damage_names_swashbuckle() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SWASHBUCKLE)
        .assert_gt(0);
}

/// `attack_interval` is 0.1 s: the four slashes take three tenths of a second, not four.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle come a tick too late each"]
fn swashbuckle_slashes_every_tenth_of_a_second() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::LINA).item("item_heart"));
    swashbuckle(&mut s, pangolier);
    let mut hit_ticks = Vec::new();
    let mut mark = s.checkpoint();
    for tick in 0..24 {
        s.advance(TICK);
        if s.observe_damage_since(mark, foe).total().value() > 0 {
            hit_ticks.push(tick);
        }
        mark = s.checkpoint();
    }
    let gaps: Vec<i32> = hit_ticks.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(gaps, [3, 3, 3], "ticks between the slashes");
}

/// Pangolier is held for a while past the last slash: half a second after the cast he still is.
#[test]
#[ignore = "pv3 RED: Swashbuckle lets Pangolier go at the last slash"]
fn swashbuckle_holds_pangolier_past_the_last_slash() {
    let (mut s, [pangolier, _]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    swashbuckle(&mut s, pangolier);
    s.advance(500.ms());
    s.observe(pangolier).stunned.assert_true();
    s.advance(200.ms());
    s.observe(pangolier).stunned.assert_false();
}

/// A stun does not end Swashbuckle, in its dash or in its slashes.
#[test]
#[ignore = "pv3 RED: a stun ends Swashbuckle"]
fn swashbuckle_goes_on_while_pangolier_is_stunned() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.hero(foe).stun(pangolier, 1.s());
    s.advance(700.ms());
    s.observe(pangolier).stunned.assert_true();
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Pudge's armor",
        260..=295,
    ));
}

/// A hex does end the slashes: two of the four have fallen by then, or one.
#[test]
#[ignore = "pv3 RED: a hexed Pangolier goes on slashing"]
fn swashbuckle_slashes_end_when_pangolier_is_hexed() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    swashbuckle(&mut s, pangolier);
    s.advance(200.ms());
    s.hero(foe).control(pangolier, ControlKind::Hex, 2.s());
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_eq(0);
}
