//! The shared engine of forced motion: pushes on targets that stand, walk and act, two motions on
//! one body, and bodies latched on to a host.

use dotaoss_proto::{Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east, effect,
};

const EAST: Vec2 = arena_east(1500);
const WEST: Vec2 = arena_east(-1500);
const GUST: &str = "drow_ranger_wave_of_silence";
const LIFT: &str = "rubick_telekinesis";

fn within(radius: i32, why: &str) -> Interval<Fixed> {
    Interval::data(why, Fixed::ZERO..=Fixed::from_int(radius))
}

fn drow() -> SeatSpec {
    Seat::rad(HeroId::DROW_RANGER)
        .east(0)
        .facing(EAST)
        .level(20)
        .learn(ab(GUST), 4)
}

/// The one that is moved about, 300 east of the pusher.
fn victim(facing: Vec2) -> SeatSpec {
    Seat::dire(HeroId::AXE).east(300).facing(facing).level(20)
}

fn gust(s: &mut TestServer, drow: SeatHandle, axe: SeatHandle) {
    s.hero(drow)
        .cast_on(ab(GUST), arena_east(600))
        .until_effect(axe, effect("modifier_drowranger_wave_of_silence"));
}

/// Back to its place and at rest, with everyone's spells ready.
fn again(s: &mut TestServer, axe: SeatHandle, all: &[SeatHandle]) {
    s.dispel(axe, true, false);
    s.hero(axe).at(arena_east(300)).face_toward(EAST);
    for &seat in all {
        s.hero(seat).refresh_hero(true, true);
    }
    s.advance(500.ms());
    s.observe(axe).pos.assert_eq(arena_east(300));
}

/// Gust throws a target 300 away 450 × (900 − 300) / 900 = 300 units back, wherever it walks.
fn gust_on_a_walker(to: Vec2, facing: Vec2) -> (TestServer, SeatHandle) {
    let (mut s, [drow, axe]) = TestServer::arena([drow(), victim(facing)])
        .passive()
        .build();
    // Standing, it is carried the whole way.
    gust(&mut s, drow, axe);
    s.advance(1.s());
    s.observe(axe).pos.assert_within(
        arena_east(599),
        within(1, "300 back from where Gust met it"),
    );
    again(&mut s, axe, &[drow]);
    s.hero(axe).face_toward(facing);
    s.hero(axe).move_to(to);
    gust(&mut s, drow, axe);
    (s, axe)
}

#[test]
#[ignore = "pv3 RED: a push has no end in time and its target walks through it; live is 4.504 or 6.234 from (13788, 5000), ours at SOFT (13548.6, 5000)"]
fn a_push_carries_a_target_that_walks_against_it_as_far_as_one_that_stands() {
    let (mut s, axe) = gust_on_a_walker(arena_east(80), WEST);
    s.advance(700.ms());
    s.observe(axe).pos.assert_within(
        arena_east(540),
        within(
            9,
            "450 × (900 − 197) / 900 past 197, less up to 1.5 steps of 10.5",
        ),
    );
}

#[test]
#[ignore = "pv3 RED: the walk of a pushed target adds to the push; live is 6.015 from (13828, 5000), ours at SOFT (13903, 5000)"]
fn a_push_carries_a_target_that_walks_along_no_faster_than_one_that_stands() {
    let (mut s, axe) = gust_on_a_walker(arena_east(1500), EAST);
    s.advance(300.ms());
    s.observe(axe).pos.assert_within(
        arena_east(580),
        within(
            12,
            "9 steps of 16.6 past 426, or past a walked step of 10.5 more (live 8.67u at 1x)",
        ),
    );
}

#[test]
#[ignore = "pv3 RED: the time of the push is drawn between its least and its most and not cut at its least; live is 0.5 from (13697, 5000), ours at SOFT (13690.33, 5000)"]
fn gust_pushes_for_the_share_of_its_duration_that_it_pushes_of_its_distance() {
    let (mut s, [drow, axe]) = TestServer::arena([drow(), victim(EAST)]).passive().build();
    gust(&mut s, drow, axe);
    s.advance(300.ms());
    // 300 units over 0.9 s × 2/3 = 18 ticks: 9 of them have passed.
    s.observe(axe)
        .pos
        .assert_within(arena_east(449), within(4, "half of 299 past 300"));
}

