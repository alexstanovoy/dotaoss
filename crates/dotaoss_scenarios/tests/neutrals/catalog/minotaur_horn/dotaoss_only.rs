//! What a player sees of Minotaur Horn, as `FindAllModifiers` lists it on Dota 7.42a build 7029.

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Minotaur Horn's immunity wears Black King Bar's name and icon, where Dota's has its own (live act modifier_minotaur_horn_immune; dotaoss modifier_black_king_bar_immune)"]
fn minotaur_horn_wears_its_own_name() {
    let (mut s, [axe, _]) = duel(
        Seat::rad(Hero::AXE).neutral(4, "item_minotaur_horn", None),
        Seat::dire(Hero::LINA).east(800),
    );
    s.hero(axe).use_neutral().until_cast();
    // Control: he is immune.
    assert!(s.view(axe).has_status(Sf::DEBUFF_IMMUNE));
    let worn: Vec<_> = s
        .view(axe)
        .effects
        .iter()
        .filter_map(|effect| dotaoss_core::effect_def(effect.id))
        .map(|effect| effect.key)
        .filter(|key| key.ends_with("_immune"))
        .collect();
    assert_eq!(worn, ["modifier_minotaur_horn_immune"]);
}
