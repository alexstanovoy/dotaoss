//! What Axe's effects do to stats.

use super::formulas::one_man_army_strength;
use super::numbers::ONE_MAN_ARMY_LINGER_TICKS;
use crate::{EffectStat, Laying};
use dotaoss_proto::Fixed;

/// The Strength One Man Army gives as a share of its wearer's armor: whole while he is on his
/// own, falling to nothing over the linger that follows.
pub fn one_man_army(laying: &Laying<'_>) -> EffectStat {
    let strength = one_man_army_strength(laying.wearer_armor);
    EffectStat {
        strength: Fixed {
            raw: laying.fade_out(strength.raw, u32::from(ONE_MAN_ARMY_LINGER_TICKS)),
        },
        ..EffectStat::ZERO
    }
}
