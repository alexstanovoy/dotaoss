//! Direct reads of a unit's disclosed defenses.
use dotaoss_proto::{BarrierKind, StatusFlags, UnitView};

/// Summed remaining barrier absorption on a unit, kept strictly separated by [`BarrierKind`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarrierTotals {
    pub physical: i32,
    pub magical: i32,
    pub all: i32,
}

/// Sums the visible barriers worn by `unit`, separated by [`BarrierKind`].
#[must_use]
pub fn barrier_totals(unit: &UnitView) -> BarrierTotals {
    let mut totals = BarrierTotals::default();
    for barrier in &unit.barriers {
        let amount = i32::try_from(barrier.remaining).unwrap_or(i32::MAX);
        match barrier.kind {
            BarrierKind::Physical => totals.physical = totals.physical.saturating_add(amount),
            BarrierKind::Magical => totals.magical = totals.magical.saturating_add(amount),
            BarrierKind::All => totals.all = totals.all.saturating_add(amount),
        }
    }
    totals
}

/// Whether `unit` cannot currently be targeted or damaged by plain attacks.
#[must_use]
pub fn is_attack_immune(unit: &UnitView) -> bool {
    const IMMUNE: u32 = StatusFlags::ETHEREAL
        | StatusFlags::INVULNERABLE
        | StatusFlags::UNTARGETABLE
        | StatusFlags::OUT_OF_GAME;
    unit.statuses.bits & IMMUNE != 0
}
