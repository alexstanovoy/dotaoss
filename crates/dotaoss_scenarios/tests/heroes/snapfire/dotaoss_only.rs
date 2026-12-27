//! What a client is told of Snapfire (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// The rows one effect takes in the buff bar: the count and the full length each shows.
fn told_rows(
    s: &TestServer,
    bearer: SeatHandle,
    key: &str,
) -> Vec<(Option<u32>, Option<Duration>)> {
    let view = s.view(bearer);
    let id = effect(key);
    let length = view.effect_duration(id);
    let rows = view.effects.iter().filter(|row| row.id == id);
    rows.map(|row| (row.stacks, length)).collect()
}

#[test]
#[ignore = "pv3 RED: Lil' Shredder's buff is told without the shots that are left in it (live: count 5; dotaoss: none)"]
fn lil_shredder_counts_the_shots_it_has_left() {
    // Live, `modifier_snapfire_lil_shredder_buff` as it is cast: GetStackCount 5, GetDuration
    // 6.0. dotaoss tells the length and no count.
    let (mut s, [snapfire, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(7)
            .learn(Ab::LIL_SHREDDER, 4),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(snapfire).cast(Ab::LIL_SHREDDER).until_cast();
    let told = told_rows(&s, snapfire, "modifier_snapfire_lil_shredder_buff");
    assert_eq!(told, [(Some(5), Some(6.s()))]);
}

#[test]
#[ignore = "pv3 RED: a hero in the hop of a Firesnap Cookie is told as standing on the ground (live: up to 257 units; dotaoss: no motion told)"]
fn firesnap_cookie_hop_is_told_as_a_flight() {
    // Live, the hop lasts 0.48 s and carries its hero up to 257 units above the ground.
    let (mut s, [snapfire, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(7)
            .learn(Ab::FIRESNAP_COOKIE, 4),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let start = s.view(snapfire).pos;
    s.hero(snapfire)
        .cast_on(Ab::FIRESNAP_COOKIE, snapfire)
        .until_cast();
    s.wait_until(1.s(), "the hop to begin", |s| s.view(snapfire).pos != start);
    s.advance(200.ms());
    // Control: she is on her way, 425 units forward in all.
    assert!(s.view(snapfire).dist_to(start) > 100.0);
    let height = s.view(snapfire).forced.map(|hop| hop.height.to_int());
    assert!(height > Some(100), "told at {height:?}");
}

#[test]
#[ignore = "pv3 RED: Scatterblast and Firesnap Cookie told reach omit KV range / Aether Lens bonus (live Scatterblast=800 bare/1000 Aether, Cookie=850 Aether; dotaoss Scatterblast=Some(0), Cookie=Some(650))"]
fn scatterblast_and_cookie_tell_their_cast_range() {
    // Live Dota 7029: Scatterblast GetEffectiveCastRange is 800 bare (1000 with Aether Lens),
    // Firesnap Cookie is 650 bare (850 with Aether Lens).
    let (mut s, [snapfire, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(7)
            .learn(Ab::SCATTERBLAST, 4)
            .learn(Ab::FIRESNAP_COOKIE, 4),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    // Control: bare Firesnap Cookie tells 650.
    assert_eq!(
        s.view(snapfire).ability(Ab::FIRESNAP_COOKIE).range(),
        Some(650)
    );
    assert_eq!(
        s.view(snapfire).ability(Ab::SCATTERBLAST).range(),
        Some(800)
    );
    s.hero(snapfire).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(
        s.view(snapfire).ability(Ab::FIRESNAP_COOKIE).range(),
        Some(850)
    );
    assert_eq!(
        s.view(snapfire).ability(Ab::SCATTERBLAST).range(),
        Some(1000)
    );
}

#[test]
#[ignore = "pv3 RED: Spit Out victim flight is told without forced motion (live IsCurrentlyVerticalMotionControlled=true, max_dz=99.8; dotaoss view.forced=None)"]
fn spit_out_victim_flight_is_told_as_forced_motion() {
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_testkit::arena_east;

    // Live Dota 7029: IsCurrentlyVerticalMotionControlled() == true and max_dz ~ 100 during Spit Out flight.
    let (mut s, [snapfire, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(12)
            .learn(Ab::MORTIMER_KISSES, 1)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(100),
        Seat::dire(HeroId::LION).east(1800),
    ])
    .passive()
    .build();
    s.hero(snapfire).cast_on(Ab::GOBBLE_UP, ally).until_cast();
    s.advance(100.ms());
    assert!(s.view(snapfire).has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY));
    s.hero(snapfire)
        .cast_on(Ab::SPIT_CREEP, arena_east(1200))
        .until_cast();
    s.advance(300.ms());
    // Control: Spit Out launched and cleared Snapfire's belly buff while the ally is mid-flight.
    assert!(!s.view(snapfire).has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY));
    assert!(s.view(ally).forced.is_some());
}

#[test]
#[ignore = "pv3 RED: Mortimer Kisses magma globs are not projected in WorldView.projectiles during flight and emit no EventKind::Landed on impact (dotaoss: 0 projectiles, 0 Landed events, while magma GroundZoneView spawns)"]
fn snapfire_mortimer_kisses_projects_in_flight_globs_and_tells_landed_impact() {
    use dotaoss_proto::{EventKind, Inflictor, Team};
    use dotaoss_scenarios::helpers::fountain;
    use dotaoss_testkit::{ARENA_WEST, arena_east};

    let target_spot = arena_east(800);
    let nearby = arena_east(1350);
    let kisses = Inflictor::Ability(Ab::MORTIMER_KISSES);

    let sampled = [nearby, fountain(Team::Dire)].map(|enemy_at| {
        let (mut s, [snapfire, foe]) = TestServer::arena([
            Seat::rad(HeroId::SNAPFIRE)
                .level(18)
                .at(ARENA_WEST)
                .learn(Ab::MORTIMER_KISSES, 3),
            Seat::dire(HeroId::AXE).at(enemy_at),
        ])
        .at_game_time(60)
        .with_fog()
        .passive()
        .build();

        let start = s.checkpoint();
        s.hero(snapfire)
            .cast_on(Ab::MORTIMER_KISSES, target_spot)
            .until_cast();
        // Sample mid-flight (~0.45 s into ~0.8 s glob travel at 800u).
        s.advance(450.ms());
        let own_globs = s
            .view_of(snapfire)
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(kisses))
            .count();
        let foe_globs = s
            .view_of(foe)
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(kisses))
            .count();

        // Advance past first glob impact and verify magma pool positive control.
        s.advance(1.2.s());
        let own_pools = s.ground_zone_count(snapfire, Ab::MORTIMER_KISSES);
        let foe_pools = s.ground_zone_count(foe, Ab::MORTIMER_KISSES);
        assert!(
            own_pools >= 1,
            "control: landed Mortimer Kisses glob creates a magma GroundZoneView"
        );
        assert_eq!(
            foe_pools >= 1,
            enemy_at == nearby,
            "control: seeing enemy observes the landed magma pool, fogged enemy does not"
        );

        let landed_for = |viewer| {
            s.events_for(viewer)
                .since(start)
                .raw()
                .iter()
                .filter(|e| matches!(e.kind, EventKind::Landed { inflictor, .. } if inflictor == kisses))
                .count()
        };
        (own_globs, foe_globs, landed_for(snapfire), landed_for(foe))
    });

    let [
        (own_globs, seen_globs, own_land, seen_land),
        (_, fog_globs, _, fog_land),
    ] = sampled;
    assert_eq!(
        (fog_globs, fog_land),
        (0, 0),
        "fogged enemy sees neither glob nor landing"
    );
    assert!(
        own_globs >= 1 && seen_globs >= 1,
        "in-flight Mortimer Kisses globs must be projected to caster ({own_globs}) and seeing enemy ({seen_globs})"
    );
    assert!(
        own_land >= 1 && seen_land >= 1,
        "glob landing must emit EventKind::Landed to caster ({own_land}) and seeing enemy ({seen_land})"
    );
}
