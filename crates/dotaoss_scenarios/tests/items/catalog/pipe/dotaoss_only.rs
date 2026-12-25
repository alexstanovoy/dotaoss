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

#[test]
#[ignore = "pv3 RED: Pipe of Insight barrier modifier row prints its remaining barrier points as stacks instead of 0 (live: None (0); dotaoss: Some(425))"]
fn pipe_barrier_row_has_no_stack_count() {
    // Live Dota 7029: `modifier_item_pipe_barrier` reports `GetStackCount() == 0` (`stacks: None`);
    // remaining barrier points belong on `UnitView.barriers`, not on `EffectView.stacks`.
    let (mut s, [lion, _]) = duel(
        Seat::rad(Hero::LION).item("item_pipe"),
        dire(Hero::LION, 900),
    );
    s.hero(lion).use_item("item_pipe").until_cast();
    let view = s.view(lion);
    // Control: BarrierView reports the 425 Magical barrier.
    assert!(
        view.barriers
            .iter()
            .any(|b| b.effect == Some(Ef::PIPE_BARRIER) && b.remaining == 425)
    );
    let row = view
        .effects
        .iter()
        .find(|row| row.id == Ef::PIPE_BARRIER)
        .expect("Pipe Barrier effect row present");
    assert_eq!(row.stacks, None);
}
