//! What the client is told about Radiance. `observe()` does not see it, so every value below was
//! read off live Dota 7029 (`GetToggleState`).

use dotaoss_proto::ItemView;
use dotaoss_scenarios::helpers::prelude::*;

/// The item as it is told, less its price at the shop, which falls once the refund window is over.
fn told(s: &TestServer, hero: SeatHandle) -> ItemView {
    ItemView {
        sell_price: None,
        ..*s.view(hero).item("item_radiance")
    }
}

#[test]
#[ignore = "pv3 RED: nothing tells whether Radiance burns, so its icon never changes: live toggle \
            state false, then true, Rust the same item twice"]
fn radiance_tells_whether_it_is_switched_on() {
    let (mut s, [sven, foe]) = duel(
        Seat::rad(Hero::SVEN).item("item_radiance"),
        dire(Hero::LINA, 300),
    );
    s.advance(1.s());
    let first = told(&s, sven);
    let burned = s.view(foe).has_effect(Ef::RADIANCE_DEBUFF);
    s.hero(sven).use_item("item_radiance");
    s.advance(8.s());
    let second = told(&s, sven);
    // Control: the switch itself works.
    assert_ne!(s.view(foe).has_effect(Ef::RADIANCE_DEBUFF), burned);
    assert_ne!(first, second);
}
