//! The shared engine of forced motion: pushes on targets that stand, walk and act, two motions on
//! one body, and bodies latched on to a host.

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::{Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east, arena_offset, effect,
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
fn a_lifted_hero_that_is_pushed_comes_down_where_the_push_took_it() {
    let (mut s, axe) = lifted_and_forced(true);
    s.advance(2.s());
    s.observe(axe).stunned.assert_false();
    s.observe(axe).pos.assert_eq(arena_east(900));
}

#[test]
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
fn blink_during_force_staff_preserves_remaining_push() {
    let (mut s, [sven]) = TestServer::arena([Seat::rad(HeroId::SVEN)
        .east(0)
        .facing(EAST)
        .level(20)
        .item(ItemId::FORCE_STAFF)
        .item("item_blink")])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sven)
        .use_item_on(ItemId::FORCE_STAFF, sven)
        .until_cast();
    s.advance(200.ms());
    let mid = s.view(sven).pos;
    // Blink further east mid-push (already facing east -> 0 turn delay); Force Staff's remaining
    // eastward push must continue from the blinked spot rather than cancelling on Blink.
    let blink_to = Vec2::from_ints(mid.x.to_int() + 200, mid.y.to_int());
    s.hero(sven)
        .use_item_on("item_blink", blink_to)
        .until_cast();
    s.advance(800.ms());
    let end = s.view(sven).pos;
    assert!(
        end.x.to_int() > blink_to.x.to_int() + 250,
        "Blink during Force Staff must preserve remaining push (mid={mid:?}, blink_to={blink_to:?}, end={end:?})"
    );
}

#[test]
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

#[test]
fn group_pulls_separate_multiple_victims_into_distinct_non_overlapping_spots() {
    use dotaoss_testkit::arena_offset;

    let assert_separated = |label: &str, positions: [Vec2; 3]| {
        let min_sep = Fixed::from_int(48);
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            assert!(
                !positions[i].within(positions[j], min_sep),
                "{label}: victims {i} and {j} overlap at {:?} vs {:?}",
                positions[i],
                positions[j]
            );
        }
    };

    // Dark Seer Vacuum pulling 3 enemy heroes to one point.
    {
        let (mut s, [ds, axe, sven, lina]) = TestServer::arena([
            Seat::rad(HeroId::DARK_SEER)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("dark_seer_vacuum"), 4),
            Seat::dire(HeroId::AXE).at(arena_offset(200, 120)).level(20),
            Seat::dire(HeroId::SVEN)
                .at(arena_offset(320, -120))
                .level(20),
            Seat::dire(HeroId::LINA).at(arena_offset(420, 40)).level(20),
        ])
        .passive()
        .build();
        let center = arena_east(300);
        s.hero(ds)
            .cast_on(ab("dark_seer_vacuum"), center)
            .until_cast();
        s.advance(1.s());
        let landed = [s.view(axe).pos, s.view(sven).pos, s.view(lina).pos];
        for (idx, pos) in landed.iter().enumerate() {
            assert!(
                pos.within(center, Fixed::from_int(150)),
                "Vacuum victim {idx} did not reach pull zone: {pos:?} vs {center:?}"
            );
        }
        assert_separated("Vacuum at +1s", landed);
        s.advance(5.s());
        let later = [s.view(axe).pos, s.view(sven).pos, s.view(lina).pos];
        assert_separated("Vacuum at +6s", later);
    }

    // Magnus Reverse Polarity pulling 3 enemy heroes to one point in front of Magnus.
    {
        let (mut s, [mag, axe, sven, lina]) = TestServer::arena([
            Seat::rad(HeroId::MAGNATAUR)
                .east(0)
                .facing(EAST)
                .level(20)
                .learn(ab("magnataur_reverse_polarity"), 3),
            Seat::dire(HeroId::AXE).at(arena_offset(180, 150)).level(20),
            Seat::dire(HeroId::SVEN)
                .at(arena_offset(-160, 120))
                .level(20),
            Seat::dire(HeroId::LINA)
                .at(arena_offset(120, -180))
                .level(20),
        ])
        .passive()
        .build();
        let pull_spot = arena_east(150);
        s.hero(mag)
            .cast(ab("magnataur_reverse_polarity"))
            .until_cast();
        s.advance(500.ms());
        let landed = [s.view(axe).pos, s.view(sven).pos, s.view(lina).pos];
        for (idx, pos) in landed.iter().enumerate() {
            assert!(
                pos.within(pull_spot, Fixed::from_int(150)),
                "Reverse Polarity victim {idx} did not reach pull spot: {pos:?} vs {pull_spot:?}"
            );
        }
        assert_separated("Reverse Polarity at +0.5s", landed);
        s.advance(5.s());
        let later = [s.view(axe).pos, s.view(sven).pos, s.view(lina).pos];
        assert_separated("Reverse Polarity at +5.5s", later);
    }
}