#[test]
#[ignore = "pv3 RED: a push goes on from where a swap took its target; live stays 0 from (14148, 5000), ours is drawn to SOFT (13847, 5000)"]
fn a_swap_ends_the_push_its_target_is_under() {
    let swap = "vengefulspirit_nether_swap";
    let (mut s, [drow, venge, axe]) = TestServer::arena([
        drow(),
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .east(900)
            .facing(WEST)
            .level(20)
            .learn(ab(swap), 1),
        victim(EAST),
    ])
    .passive()
    .build();
    // A target that nothing moves takes the very place of the one it changes with.
    s.hero(venge).cast_on(ab(swap), axe).until_cast();
    s.advance(1.s());
    s.observe(axe).pos.assert_eq(arena_east(900));
    s.hero(axe).at(arena_east(1300));
    s.hero(venge).at(arena_east(900)).face_toward(WEST);
    again(&mut s, axe, &[drow, venge]);
    gust(&mut s, drow, axe);
    s.hero(venge).cast_on(ab(swap), axe).until_cast();
    s.advance(1.s());
    s.observe(axe).pos.assert_eq(arena_east(900));
}

/// Rubick lifts Axe and a Lion pushes him while he is in the air.
fn lifted_and_forced(force: bool) -> (TestServer, SeatHandle) {
    let (mut s, [rubick, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(LIFT), 4),
        Seat::rad(HeroId::LION)
            .east(-200)
            .facing(EAST)
            .level(20)
            .item(ItemId::FORCE_STAFF),
        victim(EAST),
    ])
    .passive()
    .build();
    s.hero(rubick).cast_on(ab(LIFT), axe).until_cast();
    s.advance(500.ms());
    if force {
        s.hero(lion)
            .use_item_on(ItemId::FORCE_STAFF, axe)
            .until_cast();
    }
    s.advance(600.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(axe)
        .pos
        .assert_eq(arena_east(if force { 900 } else { 300 }));
    (s, axe)
}

#[test]
fn a_lifted_hero_comes_down_where_it_was_lifted() {
    let (mut s, axe) = lifted_and_forced(false);
    s.advance(2.s());
    s.observe(axe).stunned.assert_false();
    s.observe(axe).pos.assert_eq(arena_east(300));
}

#[test]
#[ignore = "pv3 RED: a lift sets its target down where it took it up; live is 0 from (14148, 5000), ours at SOFT (13548, 5000)"]
fn a_lifted_hero_that_is_pushed_comes_down_where_the_push_took_it() {
    let (mut s, axe) = lifted_and_forced(true);
    s.advance(2.s());
    s.observe(axe).stunned.assert_false();
    s.observe(axe).pos.assert_eq(arena_east(900));
}

#[test]
#[ignore = "pv3 RED: a toss sets its target down where it was aimed; live is 0 from (14148, 5000), ours at SOFT (13564.23, 5000)"]
fn a_tossed_hero_that_is_pushed_comes_down_where_the_push_took_it() {
    let toss = "tiny_toss";
    let (mut s, [tiny, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .east(120)
            .facing(EAST)
            .level(20)
            .learn(ab(toss), 4),
        Seat::rad(HeroId::LION)
            .east(-300)
            .facing(EAST)
            .level(20)
            .item(ItemId::FORCE_STAFF),
        victim(EAST),
    ])
    .passive()
    .build();
    // Thrown at his own feet, he comes down where he stood.
    s.hero(tiny).cast_on(ab(toss), axe).until_cast();
    s.advance(2.s());
    s.observe(axe).pos.assert_eq(arena_east(300));
    again(&mut s, axe, &[tiny, lion]);
    s.hero(tiny).cast_on(ab(toss), axe).until_cast();
    s.advance(200.ms());
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.advance(2.s());
    s.observe(axe).pos.assert_eq(arena_east(900));
}

