//! Preserved DotaOSS-only legacy Largo tests exercising Ability Draft, team replay parity, and
//! rune spawning outside the VScript oracle.
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_core::DOTA_RUNE_SPOTS;
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, Fixed, HeroId, RuneKind, SlotId, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east,
};

use dotaoss_scenarios::helpers::{pudge_kit, rad};

fn largo_frost_kit() -> DraftedKit {
    DraftedKit::new(
        SlotId::of::<0>(),
        vec![
            Ab::FROST_SHIELD,
            Ab::FROGSTOMP,
            Ab::CROAK_OF_GENIUS,
            Ab::AMPHIBIAN_RHAPSODY,
        ],
    )
}

fn rhapsody_replay_duel() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::LARGO)
            .at(ARENA_EAST)
            .level(12)
            .max_abilities(),
    ])
    .with_fog()
    .with_replay_parity()
    .build()
}

#[test]
fn encore_shard_repeats_a_drafted_friendly_buff_to_the_nearest_ally() {
    let kits = vec![
        largo_frost_kit(),
        pudge_kit(1),
        DraftedKit::new(
            SlotId::of::<2>(),
            vec![
                Ab::STORM_BOLT,
                Ab::GREAT_CLEAVE,
                Ab::WARCRY,
                Ab::GODS_STRENGTH,
            ],
        ),
        DraftedKit::new(
            SlotId::of::<3>(),
            vec![
                Ab::DRAGON_SLAVE,
                Ab::LIGHT_STRIKE_ARRAY,
                Ab::FIERY_SOUL,
                Ab::LAGUNA_BLADE,
            ],
        ),
    ];
    let (mut s, [largo, far, near, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            rad(HeroId::LARGO, 6, &[(Ab::FROST_SHIELD, 1)])
                .at(ARENA_WEST)
                .shard(),
            Seat::rad(HeroId::PUDGE).east(300),
            Seat::rad(HeroId::SVEN).east(120),
            Seat::dire(HeroId::PUDGE).east(600),
        ])
        .build();

    s.hero(largo)
        .cast_on(Ab::FROST_SHIELD, largo)
        .until_effect(largo, Ef::LICH_FROST_SHIELD);
    s.expect_effect(near, Ef::LICH_FROST_SHIELD);
    s.expect_no_effect(far, Ef::LICH_FROST_SHIELD);
}

#[test]
fn shard_encore_ignores_allied_creeps() {
    let (mut s, [largo, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![largo_frost_kit(), pudge_kit(1)])
        .seats([
            rad(HeroId::LARGO, 6, &[(Ab::FROST_SHIELD, 1)])
                .at(ARENA_WEST)
                .shard(),
            Seat::dire(HeroId::PUDGE).east(600),
        ])
        .build();
    let creep = s.spawn_demo_melee_creep(largo, Team::Radiant, arena_east(120));

    s.hero(largo)
        .cast_on(Ab::FROST_SHIELD, creep)
        .until_effect(creep, Ef::LICH_FROST_SHIELD);
    s.expect_no_effect(largo, Ef::LICH_FROST_SHIELD);
}

#[test]
fn catchy_lick_pulls_a_rune_over_three_tenths_of_a_second() {
    let (mut s, [largo, _]) = TestServer::arena([
        rad(HeroId::LARGO, 10, &[(Ab::CATCHY_LICK, 1)]).held(),
        Seat::dire(HeroId::PUDGE).east(-2000).held(),
    ])
    .with_spectator()
    .build();
    s.spawn_rune(RuneKind::Haste, ARENA_WEST);
    let rune_pos = s.full_view().rune_of_kind(RuneKind::Haste).unwrap().pos;
    s.hero(largo).hold().at(rune_pos - Vec2::from_ints(300, 0));
    let rune = *s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap();

    let cast_start = s.game_time();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, rune.id).until_cast();
    let after_cast = s.game_time();
    s.wait_until(1.s(), "rune pulled to Largo", |s| {
        s.view_of(largo)
            .rune_of_kind(RuneKind::Haste)
            .is_none_or(|r| r.pos.within(s.view(largo).pos, Fixed::from_int(30)))
    });
    assert_eq!(
        s.game_time() - after_cast,
        300.ms(),
        "rune pull lasts ~0.3s"
    );
    assert!(s.game_time() > cast_start);
}

#[test]
fn catchy_lick_on_a_rune_refunds_its_mana() {
    let spot = DOTA_RUNE_SPOTS[0].at;
    let (mut s, [largo, _]) = TestServer::arena([
        rad(HeroId::LARGO, 4, &[(Ab::CATCHY_LICK, 1)]).at(spot + Vec2::from_ints(350, 0)),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = s.view_of(largo).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(largo).refresh();
    let before = s.view(largo).mana;
    assert_eq!(before, s.view(largo).max_mana);
    let cast_t = s
        .hero(largo)
        .cast_on(Ab::CATCHY_LICK, rune)
        .capture_cast()
        .events()
        .casts()
        .ability(Ab::CATCHY_LICK)
        .first_time()
        .unwrap();
    s.advance(0.5.s());
    assert_eq!(
        s.view(largo).ability_cooldown_remaining(Ab::CATCHY_LICK),
        15.s() - (s.game_time() - cast_t)
    );
    assert_eq!(s.view(largo).mana, before);
}

#[test]
fn enemy_largo_ability_bar_during_amphibian_rhapsody_matches_live_and_team_replay() {
    let (mut s, [axe, largo]) = rhapsody_replay_duel();
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY).until_cast();
    s.advance(0.3.s());
    assert!(
        s.view_of(largo)
            .hero_ability_bar(HeroId::LARGO)
            .unwrap()
            .contains(&Ab::LARGO_SONG_FIGHT_SONG)
    );
    assert!(s.view_of(axe).hero_ability_bar(HeroId::LARGO).is_some());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.hero_ability_bar(HeroId::LARGO));
}

#[test]
fn largo_in_amphibian_rhapsody_reads_the_same_live_and_in_both_team_replays_on_every_tick() {
    let (mut s, [_, largo]) = rhapsody_replay_duel();
    let mark = s.checkpoint();
    s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(1.6.s());
    s.assert_all_replay_parity_since(mark);
}
