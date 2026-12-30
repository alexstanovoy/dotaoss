//! What a client is told of Dawnbreaker (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, NavTarget, Order};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// How high a client is told that a hero is carried, if it is told that it is carried at all.
fn told_height(s: &TestServer, hero: SeatHandle) -> Option<i32> {
    s.view(hero).forced.map(|flight| flight.height.to_int())
}

fn dawnbreaker(skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).level(18).skills(skills),
        Seat::dire(HeroId::SVEN).east(200).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build()
}

#[test]
fn solar_guardian_flight_tells_how_high_she_is() {
    // Live 7029: 24-tick (0.8 s) parabolic arc under horizontal and vertical motion with an exact
    // apex of 2500 units above ground (z=2628 over gz=128 at midpoint).
    let (mut s, [dawnbreaker, _]) = dawnbreaker(&[(Ab::SOLAR_GUARDIAN, 1)]);
    s.hero(dawnbreaker)
        .cast_on(Ab::SOLAR_GUARDIAN, arena_east(900));
    s.advance(2100.ms());
    // Control: she is in the air: debuff immune, silenced and muted, as live.
    s.observe(dawnbreaker).debuff_immune.assert_true();
    s.observe(dawnbreaker).silenced.assert_true();
    let height = told_height(&s, dawnbreaker);
    assert!(height > Some(2000), "told at {height:?}");
    let mut apex = height.unwrap_or(0);
    for _ in 0..24 {
        s.advance(34.ms());
        if let Some(h) = told_height(&s, dawnbreaker) {
            apex = apex.max(h);
        }
    }
    assert_eq!(apex, 2500, "exact Solar Guardian flight apex");
}

#[test]
fn converge_flight_is_told_as_a_forced_motion() {
    // Live, she is under horizontal motion, disarmed and phased until she meets the hammer.
    let (mut s, [dawnbreaker, _]) = dawnbreaker(&[(Ab::CELESTIAL_HAMMER, 4)]);
    s.hero(dawnbreaker)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(1300))
        .until_cast();
    s.advance(1.5.s());
    let start = s.view(dawnbreaker).pos;
    s.hero(dawnbreaker).cast(Ab::CONVERGE).until_cast();
    s.wait_until(1.s(), "her flight to begin", |s| {
        s.view(dawnbreaker).pos != start
    });
    // Control: she moves without an order to.
    s.advance(66.ms());
    assert!(s.view(dawnbreaker).dist_to(start) > 20.0);
    assert!(s.view(dawnbreaker).is_forced_moving());
}

#[test]
fn starbreaker_smash_tells_how_high_it_throws_its_victims() {
    // Live, the smash carries who it hits up to 90 units, for 0.4 s.
    let (mut s, [dawnbreaker, sven]) = dawnbreaker(&[(Ab::STARBREAKER, 4)]);
    s.hero(dawnbreaker)
        .cast_on(Ab::STARBREAKER, arena_east(300));
    s.wait_until(2.s(), "the smash", |s| s.view(sven).is_stunned());
    s.advance(200.ms());
    // Control: he is stunned, as live.
    s.observe(sven).stunned.assert_true();
    let height = told_height(&s, sven);
    assert_eq!(height, Some(90), "told at {height:?}");
}

#[test]
fn converge_takes_the_button_of_celestial_hammer_while_it_is_out() {
    // Live, the hammer's button is hidden from the throw until it is back in her hand, and
    // Converge has its place. dotaoss shows both, and moves Solar Guardian to a fifth button.
    let kit = [
        (Ab::STARBREAKER, 4),
        (Ab::CELESTIAL_HAMMER, 4),
        (Ab::LUMINOSITY, 4),
        (Ab::SOLAR_GUARDIAN, 1),
    ];
    let (mut s, [dawnbreaker, _]) = dawnbreaker(&kit);
    let buttons = |s: &TestServer| {
        let bar = s.view(dawnbreaker).ability_bar();
        let shown = [Ab::CELESTIAL_HAMMER, Ab::CONVERGE, Ab::SOLAR_GUARDIAN];
        shown.map(|ability| bar.iter().position(|&button| button == ability))
    };
    // Control: before the throw the bar is the one of live.
    let [hammer, converge, guardian] = buttons(&s);
    assert!(hammer.is_some());
    assert_eq!(converge, None);

    s.hero(dawnbreaker)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(1300))
        .until_cast();
    s.advance(200.ms());
    assert_eq!(buttons(&s), [None, hammer, guardian]);
}

#[test]
fn solar_guardian_flight_adds_no_button_to_the_bar() {
    // Live, `dawnbreaker_land` stays hidden through the whole flight. dotaoss puts it beside
    // Solar Guardian.
    let kit = [
        (Ab::STARBREAKER, 4),
        (Ab::CELESTIAL_HAMMER, 4),
        (Ab::LUMINOSITY, 4),
        (Ab::SOLAR_GUARDIAN, 1),
    ];
    let (mut s, [dawnbreaker, _]) = dawnbreaker(&kit);
    let bar = |s: &TestServer| s.view(dawnbreaker).ability_bar();
    let standing = bar(&s);
    s.hero(dawnbreaker)
        .cast_on(Ab::SOLAR_GUARDIAN, arena_east(900));
    // Control: the channel leaves the bar as it was.
    s.advance(1.s());
    assert_eq!(bar(&s), standing);
    s.advance(1100.ms());
    assert_eq!(bar(&s), standing);
}

