//! What the client is told about Pipe of Insight. `observe()` does not see it, so every value below
//! was read off live Dota 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
#[ignore = "pv3 RED: the magic resistance of Insight Aura has no stat row for its tooltip: live \
            +8%, Rust None"]
fn insight_aura_tells_its_8_percent_magic_resistance() {
    let laying = Laying::unbonused(0).with_item(item("item_pipe"), 1, 0);
    let resistance = effect_stat(Ef::PIPE_AURA, &laying)
        .map(|stat| i32::from(stat.delta.magic_resist_pct) * 100 + stat.magic_resist_bp);
    assert_eq!(resistance, Some(800));
}
