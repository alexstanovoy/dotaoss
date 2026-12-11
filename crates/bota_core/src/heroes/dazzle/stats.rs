//! What Dazzle's effects do to stats.

use super::data::{
    DAZZLE_INNATE_WEAVE_V as INNATE_WEAVE, DAZZLE_POISON_TOUCH_V as POISON_TOUCH,
    DAZZLE_SHALLOW_GRAVE_V as SHALLOW_GRAVE,
};
use crate::{EffectStat, Laying, StatDelta};

/// The form of Weave on an ally of Dazzle's, whose armor it raises where it cuts an enemy's.
pub const ALLY: u8 = 1;

/// Weave's armor, a share a stack: raised on allies, cut on enemies.
pub fn innate_weave_armor(laying: &Laying<'_>) -> EffectStat {
    let armor_tenths = (laying.value(&INNATE_WEAVE.armor_change).0 / 100) as i16;
    EffectStat::of(
        StatDelta {
            armor_tenths: if laying.form == ALLY {
                armor_tenths
            } else {
                -armor_tenths
            },
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Poison Touch's slow.
pub fn poison_touch(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&POISON_TOUCH.slow) as i16,
        ..StatDelta::ZERO
    })
}

/// Shallow Grave's heal amplification: a share for every tenth of its health the wearer
/// misses, which the laying holds as its stacks.
pub fn shallow_grave(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        heal_amp_pct: (i32::from(laying.stacks) * laying.int(&SHALLOW_GRAVE.heal_amplify)) as i16,
        ..StatDelta::ZERO
    })
}
