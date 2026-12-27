//! What the client is told about Puck: the order of its bar and the reach of its casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Puckish is told after Dream Coil: live [Illusory Orb, Waning Rift, Phase Shift, Ethereal Jaunt, Puckish, Dream Coil], dotaoss swaps the last two"]
fn puckish_sits_before_dream_coil() {
    let (s, [puck]) = TestServer::arena([Seat::rad(HeroId::PUCK).level(12)]).build();
    let hero = s.view(puck);
    let shown = hero.abilities.iter().filter(|a| a.visible());
    let bar: Vec<_> = shown.map(|a| a.id).collect();
    let basics = [
        Ab::ILLUSORY_ORB,
        Ab::WANING_RIFT,
        Ab::PHASE_SHIFT,
        Ab::ETHEREAL_JAUNT,
    ];
    assert_eq!(bar[..4], basics, "the first four are in order");
    assert_eq!(bar[4..], [Ab::PUCKISH, Ab::DREAM_COIL]);
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 950 with an Aether Lens, dotaoss 750"]
fn dream_coil_reach_includes_an_aether_lens() {
    let (mut s, [puck]) =
        TestServer::arena([Seat::rad(HeroId::PUCK).level(12).learn(Ab::DREAM_COIL, 1)]).build();
    assert_eq!(s.view(puck).ability(Ab::DREAM_COIL).range(), Some(750));
    s.hero(puck).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(puck).ability(Ab::DREAM_COIL).range(), Some(950));
}
