//! What a player sees of Hammer of Purity's healing.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Hammer of Purity's healing puts an icon on Omniknight, where Dota shows none (live act no modifier; dotaoss 1 effect)"]
fn hammer_of_purity_heals_without_an_icon() {
    // Dota 7029: Omniknight gains 31 health a second for 4 s, and `FindAllModifiers` lists
    // nothing on him but the passive's own `modifier_omniknight_hammer_of_purity`. No tooltip
    // names an effect of the healing either.
    let (mut s, [omni, foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(20)
            .learn(Ab::HAMMER_OF_PURITY, 4)
            .hp(600),
        Seat::dire(HeroId::AXE).east(150).level(20),
    ])
    .passive()
    .build();
    s.hero(omni)
        .cast_on(Ab::HAMMER_OF_PURITY, foe)
        .until_damage_on(foe);
    let start = s.checkpoint();
    s.advance(1500.ms());
    // Control: the healing is under way.
    let healed = s.events_for(omni).since(start).heals().on(omni).amounts();
    assert_eq!(healed, [31]);
    assert!(!s.view(omni).has_effect(Ef::HAMMER_OF_PURITY_HEAL));
}