#[test]
#[ignore = "pv3 RED: a push gives way to the vacuum it is given in; live is 6.667 or 15 from (14133, 5000), ours at SOFT (13398, 5000)"]
fn force_staff_takes_a_hero_out_of_a_vacuum() {
    let vacuum = "dark_seer_vacuum";
    let (mut s, [seer, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(vacuum), 4),
        Seat::rad(HeroId::LION)
            .east(-200)
            .facing(EAST)
            .level(20)
            .item(ItemId::FORCE_STAFF),
        victim(EAST),
    ])
    .passive()
    .build();
    // Alone, the vacuum draws him to its middle.
    s.hero(seer)
        .cast_on(ab(vacuum), arena_east(150))
        .until_cast();
    s.advance(1.s());
    s.observe(axe)
        .pos
        .assert_within(arena_east(150), within(1, "the middle of the vacuum"));
    again(&mut s, axe, &[seer, lion]);
    s.hero(seer)
        .cast_on(ab(vacuum), arena_east(150))
        .until_cast();
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.advance(1.s());
    s.observe(axe).pos.assert_within(
        arena_east(885),
        within(25, "600 on from where Force Staff took him"),
    );
}

#[test]
#[ignore = "pv3 RED: a second push is lost on a target that one carries; live is 24.444 or 41.056 from (14055, 5000), ours at the end of the first, SOFT (13847, 5000)"]
fn flamebreak_throws_a_hero_that_gust_is_pushing() {
    let flamebreak = "batrider_flamebreak";
    let (mut s, [drow, bat, axe]) = TestServer::arena([
        drow(),
        Seat::rad(HeroId::BATRIDER)
            .east(700)
            .facing(WEST)
            .level(20)
            .learn(ab(flamebreak), 4),
        victim(EAST),
    ])
    .passive()
    .build();
    // Alone, the blast 100 west of him throws him 250 east.
    s.hero(bat)
        .cast_on(ab(flamebreak), arena_east(200))
        .until_cast();
    s.advance(2.s());
    s.observe(axe)
        .pos
        .assert_within(arena_east(550), within(1, "250 on from where he stood"));
    again(&mut s, axe, &[drow, bat]);
    // Gust alone would leave him at 599.
    gust(&mut s, drow, axe);
    s.hero(bat)
        .cast_on(ab(flamebreak), arena_east(400))
        .until_cast();
    s.advance(2.s());
    s.observe(axe).pos.assert_within(
        arena_east(807),
        within(
            42,
            "250 on from 13 to 18 steps of 16.6 into Gust's push of 18",
        ),
    );
}

#[test]
#[ignore = "pv3 RED: a latched beetle has a body that shoves its host; live stays 0 from (13548, 5000), ours is at SOFT (13424, 5000), (13304, 5000) and (13241, 5000)"]
fn a_host_that_a_beetle_latches_on_to_stays_where_it_stands() {
    let swarm = "weaver_the_swarm";
    let (mut s, [weaver, axe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(swarm), 4),
        victim(EAST),
    ])
    .passive()
    .build();
    s.observe(axe).pos.assert_eq(arena_east(300));
    s.hero(weaver)
        .cast_on(ab(swarm), arena_east(600))
        .until_effect(axe, effect("modifier_weaver_swarm_debuff"));
    for _ in 0..3 {
        s.advance(1.s());
        s.observe(axe)
            .has_effect(effect("modifier_weaver_swarm_debuff"))
            .assert_true();
        s.observe(axe).pos.assert_eq(arena_east(300));
    }
}