fn assert_all_separated(label: &str, positions: &[Vec2]) {
    let min_sep = Fixed::from_int(48);
    for i in 0..positions.len() {
        for j in (i + 1)..positions.len() {
            assert!(
                !positions[i].within(positions[j], min_sep),
                "{label}: units {i} and {j} overlap at {:?} vs {:?}",
                positions[i],
                positions[j]
            );
        }
    }
}

#[test]
fn ball_lightning_separates_from_standing_hero_after_landing() {
    let (mut s, [storm, axe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("storm_spirit_ball_lightning"), 3),
        Seat::dire(HeroId::AXE).east(700).level(20),
    ])
    .passive()
    .build();
    s.hero(storm)
        .cast_on(ab("storm_spirit_ball_lightning"), arena_east(700))
        .until_cast();
    s.advance(1.5.s());
    assert_all_separated(
        "Ball Lightning at +1.5s",
        &[s.view(storm).pos, s.view(axe).pos],
    );
    s.advance(1.5.s());
    assert_all_separated(
        "Ball Lightning at +3.0s",
        &[s.view(storm).pos, s.view(axe).pos],
    );
}

#[test]
fn mirana_leap_separates_from_standing_hero_after_landing() {
    let (mut s, [mirana, axe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("mirana_leap"), 4),
        Seat::dire(HeroId::AXE).east(650).level(20),
    ])
    .passive()
    .build();
    s.hero(mirana).cast(ab("mirana_leap")).until_cast();
    s.advance(1.5.s());
    assert_all_separated(
        "Mirana Leap at +1.5s",
        &[s.view(mirana).pos, s.view(axe).pos],
    );
    s.advance(1.5.s());
    assert_all_separated(
        "Mirana Leap at +3.0s",
        &[s.view(mirana).pos, s.view(axe).pos],
    );
}

#[test]
fn rubick_telekinesis_separates_victim_from_standing_hero_after_landing() {
    let (mut s, [rubick, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab(LIFT), 4),
        Seat::dire(HeroId::SVEN).east(200).level(20),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ])
    .passive()
    .build();
    s.hero(rubick)
        .cast_on(ab(LIFT), sven)
        .until_effect(sven, effect("modifier_rubick_telekinesis"));
    s.wait_until(300.ms(), "rubick_telekinesis_land on bar", |s| {
        s.view(rubick)
            .abilities
            .iter()
            .any(|a| a.id == ab("rubick_telekinesis_land"))
    });
    s.hero(rubick)
        .cast_on(ab("rubick_telekinesis_land"), arena_east(300))
        .until_cast();
    s.advance(3.s());
    assert_all_separated("Telekinesis at +3.0s", &[s.view(sven).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated("Telekinesis at +4.5s", &[s.view(sven).pos, s.view(axe).pos]);
}

#[test]
fn tusk_snowball_separates_caster_ally_and_target_after_impact() {
    let (mut s, [tusk, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("tusk_snowball"), 4),
        Seat::rad(HeroId::SVEN).east(100).level(20),
        Seat::dire(HeroId::AXE).east(400).level(20),
    ])
    .passive()
    .build();
    s.hero(tusk)
        .cast_on(ab("tusk_snowball"), axe)
        .until_effect(tusk, effect("modifier_tusk_snowball_movement"));
    let _ = s.hero(tusk).attack(ally);
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_true();
    s.hero(tusk)
        .cast(ab("tusk_launch_snowball"))
        .until_damage_on(axe);
    s.advance(1.5.s());
    assert_all_separated(
        "Snowball with ally at +1.5s",
        &[s.view(tusk).pos, s.view(ally).pos, s.view(axe).pos],
    );
    s.advance(1.5.s());
    assert_all_separated(
        "Snowball with ally at +3.0s",
        &[s.view(tusk).pos, s.view(ally).pos, s.view(axe).pos],
    );
}