#[test]
fn luminosity_pre_crit_stacks_are_shown_on_luminosity_modifier() {
    // Live Dota 7029: hits 1 and 2 show stack counts 1 and 2 on `modifier_dawnbreaker_luminosity`
    // with no `modifier_dawnbreaker_luminosity_attack_buff`; only the 3rd hit grants
    // `modifier_dawnbreaker_luminosity_attack_buff` ("Next hit will heal and deal a critical strike").
    let (mut s, [db, sven]) = dawnbreaker(&[(Ab::LUMINOSITY, 4)]);
    let counter_id = dotaoss_testkit::effect("modifier_dawnbreaker_luminosity");
    let ready_id = dotaoss_testkit::effect("modifier_dawnbreaker_luminosity_attack_buff");

    // 1st hit: counter shows 1 stack, ready buff is absent.
    s.hero(db).attack(sven).until_hit_on(sven);
    s.hero(db).stop();
    assert_eq!(s.view(db).effect_stacks(counter_id), Some(1));
    assert!(!s.view(db).has_effect(ready_id));

    // 2nd hit: counter shows 2 stacks, ready buff is still absent.
    s.hero(db).attack(sven).until_hit_on(sven);
    s.hero(db).stop();
    assert_eq!(s.view(db).effect_stacks(counter_id), Some(2));
    assert!(!s.view(db).has_effect(ready_id));

    // Control: 3rd hit arms `modifier_dawnbreaker_luminosity_attack_buff`.
    s.hero(db).attack(sven).until_hit_on(sven);
    s.hero(db).stop();
    assert!(s.view(db).has_effect(ready_id));
}

#[test]
fn solar_guardian_drops_shift_queued_orders_during_channel() {
    // Live 7029 (verified with Puck Phase Shift as a positive control): Shift-queued move orders
    // issued during a normal channel execute when the channel ends, whereas Shift-queued orders
    // issued during Dawnbreaker's Solar Guardian channel are dropped and do not run after landing.
    let (mut s, [puck, db, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(6)
            .at(arena_east(-300))
            .learn(Ab::PHASE_SHIFT, 1)
            .no_auto_attack(),
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .at(arena_east(0))
            .learn(Ab::SOLAR_GUARDIAN, 1)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(700).no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(1800).no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Positive control: Shift-queued move during Puck's 0.75 s Phase Shift runs after channel ends.
    s.hero(puck).cast(Ab::PHASE_SHIFT);
    s.advance(300.ms());
    s.hero(puck).order_queued(Order::Move {
        target: NavTarget::Pos(arena_east(-100)),
    });
    s.advance(2.5.s());
    assert!(
        s.view(puck).dist_to(arena_east(-100)) < 20.0,
        "Puck must execute Shift-queued move after Phase Shift (at {:?})",
        s.view(puck).pos
    );

    // Subject: Shift-queued move during Solar Guardian channel is dropped; DB stays at landing.
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(600.ms());
    s.hero(db).order_queued(Order::Move {
        target: NavTarget::Pos(arena_east(1200)),
    });
    s.advance(5.0.s());
    assert!(
        s.view(db).dist_to(arena_east(700)) < 80.0,
        "Dawnbreaker must drop Shift-queued move issued during Solar Guardian channel (at {:?})",
        s.view(db).pos
    );
}

#[test]
fn solar_guardian_drops_shift_queued_and_unqueued_orders_during_flight() {
    // Live 7029 (`modifier_dawnbreaker_solar_guardian_disable` sets COMMAND_RESTRICTED throughout
    // flight): both Shift-queued (PROBE_SGQ2_P2) and unqueued (Probe 07) move orders issued while
    // airborne during Solar Guardian flight are dropped, whereas a move issued right after landing
    // executes normally.
    let (mut s, [db, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .at(arena_east(0))
            .learn(Ab::SOLAR_GUARDIAN, 1)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(700).no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(1800).no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // 1. Shift-queued move issued mid-flight (2.1 s after cast: airborne) is dropped.
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(2100.ms());
    assert!(
        told_height(&s, db) > Some(1000),
        "control: Dawnbreaker must be airborne during Solar Guardian flight"
    );
    s.hero(db).order_queued(Order::Move {
        target: NavTarget::Pos(arena_east(1200)),
    });
    s.advance(3.5.s());
    assert!(
        s.view(db).dist_to(arena_east(700)) < 80.0,
        "Dawnbreaker must drop Shift-queued move issued during Solar Guardian flight (at {:?})",
        s.view(db).pos
    );

    // 2. Unqueued move issued mid-flight (2.1 s after cast: airborne) is also dropped.
    s.hero(db).at(arena_east(0)).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(2100.ms());
    assert!(
        told_height(&s, db) > Some(1000),
        "control: Dawnbreaker must be airborne during second Solar Guardian flight"
    );
    s.hero(db).move_to(arena_east(1200));
    s.advance(3.5.s());
    assert!(
        s.view(db).dist_to(arena_east(700)) < 80.0,
        "Dawnbreaker must drop unqueued move issued during Solar Guardian flight (at {:?})",
        s.view(db).pos
    );

    // 3. Positive control: unqueued move issued right after landing executes normally.
    s.hero(db).move_to(arena_east(1000));
    s.advance(2.5.s());
    assert!(
        s.view(db).dist_to(arena_east(1000)) < 40.0,
        "Dawnbreaker must execute unqueued move issued after landing (at {:?})",
        s.view(db).pos
    );
}
