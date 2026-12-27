//! Legacy non-VScript coverage preserved from the previous suite: Ice Spire destruction gold and
//! the fog-hidden Chain Frost linger. These scenarios use fog of war, Ability Draft, buildings or
//! gold, which the live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot replay, so
//! they run in dotaoss only.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags as Sf};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{dire, rad};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east};

fn spawn_ice_spire(ab: Ab) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [lich, drow]) = TestServer::arena([
        rad(HeroId::LICH, 6, &[(ab, 1)]).shard().no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER).east(540),
    ])
    .build();
    s.hero(drow).disarm_self(0.05.s());
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(320))
        .until_cast();
    let spire = s.wait_spawn(lich, "Ice Spire stands", |u| {
        u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
    });
    (s, lich, drow, spire)
}

#[test]
fn ice_spire_destruction_casts_frost_blast_and_pays_20_unreliable_gold() {
    let (mut s, _, drow, spire) = spawn_ice_spire(Ab::FROST_BLAST);
    s.hero(drow).at(arena_east(470)).stop();
    let unreliable = |s: &TestServer| {
        let p = s.player(drow);
        p.gold() - p.reliable_gold()
    };
    let gold0 = unreliable(&s);
    let hits = s
        .measure(drow, |s| {
            s.hero(drow).attack(spire);
            s.wait_gone(spire);
            s.advance(100.ms());
        })
        .damaged(drow)
        .by_ability(Ab::FROST_BLAST)
        .count();
    assert_eq!((hits, unreliable(&s) - gold0), (1, 20));
}

/// Legacy (part 1 of `chain_frost_linger_respects_fow_stays_anchored_after_death_and_cleans_up`;
/// part 2, "linger stays anchored at the death spot", is contradicted by live Dota 7029 and pinned
/// by `lich_chain_frost_frostbound_ends_when_victim_dies`).
#[test]
fn chain_frost_linger_skips_invisible_enemy_in_fog() {
    // FoW: lingering Chain Frost must not bounce to an invisible enemy and expires after ~2s.
    let (mut s, [lich, foe, hidden]) = TestServer::arena([
        rad(HeroId::LICH, 18, &[(Ab::CHAIN_FROST, 3)]),
        dire(HeroId::PUDGE, 350, 20, &[]),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(hidden)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed();
    s.wait_status(hidden, Sf::INVISIBLE);
    let hidden_hp = s.view(hidden).hp;

    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, foe)
        .until_damage_on(foe);
    s.advance(2.6.s());
    assert_eq!(s.view(hidden).hp, hidden_hp);
    s.hero(hidden).move_to(arena_east(400));
    s.advance(0.5.s());
    assert_eq!(s.view(hidden).hp, hidden_hp);
}
