//! What a modifier does to whatever wears it, and how much of it there is.

use std::num::NonZeroU16;

use dotaoss_proto::{DamageKind, EffectId, Fixed, ItemId, Period, StatusFlags, Team};

use crate::{
    Act, Buff, Holding, NeutralAbility, Phase, Spell, State, StateRow, Strike, Then, Throe,
    WATER_BUBBLE_EFFECT, rules,
};

/// What a registered control modifier prevents; shared with the bounded control cheat.
pub use dotaoss_proto::ControlKind as Control;

/// O(1), the registered effect used by a generic control modifier.
pub fn control_effect(control: Control) -> EffectId {
    match control {
        Control::Stun => EffectId::STUNNED,
        Control::Root => EffectId::ROOTED,
        Control::Disarm => EffectId::DISARMED,
        Control::Silence => EffectId::SILENCED,
        Control::Break => EffectId::BROKEN,
        Control::Mute => EffectId::MUTED,
        Control::Hex => EffectId::POISON_TOUCH_HEX,
        Control::Ethereal => EffectId::GHOST_FORM,
    }
}

/// Delay before the first beat of a repeating effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickPhase {
    Immediate,
    Delayed,
}

impl TickPhase {
    pub const fn delay(self, interval: u16) -> u16 {
        match self {
            Self::Immediate => 0,
            Self::Delayed => interval,
        }
    }
}

/// Periodic tick cadence for DoT/HoT modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TickSchedule {
    /// Fires at `I, 2I, ..., N*I` (`N` beats), including the boundary beat on `RemovalReason::Expired`.
    AfterInterval = 0,
    /// Fires at `0, I, ..., (N-1)*I` (`N` beats); omits the boundary beat on `RemovalReason::Expired`.
    ImmediateNoFinal = 1,
    /// Fires at `0, I, ..., N*I` (`N+1` beats), including both impact and expiry boundary beats.
    ImmediateAndFinal = 2,
    /// Distribute a fixed number of pulses across the resolved duration.
    OverPulses = 3,
}

impl TickSchedule {
    pub const fn fires_final(self) -> bool {
        !matches!(self, Self::ImmediateNoFinal)
    }

    pub const fn phase(self) -> TickPhase {
        match self {
            Self::ImmediateNoFinal | Self::ImmediateAndFinal => TickPhase::Immediate,
            Self::AfterInterval | Self::OverPulses => TickPhase::Delayed,
        }
    }

    pub const fn from_bits(bits: u8) -> Self {
        match bits {
            1 => Self::ImmediateNoFinal,
            2 => Self::ImmediateAndFinal,
            3 => Self::OverPulses,
            _ => Self::AfterInterval,
        }
    }
}

/// What spaces the beats of a [`ModifierKind::Periodic`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rhythm {
    /// A beat every period.
    Every(Period),
    /// This many pulses over however long it holds ([`TickSchedule::OverPulses`]).
    Pulses(NonZeroU16),
}

/// Which damage kinds a [`ModifierKind::Barrier`] absorbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierKind {
    /// Universal damage barrier (absorbs Physical, Magical, and Pure damage).
    All,
    /// Physical damage barrier (absorbs Physical attack and spell damage).
    Physical,
    /// Magical damage barrier.
    Magical,
    /// Physical attack barrier (absorbs Physical attack damage only, letting Physical spells through).
    PhysicalAttack,
}

/// Whole percent as the basis points of a [`StatDelta`].
pub const fn percent_to_bp(percent: i16) -> i32 {
    percent as i32 * 100
}

/// Whole points as a field of a [`StatDelta`] holds them, cut to the most and the least it can.
pub const fn stat_points(value: i32) -> i16 {
    if value > i16::MAX as i32 {
        i16::MAX
    } else if value < i16::MIN as i32 {
        i16::MIN
    } else {
        value as i16
    }
}

/// Tenths as the hundredths of a [`StatDelta`].
pub const fn tenths_to_hundredths(tenths: i16) -> i32 {
    tenths as i32 * 10
}

/// `fine` in a unit `each` times as coarse, toward zero, or the most of it that fits.
const fn coarse(fine: i32, each: i32) -> i16 {
    let whole = fine / each;
    if whole > i16::MAX as i32 {
        i16::MAX
    } else if whole < i16::MIN as i32 {
        i16::MIN
    } else {
        whole as i16
    }
}

/// Compact, `Copy` stat delta carried by declarative modifiers ([`ModifierKind::StatMod`],
/// [`ModifierKind::Periodic`], [`ModifierKind::Stacks`]).
///
/// Every stat has one field in one unit, which the field names. A number given in a coarser unit
/// goes in through [`percent_to_bp`] or [`tenths_to_hundredths`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatDelta {
    /// Flat movement speed delta (world units per second).
    pub move_speed: i16,
    /// Percentage movement speed delta in basis points (positive for haste, negative for slow):
    /// `+60` = `+0.6%`, one of Wex's steps.
    pub move_speed_bp: i32,
    /// Flat attack speed delta.
    pub attack_speed: i16,
    /// Flat bonus (green) attack damage delta.
    pub damage: i16,
    /// Share of the average base (white) attack damage added to bonus damage, in basis points:
    /// `+2280` = `+22.8%`, what a level 19 Slardar has in the river.
    pub damage_bp: i32,
    /// Armor delta in tenths (e.g., `+50` = `+5.0` armor, `-35` = `-3.5` armor).
    pub armor_tenths: i16,
    /// Magic resistance delta in percentage points (e.g., `+20` = `+20%`, `-25` = `-25%`).
    pub magic_resist_pct: i16,
    /// Status resistance delta in percentage points.
    pub status_resist_pct: i16,
    /// Outgoing spell damage amplification delta in percentage points.
    pub spell_amp_pct: i16,
    /// Evasion / miss chance delta in percentage points: positive adds evasion to the wearer,
    /// negative adds blind (miss chance) to the wearer's outgoing attacks.
    pub evasion_pct: i16,
    /// Health regeneration delta in hundredths per second (e.g., `+150` = `+1.5` HP/s).
    pub hp_regen_hundredths: i32,
    /// Max-health regeneration per second in hundredths of a percentage point.
    pub hp_regen_pct: i16,
    /// Mana regeneration delta in hundredths per second.
    pub mana_regen_hundredths: i16,
    /// Attack range delta in world units.
    pub attack_range: i16,
    /// Cast range delta in world units.
    pub cast_range: i16,
    /// Strength delta in tenths.
    pub str_tenths: i16,
    /// Agility delta in tenths.
    pub agi_tenths: i16,
    /// Intelligence delta in tenths.
    pub int_tenths: i16,
    /// Incoming damage amplification delta in basis points (positive increases damage taken,
    /// negative reduces damage taken).
    pub incoming_damage_bp: i32,
    /// Outgoing attack damage delta in percentage points (e.g., `-30` reduces attack damage dealt by 30%).
    pub outgoing_damage_pct: i16,
    /// Health restoration / healing amplification delta in percentage points (negative reduces healing).
    pub heal_amp_pct: i16,
    /// Outgoing heal amplification delta in percentage points (e.g. Oracle The Lovers, Pugna Decrepify ally).
    pub outgoing_heal_amp_pct: i16,
    /// Percentage amplification of base HP regeneration before restoration modifiers (e.g. Mars Dauntless).
    pub hp_regen_amp_pct: i16,
    /// Percentage modification to total armor (base + bonus), e.g. Metamorphic Mandible `-30%`.
    pub total_armor_pct: i16,
}

const _: () = assert!(std::mem::size_of::<StatDelta>() <= 56);

impl StatDelta {
    /// Zero stat delta across all fields.
    pub const ZERO: Self = Self {
        move_speed: 0,
        move_speed_bp: 0,
        attack_speed: 0,
        damage: 0,
        damage_bp: 0,
        armor_tenths: 0,
        magic_resist_pct: 0,
        status_resist_pct: 0,
        spell_amp_pct: 0,
        evasion_pct: 0,
        hp_regen_hundredths: 0,
        hp_regen_pct: 0,
        mana_regen_hundredths: 0,
        attack_range: 0,
        cast_range: 0,
        str_tenths: 0,
        agi_tenths: 0,
        int_tenths: 0,
        incoming_damage_bp: 0,
        outgoing_damage_pct: 0,
        heal_amp_pct: 0,
        outgoing_heal_amp_pct: 0,
        hp_regen_amp_pct: 0,
        total_armor_pct: 0,
    };

    /// The movement speed change in whole percent, toward zero.
    pub const fn move_speed_pct(self) -> i16 {
        coarse(self.move_speed_bp, percent_to_bp(1))
    }

    /// The incoming damage change in whole percent, toward zero.
    pub const fn incoming_damage_pct(self) -> i16 {
        coarse(self.incoming_damage_bp, percent_to_bp(1))
    }

    /// The health regeneration change in tenths per second, toward zero.
    pub const fn hp_regen_tenths(self) -> i16 {
        coarse(self.hp_regen_hundredths, tenths_to_hundredths(1))
    }

    /// Whether this delta applies a movement speed slow.
    #[inline]
    pub const fn is_slow(self) -> bool {
        self.move_speed < 0 || self.move_speed_bp < 0
    }

    /// Scales every field by `stacks`, saturating at its bounds.
    #[must_use]
    pub const fn scaled(self, stacks: u16) -> Self {
        const fn scale_i16(v: i16, s: u16) -> i16 {
            let prod = v as i32 * s as i32;
            if prod < i16::MIN as i32 {
                i16::MIN
            } else if prod > i16::MAX as i32 {
                i16::MAX
            } else {
                prod as i16
            }
        }
        Self {
            move_speed: scale_i16(self.move_speed, stacks),
            move_speed_bp: self.move_speed_bp.saturating_mul(stacks as i32),
            attack_speed: scale_i16(self.attack_speed, stacks),
            damage: scale_i16(self.damage, stacks),
            damage_bp: self.damage_bp.saturating_mul(stacks as i32),
            armor_tenths: scale_i16(self.armor_tenths, stacks),
            magic_resist_pct: scale_i16(self.magic_resist_pct, stacks),
            status_resist_pct: scale_i16(self.status_resist_pct, stacks),
            spell_amp_pct: scale_i16(self.spell_amp_pct, stacks),
            evasion_pct: scale_i16(self.evasion_pct, stacks),
            hp_regen_hundredths: self.hp_regen_hundredths.saturating_mul(stacks as i32),
            hp_regen_pct: scale_i16(self.hp_regen_pct, stacks),
            mana_regen_hundredths: scale_i16(self.mana_regen_hundredths, stacks),
            attack_range: scale_i16(self.attack_range, stacks),
            cast_range: scale_i16(self.cast_range, stacks),
            str_tenths: scale_i16(self.str_tenths, stacks),
            agi_tenths: scale_i16(self.agi_tenths, stacks),
            int_tenths: scale_i16(self.int_tenths, stacks),
            incoming_damage_bp: self.incoming_damage_bp.saturating_mul(stacks as i32),
            outgoing_damage_pct: scale_i16(self.outgoing_damage_pct, stacks),
            heal_amp_pct: scale_i16(self.heal_amp_pct, stacks),
            outgoing_heal_amp_pct: scale_i16(self.outgoing_heal_amp_pct, stacks),
            hp_regen_amp_pct: scale_i16(self.hp_regen_amp_pct, stacks),
            total_armor_pct: scale_i16(self.total_armor_pct, stacks),
        }
    }
}

/// Stat changes applied while a periodic effect is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PeriodicStats {
    pub move_speed_bp: i32,
    pub attack_speed: i16,
    pub damage_bp: i32,
    pub incoming_damage_bp: i32,
    pub hp_regen_hundredths: i32,
    pub outgoing_damage_pct: i16,
    pub heal_amp_pct: i16,
    pub magic_resist_pct: i16,
}

impl PeriodicStats {
    pub const ZERO: Self = Self {
        move_speed_bp: 0,
        attack_speed: 0,
        damage_bp: 0,
        incoming_damage_bp: 0,
        hp_regen_hundredths: 0,
        outgoing_damage_pct: 0,
        heal_amp_pct: 0,
        magic_resist_pct: 0,
    };

    /// The part of `delta` a periodic effect holds; a debug build fails for a change it cannot
    /// hold, which would otherwise be lost.
    pub fn of(delta: StatDelta) -> Self {
        let stats = Self {
            move_speed_bp: delta.move_speed_bp,
            attack_speed: delta.attack_speed,
            damage_bp: delta.damage_bp,
            incoming_damage_bp: delta.incoming_damage_bp,
            hp_regen_hundredths: delta.hp_regen_hundredths,
            outgoing_damage_pct: delta.outgoing_damage_pct,
            heal_amp_pct: delta.heal_amp_pct,
            magic_resist_pct: delta.magic_resist_pct,
        };
        debug_assert_eq!(
            stats.delta(),
            delta,
            "a periodic effect holds no such stat change"
        );
        stats
    }

    /// Whether this periodic stat delta applies a movement speed slow.
    #[inline]
    pub const fn is_slow(self) -> bool {
        self.move_speed_bp < 0
    }

    pub const fn delta(self) -> StatDelta {
        StatDelta {
            move_speed_bp: self.move_speed_bp,
            attack_speed: self.attack_speed,
            damage_bp: self.damage_bp,
            incoming_damage_bp: self.incoming_damage_bp,
            hp_regen_hundredths: self.hp_regen_hundredths,
            outgoing_damage_pct: self.outgoing_damage_pct,
            heal_amp_pct: self.heal_amp_pct,
            magic_resist_pct: self.magic_resist_pct,
            ..StatDelta::ZERO
        }
    }
}

/// Bitflags for control states and movement/combat properties on declarative modifiers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModFlags(pub u32);

macro_rules! modifier_flags {
    ($($name:ident = $bit:literal),+ $(,)?) => {
        impl ModFlags {
            $(pub const $name: Self = Self(1 << $bit);)+
        }

        const _: () = crate::assert_distinct_bits(&[$(ModFlags::$name.0),+]);
    };
}

modifier_flags! {
    STUNNED = 0,
    ROOTED = 1,
    SILENCED = 2,
    MUTED = 3,
    DISARMED = 4,
    BROKEN = 5,
    HEXED = 6,
    TAUNTED = 7,
    FEARED = 8,
    LEASHED = 9,
    PHASED = 10,
    UNSLOWABLE = 11,
    INVULNERABLE = 12,
    ETHEREAL = 13,
    DEBUFF_IMMUNE = 14,
    INVISIBLE = 15,
    TRUE_STRIKE = 16,
    FLIES = 17,
    FREE_PATHING = 18,
    REVEALED = 19,
    UNBOUNDED_SPEED = 20,
    PHYSICAL_IMMUNE = 21,
    VISIBLE_OUT_OF_WORLD = 22,
    TREE_WALKING = 23,
    DAMAGE_IMMUNE = 24,
    TRUE_SIGHT_IMMUNE = 25,
    OUT_OF_WORLD = 26,
    UNTARGETABLE = 27,
    FLYING_VISION = 28,
    DISABLE_HEALING = 29,
    UNDISPELLABLE = 30,
    ZERO_VISION = 31,
}

