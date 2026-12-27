//! What the client is told about Clarity (`item_clarity`): item cast range with an Aether Lens
//! and its mana regeneration effect stat row. Every expected value below was read off live Dota
//! 7029 (`GetEffectiveCastRange`, `items.txt`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Clarity's told reach leaves out the holder's cast range bonuses: live 450 \
            with an Aether Lens, Rust 250"]
fn clarity_reach_includes_an_aether_lens() {
    let (mut s, [lina, _]) = duel(
        Seat::rad(Hero::LINA).item("item_clarity"),
        Seat::dire(Hero::SVEN).east(900),
    );
    s.advance(100.ms());
    // Control: bare Clarity cast range is 250.
    assert_eq!(s.view(lina).item("item_clarity").range().unwrap(), 250);
    s.hero(lina).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(lina).item("item_clarity").range().unwrap(), 450);
}

#[test]
#[ignore = "pv3 RED: Clarity's modifier_clarity_potion has no effect_stat row for its mana \
            regeneration: live 6 mana/s, Rust None"]
fn clarity_potion_has_a_stat_row_for_its_mana_regeneration() {
    let laying = Laying::unbonused(0).with_item(item("item_clarity"), 1, 0);
    let regen = effect_stat(Ef::CLARITY, &laying)
        .map(|stat| Fixed::from_ratio(i32::from(stat.delta.mana_regen_hundredths), 100));
    assert_eq!(regen, Some(Fixed::from_int(6)));
}
