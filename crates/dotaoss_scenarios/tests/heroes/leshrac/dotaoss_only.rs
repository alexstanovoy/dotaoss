//! What the client is told of Leshrac beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The modifiers of Leshrac's told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("leshrac"))
        .collect()
}

#[test]
#[ignore = "pv3 RED: Nihilism is told under the names of Greater Lightning Storm, which no tooltip has: live Dota 7029 shows modifier_leshrac_decrepify_aura and modifier_leshrac_decrepify, dotaoss modifier_leshrac_greater_lightning_storm and modifier_leshrac_greater_lightning_storm_debuff"]
fn nihilism_goes_by_the_names_its_tooltips_have() {
    let (mut s, [leshrac, sven]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(12).scepter(),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(leshrac)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_cast();
    s.advance(500.ms());
    s.observe(sven).disarmed.assert_true();
    assert_eq!(
        [told(&s, leshrac), told(&s, sven)],
        [
            ["modifier_leshrac_decrepify_aura"],
            ["modifier_leshrac_decrepify"]
        ]
    );
}

#[test]
fn leshrac_shard_split_earth_projects_expanding_repeat_ground_zones() {
    // Stock Dota 7.42a (build 7029) Aghanim's Shard Split Earth: after Pulse 1 (0.35 s), the two
    // repeating pulses charge for 5.0 s each and expand by +45 radius per repeat. Both pending
    // repeat pulses are projected as public GroundZoneViews (visible to caster and enemies, with
    // enemy remaining_ticks redacted to zero).
    use dotaoss_proto::{Team, Ticks};
    use dotaoss_scenarios::helpers::fountain;
    use dotaoss_testkit::{ARENA_WEST, arena_east};

    let spot = arena_east(400);
    let nearby = arena_east(1050);
    let zones_at = |s: &TestServer, viewer: SeatHandle| -> Vec<(i32, Ticks)> {
        s.view_of(viewer)
            .ground_zones
            .iter()
            .filter(|z| {
                z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SPLIT_EARTH) && z.at == spot
            })
            .map(|z| {
                let radius = match z.shape {
                    dotaoss_proto::ZoneShape::Circle { radius } => radius,
                    dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
                    dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
                };
                (radius, z.remaining)
            })
            .collect()
    };

    let sampled = [nearby, fountain(Team::Dire)].map(|enemy_at| {
        let (mut s, [lesh, foe]) = TestServer::arena([
            Seat::rad(HeroId::LESHRAC)
                .level(10)
                .at(ARENA_WEST)
                .learn(Ab::SPLIT_EARTH, 4)
                .shard(),
            Seat::dire(HeroId::AXE).at(enemy_at),
        ])
        .at_game_time(60)
        .with_fog()
        .passive()
        .build();

        s.hero(lesh).cast_on(Ab::SPLIT_EARTH, spot).until_cast();
        // Wait past Pulse 1 (0.35 s) into the 5 s charge window for Pulse 2 (+45 radius).
        s.advance(1.5.s());
        assert_eq!(s.can_see(foe, lesh), enemy_at == nearby);
        let p2 = (zones_at(&s, lesh), zones_at(&s, foe));

        // Advance past Pulse 2 (5.35 s) into the 5 s charge window for Pulse 3 (+45 more radius).
        s.advance(5.0.s());
        let p3 = (zones_at(&s, lesh), zones_at(&s, foe));
        (p2, p3)
    });

    let [
        ((p2_own, p2_seen), (p3_own, p3_seen)),
        ((_, p2_fog), (_, p3_fog)),
    ] = sampled;
    assert_eq!(
        p2_own.len(),
        1,
        "caster sees Pulse 2 charging ring: {p2_own:?}"
    );
    assert_eq!(
        p3_own.len(),
        1,
        "caster sees Pulse 3 charging ring: {p3_own:?}"
    );
    assert!(p2_own[0].1 > Ticks::ZERO && p3_own[0].1 > Ticks::ZERO);
    assert_eq!(
        p3_own[0].0 - p2_own[0].0,
        45,
        "Shard Split Earth expands +45 radius per repeat"
    );
    // Enemies see both public pending Shard rings at the exact expanding radius, with timers zeroed.
    assert_eq!(p2_seen, [(p2_own[0].0, Ticks::ZERO)]);
    assert_eq!(p3_seen, [(p3_own[0].0, Ticks::ZERO)]);
    assert_eq!(p2_fog, [(p2_own[0].0, Ticks::ZERO)]);
    assert_eq!(p3_fog, [(p3_own[0].0, Ticks::ZERO)]);
}
