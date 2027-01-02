//! Legacy non-VScript Leshrac tests (fog-of-war / replay-parity, enemy building damage,
//! and `reset_hero()` teardown — none of which are supported by the VScript oracle).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, StatusFlags, Team, Vec2, WorldView};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, dire, rad};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn split_earth_echo_is_disclosed_by_sight_in_live_and_replay() {
    let (mut s, [lesh, riki]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).learn(Ab::SPLIT_EARTH, 1).shard(),
        Seat::dire(HeroId::RIKI)
            .at(Vec2::from_ints(15528, 15304))
            .learn(Ab::SMOKE_SCREEN, 1),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let smoke_at = s.view(riki).pos;
    s.hero(riki).cast_on(Ab::SMOKE_SCREEN, smoke_at);
    let (center, mark) = (arena_east(225), s.checkpoint());
    s.hero(lesh).cast_on(Ab::SPLIT_EARTH, center);
    let marker = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| {
                z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SPLIT_EARTH) && z.at == center
            })
            .copied()
    };
    s.wait_until(2.s(), "Radiant sees its own Split Earth echo", |srv| {
        marker(&srv.view_of(lesh)).is_some()
    });
    assert!(
        marker(&s.view_of(riki)).is_none(),
        "Dire in fog must not see Leshrac's Split Earth echo"
    );
    assert!(
        s.view_of(riki)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SMOKE_SCREEN))
    );
    assert!(
        s.view_of(riki)
            .units()
            .all(|u| u.hero != Some(HeroId::LESHRAC))
    );
    assert!(
        s.view_of(lesh)
            .ground_zones
            .iter()
            .all(|z| z.inflictor != dotaoss_proto::Inflictor::Ability(Ab::SMOKE_SCREEN))
    );

    // Move Dire into sight of the echo spot: the Split Earth echo becomes visible with redacted timer.
    s.hero(riki).at(arena_east(400));
    s.wait_until(2.s(), "Dire sees Split Earth echo once in sight", |srv| {
        marker(&srv.view_of(riki)).is_some()
    });
    assert_eq!(
        marker(&s.view_of(riki)).unwrap().remaining,
        dotaoss_proto::Ticks::ZERO
    );

    s.advance(11.s());
    assert!(marker(&s.view_of(lesh)).is_none() && marker(&s.view_of(riki)).is_none());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn leshrac_lightning_storm_does_not_bounce_to_invisible_enemies() {
    let (mut s, [leshrac, foe1, hidden]) = TestServer::arena([
        rad(HeroId::LESHRAC, 7, &[(Ab::LIGHTNING_STORM, 4)]),
        dire(HeroId::PUDGE, 300, 10, &[]),
        dire(HeroId::PUDGE, 450, 10, &[]).item("item_shadow_amulet"),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(hidden)
        .use_item_on("item_shadow_amulet", hidden)
        .until_cast();
    s.wait_for_status(hidden, StatusFlags::INVISIBLE, 2.5.s());
    assert!(s.entity_of(leshrac, hidden).is_none());

    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(Ab::LIGHTNING_STORM, foe1)
        .until_damage_on(foe1);
    s.advance(1.s());
    s.events_for(leshrac)
        .since(mark)
        .damaged(hidden)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_none();
}

#[test]
fn leshrac_diabolic_edict_damages_enemy_tower() {
    let (mut s, [leshrac, _foe]) = arena_passive([
        rad(HeroId::LESHRAC, 10, &[(Ab::DIABOLIC_EDICT, 4)]),
        dire(HeroId::PUDGE, 1500, 1, &[]),
    ]);
    let tower = s.nearest_tower(leshrac, Team::Dire, ARENA_WEST);
    let t_pos = s.unit_view(tower).pos;
    s.hero(leshrac).at(t_pos - Vec2::from_ints(180, 0)).hold();
    let t_hp0 = s.unit_view(tower).hp;
    s.hero(leshrac).cast(Ab::DIABOLIC_EDICT).until_cast();
    s.wait_until(4.s(), "Diabolic Edict damages enemy tower", |s| {
        s.unit_view(tower).hp < t_hp0
    });
}

#[test]
fn leshrac_teardown_cleans_all_state() {
    let (mut s, [leshrac, _foe]) = arena_passive([
        rad(
            HeroId::LESHRAC,
            18,
            &[(Ab::DIABOLIC_EDICT, 4), (Ab::PULSE_NOVA, 3)],
        )
        .scepter(),
        dire(HeroId::PUDGE, 250, 10, &[]),
    ]);
    s.hero(leshrac)
        .cast(Ab::DIABOLIC_EDICT)
        .until_effect(leshrac, Ef::LESHRAC_DIABOLIC_EDICT);
    s.hero(leshrac)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_effect(leshrac, Ef::LESHRAC_NIHILISM);
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    s.hero(leshrac).reset_hero();
    s.expect_no_effect(leshrac, Ef::LESHRAC_DIABOLIC_EDICT);
    s.expect_no_effect(leshrac, Ef::LESHRAC_NIHILISM);
    s.expect_no_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
}
