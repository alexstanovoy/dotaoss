//! What an effect does to the stats of whatever wears it, from the rank of the ability that laid
//! it and the bonuses its caster holds: the one table the live server lays its effects with and a
//! recording re-derives stats from.
//!
//! A table is a function of the laying ([`Laying`]): the rank, the stacks, whether the effect
//! sits on its caster, and the caster's values with its talents, Scepter, Shard and hero level,
//! or the numbers the effect kept as it was laid; how far into its lifetime it is and what its
//! wearer holds, for a change that grows, fades or deepens. What the world decides — whether an
//! effect is laid at all, and for how long — stays with the world.

use bota_proto::{Attribute, Attributes, EffectId, Fixed, ItemId};

use crate::{Dec, ItemDef, Lv, NeutralAbility, StatDelta, effect_def, fixed, item_def};

/// How one effect changes the stats of one wearer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectStat {
    /// Every change whole points hold.
    pub delta: StatDelta,
    /// Flat attack speed finer than the whole points of [`StatDelta::attack_speed`]: Curse of
    /// Avernus's 22.5 for its owner.
    pub attack_speed: Fixed,
    /// Flat agility finer than the whole points of [`StatDelta::agi_tenths`]: Bladeform's share
    /// of its wearer's base agility.
    pub agility: Fixed,
    /// Flat health regeneration per second, finer than the tenths and hundredths of
    /// [`StatDelta`]: what Seaborn Sentinel's river keeps as its wearer's extra regeneration.
    pub hp_regen: Fixed,
    /// Slow resistance, in basis points, resisted multiplicatively across sources.
    pub slow_resist_bp: i32,
    /// A cut of the healing and regeneration the wearer receives, in basis points: Withering
    /// Mist's, which deepens as the wearer's health runs low.
    pub restoration_cut_bp: i32,
}

impl EffectStat {
    /// No change.
    pub const ZERO: Self = Self {
        delta: StatDelta::ZERO,
        attack_speed: Fixed::ZERO,
        agility: Fixed::ZERO,
        hp_regen: Fixed::ZERO,
        slow_resist_bp: 0,
        restoration_cut_bp: 0,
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
    /// The share of its most health the wearer holds: for a change that deepens as it runs low.
    pub wearer_health: Fixed,
    /// The wearer's attributes as the effect is laid, and the one its unit definition names
    /// primary: for a change that is a share of them.
    pub wearer_attributes: (Attributes, Option<Attribute>),
    /// The caster's agility in whole points, without what the effect itself gives: for a change
    /// that is a share of it.
    pub caster_agility: i32,
    /// The caster's hero level: for a change that grows with it.
    pub caster_level: i32,
    /// The agility the wearer's unit definition holds at its level, without anything gained: for
    /// a change that is a share of it.
    pub wearer_base_agility: Fixed,
    /// How many ticks the effect has been worn, and how many it lasts in all: for a change that
    /// grows or fades over the effect's lifetime. A lifetime of zero asks for the change
    /// unshaped, as the effect keeps it.
    pub age: (u32, u32),
    /// The item that laid it, with the level it is at (counted from one) and the charges it
    /// holds, for an effect an item lays: the item's row and its numbers are the table's.
    item: Option<(ItemId, u8, u8)>,
    /// The neutral creep ability that laid it; its level is the rank (counted from zero) plus
    /// one.
    neutral: Option<NeutralAbility>,
    /// Which of its forms the effect is laid in ([`EffectForm`]), for an effect whose change
    /// hangs on a state the world keeps: Drunken Brawler's stance. Zero is each effect's first.
    form: u8,
    /// The numbers the effect took as it was laid and keeps, as its table names them, which a
    /// table shaping the change over the effect's age or its wearer's health reads in place of
    /// the caster's values: Dota's modifiers keep the values they were made with.
    kept: &'a [i32],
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
            wearer_health: Fixed::ONE,
            wearer_attributes: (Attributes::ZERO, None),
            caster_agility: 0,
            caster_level: 1,
            wearer_base_agility: Fixed::ZERO,
            age: (0, 0),
            item: None,
            neutral: None,
            form: 0,
            kept: &[],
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

    /// The same laying on a wearer holding `share` of its most health.
    #[must_use]
    pub fn with_wearer_health(self, share: Fixed) -> Self {
        Self {
            wearer_health: share,
            ..self
        }
    }

    /// The same laying on a wearer holding `attributes`, of which `primary` is its primary one.
    #[must_use]
    pub fn with_wearer_attributes(
        self,
        attributes: Attributes,
        primary: Option<Attribute>,
    ) -> Self {
        Self {
            wearer_attributes: (attributes, primary),
            ..self
        }
    }

    /// The same laying on a wearer whose unit definition holds `agility` at its level.
    #[must_use]
    pub fn with_wearer_base_agility(self, agility: Fixed) -> Self {
        Self {
            wearer_base_agility: agility,
            ..self
        }
    }

    /// The same laying by a caster holding `points` of agility besides the effect's own.
    #[must_use]
    pub fn with_caster_agility(self, points: i32) -> Self {
        Self {
            caster_agility: points,
            ..self
        }
    }

    /// The same laying by a caster at hero level `level`.
    #[must_use]
    pub fn with_caster_level(self, level: i32) -> Self {
        Self {
            caster_level: level,
            ..self
        }
    }

    /// The same laying holding the numbers `kept` the effect took as it was laid.
    #[must_use]
    pub fn with_kept(self, kept: &'a [i32]) -> Self {
        Self { kept, ..self }
    }

    /// The `at`-th number the effect kept, if it keeps its numbers.
    pub fn kept(&self, at: usize) -> Option<i32> {
        self.kept.get(at).copied()
    }

    /// The `at`-th number the effect kept, or else `value` as the caster holds it now.
    pub fn kept_or(&self, at: usize, value: &Lv) -> i32 {
        self.kept(at).unwrap_or_else(|| self.int(value))
    }

    /// The same laying `elapsed` ticks into an effect lasting `lifetime` ticks.
    #[must_use]
    pub fn with_age(self, elapsed: u32, lifetime: u32) -> Self {
        Self {
            age: (elapsed, lifetime),
            ..self
        }
    }

    /// The same laying by `item`, at `level` (counted from one) and holding `charges`.
    #[must_use]
    pub fn with_item(self, item: ItemId, level: u8, charges: u8) -> Self {
        Self {
            item: Some((item, level, charges)),
            ..self
        }
    }

    /// The row of the item the effect was laid by, which must be `item`: a table is of one
    /// effect, and an effect is laid by one item.
    pub fn item(&self, item: ItemId) -> &'static ItemDef {
        let (held, ..) = self.item.expect("an effect laid by an item names it");
        assert_eq!(held, item, "an effect laid by another item");
        item_def(item).expect("a registered item")
    }