impl ModFlags {
    pub const NONE: Self = Self(0);

    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn has(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    pub const fn when(self, condition: bool) -> Self {
        if condition { self } else { Self::NONE }
    }
}

/// Single source of truth for every [`ModifierKind`] variant and its unique `u16` fingerprint tag.
///
/// Adding a variant here automatically updates `ModifierKind`, [`ModifierKind::hash_tag`],
/// [`ModifierKind::HASH_TAG_TABLE`], the compile-time tag collision check, and `dotaoss_server`'s
/// `StateHash` implementation without editing `hash.rs` or `tests/hash.rs`.
#[macro_export]
macro_rules! with_modifier_kinds {
    ($cb:ident) => {
        $cb! {
            1 =>
            /// Health mends faster.
            Mending {
                effect: EffectId,
                per_tick: Fixed,
                breaks: bool,
            },
            2 =>
            /// Mana mends faster.
            Clarity {
                effect: EffectId,
                per_tick: Fixed,
                breaks: bool,
            },
            3 =>
            /// Health and mana both mend faster, for standing in a fountain.
            Fountain {
                hp_pct: i32,
                mana_pct: i32,
            },
            10 =>
            /// Wears less armor, and keeps less magic out, for standing near a dark presence.
            ArmorBroken {
                armor: Fixed,
                magic_pct: i32,
            },
            11 =>
            /// Additional damage (and with Shard, stacking slow) from subsequent Shadowrazes.
            Shadowraze {
                stacks: u8,
                slow_pct: u8,
            },
            12 =>
            /// Wears more armor and mends faster for standing by a tower of its own.
            Guarded {
                armor: i32,
                hp_per_second: i32,
            },
            13 =>
            /// Mends faster and shrugs off more magic for marching beside the flagbearer.
            Inspired {
                hp_per_second: i32,
                magic_resist_pct: i32,
            },
            14 =>
            /// Pudge's Rot switched on (`modifier_pudge_rot` on its owner).
            Rot {
                level: u8,
                since: u32,
            },
            17 =>
            /// Walks slower and takes periodic magical damage from Blood Grenade.
            BloodGrenade {
                since: u32,
            },
            20 =>
            /// Its passives do nothing, its auras included.
            Broken,
            21 =>
            /// What a neutral's spell left, at the level it was cast at.
            Spell {
                ability: NeutralAbility,
                level: u8,
                amount: u16,
            },
            22 =>
            /// Held by Pudge's Dismember.
            Dismembered {
                level: u8,
                bites: u8,
                channel_ms: u16,
                pulling: bool,
            },
            23 =>
            /// Takes `amount` off every blow that reaches it (Pudge's Meat Shield).
            MeatShield {
                amount: i32,
            },
            26 =>
            /// What Pudge's Flesh Heap has kept: one for every enemy hero that fell near him.
            FleshHeap {
                count: u32,
            },
            27 =>
            /// The souls Necromastery has gathered, kept through death.
            Souls {
                count: u32,
            },
            28 =>
            /// A Feast of Souls under way on its caster.
            Feasting {
                level: u8,
                souls: u16,
            },
            29 =>
            /// What a Feast of Souls left once it ended, held past the cap until expiry.
            FeastLinger {
                souls: u16,
            },
            31 =>
            /// What the clock has raised a neutral by (`modifier_neutral_upgrade`).
            NeutralUpgrade {
                count: u32,
            },
            32 =>
            /// Standing in an enemy's Rot (`modifier_pudge_rot` on enemies).
            Rotting {
                level: u8,
                slow_pct: u8,
                regen_cut_pct: u8,
                since: u32,
            },
            34 =>
            /// Dota's hasted movement: walks faster by `pct` percent, unslowable.
            Haste {
                pct: i32,
            },
            38 =>
            /// The fountain's shots stacked on a unit.
            FountainDamage {
                stacks: u32,
            },
            39 =>
            /// Sight given to a side from where the wearer stands (`modifier_lamp_on`).
            VisionGrant {
                side: Team,
                day: i32,
                night: i32,
            },
            46 =>
            /// A Regeneration Rune (`modifier_rune_regen`).
            RuneRegeneration {
                damped: u16,
            },
            48 =>
            /// A Shield Rune (`modifier_rune_shield`): universal damage barrier.
            RuneShield {
                left: i32,
            },
            49 =>
            /// A drink of a Bottle (`modifier_bottle_regeneration`). Each per-tick amount is
            /// raw [`Fixed`], rounded up, so the drink's ticks add up to its whole restore.
            BottleRegeneration {
                hp_per_tick: i32,
                mana_per_tick: i32,
            },
            50 =>
            /// What an item's `OnAttack` passive laid on whatever its carrier struck.
            Laid {
                item: ItemId,
                since: u32,
                potency: $crate::ItemPotency,
            },
            51 =>
            /// Ethereal form (`modifier_ghost_state` or `modifier_item_ethereal_blade_ethereal`).
            Ethereal {
                effect: EffectId,
                pct: i32,
            },
            52 =>
            /// Generic control modifier with its registered effect.
            Control {
                control: Control,
                effect: EffectId,
            },
            53 =>
            /// Windup marker for a delayed neutral spell.
            DelayedSpell {
                ability: NeutralAbility,
                level: u8,
            },
            54 =>
            /// Aura emitter for a neutral spell.
            AuraEmitter {
                ability: NeutralAbility,
                level: u8,
            },
            55 =>
            /// The intrinsic policy and progress of a journey between a boss's homes.
            Journey {
                ability: NeutralAbility,
                stops: u8,
                throws: u8,
            },
            58 =>
            /// An aura's fractional armor bonus and its registered effect.
            BonusArmor {
                armor: Fixed,
                effect: EffectId,
            },
            59 =>
            /// Percentage-of-maximum recovery, recalculated as the pools change.
            Recovery {
                health_pct: i32,
                mana_pct: i32,
            },
            64 =>
            /// An item effect, resolved through its data row.
            ItemBuff {
                item: ItemId,
                index: u8,
                amount: i32,
                since: u32,
            },
            68 =>
            /// An allied hero swallowed by Pudge's Aghanim's Shard Dismember.
            Swallowed {
                lock_ticks: u16,
            },
            74 =>
            /// Hexed into a critter (Lion Hex, Scythe of Vyse, Shadow Shaman).
            Hexed {
                movespeed: i32,
                effect: EffectId,
                breaks: bool,
            },
            75 =>
            /// Lion's Earth Spike stun (`modifier_lion_impale`).
            EarthSpikeStun {
                damage: i32,
                land_at: u32,
            },
            76 =>
            /// Lion's Mana Drain tether (`modifier_lion_mana_drain`).
            ManaDrain {
                move_pct: i32,
                ally: bool,
            },
            77 =>
            /// Lion's Aghanim's Shard Mana Drain buff (`modifier_lion_mana_drain_immunity`).
            ManaDrainImmunity {
                magic_resist_pct: i32,
            },
            78 =>
            /// Lion's Finger of Death 0.25s delay marker (`modifier_lion_finger_of_death`).
            FingerOfDeathDelay {
                damage: i32,
                splash_radius: i32,
                grace_ticks: u32,
            },
            81 =>
            /// Lion's empowered melee cleaving fist (`modifier_lion_finger_punch`).
            FingerPunch {
                level: u8,
                cleave_pct: u8,
            },
            84 =>
            /// Queen of Pain's Shadow Strike debuff (`modifier_queenofpain_shadow_strike`).
            ShadowStrike {
                slow_pct: u8,
                tick_damage: i32,
                period: Period,
                since: u32,
                scepter_scream: bool,
            },
            85 =>
            /// Queen of Pain's Sonic Wave Pure damage over time.
            SonicWaveDamage {
                total_damage: i32,
                tick_rate_ticks: u16,
                total_beats: u16,
                beats_done: u16,
                since: u32,
            },
            86 =>
            /// Queen of Pain's Sonic Wave forced knockback.
            SonicWaveKnockback {
                dir_x_milli: i16,
                dir_y_milli: i16,
                distance: i32,
                total_ticks: u16,
                step_done: u16,
            },
            88 =>
            /// Reusable forced-attack taunt (e.g. Axe's Berserker's Call, Legion Commander's Duel).
            Taunted {
                effect: EffectId,
            },
            90 =>
            /// Axe's Battle Hunger Pure DoT and conditional facing-away slow.
            BattleHunger {
                tick_damage: i32,
                slow_pct: u8,
                since: u32,
                facing_away: bool,
                stacks_independently: bool,
            },
            92 =>
            /// Axe's Counter Helix deterministic attack counter (`modifier_axe_counter_helix`).
            CounterHelix {
                count: u8,
                hits_taken: u8,
                ready_tick: u32,
            },
            93 =>
            /// Axe's Counter Helix Scepter reduces physical damage taken from this unit (up to 5 stacks).
            CounterHelixDamageReduction {
                stacks: u8,
            },
            96 =>
            /// Axe's One Man Army innate (`modifier_axe_one_man_army`).
            OneManArmy {
                linger_ticks: u16,
            },
            97 =>
            /// Witch Doctor's Voodoo Restoration active toggle aura.
            VoodooRestorationAura {
                level: u8,
                since: u32,
            },
            98 =>
            /// Witch Doctor's Voodoo Restoration allied heal buff (`modifier_voodoo_restoration_heal`).
            VoodooRestorationHeal {
                heal_per_sec: i32,
                bonus_pct: u8,
                since: u32,
            },
            99 =>
            /// Witch Doctor's Maledict curse (`modifier_maledict`).
            Maledict {
                dps: i16,
                burst_pct: u8,
                start_hp: i32,
                burst_interval: u16,
                bursts_done: u8,
                total_bursts: u8,
                since: u32,
                spread_pct: u8,
                spread_radius: u16,
            },
            101 =>
            /// Witch Doctor's Gris-Gris gold accumulator (`modifier_item_grisgris_counter`).
            GrisGrisCounter {
                gold: u32,
                since: u32,
            },
            102 =>
            /// Reusable stat buff/debuff or pure indicator modifier (`Buff` + `EffectId`).
            StatBuff {
                effect: EffectId,
                undispellable: bool,
                slows: bool,
            },
            103 =>
            /// Reusable typed damage barrier (`BarrierKind`, remaining soak `remaining`, `EffectId`, `Dispel`).
            Barrier {
                effect: EffectId,
                dispel: $crate::Dispel,
                kind: $crate::BarrierKind,
                remaining: i32,
            },
            104 =>
            /// Reusable permanent/stacking integer counter (`count`, `EffectId`).
            Counter {
                effect: EffectId,
                count: u32,
            },
            106 =>
            /// Separate non-cooldown-gated magic resistance reduction debuff laid on attack (Parasma).
            LaidMagicResist {
                item: ItemId,
                potency: $crate::ItemPotency,
            },
            107 =>
            /// Decaying 100% movement slow applied by Diffusal Blade Inhibit / Disperser Suppress.
            PurgeSlow {
                rate: u8,
            },
            108 =>
            /// Phased, unslowable decaying speed burst applied by Disperser Suppress on self/ally.
            SuppressBuff {
                speed_pct: i32,
                rate: u8,
            },
            109 =>
            /// Swift Blink post-land phased speed + Agility buff (`modifier_item_swift_blink_buff`).
            SwiftBlink {
                move_pct: i32,
                bonus_agi: i32,
            },
            110 =>
            /// Overwhelming Blink slow + Strength-scaled DoT (`modifier_item_overwhelming_blink_debuff`).
            OverwhelmingBlink {
                move_slow: i32,
                attack_slow: i32,
                total_dot: i32,
                ticks_total: u16,
                ticks_done: u16,
            },
            111 =>
            /// Hurricane Pike unlimited attack range + attack speed vs `target` (`modifier_item_hurricane_pike_range`).
            HurricanePikeRange {
                target: dotaoss_proto::EntityId,
                attacks_left: u8,
                bonus_as: i32,
            },
            112 =>
            /// Eul's Scepter / Wind Waker invulnerable cyclone (`modifier_eul_cyclone` / `modifier_wind_waker`).
            Cyclone {
                effect: EffectId,
                drop_damage: i32,
                movable_speed: i32,
            },
            115 =>
            /// Reusable item invisibility with fade delay, speed, backstab, Break, and magic barrier.
            ItemInvis {
                effect: EffectId,
                fade_left: u16,
                move_pct: i32,
                backstab_damage: i32,
                break_ticks: u16,
                magic_barrier_left: i32,
                phased: bool,
            },
            116 =>
            /// Dust of Appearance reveal and slow (`modifier_item_dustofappearance`).
            DustRevealed {
                slow_pct: i32,
            },
            117 =>
            /// Smoke of Deceit team disguise (`modifier_smoke_of_deceit`).
            SmokeOfDeceit {
                move_pct: i32,
                break_radius: i32,
            },
            118 =>
            /// Phylactery / Caduceus enemy spell-proc slow (`modifier_item_phylactery_slow` / `modifier_item_caduceus_slow`).
            CaduceusSlow {
                effect: EffectId,
                slow_pct: i32,
            },
            119 =>
            /// Caduceus allied spell-proc haste (`modifier_item_caduceus_haste`).
            CaduceusHaste {
                move_pct: i32,
            },
            120 =>
            /// Echo Sabre / Harpoon melee double-strike slow.
            EchoSabreSlow {
                effect: EffectId,
                slow_pct: i32,
                attack_slow: i32,
            },
            121 =>
            /// Urn of Shadows / Spirit Vessel / Essence Distiller ally heal over time,
            /// broken by enemy player or Roshan damage.
            SoulHeal {
                effect: EffectId,
                heal_per_second: i32,
            },
            122 =>
            /// Urn of Shadows / Spirit Vessel / Essence Distiller enemy damage over time,
            /// optional current-HP % drain, optional restoration reduction, and optional vision/True Sight.
            SoulDamage {
                effect: EffectId,
                dps: i32,
                current_hp_pct: u8,
                restoration_cut_pct: u8,
                true_sight_and_vision: bool,
                since: u32,
            },
            123 =>
            /// Holy Locket active incoming Health Restoration amplification buff.
            HealAmpBuff {
                effect: EffectId,
                amp_pct: i32,
            },
            124 =>
            /// Bloodslinger impact debuff: periodic magical damage and decaying movement slow.
            BloodslingerDebuff {
                dps: i32,
                since: u32,
            },
            125 =>
            /// Consecrated Wraps all-damage barrier granted on taking enemy/Roshan damage.
            ConsecratedBarrier {
                left: i32,
                stacks: u8,
            },
            127 =>
            /// Armlet of Mordiggian / Berserker's Sabatons active Unholy Strength toggle
            /// (`modifier_item_armlet_unholy_strength`).
            UnholyStrength {
                item: ItemId,
                ramp_ticks: u8,
                since: u32,
            },
            129 =>
            /// Helm of the Dominator / Overlord dominated creep (`modifier_dominated`).
            Dominated {
                overlord: bool,
            },
            130 =>
            /// Meteor Hammer / Fallen Sky burn and slow debuff.
            MeteorBurn {
                effect: EffectId,
                dps: i32,
                slow_pct: u8,
                building_pct: u8,
                since: u32,
            },
            131 =>
            /// Mjollnir Static Charge ally buff (`modifier_item_mjollnir_static`).
            StaticCharge {
                next_proc_tick: u32,
            },
            132 =>
            /// Consecrated Wraps movement speed burst granted on gaining a charge.
            ConsecratedSpeed {
                move_pct: u8,
            },
            133 =>
            /// Starforge passive Frostfire Burn applied on stun expiry (`modifier_item_starforge_frostfire_burn`).
            StarforgeFrostfireBurn {
                dps: i32,
                slow_pct: u8,
                since: u32,
            },
            134 =>
            /// Earthshaker's Enchant Totem attack buff: `+damage_pct` base attack damage,
            /// `+100` attack range, True Strike, and optional Scepter cleave.
            EnchantTotem {
                damage_pct: i32,
                cleave_pct: u8,
            },
            135 =>
            /// Necrophos's Ghost Shroud ethereal form, restoration amp, and slow aura.
            GhostShroud {
                heal_bonus_pct: u8,
                magic_resist_cut_pct: u8,
                slow_pct: u8,
                slow_radius: i32,
            },
            136 =>
            /// Necrophos's Heartstopper Aura debuff on nearby enemies.
            HeartstopperAura {
                decay_milli_pct: u16,
                scepter_bonus_dps_milli: i32,
                heal_reduction_pct: u8,
                since: u32,
            },
            137 =>
            /// Necrophos's Reaper's Scythe stun + delayed missing-HP execute.
            ReapersScythe {
                level: u8,
                damage_per_hp_milli: u16,
            },
            138 =>
            /// Necrophos's Sadist kill-triggered independent-duration regen stack.
            SadistStack {
                regen_milli: u16,
                stacks: u8,
            },
            140 =>
            /// Tidehunter's Kraken Shell passive damage accumulator for Strong Dispel.
            KrakenShell {
                accumulated: u16,
                reset_at: u32,
            },
            141 =>
            /// Tidehunter's Ravage stun with tentacle air-time delayed Magical damage.
            RavageStun {
                damage: i32,
                land_at: u32,
            },
            142 =>
            /// Tidehunter's Dead in the Water anchor leash clamping movement speed when dragging.
            DeadInTheWater {
                max_speed: i32,
                chain_length: i32,
                dragging: bool,
            },
            143 =>
            /// Viper's Poison Attack stacking DoT, slow, magic resist shred, and Shard armor shred.
            ViperPoisonAttack {
                stacks: u8,
                dps_milli: i32,
                slow_milli: i32,
                magic_resist_pct: u8,
                armor_shred: u8,
                building_dmg_pct: u8,
                since: u32,
            },
            144 =>
            /// Viper's Nethertoxin pool debuff (ramping Magical DoT and attack speed slow).
            ViperNethertoxin {
                min_dps: i32,
                max_dps: i32,
                attack_slow: u8,
                since: u32,
            },
            145 =>
            /// Viper's Corrosive Skin retaliation debuff (1.0s Magical DoT and attack speed slow).
            CorrosiveSkinSlow {
                dps: i32,
                attack_slow: i16,
                since: u32,
            },
            146 =>
            /// Viper's Viper Strike ultimate (1.0s Magical DoT, decaying MS/AS slow, and Break).
            ViperStrike {
                dps: i32,
                move_slow_pct: u8,
                attack_slow: u16,
                since: u32,
            },
            149 =>
            /// Death Prophet's Spirit Siphon drain link on an enemy (`modifier_death_prophet_spirit_siphon_slow`).
            SpiritSiphon {
                attack_slow: i16,
            },
            150 =>
            /// Death Prophet's Exorcism active spirit swarm (`modifier_death_prophet_exorcism`).
            Exorcism {
                unslowable: bool,
            },
            151 =>
            /// Riki's Smoke Screen silence, blind, and Shard armor/targeting block debuff.
            SmokeScreen {
                miss_pct: u8,
                armor_reduction: u8,
                block_targeting: bool,
            },
            153 =>
            /// Riki's Cloak and Dagger permanent invisibility and L10 movement speed bonus.
            CloakAndDagger {
                faded: bool,
                fade_left: u16,
                bonus_ms_pct: u8,
            },
            155 =>
            /// Slark's Dark Pact delay and 10-pulse Strong Dispel + AoE damage.
            DarkPact {
                delay_left: u8,
                pulses_left: u8,
                next_pulse: u8,
                pulse_damage: u16,
                self_damage: u16,
                radius: u16,
            },
            156 =>
            /// Slark's Pounce forward leap toward `(target_x, target_y)`.
            Pounce {
                target_x: i32,
                target_y: i32,
                level: u8,
            },
            157 =>
            /// Slark's Pounce leash tethering an enemy hero within `radius` of `(anchor_x, anchor_y)`.
            PounceLeash {
                anchor_x: i32,
                anchor_y: i32,
                radius: u16,
            },
            158 =>
            /// Slark's temporary Essence Shift Agility gain stack (`+3` or `+4` Agility).
            EssenceShiftBuff {
                agi: u8,
            },
            160 =>
            /// Slark's active Shadow Dance / Depth Shroud undetectable invisibility cloud.
            ShadowDance {
                bonus_as: u16,
            },
            161 =>
            /// Gyrocopter's Rocket Barrage active salvo (`modifier_gyrocopter_rocket_barrage`).
            RocketBarrage {
                level: u8,
                since: u32,
                damage: i32,
            },
            162 =>
            /// Gyrocopter's Flak Cannon split-attack charges (`modifier_gyrocopter_flak_cannon`).
            FlakCannon {
                attacks_left: u8,
            },
            163 =>
            /// Gyrocopter's Afterburner stacking movement speed in half-units (`modifier_gyrocopter_afterburner`).
            Afterburner {
                half_ms: u16,
                stacks: u16,
            },
            165 =>
            /// Razor's Eye of the Storm active storm cloud (`modifier_razor_eye_of_the_storm`).
            EyeOfTheStorm {
                level: u8,
                period: Period,
                next_strike_tick: u32,
            },
            166 =>
            /// Crystal Maiden's Frostbite (`modifier_crystal_maiden_frostbite`): root, disarm, True Sight, DoT.
            Frostbite {
                tick_damage: i32,
                beats_done: u8,
                since: u32,
            },
            167 =>
            /// Crystal Maiden's active Freezing Field (`modifier_crystal_maiden_freezing_field`).
            FreezingField {
                level: u8,
                since: u32,
                explosions_done: u8,
                scepter: bool,
                damage: i32,
            },
            168 =>
            /// Crystal Maiden's Crystal Clone frozen statue (`modifier_crystal_maiden_crystal_clone_statue`).
            CrystalCloneStatue {
                radius: i32,
                frostbite_level: u8,
            },
            169 =>
            /// Silver Edge Break (`modifier_silver_edge_debuff`): undispellable Break
            /// (suppressed, not purged, by Debuff Immunity).
            SilverEdgeBreak,
            170 =>
            /// One Astral Step mark. Its damage is released when this instance ends.
            AstralStepMark {
                slow_pct: i16,
                damage: i32,
            },
            256 =>
            /// Declarative stat and control modifier parameterized by [`EffectId`],
            /// out-of-line [`StatDelta`], and [`ModFlags`].
            StatMod {
                effect: EffectId,
                stackable: bool,
                slows: bool,
                flags: $crate::ModFlags,
            },
            257 =>
            /// Declarative periodic damage-over-time or heal-over-time modifier with optional
            /// out-of-line [`PeriodicStats`] and [`ModFlags`].
            Periodic {
                effect: EffectId,
                rhythm: $crate::Rhythm,
                amount: i32,
                kind: DamageKind,
                is_heal: bool,
                lethal: bool,
                slows: bool,
                since: u32,
                flags: $crate::ModFlags,
            },
            258 =>
            /// Declarative stacking stat modifier scaling out-of-line `per_stack` [`StatDelta`]
            /// by `stacks` (up to `max_stacks`).
            Stacks {
                effect: EffectId,
                dispel: $crate::Dispel,
                stacks: u16,
                max_stacks: u16,
                slows: bool,
                harmful: bool,
            },
            259 =>
            /// Wraith King's Bone Guard skeleton summon (`modifier_skeleton_king_bone_guard_summon`):
            /// tracks its one-time reincarnation charge, remaining reincarnate delay ticks, and hero damage bonus %.
            BoneGuardSummon {
                can_respawn: bool,
                respawn_ticks: u8,
                bonus_hero_dmg_pct: u8,
            },
            260 =>
            /// Wraith King's Vampiric Spirit Wraith death delay (`modifier_skeleton_king_reincarnation_scepter_active`):
            /// prevents death at 1 HP, grants bonus AS/MS and phased movement, and credits `killer` on expiry.
            WraithDelay {
                killer: Option<dotaoss_proto::EntityId>,
                attack_speed: i16,
                move_speed_pct: i16,
            },
            261 =>
            /// Juggernaut's Blade Fury (`modifier_juggernaut_blade_fury`): Debuff Immunity, 80% MR,
            /// AoE Magical pulses every 0.2s, optional Scepter spin slashes, and end Basic Dispel.
            BladeFury {
                tick_damage: u16,
                radius: u16,
                move_speed: i16,
                scepter_attack_pct: u8,
                since: u32,
            },
            262 =>
            /// Juggernaut's Omnislash (`modifier_juggernaut_omnislash`): invulnerable jump-slash state
            /// with bonus attack damage and attack speed at 1.4x attack rate.
            Omnislash {
                bonus_damage: i16,
                bonus_as: i16,
                radius: u16,
                next_slash_tick: u32,
            },
            269 =>
            /// Last Word retains its applied level and grants sight around its target.
            LastWord { level: u8, side: dotaoss_proto::Team },
            270 =>
            /// One half of an independently timed Glaives intelligence transfer.
            GlaivesTransfer { partner: dotaoss_proto::EntityId, expires_at: u32, amount: i16 },
            263 =>
            /// Ursa's Earthshock forward hop (`modifier_ursa_earthshock_move`): moves forward
            /// `distance` over `total_ticks` and slams on landing.
            EarthshockHop {
                dir_x_milli: i16,
                dir_y_milli: i16,
                distance: u16,
                total_ticks: u8,
                step_done: u8,
                level: u8,
            },
            264 =>
            /// Lifestealer's Infest host modifier (`modifier_life_stealer_infest_effect`):
            /// Grants allied hosts bonus max HP and move speed. Controlled creeps share the
            /// passenger's movement speed before the bonus.
            InfestHost {
                bonus_hp: u16,
                bonus_ms_pct: u8,
                disarmed: bool,
                controller_speed: Option<Fixed>,
            },
            265 =>
            /// Ancient Apparition's Bone Chill stacking Strength reduction and optional L15R slow
            /// (`modifier_ancient_apparition_bone_chill_debuff`).
            BoneChill {
                stacks: u16,
                str_loss_milli: u16,
                slow_pct: u8,
            },
            266 =>
            /// Ancient Apparition's Cold Feet countdown debuff (`modifier_cold_feet`): deals
            /// periodic Magical damage, slows, optionally leashes, and freezes if unbroken.
            /// The cast-time origin position is stored out-of-line in modifier runtime state.
            ColdFeet {
                break_dist: u16,
                dps: u16,
                slow_pct: u8,
                stun_ticks: u16,
                leashed: bool,
                since: u32,
            },
            267 =>
            /// Ancient Apparition's Ice Blast Frostbitten debuff (`modifier_ice_blast`): pierces
            /// Debuff Immunity, prevents all healing/regen, deals Magical DoT, and shatters below
            /// `kill_pct`% max HP.
            IceBlast {
                dps: u16,
                kill_pct: u8,
                since: u32,
            },
            268 =>
            /// Disruptor's Thunder Strike debuff (`modifier_disruptor_thunder_strike`): periodically
            /// strikes in an AoE around the wearer for Magical damage, brief slow, and vision.
            ThunderStrike {
                strikes_left: u8,
                strike_idx: u8,
                period: Period,
                next_strike_in: u16,
                damage: u16,
                bonus_per_strike: u16,
                radius: u16,
                slow_pct: u8,
                slow_ticks: u16,
            },
            271 => PackHunterMark { owner: dotaoss_proto::EntityId, side: dotaoss_proto::Team },
            272 =>
            /// A named effect with no per-instance parameters beyond a modifier's normal fields.
            Marker { effect: EffectId },
            273 =>
            Track { damage_amp_pct: i16, full_vision: bool },
            274 => VilePhialCounter { stacks: u8, max_potency_bp: u16 },
            275 => FatalBonds { group_id: u32, share_pct: u8 },
            276 => Malefice {
                since: u32,
                period: Period,
                damage: i32,
                stun_ticks: u16,
                eidolon_spawns: u8,
            },
            277 =>
            /// Knock-up spike stun whose damage lands independently of forced motion at `land_at`.
            SpikeStun {
                effect: EffectId,
                damage: i32,
                land_at: u32,
            },
        }
    };
}

macro_rules! define_modifier_enum {
    (
        $(
            $tag:expr => $(#[$meta:meta])* $variant:ident $({ $($field:ident : $ty:ty),* $(,)? })?
        ),* $(,)?
    ) => {
        /// One kind of modifier, with what there is of it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ModifierKind {
            $(
                $(#[$meta])*
                $variant $({ $($field: $ty),* })?,
            )*
        }

        impl ModifierKind {
            /// Unique fingerprint discriminant tag for every [`ModifierKind`] variant.
            pub const fn hash_tag(&self) -> u16 {
                match self {
                    $(
                        ModifierKind::$variant $({ $($field: _),* })? => $tag,
                    )*
                }
            }

            /// Exhaustive `(variant_name, hash_tag)` table, auto-generated from the enum.
            pub const HASH_TAG_TABLE: &'static [(&'static str, u16)] = &[
                $(
                    (stringify!($variant), $tag),
                )*
            ];
        }

        const _: () = {
            let table = ModifierKind::HASH_TAG_TABLE;
            let mut i = 0;
            while i < table.len() {
                assert!(table[i].1 != 0, "modifier hash tag must be non-zero");
                let mut j = i + 1;
                while j < table.len() {
                    assert!(table[i].1 != table[j].1, "duplicate ModifierKind hash tag");
                    j += 1;
                }
                i += 1;
            }
        };
    };
}

