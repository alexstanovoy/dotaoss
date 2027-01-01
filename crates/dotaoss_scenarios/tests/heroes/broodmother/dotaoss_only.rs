//! What the client is told about Broodmother: her brood's bar, her marks and the reach of her casts.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::summons;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::spawn_single_spiderling;

#[test]
fn spiderling_shows_its_two_passives() {
    let (mut s, [brood]) = TestServer::arena([Seat::rad(HeroId::BROODMOTHER)
        .level(10)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)
        .passive()])
    .build();
    assert_eq!(s.view(brood).ability(Ab::SPAWN_SPIDERLINGS).level, Some(1));
    let spiderling = spawn_single_spiderling(&mut s, brood, ARENA_WEST, 1, 0);
    s.advance(100.ms());
    let hatched = s.unit_view(spiderling);
    let shown = hatched.visible_abilities();
    let keys: Vec<_> = shown.map(|a| a.id.key().unwrap_or_default()).collect();
    assert_eq!(
        keys,
        ["broodmother_poison_sting", "broodmother_spawn_spiderite"]
    );
}

#[test]
fn each_spawn_spiderlings_cast_lays_its_own_mark() {
    let (mut s, [brood, foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();
    let marks = |s: &TestServer| s.view(foe).effect_count(Ef::SPAWN_SPIDERLINGS);
    for marked in 1..=2 {
        s.hero(brood)
            .refresh_hero(true, true)
            .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
            .until_cast();
        s.advance(1.s());
        assert_eq!(marks(&s), marked);
    }
}

#[test]
fn spawn_spiderlings_reach_includes_an_aether_lens() {
    let (mut s, [brood]) = TestServer::arena([Seat::rad(HeroId::BROODMOTHER)
        .level(10)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)])
    .build();
    let reach = |s: &TestServer| s.view(brood).ability(Ab::SPAWN_SPIDERLINGS).range();
    assert_eq!(reach(&s), Some(900));
    s.hero(brood).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1100));
}

/// Two casts on one foe lay two marks, and both hatch when it dies.
#[test]
fn a_foe_under_two_spawn_spiderlings_marks_hatches_both_broods() {
    let (mut s, [brood, once, twice]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(dotaoss_testkit::arena_offset(500, 400))
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();
    let mut hatch = |foe, casts: u8| {
        for _ in 0..casts {
            s.hero(brood)
                .refresh_hero(true, true)
                .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
                .until_cast();
            s.advance(1.s());
        }
        let before = summons(&s, brood, Ab::SPAWN_SPIDERLINGS).len();
        s.hero(brood).hit(foe, 20_000, DamageKind::Pure);
        s.advance(500.ms());
        summons(&s, brood, Ab::SPAWN_SPIDERLINGS).len() - before
    };
    assert_eq!(hatch(once, 1), 4);
    assert_eq!(hatch(twice, 2), 8);
}

/// How many zones of `inflictor` `viewer` sees.
fn zones(s: &TestServer, viewer: SeatHandle, inflictor: Inflictor) -> usize {
    s.view_of(viewer)
        .ground_zones
        .iter()
        .filter(|zone| zone.inflictor == inflictor)
        .count()
}

/// "Invisible web lines": whom they wait for sees them only as they close.
#[test]
#[ignore = "pv3 RED: no client is shown a Spinner's Snare"]
fn a_spinners_snare_shows_to_its_own_side_until_it_springs() {
    let (mut s, [broodmother, foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER).level(10).scepter(),
        Seat::dire(HeroId::AXE).east(900).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(broodmother)
        .cast_vector(
            Ab::STICKY_SNARE,
            arena_offset(400, -150),
            arena_offset(400, 150),
        )
        .until_cast();
    s.advance(2500.ms());
    let snare = Inflictor::Ability(Ab::STICKY_SNARE);
    assert_eq!(zones(&s, broodmother, snare), 1, "to her own side");
    assert_eq!(zones(&s, foe, snare), 0, "to the other side");
    s.hero(foe).at(arena_east(400));
    s.advance(200.ms());
    assert_eq!(zones(&s, foe, snare), 1, "to the other side as it springs");
}
