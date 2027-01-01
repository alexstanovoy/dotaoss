//! What the client is told of Ancient Apparition beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .visible_abilities()
        .map(|button| button.id)
        .collect()
}

#[test]
fn the_release_takes_the_place_of_ice_blast_while_the_blast_flies() {
    let (mut s, [aa, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Control: the bar at rest.
    s.observe(aa).alive.assert_true();
    assert_eq!(
        bar(&s, aa),
        [
            Ab::COLD_FEET,
            Ab::ICE_VORTEX,
            Ab::CHILLING_TOUCH,
            Ab::ICE_BLAST
        ]
    );
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(3000))
        .until_cast();
    s.advance(200.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(
        bar(&s, aa),
        [
            Ab::COLD_FEET,
            Ab::ICE_VORTEX,
            Ab::CHILLING_TOUCH,
            Ab::ICE_BLAST_RELEASE
        ]
    );
}

/// Live Dota 7.42a (`build 7029`): R4 Cold Feet has cast range 1000 (1200 with Aether Lens) and
/// Ice Vortex has cast range 1200 (1400 with Aether Lens). `AbilityView.range` must track rank
/// and cast-range bonuses.
#[test]
fn cold_feet_and_ice_vortex_told_reach_follows_rank_and_aether_lens() {
    let (mut s, [aa]) = TestServer::arena([Seat::rad(HeroId::ANCIENT_APPARITION)
        .level(18)
        .skills(&[(Ab::COLD_FEET, 4), (Ab::ICE_VORTEX, 4)])])
    .build();
    assert_eq!(s.view(aa).ability(Ab::COLD_FEET).range(), Some(1000));
    assert_eq!(s.view(aa).ability(Ab::ICE_VORTEX).range(), Some(1200));
    s.hero(aa).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(aa).ability(Ab::COLD_FEET).range(), Some(1200));
    assert_eq!(s.view(aa).ability(Ab::ICE_VORTEX).range(), Some(1400));
}

/// How many missiles of `ability` `viewer` sees.
fn missiles(s: &TestServer, viewer: SeatHandle, ability: Ab) -> usize {
    s.view_of(viewer)
        .projectiles
        .iter()
        .filter(|shot| shot.inflictor == Some(Inflictor::Ability(ability)))
        .count()
}

#[test]
#[ignore = "pv3 RED: no client is shown the tracer of an Ice Blast or the blast after it"]
fn ice_blast_is_shown_on_its_way_out_and_on_its_way_in() {
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .learn(Ab::ICE_BLAST, 3),
        Seat::dire(HeroId::AXE).east(600).item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(caster)
        .cast_on(Ab::ICE_BLAST, arena_east(1200))
        .until_cast();
    s.advance(300.ms());
    assert_eq!(missiles(&s, caster, Ab::ICE_BLAST), 1, "the tracer");
    s.hero(caster).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(200.ms());
    for viewer in [caster, foe] {
        assert_eq!(missiles(&s, viewer, Ab::ICE_BLAST), 1, "the blast");
    }
}
