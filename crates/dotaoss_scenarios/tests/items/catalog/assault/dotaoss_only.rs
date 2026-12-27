//! What a player is told of Assault Cuirass's two auras. The expected changes were read off a hero
//! with and without them on Dota 7.42a build 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Assault Cuirass's auras tell no numbers of their own, where Dota's tooltips read +5 armor, +30 attack speed and -5 armor (live act +5 and +30, -5; dotaoss None and None)"]
fn assault_cuirass_auras_tell_their_armor_and_attack_speed() {
    let (mut s, [sven, axe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(300)])
            .passive()
            .build();
    let bare = s.view(axe).armor;
    s.hero(sven).item("item_assault");
    s.advance(600.ms());
    // Control: the aura itself works, and by as much.
    assert_eq!(bare - s.view(axe).armor, Fixed::from_int(5));
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_assault"), 1, 0);
    let told = [Ef::ASSAULT_POSITIVE_ARMOR, Ef::ASSAULT_NEGATIVE_ARMOR].map(|aura| {
        effect_stat(aura, &laying)
            .map(|stat| (stat.delta.armor_tenths, stat.delta.attack_speed))
    });
    assert_eq!(told, [Some((50, 30)), Some((-50, 0))]);
}
