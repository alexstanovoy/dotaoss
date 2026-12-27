//! What a client is told of Dawnbreaker (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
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
#[ignore = "pv3 RED: Dawnbreaker in the air of Solar Guardian is told as standing on the ground (live: up to 2483 units; dotaoss: no motion told)"]
fn solar_guardian_flight_tells_how_high_she_is() {
    // Live, she is under horizontal and vertical motion for the 0.8 s in the air, more than 2000
    // units up in the middle of it.
    let (mut s, [dawnbreaker, _]) = dawnbreaker(&[(Ab::SOLAR_GUARDIAN, 1)]);
    s.hero(dawnbreaker)
        .cast_on(Ab::SOLAR_GUARDIAN, arena_east(900));
    s.advance(2100.ms());
    // Control: she is in the air: debuff immune, silenced and muted, as live.
    s.observe(dawnbreaker).debuff_immune.assert_true();
    s.observe(dawnbreaker).silenced.assert_true();
    let height = told_height(&s, dawnbreaker);
    assert!(height > Some(1000), "told at {height:?}");
}

#[test]
#[ignore = "pv3 RED: Dawnbreaker pulled to her hammer by Converge is told as walking (live: under motion; dotaoss: no motion told)"]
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
#[ignore = "pv3 RED: who is thrown up by the last strike of Starbreaker is told as standing (live: up to 90 units; dotaoss: no motion told)"]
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
    assert!(height > Some(50), "told at {height:?}");
}

#[test]
#[ignore = "pv3 RED: Converge comes to the bar beside Celestial Hammer, not in its place (live: hammer hidden, Converge second; dotaoss: hammer second, Converge fourth)"]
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
#[ignore = "pv3 RED: a hidden ability takes a fifth button on the bar while Dawnbreaker flies (live: 4 buttons; dotaoss: 5)"]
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
#[ignore = "pv3 RED: Luminosity pre-crit stack counts 1..2 are not shown on modifier_dawnbreaker_luminosity (live 7029: stacks=1,2 on modifier_dawnbreaker_luminosity; dotaoss: effect_stacks=None)"]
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