#[test]
fn spirit_lance_illusion_separates_from_target_after_spawning() {
    use dotaoss_proto::UnitKind;

    let (mut s, [pl, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("phantom_lancer_spirit_lance"), 4),
        Seat::dire(HeroId::AXE).east(400).level(20),
    ])
    .passive()
    .build();
    s.hero(pl)
        .cast_on(ab("phantom_lancer_spirit_lance"), axe)
        .until_damage_on(axe);
    s.advance(1.5.s());
    let lance_illusions = |s: &TestServer| -> Vec<Vec2> {
        s.view_of(pl)
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Hero && u.is_illusion && u.hp > 0)
            .map(|u| u.pos)
            .collect()
    };
    let mut spots = lance_illusions(&s);
    assert!(
        !spots.is_empty(),
        "Spirit Lance did not spawn a live illusion"
    );
    spots.push(s.view(axe).pos);
    assert_all_separated("Spirit Lance at +1.5s", &spots);
    s.advance(1.5.s());
    let mut later = lance_illusions(&s);
    assert!(
        !later.is_empty(),
        "Spirit Lance illusion disappeared too early"
    );
    later.push(s.view(axe).pos);
    assert_all_separated("Spirit Lance at +3.0s", &later);
}

#[test]
fn terrorblade_conjure_image_illusions_spawn_on_distinct_spots() {
    use dotaoss_proto::UnitKind;

    let (mut s, [tb, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("terrorblade_conjure_image"), 4),
        Seat::dire(HeroId::AXE).east(900).level(20),
    ])
    .passive()
    .build();
    for _ in 0..3 {
        s.hero(tb).refresh_hero(true, true);
        s.hero(tb)
            .cast(ab("terrorblade_conjure_image"))
            .until_cast();
        s.advance(200.ms());
    }
    let tb_bodies = |s: &TestServer| -> Vec<Vec2> {
        s.view_of(tb)
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Hero && u.hp > 0 && u.team == s.view(tb).team)
            .map(|u| u.pos)
            .collect()
    };
    s.advance(1.5.s());
    let bodies = tb_bodies(&s);
    assert_eq!(bodies.len(), 4, "expected TB + 3 Conjure Image illusions");
    assert_all_separated("3x Conjure Image at +1.5s", &bodies);
    s.advance(1.5.s());
    let later = tb_bodies(&s);
    assert_eq!(later.len(), 4, "expected TB + 3 Conjure Image illusions");
    assert_all_separated("3x Conjure Image at +3.0s", &later);
}

#[test]
fn will_o_wisp_separates_pulled_heroes_after_pulse_and_expiry() {
    use dotaoss_testkit::arena_offset;

    let (mut s, [kotl, axe, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("keeper_of_the_light_spirit_form"), 3)
            .scepter(),
        Seat::dire(HeroId::AXE).at(arena_offset(300, 120)).level(20),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(400, -120))
            .level(20),
        Seat::dire(HeroId::LINA).at(arena_offset(500, 60)).level(20),
    ])
    .passive()
    .build();
    s.hero(kotl)
        .cast_on(ab("keeper_of_the_light_will_o_wisp"), arena_east(400))
        .until_cast();
    s.advance(3.s());
    assert_all_separated(
        "Will-O-Wisp after pulse",
        &[s.view(axe).pos, s.view(sven).pos, s.view(lina).pos],
    );
    s.advance(12.s());
    assert_all_separated(
        "Will-O-Wisp after expiry",
        &[s.view(axe).pos, s.view(sven).pos, s.view(lina).pos],
    );
}

#[test]
fn pulverize_separates_victim_from_primal_beast_after_ending() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [pb, axe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("primal_beast_pulverize"), 3),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(pb)
        .cast_on(ab("primal_beast_pulverize"), axe)
        .until_effect(axe, Ef::PULVERIZE_TARGET);
    s.advance(4.s());
    s.observe(axe).alive.assert_true();
    s.observe(axe)
        .has_effect(Ef::PULVERIZE_TARGET)
        .assert_false();
    assert_all_separated("Pulverize after end", &[s.view(pb).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Pulverize +1.5s after end",
        &[s.view(pb).pos, s.view(axe).pos],
    );
}

