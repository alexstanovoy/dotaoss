//! What an effect does to the stats of whatever wears it, from the rank of the ability that laid
//! it and the bonuses its caster holds: the one table the live server lays its effects with and a
//! recording re-derives stats from.
//!
//! A table is a function of the laying ([`Laying`]): the rank, the stacks, whether the effect
//! sits on its caster, and the caster's values with its talents, Scepter, Shard and hero level,
//! or the numbers the effect kept as it was laid; how far into its lifetime it is and what its
//! wearer holds, for a change that grows, fades or deepens. What the world decides — whether an
//! effect is laid at all, and for how long — stays with the world.

use dotaoss_proto::{Attribute, Attributes, EffectId, Fixed, ItemId};

use crate::{
    Buff, Dec, ItemDef, Lv, NeutralAbility, Stat, StatCombine, StatDelta, UnitDef, effect_def,
    fixed, item_def, percent_to_bp, rules, stat_points,
};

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
    /// Movement speed in percent, finer than the points and hundredths of [`StatDelta`] hold:
    /// what Tailwind's stacks and Venomous Gale's slow come to as they fade.
    pub pace: Fixed,
    /// Flat armor finer than the tenths of [`StatDelta::armor_tenths`], in place of them: the 2.25
    /// a Melting Strike may take.
    pub armor: Fixed,
    /// Flat strength finer than the whole points of [`StatDelta::str_tenths`]: One Man Army's
    /// share of its wearer's armor, as it lingers.
    pub strength: Fixed,
    /// Slow resistance, in basis points, resisted multiplicatively across sources.
    pub slow_resist_bp: i32,
    /// A cut of the healing and/or regeneration the wearer receives, in basis points: covers both
    /// full restoration cuts (e.g. Withering Mist, which deepens as the wearer's health runs low)
    /// and regeneration-only debuffs (e.g. Gnoll Assassin's Envenomed Weapon).
    pub restoration_cut_bp: i32,
    /// Magic resistance delta finer than [`StatDelta::magic_resist_pct`], in basis points
    /// (negative reduces magic resistance multiplicatively, e.g. `-20` = `-0.2%`).
    pub magic_resist_bp: i32,
    /// Incoming spell damage amplification in percentage points (e.g. Black Drake Magic
    /// Amplification Aura `+5/6/7/9%`).
    pub spell_amp_taken_pct: i16,
    /// Incoming physical damage amplification in percentage points (e.g. Medusa Stone Gaze
    /// petrify `+35/45/55%`), separate from all-damage `StatDelta::incoming_damage_bp`.
    pub incoming_physical_damage_pct: i16,
    /// Percentage change to base armor (e.g. Prowler Shaman Desecrate `-50%`).
    pub base_armor_pct: i16,
    /// Percentage change to maximum health (e.g. Scepter Shrink Ray `-9%` per stack).
    pub max_hp_pct: i16,
    /// Flat world units added to vision range (e.g. Sniper active Take Aim).
    pub vision: i16,
}

impl EffectStat {
    /// No change.
    pub const ZERO: Self = Self {
        delta: StatDelta::ZERO,
        attack_speed: Fixed::ZERO,
        agility: Fixed::ZERO,
        hp_regen: Fixed::ZERO,
        pace: Fixed::ZERO,
        armor: Fixed::ZERO,
        strength: Fixed::ZERO,
        slow_resist_bp: 0,
        restoration_cut_bp: 0,
        magic_resist_bp: 0,
        spell_amp_taken_pct: 0,
        incoming_physical_damage_pct: 0,
        base_armor_pct: 0,
        max_hp_pct: 0,
        vision: 0,
    };

    /// The change of a buff laid at its first level, as far as a recording re-derives it.
    pub fn of_buff(buff: &Buff) -> Self {
        Self::of_buff_at(buff, 1)
    }

    /// The change of a buff laid at 1-based `level`, as far as a recording re-derives it.
    pub fn of_buff_at(buff: &Buff, level: u8) -> Self {
        let get = |stat| buff.get(stat, level);
        let restoration_cut = get(Stat::RestorationCutPct).saturating_add(get(Stat::RegenCutPct));
        Self {
            delta: StatDelta {
                armor_tenths: stat_points(get(Stat::Armor).saturating_mul(10)),
                attack_speed: stat_points(get(Stat::AttackSpeed)),
                attack_range: stat_points(get(Stat::AttackRange)),
                move_speed: stat_points(get(Stat::MoveFlat)),
                move_speed_bp: percent_to_bp(stat_points(get(Stat::MovePct))),
                damage: stat_points(get(Stat::Damage)),
                damage_bp: percent_to_bp(stat_points(get(Stat::DamagePct))),
                outgoing_damage_pct: stat_points(get(Stat::OutgoingPct)),
                hp_regen_hundredths: get(Stat::HpRegen).saturating_mul(10),
                mana_regen_hundredths: stat_points(get(Stat::ManaRegen)),
                magic_resist_pct: stat_points(get(Stat::MagicResistPct)),
                status_resist_pct: stat_points(get(Stat::StatusResistPct)),
                evasion_pct: stat_points(get(Stat::EvasionPct)),
                ..StatDelta::ZERO
            },
            slow_resist_bp: get(Stat::SlowResistPct).saturating_mul(100),
            restoration_cut_bp: restoration_cut.saturating_mul(100),
            spell_amp_taken_pct: stat_points(get(Stat::SpellAmpTakenPct)),
            base_armor_pct: stat_points(get(Stat::BaseArmorPct)),
            max_hp_pct: stat_points(get(Stat::MaxHpPct)),
            vision: stat_points(get(Stat::Vision)),
            ..Self::ZERO
        }
    }

    /// A change whole points hold.
    pub const fn of(delta: StatDelta) -> Self {
        Self {
            delta,
            ..Self::ZERO
        }
    }
}

