//! What the client of a hero with a Harmonizer is told, read off live Dota 7.42a (build 7029) with
//! `FindAllModifiers`.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// Live's `modifier_item_harmonizer` is not hidden: "Mana costs reduced by ... Spell Lifesteal
/// increased by ...".
#[test]
#[ignore = "pv3 RED: no effect tells what a Harmonizer gives right now: live shows one, dotaoss none"]
fn harmonizer_shows_an_effect_on_its_owner() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4)
            .neutral(3, "item_harmonizer", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER).east(1000),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: it is at work on the mana cost, 120 less 7 % for the one ability ready.
    let slave = s.view(lina).as_view().abilities[0];
    assert_eq!(slave.id, Ab::DRAGON_SLAVE);
    assert_eq!(slave.mana_cost(), Some(111));
    let harmonizer = Inflictor::Item(item("item_harmonizer"));
    assert!(s.view(lina).has_effect_from(harmonizer));
}
