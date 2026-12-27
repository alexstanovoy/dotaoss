//! What a client is told of the effects of Orb of Corrosion (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected name is the
//! `GetName` of the modifier a dedicated build 7029 server puts on in the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

/// A client finds the tooltip, the icon and the particles of an effect by its name.
#[test]
#[ignore = "pv3 RED: an effect of Orb of Corrosion goes by a name that Dota gives to none (live: modifier_orb_of_corrosion_debuff; dotaoss: modifier_item_orb_of_corrosion_debuff)"]
fn orb_of_corrosion_debuff_has_the_name_of_dota() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_orb_of_corrosion"),
        Seat::dire(HeroId::LION).east(130).item("item_heart"),
    ])
    .no_auto_attack()
    .with_spectator()
    .build();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    let told = s
        .view(lion)
        .effect_from(Inflictor::Item(item("item_orb_of_corrosion")))
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    // Live. dotaoss: `modifier_item_orb_of_corrosion_debuff`.
    assert_eq!(told, Some("modifier_orb_of_corrosion_debuff"));
}

#[test]
#[ignore = "pv3 RED: Orb of Corrosion debuff has no effect_stat row for its -2 armor reduction: live -2.0 armor, Rust None"]
fn orb_of_corrosion_debuff_tells_its_armor_reduction() {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::{EffectId as Ef, Fixed};

    let laying = Laying::unbonused(0).with_item(item("item_orb_of_corrosion"), 1, 0);
    let armor = effect_stat(Ef::ORB_OF_CORROSION_DEBUFF, &laying)
        .map(|stat| Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor);
    assert_eq!(armor, Some(Fixed::from_int(-2)));
}
