//! What the client is told of a Desolator, read off live Dota 7.42a (build 7029) with
//! `GetCurrentCharges` and `GetPhysicalArmorValue`.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer};

/// Live counts the damage that Soul Stealer has gathered on the item.
#[test]
#[ignore = "pv3 RED: a Desolator tells no charges: live reads 2 after a kill, dotaoss none"]
fn desolator_shows_what_it_has_stolen_as_charges() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_desolator"),
        Seat::dire(HeroId::LION).east(220),
    ])
    .passive()
    .build();
    s.set_hp(foe, 20);
    s.hero(lion).attack(foe).until_death_of(foe).hold();
    // Control: the kill has given its 2 damage.
    assert_eq!(s.view(lion).attack_damage, 108);
    assert_eq!(s.view(lion).item("item_desolator").charges, Some(2));
}

#[test]
#[ignore = "pv3 RED: Corruption has no stat row, so its tooltip cannot tell the armor it takes: live takes 6, dotaoss has none"]
fn corruption_has_a_stat_row_for_the_armor_it_takes() {
    let laying = Laying::unbonused(0).with_item(dotaoss_testkit::item("item_desolator"), 1, 0);
    let row = effect_stat(Ef::DESOLATOR_CORRUPTION, &laying);
    assert_eq!(row.map(|s| s.armor), Some(Fixed::from_int(-6)));
}
