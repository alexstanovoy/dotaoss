//! What the client is told about Hand of Midas. `observe()` does not see it, so every value below
//! was read off live Dota 7029.

use dotaoss_proto::{EventKind, ItemView};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

/// The item as it is told, less its price at the shop, which falls once the refund window is over.
fn told(s: &TestServer, hero: SeatHandle) -> ItemView {
    let mut item = *s.view(hero).item("item_hand_of_midas");
    item.set_sell_price(None);
    item
}

#[test]
fn hand_of_midas_tells_how_long_its_next_charge_takes() {
    let (mut s, [sven, _]) = duel(
        Seat::rad(Hero::SVEN).item("item_hand_of_midas"),
        dire(Hero::LINA, 900),
    );
    s.advance(20.s());
    let early = told(&s, sven);
    s.advance(30.s());
    let late = told(&s, sven);
    // Control: the second charge has not come between the two.
    assert_eq!((early.charges, late.charges), (Some(1), Some(1)));
    assert_ne!(early, late, "30 s of the clock are gone");
}

#[test]
fn transmute_tells_its_160_gold() {
    let (mut s, [sven, _]) = duel(
        Seat::rad(Hero::SVEN).item("item_hand_of_midas"),
        dire(Hero::LINA, 900),
    );
    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_offset(300, 0));
    s.advance(100.ms());
    let gold = s.player(sven).gold();
    let cast = s.checkpoint();
    s.hero(sven)
        .use_item_on("item_hand_of_midas", creep)
        .until_cast();
    s.advance(100.ms());
    // Control: the purse took it.
    assert_eq!(s.player(sven).gold() - gold, 160);
    let slot = s.player(sven).slot;
    let told: i32 = s
        .events_for(sven)
        .since(cast)
        .all()
        .filter_map(|event| match &event.kind {
            EventKind::Paid {
                to,
                payment: dotaoss_proto::Payment::Gold { amount, .. },
                ..
            } if *to == slot => Some(*amount),
            _ => None,
        })
        .sum();
    assert_eq!(told, 160);
}
