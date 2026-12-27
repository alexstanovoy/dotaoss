//! What a player is told of Pugna's spells: cast reach and Nether Ward zap events.

use dotaoss_proto::{AbilityId as Ab, EventKind, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: a spell's told reach leaves out what the caster's items add, where Dota's counts it (live act 900; dotaoss 700)"]
fn life_drain_tells_its_reach_with_aether_lens() {
    // Dota 7029: `GetEffectiveCastRange` 700, and 900 with the 200 of an Aether Lens, from where a
    // target 850 units away is drained in both games.
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(20)
            .learn(Ab::LIFE_DRAIN, 3)
            .item("item_aether_lens"),
        Seat::dire(HeroId::AXE).east(850).level(20),
    ])
    .passive()
    .build();
    let from = s.view(pugna).pos;
    s.hero(pugna)
        .cast_on(Ab::LIFE_DRAIN, foe)
        .until_damage_on(foe);
    // Control: cast from where Pugna stood.
    assert_eq!(s.view(pugna).pos, from);
    assert_eq!(s.view(pugna).ability(Ab::LIFE_DRAIN).range(), Some(900));
}

#[test]
#[ignore = "pv3 RED: Nether Ward zap emits no Landed event identifying the ward and strike location (only a Pugna-sourced Damaged event): expected 1 Landed event, dotaoss 0"]
fn nether_ward_zap_tells_a_landed_event_from_the_ward() {
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).level(6).learn(Ab::NETHER_WARD, 1),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .east(600)
            .learn(Ab::WARCRY, 1)
            .item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(150))
        .until_cast();
    let ward = s.summoned(pugna, Ab::NETHER_WARD, "npc_dota_pugna_nether_ward", 0);
    let ward_id = s.unit_view(ward).id;
    let foe_pos = s.view(foe).pos;
    s.advance(200.ms());

    let start = s.checkpoint();
    s.hero(foe).cast(Ab::WARCRY).until_cast();
    s.advance(300.ms());
    // Control: Nether Ward zapped Sven for 69 magic damage.
    assert_eq!(s.events_for(pugna).since(start).damaged(foe).total(), 69);

    let ward_inflictor = Inflictor::Ability(Ab::NETHER_WARD);
    let zaps: Vec<_> = s
        .events_for(pugna)
        .since(start)
        .raw()
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Landed {
                    inflictor,
                    caster,
                    at,
                    ..
                } if inflictor == ward_inflictor && caster == Some(ward_id) && at == foe_pos
            )
        })
        .collect();
    assert_eq!(zaps.len(), 1);
}