with_modifier_kinds!(define_modifier_enum);

// Marker names keep intent at call sites. The numeric tags are the legacy fingerprint bytes.
macro_rules! modifier_markers {
    ($($(#[$meta:meta])* $name:ident => ($effect:expr, $tag:literal);)*) => {
        #[allow(non_upper_case_globals)]
        impl ModifierKind {
            $(
                $(#[$meta])*
                pub const $name: Self = Self::Marker { effect: $effect };
            )*

            /// Former variant name used by the effect registry coverage test.
            #[doc(hidden)]
            pub fn legacy_marker_name(effect: EffectId) -> Option<&'static str> {
                $(if effect == $effect { return Some(stringify!($name)); })*
                None
            }

            /// Tags assigned when these markers were distinct variants.
            pub const fn legacy_marker_tag(effect: EffectId) -> Option<u8> {
                $(
                    if effect.0 == $effect.0 {
                        return Some($tag);
                    }
                )*
                None
            }
        }
    };
}

modifier_markers! {
    /// Cannot act at all: it neither walks, nor turns, nor swings, nor casts.
    Stunned => (EffectId::STUNNED, 4);
    /// Nothing gets through: damage passes it by while it holds.
    Shielded => (EffectId::SHIELDED, 8);
    /// Walks through the bodies in its way, and nothing eases it out of one.
    Phased => (EffectId::PHASED, 9);
    /// Runs from whoever put it on, and neither swings nor casts, until it lifts.
    Feared => (EffectId::FEARED, 15);
    /// Cannot walk; it may still swing and cast.
    Rooted => (EffectId::ROOTED, 18);
    /// Cannot swing.
    Disarmed => (EffectId::DISARMED, 19);
    /// A building's backdoor protection.
    BackdoorProtection => (EffectId::BACKDOOR_PROTECTION, 24);
    /// Under its side's Glyph of Fortification (`modifier_fountain_glyph`).
    Fortified => (EffectId::FORTIFIED, 25);
    /// A unit that stands for a while (`modifier_kill`), gone when this runs out.
    TimedLife => (EffectId::TIMED_LIFE, 30);
    /// What makes a unit an illusion (`modifier_illusion`).
    Illusion => (EffectId::ILLUSION, 33);
    /// Flies over closed ground, trees, and bodies (`modifier_courier_flying`).
    Flying => (EffectId::FLYING, 35);
    /// Invulnerable and untargetable (`modifier_fountain_invulnerability`).
    FountainInvulnerable => (EffectId::FOUNTAIN_INVULNERABLE, 36);
    /// The fountain's passive (`modifier_fountain_passive`).
    FountainPassive => (EffectId::FOUNTAIN_PASSIVE, 37);
    /// A Watcher put out (`modifier_lamp_off`).
    LampOff => (EffectId::LAMP_OFF, 40);
    /// An Outpost the other side may not capture yet (`modifier_watch_tower_invulnerable`).
    CaptureGuard => (EffectId::CAPTURE_GUARD, 41);
    /// A Shrine of Wisdom holding experience for whoever gathers it: Dota keeps one stack of
    /// `modifier_xp_fountain_aura` on the Shrine's thinker for as long.
    ShrineReady => (EffectId::XP_FOUNTAIN_AURA, 42);
    /// A Haste Rune (`modifier_rune_haste`).
    RuneHaste => (EffectId::RUNE_HASTE, 43);
    /// An Amplify Damage Rune (`modifier_rune_doubledamage`).
    RuneAmplifyDamage => (EffectId::RUNE_AMPLIFY_DAMAGE, 44);
    /// An Arcane Rune (`modifier_rune_arcane`).
    RuneArcane => (EffectId::RUNE_ARCANE, 45);
    /// An Invisibility Rune (`modifier_rune_invis`).
    RuneInvisibility => (EffectId::RUNE_INVISIBILITY, 47);
    /// Meat Hook's followthrough on its thrower (`modifier_pudge_meat_hook_followthrough`).
    HookFollowthrough => (EffectId::HOOK_FOLLOWTHROUGH, 56);
    /// A Twin Gate a warp is channelled through (`modifier_twin_gate_fx`).
    TwinGateActive => (EffectId::TWIN_GATE_ACTIVE, 57);
    /// The spell immunity a cheat grants, which is the one of Black King Bar
    /// (`modifier_black_king_bar_immune`).
    SpellImmunity => (crate::ITEM_DEBUFF_IMMUNITY_EFFECT, 66);
    /// The Invisibility Rune's separate protection from True Sight.
    RuneDisguise => (EffectId::RUNE_DISGUISE, 67);
    /// Sven's Wrath of God innate (`modifier_sven_wrath_of_god`).
    WrathOfGod => (EffectId::WRATH_OF_GOD, 72);
    /// Sven travelling with Aghanim's Scepter alt-cast Storm Hammer.
    StormboltHide => (EffectId::STORMBOLT_HIDE, 73);
    /// Lion's Finger of Death 3.0s kill-stack grace period.
    FingerOfDeathGrace => (EffectId::LION_FINGER_OF_DEATH_DELAY, 79);
    /// Queen of Pain's Succubus innate (`modifier_queenofpain_succubus`): breakable.
    Succubus => (EffectId::QOP_SUCCUBUS, 87);
    /// Witch Doctor's Voodoo Switcheroo hidden invulnerability.
    VoodooSwitcheroo => (EffectId::VOODOO_SWITCHEROO, 100);
    /// Transferred Linken's Sphere single-charge spell block (`modifier_item_sphere_target`).
    SpellBlock => (EffectId::SPHERE_TARGET, 113);
    /// Lotus Orb Echo Shell spell reflection (`modifier_item_lotus_orb_active`).
    EchoShell => (EffectId::LOTUS_ORB_ACTIVE, 114);
    /// Manta Style split invulnerability (`modifier_manta_phase`): hidden & invulnerable for 0.1s.
    MantaPhase => (EffectId::MANTA_PHASE, 126);
    /// Aeon Disk Combo Breaker buff (`modifier_item_aeon_disk_buff`): 0 dmg in/out, 75% status resist.
    ComboBreaker => (EffectId::AEON_DISK_BUFF, 128);
    /// Necrophos hidden and invulnerable while traveling as Death Seeker.
    DeathSeekerHide => (EffectId::NECROPHOS_DEATH_SEEKER_HIDE, 139);
    /// Viper's Aghanim's Scepter Nose Dive flight state.
    ViperNoseDive => (EffectId::VIPER_NOSE_DIVE, 147);
    /// Death Prophet's Witchcraft innate (`modifier_death_prophet_witchcraft`).
    Witchcraft => (EffectId::WITCHCRAFT, 148);
    /// Riki phased out and invulnerable during Tricks of the Trade.
    TricksOfTheTradePhase => (EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE, 152);
    /// Riki's innate Backstab marker.
    RikiInnateBackstab => (EffectId::RIKI_INNATE_BACKSTAB, 154);
    /// Slark's temporary Essence Shift all-attribute drain stack (`-1` STR/AGI/INT).
    EssenceShiftDebuff => (EffectId::ESSENCE_SHIFT_DEBUFF, 159);
    /// Razor's Unstable Current innate per-level movement speed bonus.
    UnstableCurrent => (EffectId::UNSTABLE_CURRENT, 164);
}

/// Compact [`ModifierKind`] paired with an out-of-line [`StatDelta`] payload for
/// declarative stat, stacking, and periodic modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeltaModifier {
    pub kind: ModifierKind,
    pub delta: StatDelta,
}

impl DeltaModifier {
    /// Pairs any [`ModifierKind`] with an explicit [`StatDelta::ZERO`] payload.
    ///
    /// Prefer [`ModifierKind::state`] for zero-delta `StatMod` flags, and use
    /// this constructor whenever a `StatMod`, `Stacks`, or `Periodic` variant
    /// intentionally carries no numeric stat delta; implicit `From<ModifierKind>`
    /// rejects delta-carrying variants so payloads cannot be stripped silently.
    #[inline]
    pub const fn without_delta(kind: ModifierKind) -> Self {
        Self {
            kind,
            delta: StatDelta::ZERO,
        }
    }
}

impl From<ModifierKind> for DeltaModifier {
    #[inline]
    fn from(kind: ModifierKind) -> Self {
        assert!(
            !kind.carries_delta(),
            "bare delta-carrying ModifierKind ({:?}) converted to DeltaModifier without payload; use ModifierKind::state, DeltaModifier::without_delta, or pass a DeltaModifier",
            kind.effect_id(),
        );
        Self {
            kind,
            delta: StatDelta::ZERO,
        }
    }
}

const _: () = assert!(std::mem::size_of::<ModifierKind>() <= 24);

impl ModifierKind {
    /// Whether this variant carries an out-of-line [`StatDelta`] payload
    /// (`StatMod`, `Stacks`, or `Periodic`) and therefore must arrive paired
    /// inside a [`DeltaModifier`] rather than as a bare [`ModifierKind`].
    #[inline]
    pub const fn carries_delta(self) -> bool {
        matches!(
            self,
            Self::StatMod { .. } | Self::Stacks { .. } | Self::Periodic { .. }
        )
    }

    /// An ordinary stat modifier with one instance per stacking identity.
    pub const fn stat_mod(effect: EffectId, delta: StatDelta, flags: ModFlags) -> DeltaModifier {
        DeltaModifier {
            kind: Self::StatMod {
                effect,
                stackable: false,
                slows: delta.is_slow(),
                flags,
            },
            delta,
        }
    }

    /// A stackable stat modifier whose instances coexist independently.
    pub const fn stat_mod_stackable(
        effect: EffectId,
        delta: StatDelta,
        flags: ModFlags,
    ) -> DeltaModifier {
        DeltaModifier {
            kind: Self::StatMod {
                effect,
                stackable: true,
                slows: delta.is_slow(),
                flags,
            },
            delta,
        }
    }

    /// A declarative stacking stat modifier scaling `per_stack` by `stacks`.
    pub const fn stacks_mod(
        effect: EffectId,
        dispel: crate::Dispel,
        stacks: u16,
        max_stacks: u16,
        per_stack: StatDelta,
    ) -> DeltaModifier {
        DeltaModifier {
            kind: Self::Stacks {
                effect,
                dispel,
                stacks,
                max_stacks,
                slows: per_stack.is_slow(),
                harmful: per_stack.armor_tenths < 0,
            },
            delta: per_stack,
        }
    }

    /// A declarative periodic damage- or heal-over-time modifier with optional stat changes.
    #[allow(clippy::too_many_arguments)]
    pub const fn periodic(
        effect: EffectId,
        period: Period,
        amount: i32,
        kind: DamageKind,
        is_heal: bool,
        lethal: bool,
        since: u32,
        delta: PeriodicStats,
        flags: ModFlags,
    ) -> DeltaModifier {
        let rhythm = Rhythm::Every(period);
        Self::repeating(
            effect, rhythm, amount, kind, is_heal, lethal, since, delta, flags,
        )
    }

    /// A declarative modifier that deals `total` over `pulses` pulses, however long it holds: one
    /// whose effect ticks [`TickSchedule::OverPulses`].
    #[allow(clippy::too_many_arguments)]
    pub const fn pulsed(
        effect: EffectId,
        pulses: NonZeroU16,
        total: i32,
        kind: DamageKind,
        is_heal: bool,
        lethal: bool,
        since: u32,
        delta: PeriodicStats,
        flags: ModFlags,
    ) -> DeltaModifier {
        let rhythm = Rhythm::Pulses(pulses);
        Self::repeating(
            effect, rhythm, total, kind, is_heal, lethal, since, delta, flags,
        )
    }

    #[allow(clippy::too_many_arguments)]
    const fn repeating(
        effect: EffectId,
        rhythm: Rhythm,
        amount: i32,
        kind: DamageKind,
        is_heal: bool,
        lethal: bool,
        since: u32,
        delta: PeriodicStats,
        flags: ModFlags,
    ) -> DeltaModifier {
        DeltaModifier {
            kind: Self::Periodic {
                effect,
                rhythm,
                amount,
                kind,
                is_heal,
                lethal,
                slows: delta.is_slow(),
                since,
                flags,
            },
            delta: delta.delta(),
        }
    }

    /// A state-only modifier with an explicit zero [`StatDelta`].
    #[inline]
    pub const fn state(effect: EffectId, flags: ModFlags) -> DeltaModifier {
        Self::stat_mod(effect, StatDelta::ZERO, flags)
    }

    /// Type identity used when parameter values are irrelevant.
    pub fn same_kind(self, other: Self) -> bool {
        match (self, other) {
            (Self::Marker { effect }, Self::Marker { effect: other }) => effect == other,
            (this, other) => std::mem::discriminant(&this) == std::mem::discriminant(&other),
        }
    }

    /// The number the wire names this kind of modifier with.
    pub const fn effect_id(self) -> EffectId {
        match self {
            ModifierKind::Marker { effect }
            | ModifierKind::StatBuff { effect, .. }
            | ModifierKind::Barrier { effect, .. }
            | ModifierKind::Counter { effect, .. }
            | ModifierKind::Control { effect, .. }
            | ModifierKind::BonusArmor { effect, .. }
            | ModifierKind::Hexed { effect, .. }
            | ModifierKind::Taunted { effect }
            | ModifierKind::StatMod { effect, .. }
            | ModifierKind::Periodic { effect, .. }
            | ModifierKind::Stacks { effect, .. } => effect,
            ModifierKind::AstralStepMark { .. } => EffectId::ASTRAL_STEP_DEBUFF,
            ModifierKind::Track { .. } => EffectId::BOUNTY_HUNTER_TRACK,
            ModifierKind::ItemBuff { item, index, .. } => {
                crate::ITEMS[item.0 as usize].modifiers[index as usize].effect
            }
            ModifierKind::Journey { ability, .. } => match crate::migration_of(ability) {
                Some(policy) => policy.effect,
                None => panic!("journey without movement policy"),
            },
            ModifierKind::DelayedSpell { ability, .. } => match *ability.spell() {
                Spell::Cast {
                    act: Act::Roar(spec),
                    ..
                } => spec.windup_effect,
                _ => panic!("not a delayed spell"),
            },
            ModifierKind::AuraEmitter { ability, .. } => match *ability.spell() {
                Spell::Cast {
                    act: Act::Roar(spec),
                    ..
                } => spec.emitter_effect,
                _ => panic!("not an aura spell"),
            },
            ModifierKind::Recovery { .. } => EffectId::AEGIS_REGENERATION,
            ModifierKind::Mending { effect, .. } | ModifierKind::Clarity { effect, .. } => effect,
            ModifierKind::Fountain { .. } => EffectId::FOUNTAIN,
            ModifierKind::Haste { .. } => EffectId::HASTENED,
            ModifierKind::FountainDamage { .. } => EffectId::FOUNTAIN_DAMAGE,
            ModifierKind::ArmorBroken { .. } => EffectId::ARMOR_BROKEN,
            ModifierKind::Guarded { .. } => EffectId::GUARDED,
            ModifierKind::Inspired { .. } => EffectId::INSPIRED,
            ModifierKind::Shadowraze { .. } => EffectId::SHADOWRAZE,
            ModifierKind::Rot { .. } | ModifierKind::Rotting { .. } => EffectId::ROT,
            ModifierKind::BloodGrenade { .. } => EffectId::BLOOD_GRENADE,
            ModifierKind::Broken => EffectId::BROKEN,
            ModifierKind::SilverEdgeBreak => EffectId::SILVER_EDGE_DEBUFF,
            ModifierKind::NeutralUpgrade { .. } => EffectId::NEUTRAL_UPGRADE,
            ModifierKind::VisionGrant { .. } => EffectId::VISION_GRANT,
            ModifierKind::FleshHeap { .. } => EffectId::FLESH_HEAP,
            ModifierKind::Souls { .. } => EffectId::SOULS,
            ModifierKind::Feasting { .. } => EffectId::FEASTING,
            ModifierKind::FeastLinger { .. } => EffectId::FEAST_LINGER,
            ModifierKind::Spell { ability, .. } => match spell_effect(ability) {
                Some(effect) => effect,
                None => panic!("a spell without a modifier left one"),
            },
            ModifierKind::Dismembered { .. } => EffectId::DISMEMBERED,
            ModifierKind::Swallowed { .. } => EffectId::PUDGE_SWALLOW_HIDE,
            ModifierKind::MeatShield { .. } => EffectId::MEAT_SHIELD,
            ModifierKind::RuneRegeneration { .. } => EffectId::RUNE_REGENERATION,
            ModifierKind::RuneShield { .. } => EffectId::RUNE_SHIELD,
            ModifierKind::BottleRegeneration { .. } => EffectId::BOTTLE_REGENERATION,
            ModifierKind::Laid { item, .. } => match crate::ITEMS[item.0 as usize].on_attack {
                Some(laid) => laid.effect,
                None => panic!("an item that lays nothing laid a modifier"),
            },
            ModifierKind::Ethereal { effect, .. } => effect,
            ModifierKind::EarthSpikeStun { .. } => EffectId::LION_IMPALE,
            ModifierKind::SpikeStun { effect, .. } => effect,
            ModifierKind::ManaDrain { .. } => EffectId::LION_MANA_DRAIN,
            ModifierKind::ManaDrainImmunity { .. } => EffectId::LION_MANA_DRAIN_IMMUNITY,
            ModifierKind::FingerOfDeathDelay { .. } => EffectId::LION_FINGER_OF_DEATH,
            ModifierKind::FingerPunch { .. } => EffectId::LION_FINGER_PUNCH,
            ModifierKind::ShadowStrike { .. } => EffectId::QOP_SHADOW_STRIKE,
            ModifierKind::SonicWaveDamage { .. } => EffectId::QOP_SONIC_WAVE_DAMAGE,
            ModifierKind::SonicWaveKnockback { .. } => EffectId::QOP_SONIC_WAVE_KNOCKBACK,
            ModifierKind::BattleHunger { .. } => EffectId::BATTLE_HUNGER,
            ModifierKind::CounterHelix { .. } => EffectId::COUNTER_HELIX,
            ModifierKind::CounterHelixDamageReduction { .. } => {
                EffectId::COUNTER_HELIX_DAMAGE_REDUCTION
            }
            ModifierKind::OneManArmy { .. } => EffectId::ONE_MAN_ARMY,
            ModifierKind::VoodooRestorationAura { .. } => EffectId::VOODOO_RESTORATION_AURA,
            ModifierKind::VoodooRestorationHeal { .. } => EffectId::VOODOO_RESTORATION_HEAL,
            ModifierKind::Maledict { .. } => EffectId::MALEDICT,
            ModifierKind::GrisGrisCounter { .. } => EffectId::GRISGRIS_COUNTER,
            ModifierKind::LaidMagicResist { item, .. } => {
                match crate::ITEMS[item.0 as usize].on_attack {
                    Some(laid) => match laid.magic_resist_cut_effect {
                        Some(effect) => effect,
                        None => panic!("an item without a magic resist cut laid one"),
                    },
                    None => panic!("an item that lays nothing laid a magic resist cut"),
                }
            }
            ModifierKind::PurgeSlow { .. } => EffectId::DIFFUSAL_BLADE_SLOW,
            ModifierKind::SuppressBuff { .. } => EffectId::DISPERSER_MOVESPEED_BUFF,
            ModifierKind::SwiftBlink { .. } => EffectId::SWIFT_BLINK,
            ModifierKind::OverwhelmingBlink { .. } => EffectId::OVERWHELMING_BLINK,
            ModifierKind::HurricanePikeRange { .. } => EffectId::HURRICANE_PIKE_RANGE,
            ModifierKind::Cyclone { effect, .. } => effect,
            ModifierKind::ItemInvis { effect, .. } => effect,
            ModifierKind::PackHunterMark { .. } => EffectId::PACK_HUNTER_MARKED,
            ModifierKind::DustRevealed { .. } => EffectId::DUST_OF_APPEARANCE,
            ModifierKind::SmokeOfDeceit { .. } => EffectId::RUNE_DISGUISE,
            ModifierKind::CaduceusSlow { effect, .. } => effect,
            ModifierKind::CaduceusHaste { .. } => EffectId::CADUCEUS_HASTE,
            ModifierKind::EchoSabreSlow { effect, .. } => effect,
            ModifierKind::SoulHeal { effect, .. }
            | ModifierKind::SoulDamage { effect, .. }
            | ModifierKind::HealAmpBuff { effect, .. } => effect,
            ModifierKind::BloodslingerDebuff { .. } => EffectId::BLOODSLINGER_DEBUFF,
            ModifierKind::ConsecratedBarrier { .. } => EffectId::CONSECRATED_WRAPS_BARRIER,
            ModifierKind::UnholyStrength { item, .. } => {
                if item.0 == ItemId::BERSERKERS_SABATONS.0 {
                    EffectId::BERSERKERS_SABATONS_ACTIVE
                } else {
                    EffectId::UNHOLY_STRENGTH
                }
            }
            ModifierKind::Dominated { .. } => EffectId::DOMINATED,
            ModifierKind::MeteorBurn { effect, .. } => effect,
            ModifierKind::StaticCharge { .. } => EffectId::MJOLLNIR_STATIC,
            ModifierKind::ConsecratedSpeed { .. } => EffectId::CONSECRATED_WRAPS_SPEED_BUFF,
            ModifierKind::StarforgeFrostfireBurn { .. } => EffectId::STARFORGE_FROSTFIRE_BURN,
            ModifierKind::EnchantTotem { .. } => EffectId::ENCHANT_TOTEM,
            ModifierKind::GhostShroud { .. } => EffectId::NECROPHOS_GHOST_SHROUD,
            ModifierKind::HeartstopperAura { .. } => EffectId::NECROPHOS_HEARTSTOPPER_AURA,
            ModifierKind::ReapersScythe { .. } => EffectId::NECROPHOS_REAPERS_SCYTHE,
            ModifierKind::SadistStack { .. } => EffectId::NECROPHOS_SADIST_COUNTER,
            ModifierKind::KrakenShell { .. } => EffectId::TIDEHUNTER_KRAKEN_SHELL,
            ModifierKind::RavageStun { .. } => EffectId::TIDEHUNTER_RAVAGE,
            ModifierKind::DeadInTheWater { .. } => EffectId::TIDEHUNTER_DEAD_IN_THE_WATER,
            ModifierKind::ViperPoisonAttack { .. } => EffectId::VIPER_POISON_ATTACK_SLOW,
            ModifierKind::ViperNethertoxin { .. } => EffectId::VIPER_NETHERTOXIN,
            ModifierKind::CorrosiveSkinSlow { .. } => EffectId::VIPER_CORROSIVE_SKIN_SLOW,
            ModifierKind::ViperStrike { .. } => EffectId::VIPER_STRIKE_SLOW,
            ModifierKind::SpiritSiphon { .. } => EffectId::SPIRIT_SIPHON_SLOW,
            ModifierKind::Exorcism { .. } => EffectId::EXORCISM,
            ModifierKind::SmokeScreen { .. } => EffectId::RIKI_SMOKE_SCREEN,
            ModifierKind::CloakAndDagger { .. } => EffectId::RIKI_BACKSTAB,
            ModifierKind::DarkPact { .. } => EffectId::DARK_PACT,
            ModifierKind::Pounce { .. } => EffectId::POUNCE,
            ModifierKind::PounceLeash { .. } => EffectId::POUNCE_LEASH,
            ModifierKind::EssenceShiftBuff { .. } => EffectId::ESSENCE_SHIFT_BUFF,
            ModifierKind::ShadowDance { .. } => EffectId::SHADOW_DANCE,
            ModifierKind::RocketBarrage { .. } => EffectId::ROCKET_BARRAGE,
            ModifierKind::FlakCannon { .. } => EffectId::FLAK_CANNON,
            ModifierKind::Afterburner { .. } => EffectId::AFTERBURNER,
            ModifierKind::EyeOfTheStorm { .. } => EffectId::EYE_OF_THE_STORM,
            ModifierKind::Frostbite { .. } => EffectId::FROSTBITE,
            ModifierKind::FreezingField { .. } => EffectId::FREEZING_FIELD,
            ModifierKind::CrystalCloneStatue { .. } => EffectId::CRYSTAL_CLONE_STATUE,
            ModifierKind::BoneGuardSummon { .. } => EffectId::BONE_GUARD_SUMMON,
            ModifierKind::WraithDelay { .. } => EffectId::WRAITH_DELAY,
            ModifierKind::BladeFury { .. } => EffectId::BLADE_FURY,
            ModifierKind::Omnislash { .. } => EffectId::OMNISLASH,
            ModifierKind::EarthshockHop { .. } => EffectId::EARTHSHOCK_MOVE,
            ModifierKind::InfestHost { .. } => EffectId::INFEST_EFFECT,
            ModifierKind::BoneChill { .. } => EffectId::BONE_CHILL_DEBUFF,
            ModifierKind::VilePhialCounter { .. } => EffectId::VILE_PHIAL_COUNTER,
            ModifierKind::FatalBonds { .. } => EffectId::FATAL_BONDS,
            ModifierKind::Malefice { .. } => EffectId::ENIGMA_MALEFICE,
            ModifierKind::ColdFeet { .. } => EffectId::COLD_FEET,
            ModifierKind::IceBlast { .. } => EffectId::ICE_BLAST,
            ModifierKind::ThunderStrike { .. } => EffectId::THUNDER_STRIKE,
            ModifierKind::LastWord { .. } => EffectId::LAST_WORD,
            ModifierKind::GlaivesTransfer { amount, .. } => {
                if amount > 0 {
                    EffectId::GLAIVES_INT_BUFF
                } else {
                    EffectId::GLAIVES_INT_DEBUFF
                }
            }
        }
    }

    /// Explicit per-instance dispel rule carried by declarative modifiers.
    pub const fn dispel(self) -> Option<crate::Dispel> {
        match self {
            ModifierKind::Barrier { dispel, .. } | ModifierKind::Stacks { dispel, .. } => {
                if matches!(dispel, crate::Dispel::Unstated) {
                    None
                } else {
                    Some(dispel)
                }
            }
            _ => None,
        }
    }

    /// Whether this specific modifier instance cannot be dispelled even if its
    /// effect row is dispellable (e.g. Aghanim's Shard Warcry).
    pub const fn undispellable(self) -> bool {
        self.declarative_flags().has(ModFlags::UNDISPELLABLE)
            || matches!(
                self,
                ModifierKind::StatBuff {
                    undispellable: true,
                    ..
                } | ModifierKind::Barrier {
                    dispel: crate::Dispel::No,
                    ..
                } | ModifierKind::Stacks {
                    dispel: crate::Dispel::No,
                    ..
                } | ModifierKind::SilverEdgeBreak
                    | ModifierKind::IceBlast { .. }
            )
    }

    pub const fn declarative_flags(self) -> ModFlags {
        match self {
            Self::StatMod { flags, .. } | Self::Periodic { flags, .. } => flags,
            _ => ModFlags::NONE,
        }
    }

    /// Whether whatever wears it takes nobody on of its own accord, as Dota's
    /// `MODIFIER_PROPERTY_DISABLE_AUTOATTACK`.
    pub const fn disables_auto_attack(self) -> bool {
        match self {
            ModifierKind::FountainInvulnerable
            | ModifierKind::ItemInvis { .. }
            | ModifierKind::SmokeOfDeceit { .. } => true,
            ModifierKind::StatMod {
                effect: EffectId::BOUNTY_HUNTER_WIND_WALK,
                flags,
                ..
            } => flags.has(ModFlags::INVISIBLE),
            _ => false,
        }
    }

    /// Whether `tick_modifiers` needs to inspect this modifier on each tick.
    /// Passive stat/control/aura/barrier/counter modifiers return `false`, avoiding
    /// copying them into the per-tick scratch buffer.
    pub const fn needs_tick(self) -> bool {
        match self {
            ModifierKind::ItemBuff { .. } => match crate::item_modifier(self) {
                Some(t) => {
                    t.pulse.is_some()
                        || t.collection_period.is_some()
                        || t.movement_steal.is_some()
                        || t.continuous_dispel
                        || t.damage_burn_end_pct > 0
                }
                None => false,
            },
            ModifierKind::EarthSpikeStun { damage, .. }
            | ModifierKind::SpikeStun { damage, .. }
            | ModifierKind::RavageStun { damage, .. } => damage > 0,
            ModifierKind::MeteorBurn { .. }
            | ModifierKind::StarforgeFrostfireBurn { .. }
            | ModifierKind::FingerOfDeathDelay { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::BattleHunger { .. }
            | ModifierKind::VoodooRestorationAura { .. }
            | ModifierKind::VoodooRestorationHeal { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::RocketBarrage { .. }
            | ModifierKind::Taunted { .. }
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::Rotting { .. }
            | ModifierKind::HeartstopperAura { .. }
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::Spell { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::Swallowed { .. }
            | ModifierKind::Laid { .. }
            | ModifierKind::BloodGrenade { .. }
            | ModifierKind::SoulDamage { .. }
            | ModifierKind::BloodslingerDebuff { .. }
            | ModifierKind::ViperPoisonAttack { .. }
            | ModifierKind::ViperNethertoxin { .. }
            | ModifierKind::CorrosiveSkinSlow { .. }
            | ModifierKind::ViperStrike { .. }
            | ModifierKind::Frostbite { .. }
            | ModifierKind::FreezingField { .. }
            | ModifierKind::CrystalCloneStatue { .. }
            | ModifierKind::Malefice { .. }
            | ModifierKind::StatMod {
                effect: EffectId::SONG_OF_THE_SIREN_AURA | EffectId::BANE_NIGHTMARE,
                ..
            }
            | ModifierKind::Periodic { .. } => true,
            _ => false,
        }
    }

    /// Whether wearing it keeps a unit from hiding: it is seen though it would be invisible,
    /// as a dismember's hold or enemy Mana Drain reveals what it holds.
    pub fn reveals(self) -> bool {
        self.cleared_states().contains(State::INVISIBLE)
    }

    /// The states wearing it denies its bearer, whatever else would give them: Dota's `CheckState` of a
    /// state set false at a higher priority, as Track ends the invisibility of whoever it marks.
    pub fn cleared_states(self) -> State {
        self.cleared_states_with_effect(self.effect_id())
    }

    /// [`Self::cleared_states`] using a pre-resolved [`EffectId`].
    #[inline]
    pub fn cleared_states_with_effect(self, effect: EffectId) -> State {
        crate::effect_def(effect)
            .map_or(State::NONE, |def| def.states.cleared)
            .union(State::INVISIBLE.when(self.reveals_by_kind()))
    }

    /// Whether the kind itself ends its wearer's invisibility, apart from the row of its effect.
    const fn reveals_by_kind(self) -> bool {
        match self {
            ModifierKind::Dismembered { .. }
            | ModifierKind::ManaDrain { ally: false, .. }
            | ModifierKind::DustRevealed { .. }
            | ModifierKind::SoulDamage {
                true_sight_and_vision: true,
                ..
            }
            | ModifierKind::Frostbite { .. }
            | ModifierKind::Track { .. }
            | ModifierKind::Control {
                effect: EffectId::EARTHBIND,
                ..
            } => true,
            ModifierKind::ItemBuff { .. } => match crate::item_modifier(self) {
                Some(t) => t.flags.has(ModFlags::REVEALED),
                None => false,
            },
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. } => {
                flags.has(ModFlags::REVEALED)
            }
            _ => false,
        }
    }

    /// The permanent Finger of Death kill stacks, `count` of them.
    pub const fn finger_kills(count: u32) -> ModifierKind {
        ModifierKind::Counter {
            effect: EffectId::LION_FINGER_OF_DEATH_KILL_COUNTER,
            count,
        }
    }

    /// The permanent Culling Blade hero-kill stacks, `count` of them.
    pub const fn culling_blade_kills(count: u32) -> ModifierKind {
        ModifierKind::Counter {
            effect: EffectId::CULLING_BLADE_PERMANENT,
            count,
        }
    }

    /// The permanent Reaper's Scythe HP/Mana regen stacks, `count` of them.
    pub const fn reapers_scythe_kills(count: u32) -> ModifierKind {
        ModifierKind::Counter {
            effect: EffectId::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
            count,
        }
    }

    /// Tidehunter's permanent Leviathan's Catch stacks, `count` of them.
    pub const fn leviathans_catch(count: u32) -> ModifierKind {
        ModifierKind::Counter {
            effect: EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
            count,
        }
    }

    /// The souls the necromastery holds, `count` of them.
    pub const fn souls(count: u32) -> ModifierKind {
        ModifierKind::Souls { count }
    }

    /// The flesh heap keeping `count` heroes.
    pub const fn flesh_heap(count: u32) -> ModifierKind {
        ModifierKind::FleshHeap { count }
    }

    /// The neutral upgrade, raised `count` intervals.
    pub const fn neutral_upgrade(count: u32) -> ModifierKind {
        ModifierKind::NeutralUpgrade { count }
    }

    /// Seal of Disapproval's slow stays attached during debuff immunity so it can resume.
    pub fn seal_slow_suppressed(self, immune: bool) -> bool {
        immune
            && matches!(
                self,
                Self::Spell {
                    ability: NeutralAbility::SealDisapprovalAura,
                    ..
                }
            )
    }

    /// What wearing it holds its bearer in: the row of its effect ([`crate::EffectDef::states`]) at the
    /// phase it is in, with what the kind holds by itself, and the controls a hex or a fear brings along.
    pub fn held_states(self) -> State {
        self.held_states_with_effect(self.effect_id())
    }

    /// [`Self::held_states`] using a pre-resolved [`EffectId`], avoiding redundant 132-arm dispatch.
    #[inline]
    pub fn held_states_with_effect(self, effect: EffectId) -> State {
        let row = crate::effect_def(effect).map_or(StateRow::NONE, |def| def.states);
        let held = row
            .union(self.own_row_with_effect(effect))
            .at(self.phase())
            .with_implied();
        if crate::control::is_taunt_effect(effect) {
            held
        } else {
            held.without(State::TAUNTED)
        }
    }

    /// How far it has come: an item's invisibility takes hold once its fade time has run.
    pub const fn phase(self) -> Phase {
        match self {
            ModifierKind::ItemInvis { fade_left, .. } if fade_left > 0 => Phase::Fading,
            _ => Phase::Held,
        }
    }

    /// The states the kind holds by itself, apart from the row of its effect: what its fields or flags
    /// say, and what the dedicated kinds of heroes hold until their effects carry rows of their own.
    const fn own_row_with_effect(self, effect: EffectId) -> StateRow {
        match self {
            ModifierKind::Control { control, .. } => StateRow::always(State::of_control(control)),
            ModifierKind::DelayedSpell { .. }
            | ModifierKind::Cyclone { .. }
            | ModifierKind::SpikeStun { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::StormboltHide
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::DeathSeekerHide
            | ModifierKind::ViperNoseDive => StateRow::always(State::STUNNED),
            ModifierKind::Swallowed { lock_ticks } if lock_ticks > 0 => {
                StateRow::always(State::STUNNED)
            }
            ModifierKind::BoneGuardSummon { respawn_ticks, .. } if respawn_ticks > 0 => {
                StateRow::always(State::STUNNED)
            }
            ModifierKind::Feared => StateRow::always(State::FEARED),
            ModifierKind::Hexed { breaks, .. } => {
                StateRow::always(State::HEXED.union(State::BROKEN.when(breaks)))
            }
            ModifierKind::SmokeScreen { .. } => StateRow::always(State::SILENCED),
            ModifierKind::BladeFury {
                scepter_attack_pct: 0,
                ..
            } => StateRow::always(State::DISARMED),
            ModifierKind::InfestHost { disarmed: true, .. } => StateRow::always(State::DISARMED),
            ModifierKind::Broken
            | ModifierKind::SilverEdgeBreak
            | ModifierKind::ViperStrike { .. } => StateRow::always(State::BROKEN),
            // The courier's shield. Monkey King's Mischief wears the same effect with only damage
            // immunity, so the shield's states are the marker's, not a row of the effect.
            ModifierKind::Shielded => {
                StateRow::always(State::INVULNERABLE.union(State::MAGIC_IMMUNE))
            }
            ModifierKind::Taunted { .. } => StateRow::always(State::TAUNTED),
            ModifierKind::ItemInvis { phased, .. } => {
                StateRow::NONE.after_fade(State::INVISIBLE.union(State::PHASED.when(phased)))
            }
            ModifierKind::ItemBuff { .. } => match crate::item_modifier(self) {
                Some(template) => StateRow::always(item_template_states(template)),
                None => StateRow::NONE,
            },
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. } => {
                let shown_immune =
                    flags.has(ModFlags::DEBUFF_IMMUNE) || flags.has(ModFlags::INVULNERABLE);
                StateRow::always(flag_states(flags).union(State::MAGIC_IMMUNE.when(shown_immune)))
            }
            _ => StateRow::NONE,
        }
        .union(StateRow::always(
            State::STUNNED.when(crate::control::is_grip_effect(effect)),
        ))
    }

    /// What wearing it holds and denies its bearer, as [`crate::unit_states`] folds it. Whether debuff
    /// immunity keeps it dormant is the wearer's to say.
    pub fn holding(self) -> Holding {
        self.holding_with_effect(self.effect_id())
    }

    /// [`Self::holding`] using a pre-resolved [`EffectId`].
    #[inline]
    pub fn holding_with_effect(self, effect: EffectId) -> Holding {
        Holding {
            states: self.held_states_with_effect(effect),
            cleared: self.cleared_states_with_effect(effect),
            dormant: false,
        }
    }

    /// Whether wearing it holds `control` on its bearer.
    pub fn controls(self, control: Control) -> bool {
        self.held_states().contains(State::of_control(control))
    }

    /// Whether wearing it makes its bearer run in fear.
    pub fn fears(self) -> bool {
        self.held_states().contains(State::FEARED)
    }

    /// Whether wearing it hexes its bearer.
    pub fn hexes(self) -> bool {
        self.held_states().contains(State::HEXED)
    }

    /// Whether this modifier applies Break.
    pub fn breaks(self) -> bool {
        self.held_states().contains(State::BROKEN)
    }

    /// Whether wearing it keeps a unit from using items: Dota's `MODIFIER_STATE_MUTED`.
    pub fn mutes(self) -> bool {
        self.held_states().contains(State::MUTED)
    }

    /// The [`StatusFlags`] bits it sets on whatever wears it: the states it holds, and whether it slows or
    /// hurts over time.
    pub fn statuses(self) -> u32 {
        self.held_states().status_flags().bits | self.wears_down()
    }

    /// Whether it slows ([`StatusFlags::SLOWED`]) or hurts over time ([`StatusFlags::DOT`]): what the wire
    /// tells of a modifier besides the states it holds.
    pub fn wears_down(self) -> u32 {
        match self {
            ModifierKind::AstralStepMark { .. } => StatusFlags::SLOWED,
            ModifierKind::StatMod { effect, slows, .. } => {
                status_if(slows, StatusFlags::SLOWED)
                    | status_if(
                        matches!(
                            effect,
                            EffectId::FLUX_DEBUFF
                                | EffectId::EARTH_SPIRIT_MAGNETIZE
                                | EffectId::SHADOW_SHAMAN_SHACKLES
                        ),
                        StatusFlags::DOT,
                    )
            }
            ModifierKind::Periodic {
                amount,
                is_heal,
                slows,
                ..
            } => {
                status_if(slows, StatusFlags::SLOWED)
                    | status_if(!is_heal && amount > 0, StatusFlags::DOT)
            }
            ModifierKind::Stacks {
                effect,
                stacks,
                slows,
                ..
            } => {
                status_if(
                    stacks > 0 && (slows || effect == EffectId::CORROSIVE_WEAPONRY),
                    StatusFlags::SLOWED,
                ) | status_if(
                    stacks > 0 && effect == EffectId::HUSKAR_BURNING_SPEAR,
                    StatusFlags::DOT,
                )
            }
            ModifierKind::ManaDrain { ally: false, .. }
            | ModifierKind::DustRevealed { .. }
            | ModifierKind::CaduceusSlow { .. }
            | ModifierKind::EchoSabreSlow { .. } => StatusFlags::SLOWED,
            ModifierKind::OverwhelmingBlink { .. } => StatusFlags::SLOWED | StatusFlags::DOT,
            ModifierKind::Shadowraze { slow_pct, .. } if slow_pct > 0 => StatusFlags::SLOWED,
            ModifierKind::Dismembered { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::SoulDamage { .. } => StatusFlags::DOT,
            ModifierKind::Rotting { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::ViperPoisonAttack { .. }
            | ModifierKind::ViperStrike { .. } => StatusFlags::SLOWED | StatusFlags::DOT,
            ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::ViperNethertoxin { .. }
            | ModifierKind::CorrosiveSkinSlow { .. }
            | ModifierKind::Frostbite { .. } => StatusFlags::DOT,
            ModifierKind::BattleHunger { facing_away, .. } => {
                StatusFlags::DOT | status_if(facing_away, StatusFlags::SLOWED)
            }
            ModifierKind::BoneChill {
                stacks, slow_pct, ..
            } if stacks > 0 && slow_pct > 0 => StatusFlags::SLOWED,
            ModifierKind::ColdFeet { slow_pct, .. } => {
                StatusFlags::DOT | status_if(slow_pct > 0, StatusFlags::SLOWED)
            }
            ModifierKind::IceBlast { .. } | ModifierKind::ThunderStrike { .. } => StatusFlags::DOT,
            ModifierKind::BloodGrenade { .. } | ModifierKind::BloodslingerDebuff { .. } => {
                StatusFlags::SLOWED | StatusFlags::DOT
            }
            ModifierKind::MeteorBurn { slow_pct, .. }
            | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. } => {
                StatusFlags::DOT | status_if(slow_pct > 0, StatusFlags::SLOWED)
            }
            ModifierKind::Laid { item, .. } => match crate::ITEMS[item.0 as usize].on_attack {
                Some(laid) => {
                    status_if(laid.has_periodic_damage(), StatusFlags::DOT)
                        | status_if(
                            laid.slow_pct > 0 || laid.ranged_slow_pct > 0,
                            StatusFlags::SLOWED,
                        )
                }
                None => 0,
            },
            ModifierKind::StatBuff { slows: true, .. } => StatusFlags::SLOWED,
            ModifierKind::ItemBuff { .. } => {
                let template = crate::item_modifier(self);
                let slow = self.stat_buff().is_some_and(|(buff, level)| {
                    buff.get(crate::Stat::MovePct, level) < 0
                        || buff.get(crate::Stat::MoveFlat, level) < 0
                }) || template.and_then(|t| t.delta).is_some_and(|d| d.is_slow());
                status_if(slow, StatusFlags::SLOWED)
                    | status_if(
                        template.is_some_and(|t| t.pulse.is_some()),
                        StatusFlags::DOT,
                    )
            }
            ModifierKind::Spell {
                ability,
                level,
                amount,
            } => spell_statuses(ability, level, amount),
            _ => 0,
        }
    }

    /// The count the wire shows beside it, for a kind that keeps one.
    pub const fn stacks(self) -> Option<u32> {
        match self {
            ModifierKind::ItemBuff {
                item,
                index,
                amount,
                ..
            } if crate::ITEMS[item.0 as usize].modifiers[index as usize].stacking => {
                Some(if amount > 0 { amount as u32 } else { 0 })
            }
            ModifierKind::Journey { stops, .. } => Some(stops as u32),
            ModifierKind::UnholyStrength { ramp_ticks, .. } => Some(ramp_ticks as u32),
            ModifierKind::Shadowraze { stacks, .. } => Some(stacks as u32),
            ModifierKind::MeatShield { amount } => Some(amount as u32),
            ModifierKind::VilePhialCounter { stacks, .. } => Some(stacks as u32),
            ModifierKind::FleshHeap { count }
            | ModifierKind::FountainDamage { stacks: count }
            | ModifierKind::Souls { count }
            | ModifierKind::Counter { count, .. }
            | ModifierKind::GrisGrisCounter { gold: count, .. }
            | ModifierKind::NeutralUpgrade { count } => Some(count),
            ModifierKind::CounterHelix { count, .. } => Some(count as u32),
            ModifierKind::CounterHelixDamageReduction { stacks }
            | ModifierKind::SadistStack { stacks, .. }
            | ModifierKind::ViperPoisonAttack { stacks, .. } => Some(stacks as u32),
            ModifierKind::Feasting { souls, .. } | ModifierKind::FeastLinger { souls } => {
                Some(souls as u32)
            }
            ModifierKind::RuneShield { left } => Some(if left > 0 { left as u32 } else { 0 }),
            ModifierKind::Stacks { stacks, .. } | ModifierKind::BoneChill { stacks, .. } => {
                Some(stacks as u32)
            }
            ModifierKind::GlaivesTransfer { amount, .. } => Some(amount.unsigned_abs() as u32),
            ModifierKind::HurricanePikeRange { attacks_left, .. } => Some(attacks_left as u32),
            ModifierKind::FlakCannon { attacks_left } => Some(attacks_left as u32),
            ModifierKind::Afterburner { stacks, .. } => Some(stacks as u32),
            ModifierKind::RuneRegeneration { damped } => Some(if damped > 0 {
                crate::REGENERATION_DAMPED_PCT as u32
            } else {
                crate::REGENERATION_PCT as u32
            }),
            _ => None,
        }
    }

    /// Whether, of two instances of one aura on a unit, this one is the stronger than `other`.
    pub fn outranks(self, other: ModifierKind) -> bool {
        match (self, other) {
            (
                ModifierKind::ItemBuff {
                    item,
                    index,
                    amount,
                    ..
                },
                ModifierKind::ItemBuff {
                    item: theirs,
                    index: their_index,
                    amount: their_amount,
                    ..
                },
            ) => {
                let ours = crate::ITEMS[item.0 as usize].modifiers[index as usize];
                let their = crate::ITEMS[theirs.0 as usize].modifiers[their_index as usize];
                ours.effect == their.effect
                    && (amount > their_amount || ours.priority > their.priority)
            }
            (
                ModifierKind::BonusArmor { armor, effect },
                ModifierKind::BonusArmor {
                    armor: their,
                    effect: their_effect,
                },
            ) => effect == their_effect && armor > their,
            (
                ModifierKind::ArmorBroken { armor, magic_pct },
                ModifierKind::ArmorBroken {
                    armor: theirs,
                    magic_pct: their_magic,
                },
            ) => (armor, magic_pct) > (theirs, their_magic),
            (
                ModifierKind::Guarded {
                    armor,
                    hp_per_second,
                },
                ModifierKind::Guarded {
                    armor: their_armor,
                    hp_per_second: their_regen,
                },
            ) => (armor, hp_per_second) > (their_armor, their_regen),
            (
                ModifierKind::Inspired {
                    hp_per_second,
                    magic_resist_pct,
                },
                ModifierKind::Inspired {
                    hp_per_second: their_regen,
                    magic_resist_pct: their_resist,
                },
            ) => (magic_resist_pct, hp_per_second) > (their_resist, their_regen),
            (
                ModifierKind::Fountain { hp_pct, mana_pct },
                ModifierKind::Fountain {
                    hp_pct: their_hp,
                    mana_pct: their_mana,
                },
            ) => (hp_pct, mana_pct) > (their_hp, their_mana),
            (
                ModifierKind::Spell { ability, level, .. },
                ModifierKind::Spell {
                    ability: theirs,
                    level: their_level,
                    ..
                },
            ) => ability == theirs && level > their_level,
            _ => false,
        }
    }

    /// The same stat representation for hero stat buffs, spells, and item grants.
    pub const fn stat_buff(self) -> Option<(crate::Buff, u8)> {
        self.stat_buff_for(false)
    }

    /// Stat representation selecting `ranged_buff` when present for ranged wearers.
    pub const fn stat_buff_for(self, ranged: bool) -> Option<(crate::Buff, u8)> {
        match self {
            Self::ItemBuff {
                item,
                index,
                amount,
                ..
            } => {
                let template = crate::ITEMS[item.0 as usize].modifiers[index as usize];
                let base = match template.ranged_buff {
                    Some(rb) if ranged => rb,
                    _ => template.buff,
                };
                let buff = if template.stacking {
                    base.scaled(amount)
                } else if potency_scaled_buff(item) && amount > 0 {
                    buff_at_percent(base, amount)
                } else {
                    base
                };
                Some((buff, 1))
            }
            Self::Spell { ability, level, .. } => match spell_buff(ability) {
                Some(buff) => Some((buff, level)),
                None => None,
            },
            _ => None,
        }
    }

    /// What an aura of this kind hands out from a source that spawned after
    /// `steps` upgrade intervals. Only the flagbearer's inspiration grows.
    #[inline]
    pub fn grown(self, steps: u32) -> ModifierKind {
        match self {
            ModifierKind::Inspired {
                hp_per_second,
                magic_resist_pct,
            } => {
                let steps = steps.min(rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP) as i32;
                ModifierKind::Inspired {
                    hp_per_second,
                    magic_resist_pct: magic_resist_pct
                        + rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT * steps,
                }
            }
            other => other,
        }
    }
}

/// The states a modifier's flags hold, with those a flag brings along: free pathing phases, and being out
/// of the world makes invulnerable and hides the body unless it stays visible.
const fn flag_states(flags: ModFlags) -> State {
    let mut held = State::from_modifier_flags(flags);
    if flags.has(ModFlags::FREE_PATHING) {
        held = held.union(State::PHASED);
    }
    if flags.has(ModFlags::OUT_OF_WORLD) {
        held = held.union(State::INVULNERABLE);
        if !flags.has(ModFlags::VISIBLE_OUT_OF_WORLD) {
            held = held
                .union(State::HIDDEN_BODY)
                .union(State::CONCEALED)
                .union(State::TRUESIGHT_IMMUNE);
        }
    }
    held
}

/// The states an item's modifier holds: its flags, its control, and its debuff immunity.
const fn item_template_states(template: crate::ItemModifier) -> State {
    let mut held = flag_states(template.flags);
    if let Some(control) = template.control {
        held = held.union(State::of_control(control));
    }
    if template.debuff_immune {
        held = held.union(State::DEBUFF_IMMUNE).union(State::MAGIC_IMMUNE);
    }
    held
}

const fn status_if(present: bool, status: u32) -> u32 {
    if present { status } else { 0 }
}

/// The effect a spell's own modifier shows, if the spell leaves one.
pub const fn spell_effect(ability: NeutralAbility) -> Option<EffectId> {
    match *ability.spell() {
        Spell::Cast {
            act: Act::Roar(spec),
            ..
        } => Some(spec.damage_effect),
        Spell::Intrinsic { effect, .. } | Spell::Block { effect, .. } => Some(effect),
        Spell::Aura(aura) => Some(aura.effect),
        Spell::GoldUpgrade { .. } => Some(EffectId::NEUTRAL_UPGRADE),
        Spell::Storm { effect, .. }
        | Spell::Strike(Strike::Bash { effect, .. })
        | Spell::Strike(Strike::Lay { effect, .. })
        | Spell::Strike(Strike::Petrify { effect, .. })
        | Spell::Throe(Throe::Rouse { effect, .. })
        | Spell::Throe(Throe::Split { effect, .. }) => Some(effect),
        Spell::Strike(Strike::Disarm { counter, .. }) => Some(counter),
        Spell::Cast { act, .. } => match act {
            Act::Stomp {
                then: Then::Wear { effect, .. },
                ..
            }
            | Act::Enrage { effect, .. } => Some(effect),
            Act::Bubble { .. } => Some(WATER_BUBBLE_EFFECT),
            Act::Purge { .. } => Some(crate::PURGE_EFFECT),
            Act::Pulses { effect, .. }
            | Act::Leap { effect, .. }
            | Act::Ricochet { effect, .. } => Some(effect),
            Act::Spikes { effect, .. } => effect,
            _ => None,
        },
        _ => None,
    }
}

/// The [`StatusFlags`] bits a neutral spell's own modifier sets at `level`.
pub fn spell_statuses(ability: NeutralAbility, level: u8, amount: u16) -> u32 {
    let slows = match ability {
        NeutralAbility::Purge => amount > 0,
        _ => spell_buff(ability).is_some_and(|buff| buff.get(crate::Stat::MovePct, level) < 0),
    };
    let burns = match *ability.spell() {
        Spell::Strike(Strike::Lay { dps, .. }) => crate::at_level(&dps, level) > 0,
        Spell::Strike(Strike::Petrify { dps, .. }) => dps > 0,
        Spell::Storm { .. } => true,
        _ => false,
    };
    let mut bits = 0;
    if slows {
        bits |= StatusFlags::SLOWED;
    }
    if burns {
        bits |= StatusFlags::DOT;
    }
    bits
}

/// What a spell's own modifier does to the stats of whatever wears it.
pub const fn spell_buff(ability: NeutralAbility) -> Option<Buff> {
    match *ability.spell() {
        Spell::Cast {
            act: Act::Roar(spec),
            ..
        } => Some(spec.buff),
        Spell::Intrinsic { buff, .. }
        | Spell::Block { buff, .. }
        | Spell::GoldUpgrade { buff, .. } => Some(buff),
        Spell::Aura(aura) => Some(aura.buff),
        Spell::Storm { buff, .. }
        | Spell::Strike(Strike::Lay { buff, .. })
        | Spell::Throe(Throe::Rouse { buff, .. }) => Some(buff),
        Spell::Cast {
            act:
                Act::Pulses { slow: buff, .. }
                | Act::Leap { slow: buff, .. }
                | Act::Ricochet { slow: buff, .. },
            ..
        } => Some(buff),
        Spell::Throe(Throe::Split { slow_pct, .. }) => {
            Some(Buff::of(crate::Stat::MovePct, [-slow_pct; 4]))
        }
        Spell::Cast {
            act:
                Act::Stomp {
                    then: Then::Wear { buff, .. },
                    ..
                }
                | Act::Enrage { buff, .. },
            ..
        } => Some(buff),
        _ => None,
    }
}

/// Ceremonial Robe (`item_ceremonial_robe`): its aura's resistances are marked for Artifact
/// Potency.
pub const CEREMONIAL_ROBE: ItemId = ItemId(205);
/// Helm of the Hivemind (`item_helm_of_the_hivemind`): its Assimilated cast range is marked for
/// Artifact Potency and grows with every assimilated hero.
pub const HELM_OF_THE_HIVEMIND: ItemId = ItemId(216);

/// Whether an item's plain (non-stacking) buff carries in its `amount` the percent its stats
/// are worth: the carrier's Artifact Potency. Zero
/// leaves the buff as written.
pub const fn potency_scaled_buff(item: ItemId) -> bool {
    item.0 == CEREMONIAL_ROBE.0
}

/// `buff` with every value worth `percent` of itself, rounded toward zero.
pub const fn buff_at_percent(mut buff: crate::Buff, percent: i32) -> crate::Buff {
    let mut stat = 0;
    while stat < buff.stats.len() {
        let mut level = 0;
        while level < buff.stats[stat].1.len() {
            buff.stats[stat].1[level] = buff.stats[stat].1[level].saturating_mul(percent) / 100;
            level += 1;
        }
        stat += 1;
    }
    buff
}

#[cfg(test)]
mod delta_unit_tests {
    use super::*;

    #[test]
    fn a_number_given_in_the_coarser_unit_reads_back_in_it() {
        for given in i16::MIN..=i16::MAX {
            let delta = StatDelta {
                move_speed_bp: percent_to_bp(given),
                incoming_damage_bp: percent_to_bp(given),
                hp_regen_hundredths: tenths_to_hundredths(given),
                ..StatDelta::ZERO
            };
            assert_eq!(delta.move_speed_bp, i32::from(given) * 100);
            assert_eq!(delta.move_speed_pct(), given);
            assert_eq!(delta.incoming_damage_pct(), given);
            assert_eq!(delta.hp_regen_hundredths, i32::from(given) * 10);
            assert_eq!(delta.hp_regen_tenths(), given);
        }
    }

    #[test]
    fn a_fraction_reads_in_the_coarser_unit_toward_zero() {
        let delta = |move_speed_bp| StatDelta {
            move_speed_bp,
            ..StatDelta::ZERO
        };
        assert_eq!(delta(160).move_speed_pct(), 1);
        assert_eq!(delta(-160).move_speed_pct(), -1);
        assert_eq!(delta(-60).move_speed_pct(), 0);
        assert_eq!(delta(i32::MAX).move_speed_pct(), i16::MAX);
        assert_eq!(delta(i32::MIN).move_speed_pct(), i16::MIN);
    }

    #[test]
    fn a_slow_of_under_a_percent_is_a_slow() {
        let slow = StatDelta {
            move_speed_bp: -60,
            ..StatDelta::ZERO
        };
        assert!(slow.is_slow());
    }

    #[test]
    fn stacks_scale_a_fine_stat_without_rounding() {
        let step = StatDelta {
            move_speed_bp: 60,
            hp_regen_hundredths: 5,
            incoming_damage_bp: -250,
            ..StatDelta::ZERO
        };
        let scaled = step.scaled(3);
        assert_eq!(scaled.move_speed_bp, 180);
        assert_eq!(scaled.hp_regen_hundredths, 15);
        assert_eq!(scaled.incoming_damage_bp, -750);
    }
}

/// The 11 declarative modifier forms targeted across the effect catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierForm {
    /// Flat, percent, best-of, or decaying stat modifier (`StatMod`).
    Stat,
    /// Repeating damage/heal/mana over time (`Periodic`).
    Periodic,
    /// Stack-counting buff/debuff (`Stacks`).
    Stacks,
    /// Crowd control (`Control`).
    Control,
    /// State/identity marker (`Marker`).
    Marker,
    /// Damage absorption shield (`Barrier`).
    Barrier,
    /// Countdown triggering a delayed effect/nuke (`DelayedSpell`).
    Delayed,
    /// Invisibility / fade (`ItemInvis`).
    Invisible,
    /// Catalogue-row-driven modifier (`Laid` / `ItemBuff` / `Spell`).
    Row,
    /// Aura emitter (`AuraEmitter`).
    Aura,
    /// Vision/reveal grant (`VisionGrant`).
    Vision,
}

/// How multiple instances of a stat property combine during stat folding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatCombine {
    /// Additive sum across all active instances.
    Sum,
    /// Only the single strongest magnitude takes effect (e.g. Ethereal, Dust, Ghost Shroud).
    BestOf,
}

impl StatCombine {
    /// Combines `value` into `acc` using additive sum or strongest-magnitude-wins semantics.
    #[must_use]
    pub const fn fold(self, acc: i32, value: i32) -> i32 {
        match self {
            Self::Sum => acc.saturating_add(value),
            Self::BestOf => {
                if value.unsigned_abs() > acc.unsigned_abs()
                    || (value.unsigned_abs() == acc.unsigned_abs() && value > acc)
                {
                    value
                } else {
                    acc
                }
            }
        }
    }
}

/// How a declarative stat modifier decays or ramps over its lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatDecay {
    /// Constant over the entire lifetime.
    None,
    /// Linearly decays to zero over `total_ticks` (e.g. Purge slow, Disperser).
    Linear { total_ticks: u32 },
    /// Holds full value for the first half of `total_ticks`, then decays linearly.
    AfterHalf { total_ticks: u32 },
}

/// Declarative stat-form modifiers: best-of vs sum and lifetime decay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatFormSpec {
    pub combine: StatCombine,
    pub decay: StatDecay,
}

