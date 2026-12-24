//! What the client is told about Polliwog Charm. `observe()` does not see it, so every value below
//! was read off live Dota 7029 (`FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the buff of Polliwog Charm shows as a Healing Salve: live \
            modifier_item_polliwog_charm_buff, Rust modifier_flask_healing"]
fn polliwog_charm_buff_is_told_under_its_own_name() {
    let (mut s, [lion, ally, _]) = arena_passive([
        Seat::rad(Hero::LION).neutral(1, "item_polliwog_charm", None),
        Seat::rad(Hero::SVEN).east(300),
        dire(Hero::PUDGE, 900),
    ]);
    s.set_hp(ally, 200);
    s.advance(100.ms());
    s.hero(lion).use_neutral_on(ally).until_cast();
    let view = s.view(ally);
    let rows = &view.as_view().effects;
    // Control: one row of 14 seconds is there.
    assert_eq!(rows.len(), 1);
    assert_eq!(view.effect_duration(rows[0].id), Some(14.s()));
    assert_eq!(rows[0].id.key(), Some("modifier_item_polliwog_charm_buff"));
}
