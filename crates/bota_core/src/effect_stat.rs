//! What an effect does to the stats of whatever wears it, from the rank of the ability that laid
//! it and the bonuses its caster holds: the one table the live server lays its effects with and a
//! recording re-derives stats from.
//!
//! A table is a function of the laying ([`Laying`]): the rank, the stacks, whether the effect
//! sits on its caster, and the caster's values with its talents, Scepter, Shard and hero level.
//! What the world decides — whether an effect is laid at all, and for how long — stays with the
//! world; how a laid change fades over the effect's lifetime is the wearer's
//! ([`effect_stat`] gives the change at its full strength).

use bota_proto::{EffectId, Fixed};

use crate::{Dec, Lv, StatDelta, effect_def, fixed};

/// How one effect changes the stats of one wearer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectStat {
    /// Every change whole points hold.
    pub delta: StatDelta,
    /// Flat attack speed finer than the whole points of [`StatDelta::attack_speed`]: Curse of
    /// Avernus's 22.5 for its owner.
    pub attack_speed: Fixed,
    /// Slow resistance, in basis points, resisted multiplicatively across sources.
    pub slow_resist_bp: i32,
}

impl EffectStat {
    /// No change.
    pub const ZERO: Self = Self {
        delta: StatDelta::ZERO,
        attack_speed: Fixed::ZERO,
        slow_resist_bp: 0,
    };

    /// A change whole points hold.
    pub const fn of(delta: StatDelta) -> Self {
        Self {
            delta,
            ..Self::ZERO
        }
    }
}

/// One laying of an effect: everything its stat change reads.
#[derive(Clone, Copy)]
pub struct Laying<'a> {
    /// The rank, counted from zero, of the ability that laid it.
    pub rank: usize,
    /// How many stacks it holds: one for an effect that does not stack.
    pub stacks: u16,
    /// Whether it sits on whoever laid it.
    pub on_caster: bool,
    /// The wearer's mana as it is laid, and its most: for a change that grows as the wearer's
    /// mana runs low.
    pub wearer_mana: (Fixed, Fixed),
    /// The wearer's strength in tenths as the effect is laid, without what the effect itself
    /// gives: for a change that is a share of it.
    pub wearer_strength_tenths: i32,
    /// How many ticks the effect has been worn, and how many it lasts in all: for a change that
    /// grows or fades over the effect's lifetime.
    pub age: (u32, u32),
    /// Which of its forms the effect is laid in, for an effect whose change hangs on a state the
    /// world keeps (Drunken Brawler's stance): zero but where a table says otherwise.
    pub form: u8,
    /// A value of the caster's at a rank counted from zero, with every bonus the caster holds.
    values: &'a dyn Fn(&Lv, usize) -> Dec,
}

impl<'a> Laying<'a> {
    /// A laying at `rank` by a caster whose values `values` gives: one stack, on another unit.
    pub fn new(rank: usize, values: &'a dyn Fn(&Lv, usize) -> Dec) -> Self {
        Self {
            rank,
            stacks: 1,
            on_caster: false,
            wearer_mana: (Fixed::ZERO, Fixed::ZERO),
            wearer_strength_tenths: 0,
            age: (0, 0),
            form: 0,
            values,
        }
    }

    /// A laying at `rank` by a caster holding no bonus: its values as the script has them.
    pub fn unbonused(rank: usize) -> Laying<'static> {
        Laying::new(rank, &script_value)
    }

    /// The same laying holding `stacks` stacks.
    #[must_use]
    pub fn with_stacks(self, stacks: u16) -> Self {
        Self { stacks, ..self }
    }

    /// The same laying, on its caster or not.
    #[must_use]
    pub fn with_on_caster(self, on_caster: bool) -> Self {
        Self { on_caster, ..self }
    }

    /// The same laying on a wearer holding `mana` of its `most`.
    #[must_use]
    pub fn with_wearer_mana(self, mana: Fixed, most: Fixed) -> Self {
        Self {
            wearer_mana: (mana, most),
            ..self
        }
    }

    /// The same laying on a wearer holding `tenths` tenths of strength besides the effect's own.
    #[must_use]
    pub fn with_wearer_strength(self, tenths: i32) -> Self {
        Self {
            wearer_strength_tenths: tenths,
            ..self
        }
    }

    /// The same laying `elapsed` ticks into an effect lasting `lifetime` ticks.
    #[must_use]
    pub fn with_age(self, elapsed: u32, lifetime: u32) -> Self {
        Self {
            age: (elapsed, lifetime),
            ..self
        }
    }

    /// The same laying in its `form`.
    #[must_use]
    pub fn with_form(self, form: u8) -> Self {
        Self { form, ..self }
    }

    /// The caster's `value` at the laying's rank.
    pub fn value(&self, value: &Lv) -> Dec {
        (self.values)(value, self.rank)
    }

    /// [`Laying::value`] as a truncated integer.
    pub fn int(&self, value: &Lv) -> i32 {
        self.value(value).trunc()
    }

    /// [`Laying::value`] as a [`Fixed`] number.
    pub fn fixed(&self, value: &Lv) -> Fixed {
        fixed(self.value(value))
    }
}

fn script_value(value: &Lv, rank: usize) -> Dec {
    value.at(rank)
}

/// The stat table of one effect.
pub type StatTable = fn(&Laying<'_>) -> EffectStat;

/// How `effect`, laid as `laying` says, changes its wearer's stats; `None` for an effect without
/// a stat table.
pub fn effect_stat(effect: EffectId, laying: &Laying<'_>) -> Option<EffectStat> {
    effect_def(effect)?.stat.map(|table| table(laying))
}
