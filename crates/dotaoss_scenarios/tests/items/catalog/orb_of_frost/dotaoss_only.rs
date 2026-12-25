//! What the client is told about Orb of Frost (`item_orb_of_frost`). Every expected value below
//! was read off live Dota 7029 (`items.txt`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Orb of Frost's modifier_orb_of_frost_debuff has no effect_stat row for its \
            slow and heal reduction: live -6%/-13% slow and -15% heal cut, Rust None"]
fn orb_of_frost_debuff_has_a_stat_row_for_its_slow_and_heal_cut() {
    let laying = Laying::unbonused(0).with_item(item("item_orb_of_frost"), 1, 0);
    let stat = effect_stat(Ef::FROST, &laying);
    assert!(
        stat.is_some(),
        "expected an effect_stat row for modifier_orb_of_frost_debuff (-6%/-13% slow, -15% heal cut)"
    );
}
