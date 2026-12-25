//! What the client is told about Bottle's regeneration buff beside live Dota 7.42a (`build 7029`):
//! `GetHealthRegen` delta = `+40.741` HP/s (`110 / 2.7`), `GetManaRegen` delta = `+22.222` mana/s (`60 / 2.7`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Bottle regeneration has no stat row for its HP and mana regen (live +40.741 HP/s, +22.222 mana/s; dotaoss None)"]
fn bottle_regeneration_has_a_stat_row_for_its_hp_and_mana_regen() {
    let row = effect_stat(Ef::BOTTLE_REGENERATION, &Laying::unbonused(0));
    assert!(
        row.is_some(),
        "expected stat row for Bottle regeneration (+40.74 HP/s, +22.22 mana/s), got None"
    );
}
