//! What the client is told about Headdress, read off live Dota 7.42a (build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, Fixed};
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: Headdress Regeneration Aura has no stat row for its tooltip health regen: \
            live grants +2.0 HP/s, dotaoss effect_stat returns None"]
fn headdress_aura_has_a_stat_row_for_its_health_regen() {
    let laying = Laying::unbonused(0).with_item(item("item_headdress"), 1, 0);
    let regen = effect_stat(Ef::HEADDRESS_AURA, &laying).map(|stat| stat.hp_regen);
    assert_eq!(regen, Some(Fixed::from_int(2)));
}