#[test]
fn aegis_revival_separates_from_enemy_standing_on_corpse() {
    use dotaoss_proto::DamageKind;

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(0).level(20).item("item_aegis"),
        Seat::dire(HeroId::AXE).east(200).level(20),
    ])
    .passive()
    .build();
    s.hero(axe).hit(sven, 50_000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(sven).alive.assert_false();
    s.hero(axe).at(arena_east(0)).hold();
    s.advance(5.5.s());
    s.observe(sven).alive.assert_true();
    s.observe(axe).pos.assert_eq(arena_east(0));
    assert_all_separated("Aegis revival", &[s.view(sven).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated("Aegis revival +1.5s", &[s.view(sven).pos, s.view(axe).pos]);
}

#[test]
fn wraith_king_reincarnation_separates_from_enemy_standing_on_corpse() {
    use dotaoss_proto::DamageKind;

    let (mut s, [wk, axe]) = TestServer::arena([
        Seat::rad(HeroId::WRAITH_KING)
            .east(0)
            .level(20)
            .learn(ab("skeleton_king_reincarnation"), 3),
        Seat::dire(HeroId::AXE).east(200).level(20),
    ])
    .passive()
    .build();
    s.hero(axe).hit(wk, 50_000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(wk).alive.assert_false();
    s.hero(axe).at(arena_east(0)).hold();
    s.advance(3.5.s());
    s.observe(wk).alive.assert_true();
    s.observe(axe).pos.assert_eq(arena_east(0));
    assert_all_separated("Reincarnation", &[s.view(wk).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated("Reincarnation +1.5s", &[s.view(wk).pos, s.view(axe).pos]);
}

#[test]
fn mud_golem_death_shards_spawn_on_distinct_spots() {
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::{DamageKind, EntityId};

    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).level(20),
        Seat::dire(HeroId::SVEN).east(1200).level(20),
    ])
    .with_spectator()
    .passive()
    .at_game_time(0)
    .build();
    let (golem, home) = s.spawn_isolated_camp_neutral(axe, NeutralKind::MudGolem);
    let before: Vec<EntityId> = s
        .full_view()
        .neutral_creeps(NeutralKind::MudGolemSplit)
        .map(|u| u.id)
        .collect();
    s.hero(axe).at(home + Vec2::from_ints(110, 0)).stop();
    s.hero(axe).damage_on(golem, 1000, DamageKind::Pure);
    s.wait_until(1.s(), "two Mud Golem shards spawn", |s| {
        s.full_view()
            .neutral_creeps(NeutralKind::MudGolemSplit)
            .filter(|u| !before.contains(&u.id))
            .count()
            == 2
    });
    let shard_pos = |s: &TestServer| -> Vec<Vec2> {
        s.full_view()
            .neutral_creeps(NeutralKind::MudGolemSplit)
            .filter(|u| !before.contains(&u.id) && u.hp > 0)
            .map(|u| u.pos)
            .collect()
    };
    s.hero(axe).at(arena_east(0)).hold();
    let spots = shard_pos(&s);
    assert_eq!(spots.len(), 2, "expected 2 live Mud Golem shards");
    assert_all_separated("Mud Golem shards on spawn", &spots);
    s.advance(2.s());
    let later = shard_pos(&s);
    assert_eq!(later.len(), 2, "expected 2 live Mud Golem shards after 2s");
    assert_all_separated("Mud Golem shards +2.0s", &later);
}

#[test]
fn time_walk_separates_from_enemy_occupying_destination_mid_dash() {
    let (mut s, [fv, axe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("faceless_void_time_walk"), 4),
        Seat::dire(HeroId::AXE)
            .east(900)
            .level(20)
            .item("item_blink"),
    ])
    .passive()
    .build();
    let dest = arena_east(600);
    s.hero(fv)
        .cast_on(ab("faceless_void_time_walk"), dest)
        .until_effect(fv, effect("modifier_faceless_void_time_walk"));
    s.hero(axe).use_item_on("item_blink", dest).until_cast();
    s.advance(1.s());
    s.observe(fv)
        .has_effect(effect("modifier_faceless_void_time_walk"))
        .assert_false();
    s.observe(axe).pos.assert_eq(dest);
    assert_all_separated("Time Walk landing", &[s.view(fv).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Time Walk landing +1.5s",
        &[s.view(fv).pos, s.view(axe).pos],
    );
}

#[test]
fn riki_tricks_of_the_trade_separates_from_standing_enemy_after_ending() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    let (mut s, [riki, axe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(200))
        .until_effect(riki, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);
    s.advance(3.s());
    s.observe(riki)
        .has_effect(Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE)
        .assert_false();
    s.observe(axe).pos.assert_eq(arena_east(200));
    assert_all_separated("Tricks on enemy", &[s.view(riki).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Tricks on enemy +1.5s",
        &[s.view(riki).pos, s.view(axe).pos],
    );
}

#[test]
fn riki_tricks_of_the_trade_inside_ally_separates_after_ending() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    let (mut s, [riki, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(200).level(20),
        Seat::dire(HeroId::AXE).east(900).level(20),
    ])
    .passive()
    .build();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, sven)
        .until_effect(sven, Ef::RIKI_TRICKS_OF_THE_TRADE_ALLY);
    s.advance(4.s());
    s.observe(riki)
        .has_effect(Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE)
        .assert_false();
    s.observe(sven).pos.assert_eq(arena_east(200));
    assert_all_separated("Tricks inside ally", &[s.view(riki).pos, s.view(sven).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Tricks inside ally +1.5s",
        &[s.view(riki).pos, s.view(sven).pos],
    );
}

#[test]
fn snapfire_gobble_up_expiry_separates_released_ally_from_snapfire() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    let (mut s, [snap, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .east(0)
            .facing(EAST)
            .level(18)
            .learn(Ab::MORTIMER_KISSES, 3)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(120).level(18),
        Seat::dire(HeroId::AXE).east(900).level(18),
    ])
    .passive()
    .build();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, sven)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.advance(3.5.s());
    s.observe(snap)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY)
        .assert_false();
    s.observe(sven)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_UNIT)
        .assert_false();
    s.observe(snap).pos.assert_eq(arena_east(0));
    assert_all_separated("Gobble Up expiry", &[s.view(snap).pos, s.view(sven).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Gobble Up expiry +1.5s",
        &[s.view(snap).pos, s.view(sven).pos],
    );
}

