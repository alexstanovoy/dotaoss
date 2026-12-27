//! What the client is told about Bounty Hunter beside live Dota 7.42a (`build 7029`):
//! ability bar order, Shard visibility, told Shuriken Toss reach, Track `effect_stat`, and
//! Track fog-of-war vision without the L25R talent.
//!
//! Each expected value was read directly off a dedicated build 7029 server
//! (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`, `CanEntityBeSeenByMyTeam`).

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, effect};

/// Visible buttons on the hero's ability bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    view.abilities
        .iter()
        .filter(|button| button.visible())
        .filter_map(|button| button.id.key())
        .collect()
}

/// Live Dota 7029: without Aghanim's Shard, `bounty_hunter_wind_walk_ally` is hidden and
/// `bounty_hunter_big_game_hunter` sits before `bounty_hunter_track`.
#[test]
fn bounty_hunter_ability_bar_order_and_shard_visibility() {
    let (s, [bh, _]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();
    assert_eq!(
        bar(&s, bh),
        [
            "bounty_hunter_shuriken_toss",
            "bounty_hunter_jinada",
            "bounty_hunter_wind_walk",
            "bounty_hunter_big_game_hunter",
            "bounty_hunter_track",
        ]
    );

    let (s_shard, [bh_shard, _]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).shard(),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .build();
    assert_eq!(
        bar(&s_shard, bh_shard),
        [
            "bounty_hunter_shuriken_toss",
            "bounty_hunter_jinada",
            "bounty_hunter_wind_walk",
            "bounty_hunter_wind_walk_ally",
            "bounty_hunter_big_game_hunter",
            "bounty_hunter_track",
        ]
    );
}

/// Live Dota 7029 (`GetEffectiveCastRange`): Shuriken Toss tells `375` at rank 1, `525` at rank 4,
/// and `600` with Aghanim's Scepter.
#[test]
#[ignore = "pv3 RED: Shuriken Toss told cast range leaves out rank and Scepter upgrades: live 525 at rank 4 and 600 with Scepter, dotaoss 375"]
fn shuriken_toss_told_reach_follows_rank_and_scepter() {
    let reach = |seat: Seat| {
        let (s, [bh, _]) = TestServer::arena([seat, Seat::dire(HeroId::LINA).east(800)])
            .passive()
            .build();
        s.view(bh).ability_range(Ab::SHURIKEN_TOSS)
    };
    assert_eq!(
        reach(
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(7)
                .learn(Ab::SHURIKEN_TOSS, 1)
        ),
        375
    );
    assert_eq!(
        reach(
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(7)
                .learn(Ab::SHURIKEN_TOSS, 4)
        ),
        525
    );
    assert_eq!(
        reach(
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(7)
                .learn(Ab::SHURIKEN_TOSS, 4)
                .scepter()
        ),
        600
    );
}

/// Stock Dota 7029 `modifier_bounty_hunter_track` tooltip prints
/// `%dMODIFIER_PROPERTY_INCOMING_DAMAGE_PERCENTAGE%%%` (`6/10/14%` by rank).
#[test]
#[ignore = "pv3 RED: modifier_bounty_hunter_track has no effect_stat row for its tooltip's incoming damage amplification: stock 14% (1400 bp) at rank 3, dotaoss None"]
fn track_tells_its_incoming_damage_amplification() {
    let laying = Laying::unbonused(2);
    let told = effect_stat(effect("modifier_bounty_hunter_track"), &laying).map(|s| s.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            incoming_damage_bp: 1400,
            ..StatDelta::ZERO
        })
    );
}

/// Live Dota 7029 (`dota_all_vision 0`): Track without the L25R vision talent reveals only the
/// tracked hero itself (`foe1_vis = true`) and does NOT grant 400-unit ground vision around it
/// (`foe2_at_220u_vis = false`).
#[test]
#[ignore = "pv3 RED: BOUNTY_HUNTER_TRACK sets with_caster_sight(400, true) unconditionally without L25R: live Dota 7029 hides a bystander 220u from a tracked hero (false), dotaoss reveals it (true)"]
fn track_without_l25r_does_not_reveal_adjacent_enemies() {
    let (mut s, [bh, tracked, bystander]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(12)
            .learn(Ab::TRACK, 2),
        Seat::dire(HeroId::LION).east(300),
        Seat::dire(HeroId::SVEN).east(520), // 220u from tracked Lion
    ])
    .passive()
    .with_fog()
    .build();

    s.hero(bh).cast_on(Ab::TRACK, tracked).until_cast();
    // Move BH far away so only Track can supply vision.
    s.hero(bh).at(arena_east(-3500)).hold();
    s.advance(500.ms());

    // Control: the tracked enemy itself remains visible.
    assert!(
        s.view_of(bh).seat_hero(tracked).is_some(),
        "tracked target must remain visible to Bounty Hunter"
    );
    // Without L25R, Track must NOT reveal an adjacent enemy 220u away.
    assert!(
        s.view_of(bh).seat_hero(bystander).is_none(),
        "Track without L25R wrongly revealed a bystander 220u from the tracked hero"
    );
}
