//! What a client is told of the effects of Berserker's Sabatons (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Berserker's Sabatons goes by a name that Dota gives to an Armlet (live: modifier_item_berserkers_sabatons_active; dotaoss: modifier_item_armlet_unholy_strength)"]
fn berserkers_sabatons_rage_has_the_name_of_dota() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .item("item_berserkers_sabatons"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(sven)
        .use_item("item_berserkers_sabatons")
        .until_cast();
    s.advance(1.s());
    let told = s
        .view(sven)
        .effect_from(Inflictor::Item(item("item_berserkers_sabatons")))
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    // Live. dotaoss: `modifier_item_armlet_unholy_strength`.
    assert_eq!(told, Some("modifier_item_berserkers_sabatons_active"));
}

#[test]
#[ignore = "pv3 RED: nothing on ItemView tells whether Berserker's Sabatons is toggled on (live GetToggleState false then true; dotaoss tells the same ItemView twice)"]
fn berserkers_sabatons_tells_whether_it_is_switched_on() {
    use dotaoss_proto::{EffectId as Ef, ItemView};

    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .item("item_berserkers_sabatons"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let snapshot = |s: &TestServer| ItemView {
        sell_price: None,
        ..*s.view(sven).item("item_berserkers_sabatons")
    };
    s.advance(1.s());
    let off = snapshot(&s);
    s.hero(sven)
        .use_item("item_berserkers_sabatons")
        .until_cast();
    s.advance(1.s());
    let on = snapshot(&s);
    // Positive control: Unholy Strength toggle activated on Sven.
    assert!(s.view(sven).has_effect(Ef::UNHOLY_STRENGTH));
    assert_ne!(off, on);
}
