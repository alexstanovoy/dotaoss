//! What the client is told about Hand of Midas. `observe()` does not see it, so every value below
//! was read off live Dota 7029.

use dotaoss_proto::{EventKind, ItemView};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

/// The item as it is told, less its price at the shop, which falls once the refund window is over.
fn told(s: &TestServer, hero: SeatHandle) -> ItemView {
    ItemView {
        sell_price: None,
        ..*s.view(hero).item("item_hand_of_midas")
    }
}

#[test]
#[ignore = "pv3 RED: nothing tells when the next charge comes: live runs a 90 s clock around the \
            charges, Rust tells the same item 30 s apart"]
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
#[ignore = "pv3 RED: nothing tells the gold of Transmute: live +160 over the creep, Rust an \
            EventKind::Died of 0 gold and no award"]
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
    let told: i32 = s
        .events_for(sven)
        .since(cast)
        .all()
        .filter_map(|event| match &event.kind {
            EventKind::Died { gold, awards, .. } => {
                let awards = awards.iter().flat_map(|awards| awards.iter());
                Some(gold + awards.map(|award| award.amount).sum::<i32>())
            }
            _ => None,
        })
        .sum();
    assert_eq!(told, 160);
}
