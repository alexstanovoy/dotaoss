//! What the client is told about Mage Slayer (`item_mage_slayer`).
//! `observe()` does not read tooltip stat rows, so expected values match live Dota 7.42a build 7029.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::EffectId as Ef;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Mage Slayer debuff has no effect_stat row for its -40% spell amp reduction: live -40%, Rust None"]
fn mage_slayer_debuff_tells_its_spell_amp_reduction() {
    let laying = Laying::unbonused(0).with_item(item("item_mage_slayer"), 1, 0);
    let told = effect_stat(Ef::MAGE_SLAYER_DEBUFF, &laying).map(|stat| stat.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            spell_amp_pct: -40,
            ..StatDelta::ZERO
        })
    );
}