    /// The level of the item the laying names, counted from one.
    pub fn item_level(&self) -> usize {
        usize::from(self.item.expect("an effect laid by an item names it").1)
    }

    /// The charges the item the laying names holds.
    pub fn item_charges(&self) -> u8 {
        self.item.expect("an effect laid by an item names it").2
    }

    /// The same laying by the neutral creep ability `ability`, at `level` (counted from one).
    #[must_use]
    pub fn with_neutral(self, ability: NeutralAbility, level: u8) -> Self {
        Self {
            rank: usize::from(level.max(1) - 1),
            neutral: Some(ability),
            ..self
        }
    }

    /// The level (counted from one) of the neutral ability that laid the effect, which must be
    /// `ability`.
    pub fn neutral_level(&self, ability: NeutralAbility) -> usize {
        assert_eq!(
            self.neutral,
            Some(ability),
            "an effect laid by another neutral ability"
        );
        self.rank + 1
    }

    /// The same laying in its `form`.
    #[must_use]
    pub fn with_form<F: EffectForm>(self, form: F) -> Self {
        Self {
            form: form.into(),
            ..self
        }
    }

    /// The form the laying names, as the effect's table tells its forms apart; the first where
    /// it names none of them.
    pub fn form<F: EffectForm>(&self) -> F {
        F::of(self.form).unwrap_or_default()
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

/// The forms of one effect a table tells apart, each a byte a laying carries.
pub trait EffectForm: Copy + Default + Into<u8> {
    /// The form `byte` names, if it is one of these.
    fn of(byte: u8) -> Option<Self>;
}

/// Declares an effect's forms: an [`EffectForm`] enum whose first variant is the default.
macro_rules! effect_forms {
    (
        $(#[$meta:meta])*
        $name:ident { $(#[$first_meta:meta])* $first:ident $(, $(#[$vmeta:meta])* $variant:ident)* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(u8)]
        pub enum $name {
            $(#[$first_meta])*
            #[default]
            $first,
            $($(#[$vmeta])* $variant,)*
        }

        impl From<$name> for u8 {
            fn from(form: $name) -> u8 {
                form as u8
            }
        }

        impl $crate::EffectForm for $name {
            fn of(byte: u8) -> Option<Self> {
                [Self::$first $(, Self::$variant)*]
                    .into_iter()
                    .find(|form| *form as u8 == byte)
            }
        }
    };
}
pub(crate) use effect_forms;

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
