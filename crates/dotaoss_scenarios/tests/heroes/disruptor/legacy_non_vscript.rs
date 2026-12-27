//! Legacy non-VScript Disruptor coverage preserved intact:
//! Fog-of-war Thunder Strike continuous vision, Roshan Electromagnetic Repulsion trigger,
//! and `reset_hero()` teardown of Kinetic Field & Static Storm.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ObjectiveKind, ObjectiveSet,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, SeatSpec, TestServer, arena_east, dist_units, east,
};

use dotaoss_scenarios::helpers::pvs_pudge;

#[test]
fn disruptor_reset_hero_tears_down_kinetic_field_and_static_storm() {
    let (mut s, [d, foe]) = pvs_pudge(
        HeroId::DISRUPTOR,
        200,
        18,
        &[(Ab::KINETIC_FIELD, 4), (Ab::STATIC_STORM, 3)],
    );
    let p = s.view(foe).pos;
    s.hero(d)
        .cast_on(Ab::KINETIC_FIELD, p)
        .until_cast()
        .cast_on(Ab::STATIC_STORM, p)
        .until_cast();
    s.advance(1.1.s());
    s.expect_effect(foe, Ef::STATIC_STORM);

    s.hero(d).reset_hero();
    s.advance(150.ms());
    s.expect_no_effect(foe, Ef::STATIC_STORM);
    s.hero(foe).move_to(east(p, 700));
    s.advance(2.s());
    assert!(dist_units(s.view(foe).pos, p) > 400);
}

#[test]
fn repulsion_triggers_on_roshan_damage() {
    let (mut s, [d, _]) = TestServer::builder()
        .arena_defaults()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .level(18),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(2000)),
        ])
        .build();
    let (_, rosh_pos) = s.find_roshan_in_pit(d);
    s.hero(d)
        .at(east(rosh_pos, -150))
        .control(d, ControlKind::Disarm, 30.s())
        .hold();
    s.wait_until(10.s(), "Roshan triggers Repulsion", |s| {
        !s.view(d).ability_ready(Ab::ELECTROMAGNETIC_REPULSION)
    });
}

#[test]
fn disruptor_thunder_strike_fails_to_grant_continuous_target_vision() {
    let (mut s, [d, am]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(Ab::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(arena_east(700))
                .level(7)
                .learn(Ab::ANTIMAGE_BLINK, 4),
        ])
        .build();
    s.time_of_day(true);
    s.hero(d)
        .cast_on(Ab::THUNDER_STRIKE, am)
        .until_effect(am, Ef::THUNDER_STRIKE);
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(1900))
        .until_cast();
    s.advance(600.ms());
    s.expect_effect(am, Ef::THUNDER_STRIKE);
    assert!(dist_units(s.view(d).pos, s.view(am).pos) >= 1500 && s.entity_of(d, am).is_some());
}