impl StatFormSpec {
    pub const FLAT_SUM: Self = Self {
        combine: StatCombine::Sum,
        decay: StatDecay::None,
    };

    /// Scales `base` according to the configured decay curve at `elapsed` ticks.
    #[must_use]
    pub fn scale_at(self, base: i32, elapsed: u32) -> i32 {
        match self.decay {
            StatDecay::None => base,
            StatDecay::Linear { total_ticks } => {
                if total_ticks == 0 || elapsed >= total_ticks {
                    return 0;
                }
                let rem = (total_ticks - elapsed) as i64;
                ((base as i64) * rem / (total_ticks as i64)) as i32
            }
            StatDecay::AfterHalf { total_ticks } => {
                if total_ticks == 0 || elapsed >= total_ticks {
                    return 0;
                }
                let half = total_ticks / 2;
                if elapsed <= half {
                    base
                } else {
                    let span = (total_ticks - half) as i64;
                    let rem = (total_ticks - elapsed) as i64;
                    ((base as i64) * rem / span) as i32
                }
            }
        }
    }
}

/// Resource scaling basis for a declarative periodic tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicScale {
    /// Flat health damage/heal per beat.
    Flat,
    /// Percentage of wearer's max HP per beat, in basis points (`100` = `1%`).
    MaxHealthBp(i32),
    /// Percentage of wearer's current HP per beat, in basis points.
    CurrentHealthBp(i32),
    /// Percentage of wearer's max mana per beat, in basis points.
    MaxManaBp(i32),
    /// Flat mana restored/drained per beat.
    ManaFlat(i32),
}