#[test]
fn snapfire_spit_creep_onto_enemy_separates_released_ally_from_enemy() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    let (mut s, [snap, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .east(0)
            .facing(EAST)
            .level(18)
            .learn(Ab::MORTIMER_KISSES, 3)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(120).level(18),
        Seat::dire(HeroId::AXE)
            .east(700)
            .level(18)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, sven)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_damage_on(axe);
    s.advance(500.ms());
    s.observe(sven)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_UNIT)
        .assert_false();
    s.observe(axe).pos.assert_eq(arena_east(700));
    assert_all_separated("Spit Creep landing", &[s.view(sven).pos, s.view(axe).pos]);
    s.advance(1.5.s());
    assert_all_separated(
        "Spit Creep landing +1.5s",
        &[s.view(sven).pos, s.view(axe).pos],
    );
}

#[test]
fn bex_eldritch_grasp_separates_two_enemies_pulled_in_one_line() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    let (mut s, [bex, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4),
        Seat::dire(HeroId::AXE)
            .east(330)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_effect(axe, Ef::BEX_ELDRITCH_GRASP_LATCH);
    s.advance(4.5.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_PULL)
        .assert_false();
    s.observe(sven)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_PULL)
        .assert_false();
    assert_all_separated(
        "Eldritch Grasp pull",
        &[s.view(bex).pos, s.view(axe).pos, s.view(sven).pos],
    );
    s.advance(1.5.s());
    assert_all_separated(
        "Eldritch Grasp pull +1.5s",
        &[s.view(bex).pos, s.view(axe).pos, s.view(sven).pos],
    );
}

#[test]
#[ignore = "pv3 RED: Blink leaves the push of a Force Staff running"]
fn blink_dagger_ends_the_push_of_a_force_staff() {
    let (mut s, [sven]) = TestServer::arena([Seat::rad(HeroId::SVEN)
        .facing(arena_east(2000))
        .level(20)
        .item("item_force_staff")
        .item("item_blink")])
    .passive()
    .build();
    s.advance(500.ms());
    s.hero(sven)
        .use_item_on("item_force_staff", sven)
        .until_cast();
    s.advance(200.ms());
    s.hero(sven)
        .use_item_on("item_blink", arena_east(500))
        .until_cast();
    s.advance(1.s());
    s.observe(sven).pos.assert_eq(arena_east(500));
}

