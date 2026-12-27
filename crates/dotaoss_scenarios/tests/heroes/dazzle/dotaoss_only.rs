//! What a player is told of how far Dazzle's spells reach.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a spell's told reach stays that of rank 1, where Dota's grows with its rank (live act 800; dotaoss 500)"]
fn poison_touch_tells_the_reach_of_its_rank() {
    // Dota 7029: `GetCastRange` 800 at rank 4, and a rank 4 Poison Touch hits 750 units away in
    // both games.
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(20)
            .learn(Ab::POISON_TOUCH, 4),
        Seat::dire(HeroId::AXE).east(750).level(20),
    ])
    .passive()
    .build();
    let from = s.view(dazzle).pos;
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_damage_on(foe);
    // Control: cast from where Dazzle stood.
    assert_eq!(s.view(dazzle).pos, from);
    assert_eq!(s.view(dazzle).ability(Ab::POISON_TOUCH).range(), Some(800));
}

#[test]
#[ignore = "pv3 RED: Nothl Projection with Aghanim's Shard tells its bare cast range instead of +200 Shard range: live GetEffectiveCastRange 650, dotaoss 450"]
fn nothl_projection_shard_tells_its_650_cast_range() {
    // Dota 7029 `GetEffectiveCastRange`: 450 bare, 650 with Aghanim's Shard.
    let (mut s, [dazzle, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(18)
            .learn(Ab::NOTHL_PROJECTION, 3),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: bare Nothl Projection tells 450.
    assert_eq!(
        s.view(dazzle).ability(Ab::NOTHL_PROJECTION).range(),
        Some(450)
    );
    s.hero(dazzle).shard();
    assert_eq!(
        s.view(dazzle).ability(Ab::NOTHL_PROJECTION).range(),
        Some(650)
    );
}
