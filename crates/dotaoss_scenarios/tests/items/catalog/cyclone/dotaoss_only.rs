//! What the client is told about the reach of Eul's Scepter and the other aimed items.
//! `observe()` does not see it, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

/// Aimed items and the reach of each in the hands of a hero with an Aether Lens.
const REACH_WITH_AETHER_LENS: [(&str, i32); 8] = [
    ("item_cyclone", 750),
    ("item_wind_waker", 750),
    ("item_orchid", 1100),
    ("item_sphere", 900),
    ("item_hand_of_midas", 800),
    ("item_holy_locket", 800),
    ("item_solar_crest", 1200),
    ("item_roshans_banner", 1400),
];

fn reach_told(item: &'static str, lens: bool) -> i32 {
    let lion = Seat::rad(Hero::LION).item(item);
    let lion = if lens {
        lion.item("item_aether_lens")
    } else {
        lion
    };
    let (s, [lion, _]) = duel(lion, dire(Hero::LINA, 900));
    s.view(lion).item(item).range().unwrap()
}

#[test]
#[ignore = "pv3 RED: the reach told of an item leaves out the cast range of its owner's other \
            items: with Aether Lens Eul's Scepter live 750, Rust 550, and so for every aimed item"]
fn aether_lens_adds_200_to_the_reach_of_every_aimed_item() {
    // Control: without the lens each reaches 200 less.
    for (item, reach) in REACH_WITH_AETHER_LENS {
        assert_eq!(reach_told(item, false), reach - 200, "{item}");
    }
    let told = REACH_WITH_AETHER_LENS.map(|(item, _)| (item, reach_told(item, true)));
    assert_eq!(told, REACH_WITH_AETHER_LENS);
}
