//! Preserved DotaOSS-only legacy Lycan tests exercising modes that `ScenarioRecorder` marks
//! `UnsupportedReason` (`ResetHero`, `immortal_structures` / `nearest_tower`, raw per-swing event timing).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

use dotaoss_scenarios::helpers::rad;

#[test]
fn lycan_wolf_bite_reset_hero_ends_buff_on_ally() {
    let (mut s, [lycan, ally, _]) = TestServer::arena([
        rad(HeroId::LYCAN, 12, &[(Ab::SHAPESHIFT, 1)]).scepter(),
        Seat::rad(HeroId::SNIPER).east(120),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();

    s.hero(lycan)
        .cast_on(Ab::WOLF_BITE, ally)
        .until_effect(ally, Ef::SHAPESHIFT);
    s.hero(lycan).reset_hero();
    s.observe(ally).has_effect(Ef::SHAPESHIFT).assert_false();
}

#[test]
fn lycan_shapeshift_does_not_crit_structures() {
    let (mut s, [lycan, _]) = TestServer::arena([
        rad(HeroId::LYCAN, 18, &[(Ab::SHAPESHIFT, 3)])
            .items(["item_moon_shard", "item_moon_shard"]),
        Seat::dire(HeroId::SVEN),
    ])
    .map(DOTA_ID)
    .immortal_structures(true)
    .build();
    let t1 = s.nearest_tower(lycan, Team::Dire, Vec2::from_ints(7500, 7500));
    let t1_pos = s.unit_view(t1).pos;
    s.hero(lycan).at(t1_pos + Vec2::from_ints(-180, 0));

    let max_hit = |s: &mut TestServer, dur| {
        s.measure(lycan, |s| {
            s.hero(lycan).attack(t1);
            s.advance(dur);
        })
        .damaged(t1)
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0)
    };
    let max_normal = max_hit(&mut s, 2.5.s());
    assert!(max_normal > 10);

    s.hero(lycan)
        .refresh()
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);
    assert!(max_hit(&mut s, 6.s()) * 10 <= max_normal * 14);
}

/// A level-four wolf's 0.33 s attack point and 0.64 s backswing exceed its 0.9 s
/// attack period. At 100 attack speed each subsequent hit is still 0.9 × 30 = 27 ticks apart.
#[test]
fn dotaoss_bug_level_four_wolves_attack_every_0_9_seconds() {
    let (mut s, [lycan, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4)
            .disarmed()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .east(300)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_damage_on(pudge);
    let first = s.checkpoint();
    s.advance(4.s());
    let mut swings = Vec::new();
    for event in s
        .events_for(lycan)
        .since(first)
        .damaged(pudge)
        .by_attack()
        .iter()
    {
        if let EventKind::Damaged {
            source: Some(wolf), ..
        } = event.kind
        {
            swings.push((wolf, event.time));
        }
    }
    let wolf = swings.first().expect("a wolf hits again").0;
    let times: Vec<_> = swings
        .iter()
        .filter(|(w, _)| *w == wolf)
        .map(|(_, t)| *t)
        .collect();
    assert!(times.len() >= 3, "wolf swings: {times:?}");
    for pair in times.windows(2) {
        assert_eq!(pair[1] - pair[0], 900.ms(), "wolf swings: {times:?}");
    }
}