/// When incoming damage cancels a breakable periodic modifier (e.g. Clarity, Healing Salve).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageBreak {
    /// Never cancelled by damage.
    None,
    /// Cancelled by any non-zero damage.
    AnyDamage,
    /// Cancelled by hero/Roshan damage strictly above `threshold`.
    HeroDamage { threshold: i32 },
}

impl DamageBreak {
    /// Whether an incoming blow of `damage` cancels this periodic modifier.
    #[must_use]
    pub fn breaks_on(self, damage: i32, from_hero_or_roshan: bool) -> bool {
        match self {
            Self::None => false,
            Self::AnyDamage => damage > 0,
            Self::HeroDamage { threshold } => from_hero_or_roshan && damage > threshold,
        }
    }
}

/// Intensity progression of a periodic modifier over its duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicRamp {
    /// Constant beat magnitude.
    Flat,
    /// Linearly interpolates from `start_bp` to `end_bp` (basis points of base magnitude).
    Linear { start_bp: i32, end_bp: i32 },
}

/// Declarative periodic-form specification: `% HP` / `% mana`, damage-break, and decay/ramp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodicFormSpec {
    pub scale: PeriodicScale,
    pub damage_break: DamageBreak,
    pub ramp: PeriodicRamp,
}

impl PeriodicFormSpec {
    pub const FLAT: Self = Self {
        scale: PeriodicScale::Flat,
        damage_break: DamageBreak::None,
        ramp: PeriodicRamp::Flat,
    };