/// What has gathered on a body: flat bonuses, percents, "the strongest of", and prohibitions.
/// Shared seam type between `dotaoss_sim` and `dotaoss_dem_convert` so both fold the same rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    pub armor: Fixed,
    pub damage: i32,
    pub move_speed: i32,
    pub move_speed_bp: i32,
    pub pace: Fixed,
    pub attack_speed: Fixed,
    pub agility: Fixed,
    pub strength: Fixed,
    pub intelligence: Fixed,
    pub hp_regen: Fixed,
    pub mana_regen_hundredths: i32,
    pub attack_range: i32,
    pub cast_range: i32,
    pub spell_amp_pct: i32,
    pub incoming_damage_bp: i32,
    pub outgoing_damage_pct: i32,
    pub heal_amp_pct: i32,
    pub outgoing_heal_amp_pct: i32,
    pub hp_regen_amp_pct: i32,
    pub total_armor_pct: i32,
    pub status_resist_pct: i32,
    pub evasion_pct: i32,
    pub magic_resist_bp: i32,
    pub spell_amp_taken_pct: i32,
    pub base_armor_pct: i32,
    pub max_hp_pct: i32,
    /// Canonical sorted multiset of `(kept_bp, count)` slow-resist factors so accumulation is
    /// strictly order-invariant and never overflows `u128` at high stack counts.
    slow_resist: SlowResistFactors,
    pub restoration_cut_bp: i32,
}

const MAX_SLOW_RESIST_BUCKETS: usize = 32;
const SLOW_RESIST_SCALE: u128 = 1_000_000_000_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SlowResistFactors {
    entries: [(u32, u32); MAX_SLOW_RESIST_BUCKETS],
    len: u8,
    has_zero: bool,
}

impl SlowResistFactors {
    fn insert(&mut self, kept_bp: u32, stacks: u16) {
        if stacks == 0 {
            return;
        }
        if kept_bp == 0 {
            self.has_zero = true;
            self.len = 0;
            self.entries = [(0, 0); MAX_SLOW_RESIST_BUCKETS];
            return;
        }
        if self.has_zero {
            return;
        }
        let len = self.len as usize;
        match self.entries[..len].binary_search_by_key(&kept_bp, |&(k, _)| k) {
            Ok(idx) => {
                self.entries[idx].1 = self.entries[idx].1.saturating_add(u32::from(stacks));
            }
            Err(idx) => {
                debug_assert!(
                    len < MAX_SLOW_RESIST_BUCKETS,
                    "distinct slow-resist factors exceeded {MAX_SLOW_RESIST_BUCKETS}"
                );
                if len < MAX_SLOW_RESIST_BUCKETS {
                    self.entries.copy_within(idx..len, idx + 1);
                    self.entries[idx] = (kept_bp, u32::from(stacks));
                    self.len += 1;
                }
            }
        }
    }

    fn kept_bp(&self) -> Option<i64> {
        if self.has_zero {
            return Some(0);
        }
        if self.len == 0 {
            return None;
        }
        let nominal = rules::NOMINAL_BP as u128;
        let mut acc = SLOW_RESIST_SCALE;
        for &(kept, count) in &self.entries[..self.len as usize] {
            let factor = u128::from(kept);
            for _ in 0..count {
                acc = acc.saturating_mul(factor) / nominal;
                if acc == 0 {
                    return Some(0);
                }
            }
        }
        Some((acc / (SLOW_RESIST_SCALE / nominal)) as i64)
    }
}

impl Sums {
    /// Remaining slow fraction in basis points, evaluated once in canonical ascending factor order
    /// so insertion order never changes the result and large stack counts never overflow.
    #[must_use]
    pub fn slow_resist_kept_bp(&self) -> Option<i64> {
        self.slow_resist.kept_bp()
    }

    /// Accumulates one [`EffectStat`] row scaled by `stacks` using additive semantics.
    /// Call order does not affect the resulting [`Sums`].
    pub fn add(&mut self, row: &EffectStat, stacks: u16) {
        self.add_with(row, stacks, StatCombine::Sum);
    }