#[test]
#[ignore = "pv3 RED: A blink spell leaves the push of an ally's Force Staff running"]
fn queen_of_pains_blink_ends_the_push_of_an_allys_force_staff() {
    let (mut s, [queen, lina]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .facing(arena_east(2000))
            .level(20)
            .learn(Ab::QOP_BLINK, 4),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(20)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    s.advance(500.ms());
    s.hero(lina)
        .use_item_on("item_force_staff", queen)
        .until_cast();
    s.hero(queen)
        .cast_on(Ab::QOP_BLINK, arena_east(800))
        .until_cast();
    s.advance(1.s());
    s.observe(queen).pos.assert_eq(arena_east(800));
}

#[test]
#[ignore = "pv3 RED: The push of a Force Staff goes on after Return"]
fn kunkkas_return_ends_the_push_of_a_force_staff() {
    let (mut s, [kunkka, lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(20)
            .learn(Ab::X_MARKS_THE_SPOT, 4),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(20)
            .item("item_force_staff"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .item("item_heart")
            .facing(arena_east(2000)),
    ])
    .passive()
    .build();
    s.hero(lina).refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, sven)
        .until_cast();
    s.advance(300.ms());
    s.hero(lina)
        .use_item_on("item_force_staff", sven)
        .until_cast();
    s.advance(133.ms());
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.advance(1.s());
    s.observe(sven).pos.assert_eq(arena_east(400));
}

#[test]
#[ignore = "pv3 RED: The push of a Force Staff goes on after Blink Strike"]
fn blink_strike_ends_the_push_of_an_allys_force_staff() {
    let (mut s, [riki, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(20)
            .learn(Ab::BLINK_STRIKE, 4)
            .facing(arena_east(2000)),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(20)
            .item("item_force_staff"),
        Seat::dire(HeroId::AXE)
            .east(600)
            .level(20)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(lina).refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, axe);
    s.advance(133.ms());
    s.hero(lina)
        .use_item_on("item_force_staff", riki)
        .until_cast();
    s.advance(1.5.s());
    s.observe(riki).pos.assert_within(
        arena_east(600),
        Interval::data("beside Axe", Fixed::ZERO..=Fixed::from_int(80)),
    );
}

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
#[ignore = "pv3 RED: A Force Staff cannot take a hero off the Spear of Mars"]
fn force_staff_takes_a_hero_off_the_spear_of_mars() {
    let (mut s, [mars, foe, friend]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(18).learn(Ab::MARS_SPEAR, 4),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(20)
            .facing(arena_offset(200, 900)),
        Seat::dire(HeroId::LINA)
            .offset(500, 450)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.advance(400.ms());
    // Control: he is on the spear.
    s.observe(foe).stunned.assert_true();
    s.hero(friend)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(1.s());
    // 1200 is where the spear would have set him down.
    s.observe(foe).pos.assert_outside(arena_east(1200), fx(400));
}

#[test]
#[ignore = "pv3 RED: A Force Staff cannot take a hero off Magnus's Skewer"]
fn force_staff_takes_a_hero_off_skewer_and_skewer_hurts_him_there() {
    let (mut s, [magnus, foe, friend]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-400)
            .level(20)
            .learn(Ab::SKEWER, 4),
        Seat::dire(HeroId::PUDGE)
            .east(-200)
            .level(25)
            .facing(arena_offset(-200, 900)),
        Seat::dire(HeroId::LINA)
            .offset(100, 450)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(500, 0))
        .until_cast();
    s.advance(300.ms());
    // Control: he is on the tusk.
    s.observe(foe).stunned.assert_true();
    s.hero(friend)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(200.ms());
    // Magnus is still rushing, the hero is free, hurt and slowed.
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SKEWER)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Horn Toss lands its victim behind Magnus whatever else moves him"]
fn force_staff_takes_a_hero_out_of_horn_toss() {
    let (mut s, [magnus, foe, friend]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(18)
            .scepter()
            .facing(arena_east(500)),
        Seat::dire(HeroId::PUDGE).east(200).level(20),
        Seat::dire(HeroId::LINA)
            .offset(100, 500)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    s.advance(200.ms());
    // Control: he is in the air.
    s.observe(foe).stunned.assert_true();
    s.hero(friend)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(1500.ms());
    // The staff throws him 600; the toss would have set him down 175 behind Magnus.
    s.observe(foe).pos.assert_outside(arena_east(0), fx(400));
}
