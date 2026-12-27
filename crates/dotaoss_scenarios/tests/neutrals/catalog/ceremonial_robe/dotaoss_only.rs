//! What the client is told about Ceremonial Robe's aura debuff (`modifier_ceremonial_robe_aura`,
//! `-10%` magic resistance and `-10%` status resistance) beside live Dota 7.42a (`build 7029`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::EffectId as Ef;

#[test]
#[ignore = "pv3 RED: Ceremonial Robe aura debuff has no stat row for its -10% magic and status resistance cuts (live -10%, -10%; dotaoss None)"]
fn ceremonial_robe_has_a_stat_row_for_its_magic_and_status_resist_cuts() {
    let laying =
        Laying::unbonused(0).with_item(dotaoss_testkit::item("item_ceremonial_robe"), 1, 0);
    let row = effect_stat(Ef::CEREMONIAL_ROBE, &laying);
    assert_eq!(
        row.map(|s| (s.delta.magic_resist_pct, s.delta.status_resist_pct)),
        Some((-10, -10))
    );
}