    /// Accumulates one [`EffectStat`] row scaled by `stacks`, respecting `combine` for
    /// strongest-wins vs additive stat fields.
    pub fn add_with(&mut self, row: &EffectStat, stacks: u16, combine: StatCombine) {
        let count = i32::from(stacks);
        self.armor += if row.armor != Fixed::ZERO {
            row.armor * Fixed::from_int(count)
        } else {
            Fixed::from_ratio(i32::from(row.delta.armor_tenths) * count, 10)
        };
        self.damage = self
            .damage
            .saturating_add(i32::from(row.delta.damage).saturating_mul(count));
        self.move_speed = combine.fold(
            self.move_speed,
            i32::from(row.delta.move_speed).saturating_mul(count),
        );
        self.move_speed_bp = combine.fold(
            self.move_speed_bp,
            row.delta.move_speed_bp.saturating_mul(count),
        );
        self.pace += row.pace * Fixed::from_int(count);
        self.attack_speed += (row.attack_speed
            + Fixed::from_int(i32::from(row.delta.attack_speed)))
            * Fixed::from_int(count);
        self.agility += (row.agility + Fixed::from_ratio(i32::from(row.delta.agi_tenths), 10))
            * Fixed::from_int(count);
        self.strength += (row.strength + Fixed::from_ratio(i32::from(row.delta.str_tenths), 10))
            * Fixed::from_int(count);
        self.intelligence +=
            Fixed::from_ratio(i32::from(row.delta.int_tenths), 10) * Fixed::from_int(count);
        self.hp_regen += (row.hp_regen + Fixed::from_ratio(row.delta.hp_regen_hundredths, 100))
            * Fixed::from_int(count);
        self.mana_regen_hundredths = self
            .mana_regen_hundredths
            .saturating_add(i32::from(row.delta.mana_regen_hundredths).saturating_mul(count));
        self.attack_range = self
            .attack_range
            .saturating_add(i32::from(row.delta.attack_range).saturating_mul(count));
        self.cast_range = self
            .cast_range
            .saturating_add(i32::from(row.delta.cast_range).saturating_mul(count));
        self.spell_amp_pct = self
            .spell_amp_pct
            .saturating_add(i32::from(row.delta.spell_amp_pct).saturating_mul(count));
        self.incoming_damage_bp = self
            .incoming_damage_bp
            .saturating_add(row.delta.incoming_damage_bp.saturating_mul(count));
        self.outgoing_damage_pct = self
            .outgoing_damage_pct
            .saturating_add(i32::from(row.delta.outgoing_damage_pct).saturating_mul(count));
        self.heal_amp_pct = self
            .heal_amp_pct
            .saturating_add(i32::from(row.delta.heal_amp_pct).saturating_mul(count));
        self.outgoing_heal_amp_pct = self
            .outgoing_heal_amp_pct
            .saturating_add(i32::from(row.delta.outgoing_heal_amp_pct).saturating_mul(count));
        self.hp_regen_amp_pct = self
            .hp_regen_amp_pct
            .saturating_add(i32::from(row.delta.hp_regen_amp_pct).saturating_mul(count));
        self.total_armor_pct = self
            .total_armor_pct
            .saturating_add(i32::from(row.delta.total_armor_pct).saturating_mul(count));
        self.status_resist_pct = self
            .status_resist_pct
            .saturating_add(i32::from(row.delta.status_resist_pct).saturating_mul(count));
        self.evasion_pct = self
            .evasion_pct
            .saturating_add(i32::from(row.delta.evasion_pct).saturating_mul(count));
        self.magic_resist_bp = combine.fold(
            self.magic_resist_bp,
            row.magic_resist_bp
                .saturating_add(percent_to_bp(row.delta.magic_resist_pct))
                .saturating_mul(count),
        );
        self.spell_amp_taken_pct = self
            .spell_amp_taken_pct
            .saturating_add(i32::from(row.spell_amp_taken_pct).saturating_mul(count));
        self.base_armor_pct = self
            .base_armor_pct
            .saturating_add(i32::from(row.base_armor_pct).saturating_mul(count));
        self.max_hp_pct = self
            .max_hp_pct
            .saturating_add(i32::from(row.max_hp_pct).saturating_mul(count));
        if row.slow_resist_bp != 0 && stacks > 0 {
            let single = (rules::NOMINAL_BP - row.slow_resist_bp).max(0) as u32;
            self.slow_resist.insert(single, stacks);
        }
        if row.restoration_cut_bp != 0 {
            self.restoration_cut_bp = combine.fold(
                self.restoration_cut_bp,
                row.restoration_cut_bp.saturating_mul(count),
            );
        }
    }
}

/// Surrounding environmental facts read once per stat fold (no world handle or entity ids).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Around {
    pub night: bool,
    pub in_water: bool,
    pub towers_down: u16,
    pub mana_stolen: Fixed,
}

/// Pure settled stat output of [`settle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settled {
    pub armor: Fixed,
    pub damage: i32,
}

/// Settles gathered [`Sums`] and environmental [`Around`] facts on top of `def` at `level`.
#[must_use]
pub fn settle(def: &UnitDef, level: u8, sums: &Sums, around: &Around) -> Settled {
    let _ = (level, around);
    let armor = Fixed::from_int(def.armor) + sums.armor;
    Settled {
        armor: def
            .min_armor
            .map_or(armor, |least| armor.max(Fixed::from_int(least))),
        damage: def.damage.saturating_add(sums.damage),
    }
}