#[test]
fn a_host_that_an_ink_creature_latches_on_to_stays_where_it_stands() {
    let ink = "grimstroke_ink_creature";
    let (mut s, [grim, axe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(ink), 4),
        victim(EAST),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(ab(ink), axe)
        .until_effect(axe, effect("modifier_grimstroke_ink_creature_debuff"));
    for _ in 0..3 {
        s.advance(1.s());
        s.observe(axe).pos.assert_eq(arena_east(300));
    }
}

#[test]
#[ignore = "pv3 RED: a root ends a tick early; live is 0 from (13697.5, 5000), ours a step ahead at SOFT (13708, 5000)"]
fn a_rooted_hero_walks_on_from_the_tick_its_root_ends() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(0)
            .facing(EAST)
            .level(20)
            .item("item_rod_of_atos"),
        Seat::dire(HeroId::AXE).east(250).facing(EAST).level(20),
    ])
    .passive()
    .build();
    s.hero(axe).move_to(arena_east(1600));
    s.advance(300.ms());
    s.hero(lion)
        .use_item_on("item_rod_of_atos", axe)
        .until_cast();
    s.advance(500.ms());
    // Caught 17 or 18 steps of 10.5 from where it set out.
    s.observe(axe).rooted.assert_true();
    s.observe(axe).pos.assert_within(
        arena_east(434),
        within(6, "17 or 18 steps of 10.5 past 250"),
    );
    s.advance(1750.ms());
    s.observe(axe).pos.assert_within(
        Vec2 {
            x: arena_east(449).x + Fixed::from_ratio(1, 2),
            y: arena_east(0).y,
        },
        Interval::data("2 steps of 10.5 past 428.5", Fixed::ZERO..=Fixed::ONE),
    );
}

/// Gust silences and pushes Lina without disarming or stunning her: ordered to attack as Gust
/// hits while already facing Drow, Lina begins her swing during the push and lands her blow by
/// +1.0s on both live Dota 7029 (tick 27 = 900ms, 63..66 dmg) and DotaOSS.
#[test]
fn a_hero_that_a_push_carries_can_swing_during_gust() {
    let (mut s, [drow, lina]) = TestServer::arena([
        drow(),
        Seat::dire(HeroId::LINA).east(300).facing(WEST).level(20),
    ])
    .passive()
    .build();
    gust(&mut s, drow, lina);
    s.hero(lina).attack(drow);
    s.advance(1.s());
    s.observe(lina)
        .pos
        .assert_within(arena_east(599), within(1, "the end of the push"));
    s.observe_damage(drow).by_attack().assert_in(Interval::data(
        "one blow of a level 20 Lina on a level 20 Drow Ranger lands during/just after Gust",
        55..=75,
    ));
}

#[test]
#[ignore = "pv3 RED: a push cuts every cast point; live casts (cooldown act 6.6), ours never does (SOFT 0)"]
fn a_hero_that_a_push_carries_casts_all_the_same() {
    let (stun, blast) = ("lina_light_strike_array", "invoker_deafening_blast");
    let (mut s, [invoker, lina]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .east(0)
            .facing(EAST)
            .level(25)
            .learn(ab("invoker_quas"), 7)
            .learn(ab("invoker_wex"), 7)
            .learn(ab("invoker_exort"), 7),
        Seat::dire(HeroId::LINA)
            .east(400)
            .facing(WEST)
            .level(25)
            .learn(ab(stun), 4),
    ])
    .passive()
    .build();
    for orb in ["invoker_quas", "invoker_wex", "invoker_exort"] {
        s.hero(invoker).cast(ab(orb));
        s.advance(100.ms());
    }
    s.hero(invoker).cast(ab("invoker_invoke")).until_cast();
    s.advance(200.ms());
    s.hero(invoker)
        .cast_on(ab(blast), arena_east(600))
        .until_effect(lina, effect("modifier_invoker_deafening_blast_disarm"));
    s.hero(lina).cast_on(ab(stun), arena_east(0));
    s.advance(1.s());
    // Still on her way, with 7 s of cooldown begun after a turn and a 0.45 s cast point.
    s.observe(lina).disarmed.assert_true();
    s.observe(lina)
        .pos
        .assert_outside(arena_east(400), Fixed::from_int(150));
    s.observe(lina)
        .ability(ab(stun))
        .cooldown
        .assert_in(Interval::data(
            "7 s begun some 0.5 s into the push",
            6.3.s()..=6.8.s(),
        ));
}
