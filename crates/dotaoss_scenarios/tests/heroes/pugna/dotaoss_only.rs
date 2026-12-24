//! What a player is told of how far Pugna's spells reach.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{Seat, TestServer};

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
    assert_eq!(s.view(pugna).ability(Ab::LIFE_DRAIN).range, Some(900));
}
