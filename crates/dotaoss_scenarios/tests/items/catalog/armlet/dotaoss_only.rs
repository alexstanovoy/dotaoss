//! What the client is told about Armlet of Mordiggian. `observe()` does not see it, so every value
//! below was read off live Dota 7029 (`GetToggleState`, `GetHealthRegen`, and the stats the
//! modifier gives).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::ItemView;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

/// The item as it is told, less its price at the shop, which falls once the refund window is over.
fn told(s: &TestServer, hero: SeatHandle) -> ItemView {
    ItemView {
        sell_price: None,
        ..*s.view(hero).item("item_armlet")
    }
}

#[test]
#[ignore = "pv3 RED: nothing tells whether Armlet is on, so its icon never changes: live toggle \
            state false, then true, Rust the same item twice"]
fn armlet_tells_whether_it_is_switched_on() {
    let (mut s, [sven, _]) = duel(
        Seat::rad(Hero::SVEN).level(10).item("item_armlet"),
        dire(Hero::LINA, 900),
    );
    s.advance(1.s());
    let off = told(&s, sven);
    s.hero(sven).use_item("item_armlet");
    s.advance(1.s());
    let on = told(&s, sven);
    // Control: the switch itself works.
    assert!(s.view(sven).has_effect(Ef::UNHOLY_STRENGTH));
    assert_ne!(off, on);
}

#[test]
#[ignore = "pv3 RED: the health regeneration told under Unholy Strength takes its 45 health per \
            second of drain off: live 11.3 -> 13.8, Rust 11.3 -> -31.2"]
fn armlet_drain_is_not_part_of_the_health_regeneration_told() {
    let (mut s, [sven, _]) = duel(
        Seat::rad(Hero::SVEN).level(10).item("item_armlet"),
        dire(Hero::LINA, 900),
    );
    s.advance(100.ms());
    let off = s.view(sven).as_view().hp_regen;
    s.hero(sven).use_item("item_armlet");
    s.advance(1.s());
    let on = s.view(sven).as_view().hp_regen;
    // 25 strength at 0.1 health regeneration each.
    let gain = (on - off - Fixed::from_ratio(5, 2)).abs();
    assert!(gain <= Fixed::from_ratio(1, 100), "{off} -> {on}");
}

#[test]
#[ignore = "pv3 RED: Unholy Strength has no stat row for its tooltip: live 35 damage, 25 strength \
            and 4 armor, Rust None"]
fn unholy_strength_tells_its_damage_strength_and_armor() {
    let laying = Laying::unbonused(0).with_item(item("item_armlet"), 1, 0);
    let told = effect_stat(Ef::UNHOLY_STRENGTH, &laying).map(|stat| {
        (
            stat.delta.damage,
            Fixed::from_ratio(i32::from(stat.delta.str_tenths), 10) + stat.strength,
            Fixed::from_ratio(i32::from(stat.delta.armor_tenths), 10) + stat.armor,
        )
    });
    assert_eq!(told, Some((35, Fixed::from_int(25), Fixed::from_int(4))));
}