    /// Evaluates the per-beat magnitude in `Fixed` units given flat base and wearer pools.
    #[must_use]
    pub fn beat_amount(
        self,
        flat: i32,
        max_hp: Fixed,
        current_hp: Fixed,
        max_mana: Fixed,
        elapsed: u32,
        total: u32,
    ) -> Fixed {
        let base = match self.scale {
            PeriodicScale::Flat => Fixed::from_int(flat),
            PeriodicScale::MaxHealthBp(bp) => max_hp.mul_ratio(bp, rules::NOMINAL_BP),
            PeriodicScale::CurrentHealthBp(bp) => current_hp.mul_ratio(bp, rules::NOMINAL_BP),
            PeriodicScale::MaxManaBp(bp) => max_mana.mul_ratio(bp, rules::NOMINAL_BP),
            PeriodicScale::ManaFlat(amount) => Fixed::from_int(amount),
        };
        match self.ramp {
            PeriodicRamp::Flat => base,
            PeriodicRamp::Linear { start_bp, end_bp } => {
                let bp = if total == 0 {
                    start_bp
                } else {
                    let clamped = elapsed.min(total) as i64;
                    let span = total as i64;
                    let delta = i64::from(end_bp) - i64::from(start_bp);
                    (i64::from(start_bp) + delta * clamped / span) as i32
                };
                base.mul_ratio(bp, rules::NOMINAL_BP)
            }
        }
    }
}

