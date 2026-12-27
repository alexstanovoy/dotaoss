//! Non-VScript legacy tests for Medusa (`reset_hero()` teardown, raw `facing.brads` turn-rate
//! delta, and `first_time()` Mystic Snake leg1/leg2 projectile acceleration). Kept intact so zero
//! legacy coverage is lost; none of these primitives exist in `observe()` / VScript oracle.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{passive_vs_pudge, rad, wait_ab_hit};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn medusa_stone_gaze_reset_hero_teardown() {
    let (mut s, [medusa, _foe]) = passive_vs_pudge(HeroId::MEDUSA, 18, &[(Ab::STONE_GAZE, 3)], 350);
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.hero(medusa).reset_hero();
    s.expect_no_effect(medusa, Ef::STONE_GAZE);
}

#[test]
fn medusa_stone_gaze_slows_facing_enemy_turn_rate() {
    let ang_diff = |a: u16, b: u16| a.wrapping_sub(b).min(b.wrapping_sub(a));
    let (mut s, [medusa, sven]) = TestServer::arena([
        rad(HeroId::MEDUSA, 6, &[(Ab::STONE_GAZE, 1)]),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let sp = s.view(sven).pos;
    let measure_turn = |s: &mut TestServer| {
        let f0 = s.view(sven).facing.brads;
        s.hero(sven).move_to(sp + Vec2::from_ints(600, 0));
        s.advance(33.ms());
        ang_diff(s.view(sven).facing.brads, f0)
    };
    s.hero(sven).face_toward(ARENA_WEST);
    s.advance(100.ms());
    let base_turn = measure_turn(&mut s);

    s.hero(sven).at(sp).face_toward(ARENA_WEST);
    s.advance(100.ms());
    s.hero(medusa).refresh().cast(Ab::STONE_GAZE);
    s.wait_until(1.5.s(), "Sven slowed by Stone Gaze", |s| {
        s.view(sven).move_speed < Fixed::from_int(230)
    });
    assert!(measure_turn(&mut s) < base_turn);
}

#[test]
fn medusa_mystic_snake_projectile_speed_increases_per_jump() {
    let (mut s, [medusa, axe, lion, zeus]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::MYSTIC_SNAKE, 4),
        Seat::dire(HeroId::AXE).east(400),
        Seat::dire(HeroId::LION).east(800),
        Seat::dire(HeroId::ZEUS).east(1200),
    ])
    .build();
    for seat in [axe, lion, zeus] {
        s.hero(seat).stun(seat, 6.s());
    }
    let mark = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, axe);
    wait_ab_hit(&mut s, zeus, mark, zeus, Ab::MYSTIC_SNAKE, 6.s());
    let hit_time = |seat| {
        s.events_for(seat)
            .since(mark)
            .damaged(seat)
            .by_ability(Ab::MYSTIC_SNAKE)
            .first_time()
            .unwrap()
    };
    let (t0, t1, t2) = (hit_time(axe), hit_time(lion), hit_time(zeus));
    let (leg1, leg2) = (t1.saturating_sub(t0), t2.saturating_sub(t1));
    assert!(
        leg2 < leg1
            && (590.ms()..=750.ms()).contains(&leg1)
            && (490.ms()..=650.ms()).contains(&leg2)
    );
}