/// Post-settle stat overlays applied in canonical rule order (`Summoned < Swapped < Morphed < Tethered`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Overlay {
    Summoned,
    Swapped,
    Morphed,
    Tethered,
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
    /// The wearer's armor as the effect is laid, for a change that is a share of it.
    pub wearer_armor: Fixed,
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
            wearer_armor: Fixed::ZERO,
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

    /// The same laying on a wearer holding `armor`.
    #[must_use]
    pub fn with_wearer_armor(self, armor: Fixed) -> Self {
        Self {
            wearer_armor: armor,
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

    /// The row of whichever item laid the effect, for an effect several items lay; none where the
    /// laying names no item.
    pub fn any_item(&self) -> Option<&'static ItemDef> {
        item_def(self.item?.0)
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

    /// Ticks the effect has left, when its age is given.
    fn left(&self) -> Option<u32> {
        (self.age.1 > 0).then(|| self.age.1.saturating_sub(self.age.0))
    }

    /// `value` as it stands at the effect's age when it falls to nothing over the last `over`
    /// ticks: whole until then ([`faded`]). The effect's change unshaped where its age is not
    /// given.
    pub fn fade_out(&self, value: Fixed, over: u32) -> Fixed {
        self.left().map_or(value, |left| faded(value, left, over))
    }

    /// `percent` as it stands at the effect's age when it holds until half the effect's
    /// lifetime is gone and then falls to nothing over the rest. Unshaped where the effect's age
    /// is not given.
    pub fn fade_after_half(&self, percent: Fixed) -> Fixed {
        self.left().map_or(percent, |left| {
            faded(percent, left.saturating_mul(2), self.age.1)
        })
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

    /// `each` for every stack the laying holds.
    pub fn stacked(&self, each: i32) -> i32 {
        each.saturating_mul(i32::from(self.stacks))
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

/// The share of `value` that `part` ticks are of a `whole`, cut toward zero: all of it once the
/// whole is over, nothing of no time at all.
pub(crate) fn share(value: i32, part: u32, whole: u32) -> i32 {
    (i64::from(value) * i64::from(part.min(whole)) / i64::from(whole.max(1))) as i32
}

/// `value` when `left` ticks remain of a span that falls to nothing over its last `over` ticks:
/// whole while more than `over` remain, then in proportion.
pub fn faded(value: Fixed, left: u32, over: u32) -> Fixed {
    let over = over.clamp(1, u32::from(u16::MAX));
    value.mul_ratio(left.min(over) as i32, over as i32)
}

fn script_value(value: &Lv, rank: usize) -> Dec {
    value.at(rank)
}

/// What lays an effect whose stat table reads the numbers of an item's row or of a neutral
/// creep's ability: the one place that says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectSource {
    /// An item: the table reads its row ([`Laying::item`]).
    Item(ItemId),
    /// A neutral creep's ability: the table reads its typed numbers.
    Neutral(NeutralAbility),
}

/// Whether the healing amplification of an effect is of heals alone. Every other one is of
/// regeneration and lifesteal as well.
pub const fn amplifies_heals_alone(effect: EffectId) -> bool {
    matches!(effect, EffectId::SHALLOW_GRAVE | EffectId::PUGNA_DECREPIFY)
}

/// Whether the change `effect`'s table gives depends on the form its laying is in, which a
/// recording cannot tell: a table that reads a form reads it of the laying that names one.
pub fn depends_on_form(effect: EffectId, laying: &Laying<'_>) -> bool {
    let at = |form| effect_stat(effect, &Laying { form, ..*laying });
    at(0) != at(1) || at(0) != at(2)
}

/// Neutral abilities whose own [`crate::spell_effect`] reads neutral ability levels in its table.
const NEUTRAL_STAT_SOURCES: &[NeutralAbility] = &[
    NeutralAbility::SpeedAura,
    NeutralAbility::EnvenomedWeapon,
    NeutralAbility::FrostAttack,
    NeutralAbility::CloakAura,
    NeutralAbility::PackleadersAura,
    NeutralAbility::ManaAura,
    NeutralAbility::UnholyAura,
    NeutralAbility::SwiftnessAura,
    NeutralAbility::DeathThroeRush,
    NeutralAbility::ThunderClap,
    NeutralAbility::DeathThroePower,
    NeutralAbility::ToughnessAura,
    NeutralAbility::MagicAmplificationAura,
    NeutralAbility::DragonhideAura,
    NeutralAbility::WeakeningAura,
    NeutralAbility::WarDrumsAura,
    NeutralAbility::Slam,
    NeutralAbility::Frenzy,
    NeutralAbility::ProwlerAura,
    NeutralAbility::Desecrate,
    NeutralAbility::RiverbornAura,
    NeutralAbility::Rally,
    NeutralAbility::Tempest,
    NeutralAbility::Purge,
    NeutralAbility::OdobenusBlight,
    NeutralAbility::MinersAura,
    NeutralAbility::SealDisapprovalAura,
    NeutralAbility::MinersSlam,
    NeutralAbility::SealFlop,
];

/// What lays `effect`, if its table needs to know.
pub fn effect_source(effect: EffectId) -> Option<EffectSource> {
    use dotaoss_data::items;
    let direct = match effect {
        EffectId::FORAGERS_KIT | EffectId::FORAGERS_NUTS_CONSUMED => {
            EffectSource::Item(ItemId::FORAGERS_STATS)
        }
        EffectId::BERSERKERS_SABATONS_ACTIVE => EffectSource::Item(ItemId::BERSERKERS_SABATONS),
        EffectId::POLLIWOG_CHARM_BUFF => EffectSource::Item(ItemId::POLLIWOG_CHARM),
        EffectId::HARPOON_SLOW => EffectSource::Item(ItemId::HARPOON),
        EffectId::FALLEN_SKY_BURN => EffectSource::Item(items::ITEM_FALLEN_SKY.id),
        EffectId::MINOTAUR_HORN_IMMUNE => EffectSource::Item(items::ITEM_MINOTAUR_HORN.id),
        EffectId::ETHEREAL_BLADE_ETHEREAL => EffectSource::Item(items::ITEM_ETHEREAL_BLADE.id),
        EffectId::RATTLECAGE_SLOW => EffectSource::Item(ItemId::RATTLECAGE),
        EffectId::STORMCRAFTER_SLOW => EffectSource::Item(ItemId::STORMCRAFTER),
        EffectId::PHASE_BOOTS_ACTIVE => EffectSource::Item(ItemId::PHASE_BOOTS),
        EffectId::BLOOD_GRENADE => EffectSource::Item(ItemId::BLOOD_GRENADE),
        EffectId::BLOODSLINGER_DEBUFF => EffectSource::Item(ItemId::BLOODSLINGER),
        EffectId::DUST_OF_APPEARANCE => EffectSource::Item(ItemId::DUST_OF_APPEARANCE),
        EffectId::OVERWHELMING_BLINK => EffectSource::Item(ItemId::OVERWHELMING_BLINK),
        EffectId::STARFORGE_FROSTFIRE_BURN => EffectSource::Item(ItemId::STARFORGE),
        EffectId::CADUCEUS_SLOW | EffectId::CADUCEUS_HASTE => EffectSource::Item(ItemId::CADUCEUS),
        EffectId::PHYLACTERY_SLOW => EffectSource::Item(ItemId::PHYLACTERY),
        EffectId::SHIVAS_GUARD_AURA | EffectId::SHIVAS_GUARD_BLAST => {
            EffectSource::Item(items::ITEM_SHIVAS_GUARD.id)
        }
        EffectId::ASSAULT_POSITIVE_ARMOR | EffectId::ASSAULT_NEGATIVE_ARMOR => {
            EffectSource::Item(items::ITEM_ASSAULT.id)
        }
        EffectId::BOOTS_OF_BEARING_AURA | EffectId::BOOTS_OF_BEARING_ACTIVE => {
            EffectSource::Item(items::ITEM_BOOTS_OF_BEARING.id)
        }
        EffectId::ANCIENT_JANGGO_AURA | EffectId::ANCIENT_JANGGO_ACTIVE => {
            EffectSource::Item(items::ITEM_ANCIENT_JANGGO.id)
        }
        EffectId::RUNE_DISGUISE => EffectSource::Item(ItemId::SMOKE_OF_DECEIT),
        EffectId::SWIFT_BLINK => EffectSource::Item(ItemId::SWIFT_BLINK),
        EffectId::BALMHOOK_PROTECTION => EffectSource::Item(items::ITEM_BALMHOOK.id),
        EffectId::HELM_OF_THE_HIVEMIND => EffectSource::Item(items::ITEM_HELM_OF_THE_HIVEMIND.id),
        EffectId::BOTTLE_REGENERATION => EffectSource::Item(ItemId::BOTTLE),
        EffectId::CLARITY => EffectSource::Item(ItemId::CLARITY),
        EffectId::CONSECRATED_WRAPS_SPEED_BUFF => EffectSource::Item(ItemId::CONSECRATED_WRAPS),
        EffectId::GLIMMER_CAPE_FADE => EffectSource::Item(ItemId::GLIMMER_CAPE),
        EffectId::HEADDRESS_AURA => EffectSource::Item(items::ITEM_HEADDRESS.id),
        EffectId::SHADOW_BLADE_INVIS => EffectSource::Item(ItemId::SHADOW_BLADE),
        EffectId::SHADOW_AMULET_FADE => EffectSource::Item(ItemId::SHADOW_AMULET),
        EffectId::SILVER_EDGE_INVIS => EffectSource::Item(ItemId::SILVER_EDGE),
        EffectId::SPIRIT_VESSEL_HEAL | EffectId::SPIRIT_VESSEL_DAMAGE => {
            EffectSource::Item(ItemId::SPIRIT_VESSEL)
        }
        EffectId::TANGO_HEAL => EffectSource::Item(ItemId::TANGO),
        EffectId::HARPY_TAKE_OFF => EffectSource::Neutral(NeutralAbility::TakeOff),
        EffectId::OGRE_MAGI_FROST_ARMOR | EffectId::OGRE_MAGI_FROST_ARMOR_SLOW => {
            EffectSource::Neutral(NeutralAbility::IceArmor)
        }
        _ => {
            return NEUTRAL_STAT_SOURCES
                .iter()
                .copied()
                .find(|&ability| crate::spell_effect(ability) == Some(effect))
                .map(EffectSource::Neutral);
        }
    };
    Some(direct)
}

/// The stat table of one effect.
pub type StatTable = fn(&Laying<'_>) -> EffectStat;

/// How `effect`, laid as `laying` says, changes its wearer's stats; `None` for an effect without
/// a stat table or matching item template.
pub fn effect_stat(effect: EffectId, laying: &Laying<'_>) -> Option<EffectStat> {
    let def = effect_def(effect)?;
    def.stat
        .map(|table| table(laying))
        .or_else(|| crate::item_stats::item_template_stat(effect, laying))
}

/// The agility an effect gives the unit that laid it on itself as a share of the agility that unit
/// has without it, in full fixed-point precision, from the laying and that agility: Drow
/// Ranger's Precision Aura. None for an effect whose agility is whole points of its table.
pub fn own_agility_share(effect: EffectId) -> Option<fn(&Laying<'_>, Fixed) -> Fixed> {
    match effect {
        EffectId::PRECISION_AURA_BUFF => {
            Some(crate::heroes::drow_ranger::stats::precision_aura_share)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{Attribute, Attributes, EffectId, Fixed};

    use super::{
        EffectSource, EffectStat, Laying, effect_source, effect_stat, faded, script_value,
    };
    use crate::{Buff, Dec, Lv, Stat, effect_def, percent_to_bp};

    fn laid_at(elapsed: u32, lifetime: u32) -> Laying<'static> {
        Laying::unbonused(0).with_age(elapsed, lifetime)
    }

    #[test]
    fn a_fade_holds_whole_until_its_last_ticks_and_then_falls_in_proportion() {
        let slow = Fixed::from_int(-30);
        assert_eq!(faded(slow, 90, 30), slow);
        assert_eq!(faded(slow, 30, 30), slow);
        assert_eq!(faded(slow, 15, 30), Fixed::from_int(-15));
        assert_eq!(faded(slow, 1, 30), Fixed::from_int(-1));
        assert_eq!(faded(slow, 0, 30), Fixed::ZERO);
    }

    #[test]
    fn a_fade_keeps_the_fraction_of_a_percent() {
        assert_eq!(
            faded(Fixed::from_int(-65), 55, 120),
            Fixed::from_ratio(-65 * 55, 120)
        );
    }

    #[test]
    fn a_fade_over_no_ticks_is_over_one_tick() {
        let whole = Fixed::from_int(100);
        assert_eq!(faded(whole, 1, 0), whole);
        assert_eq!(faded(whole, 0, 0), Fixed::ZERO);
    }

    #[test]
    fn a_laying_without_a_lifetime_asks_for_the_change_unshaped() {
        let laying = Laying::unbonused(0);
        assert_eq!(
            laying.fade_out(Fixed::from_int(-30), 30),
            Fixed::from_int(-30)
        );
        assert_eq!(
            laying.fade_after_half(Fixed::from_int(12)),
            Fixed::from_int(12)
        );
    }

    #[test]
    fn a_fade_out_counts_the_ticks_left_from_the_age() {
        let slow = Fixed::from_int(-30);
        assert_eq!(laid_at(60, 90).fade_out(slow, 30), slow);
        assert_eq!(laid_at(75, 90).fade_out(slow, 30), Fixed::from_int(-15));
    }

    #[test]
    fn an_effect_whose_table_reads_a_form_depends_on_it_and_one_that_does_not_is_independent() {
        use dotaoss_proto::EffectId;
        let laying = Laying::unbonused(0);
        assert!(super::depends_on_form(EffectId::CLINKZ_STRAFE, &laying));
        assert!(!super::depends_on_form(EffectId::EARTHSHOCK_SLOW, &laying));
    }

    #[test]
    fn the_effects_that_read_an_items_row_or_a_neutral_abilitys_numbers_name_what_lays_them() {
        use super::{EffectSource, effect_source};
        use crate::NeutralAbility;
        use dotaoss_proto::{EffectId, ItemId};
        assert_eq!(
            effect_source(EffectId::RATTLECAGE_SLOW),
            Some(EffectSource::Item(ItemId::RATTLECAGE))
        );
        assert_eq!(
            effect_source(EffectId::OGRE_MAGI_FROST_ARMOR_SLOW),
            Some(EffectSource::Neutral(NeutralAbility::IceArmor))
        );
        assert_eq!(effect_source(EffectId::EARTHSHOCK_SLOW), None);
    }

    /// Every whole number an effect changes, by the name of its field.
    fn numbers(stat: &EffectStat) -> [(&'static str, i64); 38] {
        let delta = &stat.delta;
        [
            ("move_speed", delta.move_speed.into()),
            ("move_speed_bp", delta.move_speed_bp.into()),
            ("attack_speed", delta.attack_speed.into()),
            ("damage", delta.damage.into()),
            ("damage_bp", delta.damage_bp.into()),
            ("armor_tenths", delta.armor_tenths.into()),
            ("magic_resist_pct", delta.magic_resist_pct.into()),
            ("status_resist_pct", delta.status_resist_pct.into()),
            ("spell_amp_pct", delta.spell_amp_pct.into()),
            ("evasion_pct", delta.evasion_pct.into()),
            ("hp_regen_hundredths", delta.hp_regen_hundredths.into()),
            ("hp_regen_pct", delta.hp_regen_pct.into()),
            ("mana_regen_hundredths", delta.mana_regen_hundredths.into()),
            ("attack_range", delta.attack_range.into()),
            ("cast_range", delta.cast_range.into()),
            ("str_tenths", delta.str_tenths.into()),
            ("agi_tenths", delta.agi_tenths.into()),
            ("int_tenths", delta.int_tenths.into()),
            ("incoming_damage_bp", delta.incoming_damage_bp.into()),
            ("outgoing_damage_pct", delta.outgoing_damage_pct.into()),
            ("heal_amp_pct", delta.heal_amp_pct.into()),
            ("outgoing_heal_amp_pct", delta.outgoing_heal_amp_pct.into()),
            ("hp_regen_amp_pct", delta.hp_regen_amp_pct.into()),
            ("total_armor_pct", delta.total_armor_pct.into()),
            ("fine attack_speed", stat.attack_speed.raw.into()),
            ("fine agility", stat.agility.raw.into()),
            ("fine hp_regen", stat.hp_regen.raw.into()),
            ("pace", stat.pace.raw.into()),
            ("fine armor", stat.armor.raw.into()),
            ("fine strength", stat.strength.raw.into()),
            ("slow_resist_bp", stat.slow_resist_bp.into()),
            ("restoration_cut_bp", stat.restoration_cut_bp.into()),
            ("magic_resist_bp", stat.magic_resist_bp.into()),
            ("spell_amp_taken_pct", stat.spell_amp_taken_pct.into()),
            (
                "incoming_physical_damage_pct",
                stat.incoming_physical_damage_pct.into(),
            ),
            ("base_armor_pct", stat.base_armor_pct.into()),
            ("max_hp_pct", stat.max_hp_pct.into()),
            ("vision", stat.vision.into()),
        ]
    }

    /// Every value a bonus gives, had by a caster holding them all.
    fn bonused(value: &Lv, rank: usize) -> Dec {
        let held = script_value(value, rank);
        if held == Dec::ZERO { Dec(10_000) } else { held }
    }

    /// Every effect with a table, laid by what lays it.
    fn tabled_effects() -> impl Iterator<Item = (EffectId, Laying<'static>)> {
        let ids = (0..=u16::MAX).map(EffectId);
        let tabled = ids.filter(|id| effect_def(*id).is_some_and(|row| row.stat.is_some()));
        tabled.map(|id| {
            let laying = Laying::new(0, &bonused);
            let laying = match effect_source(id) {
                Some(EffectSource::Item(item)) => laying.with_item(item, 1, 1),
                Some(EffectSource::Neutral(ability)) => laying.with_neutral(ability, 1),
                None => laying,
            };
            (id, laying)
        })
    }

    /// `laying` on a wearer whose every number is at the end of what can be told.
    fn on_extreme_wearer(laying: Laying<'static>, whole: i32, number: Fixed) -> Laying<'static> {
        let attributes = Attributes {
            strength: number,
            agility: number,
            intelligence: number,
        };
        laying
            .with_caster_level(whole.clamp(0, 255))
            .with_caster_agility(whole)
            .with_wearer_mana(number, number)
            .with_wearer_strength(whole)
            .with_wearer_health(number)
            .with_wearer_attributes(attributes, Some(Attribute::Strength))
            .with_wearer_base_agility(number)
            .with_wearer_armor(number)
    }

    /// A recording tells whatever stacks, times, ranks and wearers it likes.
    #[test]
    fn no_table_breaks_on_what_a_recording_can_tell() {
        const PAST_SIGNED: u32 = i32::MAX as u32 + 1;
        const TICKS: [u32; 6] = [0, 1, 450, PAST_SIGNED - 1, PAST_SIGNED, u32::MAX];
        let ages = TICKS
            .into_iter()
            .flat_map(|age| TICKS.map(|lifetime| (age, lifetime)));
        let mut told = Vec::new();
        for (elapsed, lifetime) in ages {
            for stacks in [0, 1, 255, 8_192, u16::MAX] {
                for (rank, form) in [(0, 0), (3, 1), (254, 2)] {
                    told.push((rank, form, stacks, elapsed, lifetime));
                }
            }
        }
        let mut broken = std::collections::BTreeSet::new();
        for (effect, laying) in tabled_effects() {
            let wearers = [
                laying,
                on_extreme_wearer(laying, i32::MAX, Fixed::MAX).with_on_caster(true),
                on_extreme_wearer(laying, i32::MIN, Fixed::MIN),
            ];
            let laid = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for (laying, &(rank, form, stacks, elapsed, lifetime)) in wearers
                    .iter()
                    .flat_map(|wearer| told.iter().map(move |told| (*wearer, told)))
                {
                    let laying = Laying {
                        rank,
                        form,
                        ..laying
                    };
                    let laying = laying.with_stacks(stacks).with_age(elapsed, lifetime);
                    assert!(effect_stat(effect, &laying).is_some());
                }
            }));
            if laid.is_err() {
                broken.insert(effect_def(effect).map(|row| row.key));
            }
        }
        assert!(broken.is_empty(), "{broken:#?}");
    }

    #[test]
    fn no_number_turns_around_as_stacks_grow() {
        const MANY: [u16; 7] = [10, 100, 1_000, 3_000, 8_192, 20_000, u16::MAX];
        let mut turned = std::collections::BTreeSet::new();
        for (effect, laying) in tabled_effects() {
            for rank in 0..4 {
                let laying = Laying { rank, ..laying };
                let laid = |stacks| {
                    let stat = effect_stat(effect, &laying.with_stacks(stacks));
                    numbers(&stat.expect("a tabled effect"))
                };
                let few = laid(2);
                for ((field, few), (_, many)) in MANY
                    .iter()
                    .flat_map(|stacks| few.into_iter().zip(laid(*stacks)))
                {
                    if few.signum() * many.signum() < 0 {
                        turned.insert((effect_def(effect).map(|row| row.key), field));
                    }
                }
            }
        }
        assert!(turned.is_empty(), "{turned:#?}");
    }

    #[test]
    fn a_neutral_buff_no_field_holds_is_cut_to_the_most_it_holds() {
        let huge = [i32::MAX, i32::MIN];
        let laid = huge.map(|most| {
            EffectStat::of_buff(&Buff::flat(&[
                (Stat::Armor, most),
                (Stat::AttackSpeed, most),
                (Stat::MovePct, most),
                (Stat::SlowResistPct, most),
            ]))
        });
        for (stat, (whole, wide)) in laid
            .into_iter()
            .zip([(i16::MAX, i32::MAX), (i16::MIN, i32::MIN)])
        {
            assert_eq!(stat.delta.armor_tenths, whole);
            assert_eq!(stat.delta.attack_speed, whole);
            assert_eq!(stat.delta.move_speed_bp, percent_to_bp(whole));
            assert_eq!(stat.slow_resist_bp, wide);
        }
    }

    #[test]
    fn a_change_that_holds_until_half_the_lifetime_falls_over_the_rest() {
        let full = Fixed::from_int(10);
        assert_eq!(laid_at(0, 100).fade_after_half(full), full);
        assert_eq!(laid_at(50, 100).fade_after_half(full), full);
        assert_eq!(
            laid_at(75, 100).fade_after_half(full),
            full.mul_ratio(50, 100)
        );
        assert_eq!(laid_at(100, 100).fade_after_half(full), Fixed::ZERO);
    }

    #[test]
    fn sums_rows_add_up_in_any_order_and_settle_applies_limits_last() {
        use super::{Around, Overlay, Sums, settle};
        let row = |armor_tenths, damage| {
            let mut row = EffectStat::ZERO;
            row.delta.armor_tenths = armor_tenths;
            row.delta.damage = damage;
            row
        };
        let rows = [
            (row(-60, 5), 1),
            (row(35, 0), 4),
            (row(-15, 12), 2),
            (row(100, -3), 1),
        ];
        let gathered = |order: [usize; 4]| {
            let mut sums = Sums::default();
            for at in order {
                sums.add(&rows[at].0, rows[at].1);
            }
            sums
        };
        let first = gathered([0, 1, 2, 3]);
        assert!(
            [[3, 2, 1, 0], [1, 3, 0, 2], [2, 0, 3, 1]]
                .into_iter()
                .all(|order| gathered(order) == first)
        );
        let axe = crate::hero_def(dotaoss_proto::HeroId::AXE).expect("axe hero def");
        let settled = settle(axe.unit, 1, &first, &Around::default());
        assert_eq!(
            (settled.armor - Fixed::from_int(axe.unit.armor)).to_int(),
            15
        );
        assert_eq!(settled.damage - axe.unit.damage, 5 + 24 - 3);
        assert!(
            [
                Overlay::Summoned,
                Overlay::Swapped,
                Overlay::Morphed,
                Overlay::Tethered,
            ]
            .is_sorted()
        );
    }

    #[test]
    fn sums_all_fields_including_slow_resist_are_strictly_order_invariant() {
        use super::Sums;
        use crate::{StatCombine, StatDelta};

        let make_row = |armor_t,
                        dmg,
                        ms,
                        ms_bp,
                        pace,
                        aspd,
                        agi,
                        str_t,
                        int_t,
                        hpr,
                        mpr,
                        ar,
                        cr,
                        sa,
                        inc,
                        out,
                        ha,
                        oha,
                        hra,
                        ta,
                        sr,
                        ev,
                        mr,
                        slow_r,
                        rest_cut| {
            EffectStat {
                delta: StatDelta {
                    armor_tenths: armor_t,
                    damage: dmg,
                    move_speed: ms,
                    move_speed_bp: ms_bp,
                    attack_speed: aspd,
                    agi_tenths: agi,
                    str_tenths: str_t,
                    int_tenths: int_t,
                    hp_regen_hundredths: hpr,
                    mana_regen_hundredths: mpr,
                    attack_range: ar,
                    cast_range: cr,
                    spell_amp_pct: sa,
                    incoming_damage_bp: inc,
                    outgoing_damage_pct: out,
                    heal_amp_pct: ha,
                    outgoing_heal_amp_pct: oha,
                    hp_regen_amp_pct: hra,
                    total_armor_pct: ta,
                    status_resist_pct: sr,
                    evasion_pct: ev,
                    magic_resist_pct: 0,
                    ..StatDelta::ZERO
                },
                attack_speed: Fixed::from_ratio(aspd as i32, 4),
                agility: Fixed::from_ratio(agi as i32, 8),
                hp_regen: Fixed::from_ratio(hpr, 100),
                pace: Fixed::from_ratio(pace, 10),
                armor: Fixed::from_ratio(armor_t as i32, 20),
                strength: Fixed::from_ratio(str_t as i32, 8),
                // Non-reducing basis-point values that previously differed by 1 bp across orders.
                slow_resist_bp: slow_r,
                restoration_cut_bp: rest_cut,
                magic_resist_bp: mr,
                spell_amp_taken_pct: sa,
                incoming_physical_damage_pct: 0,
                base_armor_pct: ta,
                max_hp_pct: sr,
                vision: 0,
            }
        };

        let rows = [
            (
                make_row(
                    -25, 11, 15, -1800, -12, 20, 15, 30, 10, 125, 50, 75, 100, 8, -500, 12, 10, 5,
                    15, 10, 15, 10, 1200, 1500, -2000,
                ),
                1u16,
            ),
            (
                make_row(
                    40, -7, -20, 2200, 25, -10, -5, 10, 20, -40, 25, 0, 50, -3, 750, -5, -8, 12,
                    -5, 0, 10, 15, -800, 3333, -3500,
                ),
                2u16,
            ),
            (
                make_row(
                    13, 29, 20, -2200, 7, 35, 22, -15, 5, 300, -10, 125, -25, 14, 250, 20, 25, -4,
                    10, -5, 5, 25, 500, 1111, 3500,
                ),
                1u16,
            ),
            (
                make_row(
                    -10, 4, -5, 900, -3, 12, 8, 12, -10, 60, 80, 50, 75, 4, -100, 6, 3, 7, 8, 12,
                    20, 5, -1200, 2719, -1500,
                ),
                1u16,
            ),
            (
                make_row(
                    7, 19, 30, 500, 11, 5, 3, 4, 9, 15, 15, 25, 25, 2, 100, 3, 4, 2, 1, 3, 0, 8,
                    250, 0, 0,
                ),
                3u16,
            ),
        ];

        for combine in [StatCombine::Sum, StatCombine::BestOf] {
            let mut base = Sums::default();
            for &(ref row, stacks) in &rows {
                base.add_with(row, stacks, combine);
            }
            assert!(base.slow_resist_kept_bp().is_some());

            // Deterministic xorshift64 Fisher-Yates across 256 permutations.
            let mut rng = 0x5EED_CAFE_BABE_1234u64;
            let mut perm = [0usize, 1, 2, 3, 4];
            for _ in 0..256 {
                for i in (1..perm.len()).rev() {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    let j = (rng as usize) % (i + 1);
                    perm.swap(i, j);
                }
                let mut candidate = Sums::default();
                for idx in perm {
                    candidate.add_with(&rows[idx].0, rows[idx].1, combine);
                }
                assert_eq!(
                    candidate, base,
                    "order sensitivity for combine={combine:?} perm={perm:?}"
                );
                assert_eq!(candidate.slow_resist_kept_bp(), base.slow_resist_kept_bp());
            }
        }
    }

    #[test]
    fn sums_slow_resist_no_overflow_and_order_invariant_across_12_sources() {
        use super::{EffectStat, Sums, rules};
        let mut s20 = Sums::default();
        let mut one_pct = EffectStat::ZERO;
        one_pct.slow_resist_bp = 100;
        s20.add(&one_pct, 20);
        assert_eq!(s20.slow_resist_kept_bp(), Some(8179));

        let mut s30 = Sums::default();
        let mut five_pct = EffectStat::ZERO;
        five_pct.slow_resist_bp = 500;
        s30.add(&five_pct, 30);
        assert_eq!(s30.slow_resist_kept_bp(), Some(2146));

        let sources = [
            137, 271, 419, 587, 733, 911, 1103, 1327, 1543, 1871, 2213, 2719,
        ];
        let mut base = Sums::default();
        for &bp in &sources {
            let mut row = EffectStat::ZERO;
            row.slow_resist_bp = bp;
            base.add(&row, 1);
        }
        let expected = base.slow_resist_kept_bp().expect("12 slow-resist sources");
        assert!(expected > 0 && expected < rules::NOMINAL_BP as i64);

        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        let mut perm = [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        for _ in 0..256 {
            for i in (1..perm.len()).rev() {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let j = (rng as usize) % (i + 1);
                perm.swap(i, j);
            }
            let mut cand = Sums::default();
            for idx in perm {
                let mut row = EffectStat::ZERO;
                row.slow_resist_bp = sources[idx];
                cand.add(&row, 1);
            }
            assert_eq!(cand, base);
            assert_eq!(cand.slow_resist_kept_bp(), Some(expected));
        }
    }

    #[test]
    fn sums_add_with_uses_fine_armor_in_place_of_tenths_without_double_counting() {
        use super::{EffectStat, Sums};
        use crate::{StatCombine, StatDelta};

        let both_pos = EffectStat {
            delta: StatDelta {
                armor_tenths: 30,
                ..StatDelta::ZERO
            },
            armor: Fixed::from_int(3),
            ..EffectStat::ZERO
        };
        let both_neg = EffectStat {
            delta: StatDelta {
                armor_tenths: -40,
                ..StatDelta::ZERO
            },
            armor: Fixed::from_int(-4),
            ..EffectStat::ZERO
        };
        let tenths_only = EffectStat::of(StatDelta {
            armor_tenths: 25,
            ..StatDelta::ZERO
        });

        let mut sums = Sums::default();
        sums.add_with(&both_pos, 1, StatCombine::Sum);
        assert_eq!(sums.armor, Fixed::from_int(3));

        sums.add_with(&both_neg, 2, StatCombine::Sum);
        assert_eq!(sums.armor, Fixed::from_int(-5));

        sums.add_with(&tenths_only, 2, StatCombine::Sum);
        assert_eq!(sums.armor, Fixed::ZERO);
    }

    #[test]
    fn sums_add_with_folds_spell_amp_taken_and_base_armor_pct() {
        use super::{EffectStat, Sums};
        use crate::StatCombine;

        let first = EffectStat {
            spell_amp_taken_pct: 9,
            base_armor_pct: -50,
            max_hp_pct: -9,
            ..EffectStat::ZERO
        };
        let second = EffectStat {
            spell_amp_taken_pct: 5,
            base_armor_pct: -10,
            max_hp_pct: -5,
            ..EffectStat::ZERO
        };
        let mut sums = Sums::default();
        sums.add_with(&first, 1, StatCombine::Sum);
        sums.add_with(&second, 2, StatCombine::Sum);
        assert_eq!(sums.spell_amp_taken_pct, 19);
        assert_eq!(sums.base_armor_pct, -70);
        assert_eq!(sums.max_hp_pct, -19);
    }
}