impl ModifierKind {
    /// Maps each [`ModifierKind`] to its canonical declarative [`ModifierForm`], or `None` for
    /// variants belonging to forced motion or hero/item runtime state.
    #[must_use]
    pub const fn form(self) -> Option<ModifierForm> {
        Some(match self {
            Self::StatMod { .. }
            | Self::StatBuff { .. }
            | Self::ArmorBroken { .. }
            | Self::Guarded { .. }
            | Self::Inspired { .. }
            | Self::Haste { .. }
            | Self::BonusArmor { .. }
            | Self::Ethereal { .. }
            | Self::LaidMagicResist { .. }
            | Self::PurgeSlow { .. }
            | Self::SuppressBuff { .. }
            | Self::SwiftBlink { .. }
            | Self::DustRevealed { .. }
            | Self::CaduceusSlow { .. }
            | Self::CaduceusHaste { .. }
            | Self::EchoSabreSlow { .. }
            | Self::HealAmpBuff { .. }
            | Self::ConsecratedSpeed { .. }
            | Self::EnchantTotem { .. }
            | Self::GhostShroud { .. }
            | Self::SmokeScreen { .. }
            | Self::SpiritSiphon { .. }
            | Self::Exorcism { .. }
            | Self::EssenceShiftBuff { .. }
            | Self::ShadowDance { .. }
            | Self::ManaDrainImmunity { .. }
            | Self::DeadInTheWater { .. }
            | Self::InfestHost { .. }
            | Self::AstralStepMark { .. }
            | Self::Track { .. }
            | Self::ManaDrain { .. } => ModifierForm::Stat,
            Self::Periodic { .. }
            | Self::Mending { .. }
            | Self::Clarity { .. }
            | Self::Fountain { .. }
            | Self::Rot { .. }
            | Self::Rotting { .. }
            | Self::BloodGrenade { .. }
            | Self::RuneRegeneration { .. }
            | Self::BottleRegeneration { .. }
            | Self::Recovery { .. }
            | Self::ShadowStrike { .. }
            | Self::SonicWaveDamage { .. }
            | Self::BattleHunger { .. }
            | Self::VoodooRestorationHeal { .. }
            | Self::Maledict { .. }
            | Self::OverwhelmingBlink { .. }
            | Self::SoulHeal { .. }
            | Self::SoulDamage { .. }
            | Self::BloodslingerDebuff { .. }
            | Self::MeteorBurn { .. }
            | Self::StarforgeFrostfireBurn { .. }
            | Self::HeartstopperAura { .. }
            | Self::ViperPoisonAttack { .. }
            | Self::ViperNethertoxin { .. }
            | Self::CorrosiveSkinSlow { .. }
            | Self::ViperStrike { .. }
            | Self::Frostbite { .. }
            | Self::ColdFeet { .. }
            | Self::IceBlast { .. }
            | Self::ThunderStrike { .. }
            | Self::Malefice { .. } => ModifierForm::Periodic,
            Self::Stacks { .. }
            | Self::Counter { .. }
            | Self::Shadowraze { .. }
            | Self::FleshHeap { .. }
            | Self::Souls { .. }
            | Self::Feasting { .. }
            | Self::FeastLinger { .. }
            | Self::NeutralUpgrade { .. }
            | Self::FountainDamage { .. }
            | Self::CounterHelix { .. }
            | Self::CounterHelixDamageReduction { .. }
            | Self::GrisGrisCounter { .. }
            | Self::SadistStack { .. }
            | Self::KrakenShell { .. }
            | Self::VilePhialCounter { .. }
            | Self::FlakCannon { .. }
            | Self::Afterburner { .. }
            | Self::FingerPunch { .. }
            | Self::HurricanePikeRange { .. }
            | Self::BoneChill { .. } => ModifierForm::Stacks,
            Self::Control { .. }
            | Self::Broken { .. }
            | Self::SilverEdgeBreak { .. }
            | Self::Dismembered { .. }
            | Self::Swallowed { .. }
            | Self::Hexed { .. }
            | Self::Taunted { .. }
            | Self::Cyclone { .. }
            | Self::EarthSpikeStun { .. }
            | Self::SpikeStun { .. }
            | Self::RavageStun { .. }
            | Self::PounceLeash { .. }
            | Self::LastWord { .. } => ModifierForm::Control,
            Self::Marker { .. }
            | Self::Dominated { .. }
            | Self::BoneGuardSummon { .. }
            | Self::OneManArmy { .. }
            | Self::PackHunterMark { .. }
            | Self::CrystalCloneStatue { .. }
            | Self::FatalBonds { .. } => ModifierForm::Marker,
            Self::Barrier { .. }
            | Self::MeatShield { .. }
            | Self::RuneShield { .. }
            | Self::ConsecratedBarrier { .. } => ModifierForm::Barrier,
            Self::DelayedSpell { .. }
            | Self::FingerOfDeathDelay { .. }
            | Self::ReapersScythe { .. }
            | Self::WraithDelay { .. } => ModifierForm::Delayed,
            Self::ItemInvis { .. } | Self::SmokeOfDeceit { .. } | Self::CloakAndDagger { .. } => {
                ModifierForm::Invisible
            }
            Self::Laid { .. } | Self::ItemBuff { .. } | Self::Spell { .. } => ModifierForm::Row,
            Self::AuraEmitter { .. } | Self::VoodooRestorationAura { .. } => ModifierForm::Aura,
            Self::VisionGrant { .. } => ModifierForm::Vision,
            Self::Journey { .. }
            | Self::SonicWaveKnockback { .. }
            | Self::Pounce { .. }
            | Self::EarthshockHop { .. }
            | Self::UnholyStrength { .. }
            | Self::StaticCharge { .. }
            | Self::DarkPact { .. }
            | Self::RocketBarrage { .. }
            | Self::EyeOfTheStorm { .. }
            | Self::FreezingField { .. }
            | Self::BladeFury { .. }
            | Self::Omnislash { .. }
            | Self::GlaivesTransfer { .. } => return None,
        })
    }
}

