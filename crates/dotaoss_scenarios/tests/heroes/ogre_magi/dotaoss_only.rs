//! What the client is told about Ogre Magi: his ability bar, told cast ranges, and Fire Shield
//! charges (Dota 7.42a, build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ogre_magi_ability_bar_hides_unrefined_fireblast_fire_shield_and_dumb_luck() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // - Base (no Scepter/Shard): visible bar is [Fireblast, Ignite, Bloodlust, Multicast];
    //   Unrefined Fireblast, Fire Shield, and Dumb Luck are hidden.
    // - With Scepter + Shard: [Fireblast, Ignite, Bloodlust, Unrefined Fireblast, Fire Shield, Multicast].
    let (mut s, [ogre]) = TestServer::arena([Seat::rad(HeroId::OGRE_MAGI).level(1)]).build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        s.view(ogre)
            .abilities
            .iter()
            .filter(|a| a.visible())
            .map(|a| a.id)
            .collect()
    };
    assert_eq!(
        bar(&s),
        [Ab::FIREBLAST, Ab::IGNITE, Ab::BLOODLUST, Ab::MULTICAST]
    );
    s.hero(ogre).scepter().shard();
    s.advance(100.ms());
    assert_eq!(
        bar(&s),
        [
            Ab::FIREBLAST,
            Ab::IGNITE,
            Ab::BLOODLUST,
            Ab::UNREFINED_FIREBLAST,
            Ab::FIRE_SHIELD,
            Ab::MULTICAST,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Ignite AbilityView cast_range reports rank-1 700 across all ranks (live 7029 GetEffectiveCastRange 700/800/900/1000, dotaoss [Some(700); 4])"]
fn ignite_told_reach_grows_with_its_rank() {
    // Live Dota 7029 (`ogre_magi_ignite`): 700 / 800 / 900 / 1000 across ranks 1..=4.
    let (mut s, [ogre]) = TestServer::arena([Seat::rad(HeroId::OGRE_MAGI).level(18)]).build();
    let told = [(); 4].map(|()| {
        s.hero(ogre).learn(Ab::IGNITE, 1);
        s.advance(100.ms());
        s.view(ogre).ability(Ab::IGNITE).range()
    });
    assert_eq!(told, [700, 800, 900, 1000].map(Some));
}

#[test]
#[ignore = "pv3 RED: Fireblast AbilityView cast_range omits Aether Lens bonus (live 7029 GetEffectiveCastRange 725, dotaoss Some(525))"]
fn fireblast_told_reach_includes_an_aether_lens() {
    // Live Dota 7029 (`ogre_magi_fireblast`): 525 base, 725 with Aether Lens.
    let (mut s, [ogre]) = TestServer::arena([Seat::rad(HeroId::OGRE_MAGI)
        .level(7)
        .learn(Ab::FIREBLAST, 1)])
    .build();
    let reach = |s: &TestServer| s.view(ogre).ability(Ab::FIREBLAST).range();
    assert_eq!(reach(&s), Some(525));
    s.hero(ogre).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(725));
}

#[test]
fn fire_shield_tells_its_three_charges_and_duration() {
    // Live Dota 7029: `modifier_ogre_magi_smash_buff` has GetStackCount 3 and GetDuration 25.0.
    let (mut s, [ogre]) = TestServer::arena([Seat::rad(HeroId::OGRE_MAGI).level(10).shard()])
        .passive()
        .with_spectator()
        .build();
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    s.advance(100.ms());
    let view = s.view(ogre);
    assert_eq!(view.effect_duration(Ef::FIRE_SHIELD), Some(25.s()));
    assert_eq!(view.effect_stacks(Ef::FIRE_SHIELD), Some(3));
}