#[cfg(test)]
mod delta_guard_tests {
    use super::*;

    fn delta_carrying_samples() -> [ModifierKind; 3] {
        [
            ModifierKind::stat_mod(EffectId::DEMON_ZEAL, StatDelta::ZERO, ModFlags::NONE).kind,
            ModifierKind::stacks_mod(
                EffectId::FURY_SWIPES,
                crate::Dispel::No,
                1,
                10,
                StatDelta::ZERO,
            )
            .kind,
            ModifierKind::periodic(
                EffectId::DOOM,
                Period::SECOND,
                10,
                DamageKind::Magical,
                false,
                true,
                0,
                PeriodicStats::ZERO,
                ModFlags::NONE,
            )
            .kind,
        ]
    }

    fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
        if let Some(msg) = payload.downcast_ref::<&str>() {
            (*msg).to_owned()
        } else if let Some(msg) = payload.downcast_ref::<String>() {
            msg.clone()
        } else {
            String::new()
        }
    }

    #[test]
    fn from_modifier_kind_rejects_delta_carrying_variants_and_allows_explicit_zero() {
        for kind in delta_carrying_samples() {
            assert!(kind.carries_delta());
            let err = std::panic::catch_unwind(|| DeltaModifier::from(kind))
                .expect_err("bare delta-carrying ModifierKind must not convert silently");
            let msg = panic_message(err);
            assert!(
                msg.contains("bare delta-carrying ModifierKind"),
                "unexpected panic message: {msg}"
            );

            let explicit = DeltaModifier::without_delta(kind);
            assert_eq!(explicit.kind, kind);
            assert_eq!(explicit.delta, StatDelta::ZERO);
        }

        let state = ModifierKind::state(EffectId::SILENCED, ModFlags::SILENCED);
        assert!(state.kind.carries_delta());
        assert_eq!(state.delta, StatDelta::ZERO);

        let non_delta = DeltaModifier::from(ModifierKind::Stunned);
        assert!(!non_delta.kind.carries_delta());
        assert_eq!(non_delta.delta, StatDelta::ZERO);
    }

    #[test]
    fn declarative_stat_and_periodic_form_specs_evaluate_best_of_decay_percent_and_break() {
        assert_eq!(StatCombine::Sum.fold(-20, -30), -50);
        assert_eq!(StatCombine::BestOf.fold(-20, -30), -30);
        assert_eq!(StatCombine::BestOf.fold(-40, -30), -40);

        let linear = StatFormSpec {
            combine: StatCombine::Sum,
            decay: StatDecay::Linear { total_ticks: 100 },
        };
        assert_eq!(linear.scale_at(-80, 0), -80);
        assert_eq!(linear.scale_at(-80, 50), -40);
        assert_eq!(linear.scale_at(-80, 100), 0);

        let after_half = StatFormSpec {
            combine: StatCombine::BestOf,
            decay: StatDecay::AfterHalf { total_ticks: 100 },
        };
        assert_eq!(after_half.scale_at(40, 50), 40);
        assert_eq!(after_half.scale_at(40, 75), 20);
        assert_eq!(after_half.scale_at(40, 100), 0);

        let pct_hp = PeriodicFormSpec {
            scale: PeriodicScale::MaxHealthBp(500),
            damage_break: DamageBreak::HeroDamage { threshold: 20 },
            ramp: PeriodicRamp::Linear {
                start_bp: 10_000,
                end_bp: 5_000,
            },
        };
        assert_eq!(
            pct_hp.beat_amount(
                0,
                Fixed::from_int(1_000),
                Fixed::from_int(500),
                Fixed::from_int(400),
                0,
                100
            ),
            Fixed::from_int(50)
        );
        assert_eq!(
            pct_hp.beat_amount(
                0,
                Fixed::from_int(1_000),
                Fixed::from_int(500),
                Fixed::from_int(400),
                100,
                100
            ),
            Fixed::from_int(25)
        );
        assert!(!pct_hp.damage_break.breaks_on(20, true));
        assert!(!pct_hp.damage_break.breaks_on(50, false));
        assert!(pct_hp.damage_break.breaks_on(21, true));

        let pct_mana = PeriodicFormSpec {
            scale: PeriodicScale::MaxManaBp(200),
            damage_break: DamageBreak::AnyDamage,
            ramp: PeriodicRamp::Flat,
        };
        assert_eq!(
            pct_mana.beat_amount(
                0,
                Fixed::from_int(1_000),
                Fixed::from_int(500),
                Fixed::from_int(500),
                0,
                30
            ),
            Fixed::from_int(10)
        );
        assert!(pct_mana.damage_break.breaks_on(1, false));
        assert!(!pct_mana.damage_break.breaks_on(0, true));

        assert_eq!(ModifierKind::Stunned.form(), Some(ModifierForm::Marker));
        assert_eq!(
            ModifierKind::state(EffectId::SILENCED, ModFlags::SILENCED)
                .kind
                .form(),
            Some(ModifierForm::Stat)
        );
        assert_eq!(
            ModifierKind::Barrier {
                effect: EffectId::APHOTIC_SHIELD,
                kind: BarrierKind::All,
                remaining: 100,
                dispel: crate::Dispel::Basic,
            }
            .form(),
            Some(ModifierForm::Barrier)
        );
    }
}
