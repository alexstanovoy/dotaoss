//! Authoritative closed value and row types for Dota 7.42a scripts (`items.txt`,
//! `npc_heroes.txt`, `npc_abilities.txt`, `npc_units.txt`, and hero scripts).
//!
//! Constructors of [`AbilityValue`], [`Dec::of`], [`HeroData`], [`AbilityData`], [`ItemData`],
//! [`NeutralUnitData`], [`ScriptData`], and [`crate::Lv`] are sealed inside `dotaoss_data`
//! so simulation rules cannot fabricate synthetic game data by hand.

use dotaoss_proto::{Attribute, DamageKind, Fixed, GameSpan, ItemId, TickRate, Ticks};

use crate::PerSecond;

/// Namespace for imported per-value Curio flags in the item catalogue.
pub const ITEM_CURIO_PREFIX: &str = "apply_curio_bonus_";

/// The key a value's growth with its hero's level ([`Bonus::HeroLevels`]) stands under.
pub const HERO_LEVELUP: &str = "hero_levelup";

/// The most ranks of a table Edda's fifth rank extends: a longer table (Invoker's orb-levelled
/// values) holds its own fifth number.
pub const EDDA_RANKS: usize = 4;

/// The number at zero-based `level` of a table of `ranks` numbers read by `value`: Edda's fifth
/// rank of a table of at most four ranks adds half the step between ranks three and four (a
/// shorter table holds its last number, which talents may still step), and every other rank,
/// and every rank of a longer table, is the table's own.
pub fn edda_value(ranks: usize, level: usize, value: impl Fn(usize) -> i64) -> i64 {
    if ranks <= EDDA_RANKS && level == EDDA_RANKS {
        let last = value(EDDA_RANKS - 1);
        last + (last - value(EDDA_RANKS - 2)) / 2
    } else {
        value(level)
    }
}

const fn step_distinct_bit(seen: u64, bit: u64) -> u64 {
    assert!(
        bit != 0 && bit.is_power_of_two(),
        "flag must be a single bit"
    );
    assert!(seen & bit == 0, "duplicate or overlapping bitflag");
    seen | bit
}

/// Compile-time assertion that every flag in `bits` is a non-zero single bit with zero overlap.
pub const fn assert_distinct_bits(bits: &[u32]) {
    let mut seen: u64 = 0;
    let mut idx = 0;
    while idx < bits.len() {
        seen = step_distinct_bit(seen, bits[idx] as u64);
        idx += 1;
    }
}

/// Compile-time assertion that every 64-bit flag in `bits` is a non-zero single bit with zero overlap.
pub const fn assert_distinct_bits_u64(bits: &[u64]) {
    let mut seen: u64 = 0;
    let mut idx = 0;
    while idx < bits.len() {
        seen = step_distinct_bit(seen, bits[idx]);
        idx += 1;
    }
}

/// Whether two strings are the same, in a const context.
pub const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// A number as Dota's scripts write it, in thousandths: `Dec::of("0.25")` is 250.
///
/// Construction is sealed to `dotaoss_data`: external crates cannot invoke the tuple constructor
/// (`Dec(n)` or via a renamed import).
///
/// ```compile_fail,E0639
/// use dotaoss_data::Dec as Dd;
/// let _ = Dd(777);
/// ```
///
/// Field `.0` stays readable alongside [`Self::raw`] while untouched legacy simulation systems
/// migrate off `.0`.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dec(pub i32);

impl Dec {
    /// Zero in script thousandths.
    pub const ZERO: Dec = Dec(0);

    /// Raw thousandths value (`Dec::of("0.25").raw() == 250`).
    #[must_use]
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// Negates this script number (`-self`).
    #[must_use]
    pub const fn neg(self) -> Dec {
        Dec(-self.0)
    }

    /// Adds `add * steps` with saturation (used for `Bonus::HeroLevels`).
    #[must_use]
    pub const fn saturating_add_scaled(self, add: Dec, steps: i32) -> Dec {
        Dec(self.0.saturating_add(add.0.saturating_mul(steps)))
    }

    /// Evaluates Eldwurm's Edda rank extrapolation over a [`Dec`]-valued rank lookup.
    #[must_use]
    pub fn edda_at(ranks: usize, level: usize, value: impl Fn(usize) -> Dec) -> Dec {
        Dec(edda_value(ranks, level, |at| i64::from(value(at).0)) as i32)
    }

    /// Internal compatibility bridge for legacy `dotaoss_core::Dec(i32)` callers in untouched
    /// simulation systems and tests. Forbidden in production code outside `dotaoss_core/src/item_data.rs`
    /// by `tools/no_systems_gameplay_consts.py`.
    #[doc(hidden)]
    #[must_use]
    pub const fn from_legacy_milli(milli: i32) -> Dec {
        Dec(milli)
    }

    /// The number a script writes as `text`: an optional minus, digits, and at most three
    /// decimal places. Anything else fails the build. Restricted to `dotaoss_data`.
    pub(crate) const fn of(text: &str) -> Dec {
        let bytes = text.as_bytes();
        let negative = !bytes.is_empty() && bytes[0] == b'-';
        let mut at = if negative { 1 } else { 0 };
        assert!(at < bytes.len(), "an empty number");
        let mut value: i32 = 0;
        let mut places: i32 = -1;
        while at < bytes.len() {
            let b = bytes[at];
            if b == b'.' {
                assert!(places < 0, "two decimal points");
                places = 0;
            } else {
                assert!(b.is_ascii_digit(), "not a digit");
                value = value * 10 + (b - b'0') as i32;
                if places >= 0 {
                    places += 1;
                }
            }
            at += 1;
        }
        assert!(places != 0, "a decimal point without places");
        assert!(places <= 3, "more than three decimal places");
        let mut scale = if places < 0 { 0 } else { places };
        while scale < 3 {
            value *= 10;
            scale += 1;
        }
        Dec(if negative { -value } else { value })
    }

    /// The whole number it is. Fails the build for one with a fraction. A value read at a rank
    /// while a match runs may have one, at the rank Eldwurm's Edda adds: [`Self::trunc`] reads that.
    pub const fn int(self) -> i32 {
        assert!(self.0 % 1000 == 0, "not a whole number");
        self.0 / 1000
    }

    /// The integer part of a runtime value, discarding any fractional part.
    pub const fn trunc(self) -> i32 {
        self.0 / 1000
    }

    /// The number in half-point units (`0.5` -> `1`). Fails the build for finer fractions.
    pub const fn halves(self) -> i32 {
        assert!(self.0 % 500 == 0, "not in half-point increments");
        self.0 / 500
    }

    /// The number in hundredths. Fails the build for one finer than that.
    pub const fn hundredths(self) -> i32 {
        assert!(self.0 % 10 == 0, "finer than hundredths");
        self.0 / 10
    }

    /// The number as seconds.
    pub const fn secs(self) -> Ms {
        assert!(self.0 >= 0, "a negative span");
        Ms(self.0 as u32)
    }

    /// Interprets this script number as a per-second rate ([`PerSecond`]).
    pub const fn per_second(self) -> PerSecond {
        PerSecond::from_dec(self)
    }
}

/// A span of game time in milliseconds: Dota's seconds, kept exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ms(pub u32);

impl Ms {
    /// The span a script writes as `text` seconds.
    pub const fn secs(text: &str) -> Ms {
        Dec::of(text).secs()
    }

    pub const fn span(self) -> GameSpan {
        GameSpan::from_millis(self.0)
    }

    pub const fn ticks_at(self, rate: TickRate) -> Ticks {
        rate.ticks(self.span())
    }

    /// For the precomputed Dota tables.
    pub const fn ticks(self) -> u32 {
        self.ticks_at(TickRate::DOTA).count()
    }
}

/// Dota's `AbilityBehavior` flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Behavior(u64);

impl Behavior {
    pub const NONE: Behavior = Behavior(0);
    pub const AOE: Behavior = Behavior(1 << 0);
    pub const CHANNELLED: Behavior = Behavior(1 << 1);
    pub const DIRECTIONAL: Behavior = Behavior(1 << 2);
    pub const DONT_CANCEL_CHANNEL: Behavior = Behavior(1 << 3);
    pub const DONT_PROC_OTHER_ABILITIES: Behavior = Behavior(1 << 4);
    pub const DONT_RESUME_ATTACK: Behavior = Behavior(1 << 5);
    pub const IGNORE_BACKSWING: Behavior = Behavior(1 << 6);
    pub const IGNORE_CHANNEL: Behavior = Behavior(1 << 7);
    pub const IMMEDIATE: Behavior = Behavior(1 << 8);
    pub const NO_TARGET: Behavior = Behavior(1 << 9);
    pub const OPTIONAL_UNIT_TARGET: Behavior = Behavior(1 << 10);
    /// Aimed past its cast range, it goes off without walking in: Blink Dagger's.
    pub const OVERSHOOT: Behavior = Behavior(1 << 11);
    pub const PASSIVE: Behavior = Behavior(1 << 12);
    pub const POINT: Behavior = Behavior(1 << 13);
    pub const ROOT_DISABLES: Behavior = Behavior(1 << 14);
    pub const SUPPRESS_ASSOCIATED_CONSUMABLE: Behavior = Behavior(1 << 15);
    pub const UNIT_TARGET: Behavior = Behavior(1 << 16);
    /// Switched on and off.
    pub const TOGGLE: Behavior = Behavior(1 << 17);
    /// Kept out of the ability bar.
    pub const HIDDEN: Behavior = Behavior(1 << 18);
    /// An innate shown nowhere of its own.
    pub const FORCE_NO_INNATE_UI: Behavior = Behavior(1 << 19);
    /// Activation leaves invisibility intact.
    pub const IGNORE_INVISIBLE: Behavior = Behavior(1 << 20);
    /// Gives an aura.
    pub const AURA: Behavior = Behavior(1 << 21);
    /// Never learned with a skill point: the hero has it from the start.
    pub const NOT_LEARNABLE: Behavior = Behavior(1 << 22);
    /// Works as it does for its owner when another hero steals it.
    pub const NORMAL_WHEN_STOLEN: Behavior = Behavior(1 << 23);
    /// Does not interrupt ongoing movement orders.
    pub const DONT_CANCEL_MOVEMENT: Behavior = Behavior(1 << 24);
    /// Skipped when assigning default keybinds (used on some innates).
    pub const SKIP_FOR_KEYBINDS: Behavior = Behavior(1 << 25);
    /// Supports alternate-cast toggle (`Order::ToggleAuto`).
    pub const ALT_CASTABLE: Behavior = Behavior(1 << 26);
    /// Shown in the hero's innate UI slot (`DOTA_ABILITY_BEHAVIOR_INNATE_UI`).
    pub const INNATE_UI: Behavior = Behavior(1 << 27);
    /// Does not resume previous movement after cast (`DOTA_ABILITY_BEHAVIOR_DONT_RESUME_MOVEMENT`).
    pub const DONT_RESUME_MOVEMENT: Behavior = Behavior(1 << 28);
    /// Shown in hero guides (`DOTA_ABILITY_BEHAVIOR_SHOW_IN_GUIDES`).
    pub const SHOW_IN_GUIDES: Behavior = Behavior(1 << 29);
    /// Cannot be swapped out of its slot (`DOTA_ABILITY_BEHAVIOR_UNSWAPPABLE`).
    pub const UNSWAPPABLE: Behavior = Behavior(1 << 30);
    /// Attack modifier ability (`DOTA_ABILITY_BEHAVIOR_ATTACK`).
    pub const ATTACK: Behavior = Behavior(1 << 31);
    /// Supports autocast toggling (`DOTA_ABILITY_BEHAVIOR_AUTOCAST`).
    pub const AUTOCAST: Behavior = Behavior(1 << 32);
    /// Disabled by item mute (`DOTA_ABILITY_BEHAVIOR_AFFECTED_BY_MUTE`).
    pub const AFFECTED_BY_MUTE: Behavior = Behavior(1 << 33);
    /// Can be self-cast via double-tap / alt-cast (`DOTA_ABILITY_BEHAVIOR_CAN_SELF_CAST`).
    pub const CAN_SELF_CAST: Behavior = Behavior(1 << 34);
    /// Does not alert the target (`DOTA_ABILITY_BEHAVIOR_DONT_ALERT_TARGET`).
    pub const DONT_ALERT_TARGET: Behavior = Behavior(1 << 35);
    /// Forces a keybind assignment (`DOTA_ABILITY_BEHAVIOR_FORCE_KEYBIND`).
    pub const FORCE_KEYBIND: Behavior = Behavior(1 << 36);
    /// Shows extended details in the HUD (`DOTA_ABILITY_BEHAVIOR_HAS_DETAILS_UI`).
    pub const HAS_DETAILS_UI: Behavior = Behavior(1 << 37);
    /// Executes immediately without entering the pseudo-queue (`DOTA_ABILITY_BEHAVIOR_IGNORE_PSEUDO_QUEUE`).
    pub const IGNORE_PSEUDO_QUEUE: Behavior = Behavior(1 << 38);
    /// Usable while silenced (`DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE`).
    pub const IGNORE_SILENCE: Behavior = Behavior(1 << 39);
    /// Occupies an ability slot as a synthetic item (`DOTA_ABILITY_BEHAVIOR_IS_FAKE_ITEM`).
    pub const IS_FAKE_ITEM: Behavior = Behavior(1 << 40);
    /// Can target runes (`DOTA_ABILITY_BEHAVIOR_RUNE_TARGET`).
    pub const RUNE_TARGET: Behavior = Behavior(1 << 41);
    /// Usable regardless of caster command restrictions (`DOTA_ABILITY_BEHAVIOR_UNRESTRICTED`).
    pub const UNRESTRICTED: Behavior = Behavior(1 << 42);
    /// Uses two-point vector targeting (`DOTA_ABILITY_BEHAVIOR_VECTOR_TARGETING`).
    pub const VECTOR_TARGETING: Behavior = Behavior(1 << 43);
    pub const IGNORE_CAST_ANGLE: Behavior = Behavior(1 << 44);

    /// Both sets of flags.
    pub const fn and(self, other: Behavior) -> Behavior {
        Behavior(self.0 | other.0)
    }

    pub const fn without(self, other: Behavior) -> Behavior {
        Behavior(self.0 & !other.0)
    }

    pub const fn when(self, condition: bool) -> Behavior {
        if condition { self } else { Self::NONE }
    }

    pub const TARGETING: Self = Self::POINT
        .and(Self::UNIT_TARGET)
        .and(Self::OPTIONAL_UNIT_TARGET)
        .and(Self::NO_TARGET)
        .and(Self::VECTOR_TARGETING);

    pub const fn from_aim(aim: dotaoss_proto::Aim) -> Behavior {
        use dotaoss_proto::Aim;
        match aim {
            Aim::Own => Self::NO_TARGET,
            Aim::Point => Self::POINT,
            Aim::Unit | Aim::Building | Aim::Tree => Self::UNIT_TARGET,
            Aim::Vector => Self::VECTOR_TARGETING,
        }
    }

    /// The flags as bits, in the order of their constants.
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Whether every flag of `flags` is set.
    pub const fn has(self, flags: Behavior) -> bool {
        self.0 & flags.0 == flags.0
    }
}

const _: () = assert_distinct_bits_u64(&[
    Behavior::AOE.0,
    Behavior::CHANNELLED.0,
    Behavior::DIRECTIONAL.0,
    Behavior::DONT_CANCEL_CHANNEL.0,
    Behavior::DONT_PROC_OTHER_ABILITIES.0,
    Behavior::DONT_RESUME_ATTACK.0,
    Behavior::IGNORE_BACKSWING.0,
    Behavior::IGNORE_CHANNEL.0,
    Behavior::IMMEDIATE.0,
    Behavior::NO_TARGET.0,
    Behavior::OPTIONAL_UNIT_TARGET.0,
    Behavior::OVERSHOOT.0,
    Behavior::PASSIVE.0,
    Behavior::POINT.0,
    Behavior::ROOT_DISABLES.0,
    Behavior::SUPPRESS_ASSOCIATED_CONSUMABLE.0,
    Behavior::UNIT_TARGET.0,
    Behavior::TOGGLE.0,
    Behavior::HIDDEN.0,
    Behavior::FORCE_NO_INNATE_UI.0,
    Behavior::IGNORE_INVISIBLE.0,
    Behavior::AURA.0,
    Behavior::NOT_LEARNABLE.0,
    Behavior::NORMAL_WHEN_STOLEN.0,
    Behavior::DONT_CANCEL_MOVEMENT.0,
    Behavior::SKIP_FOR_KEYBINDS.0,
    Behavior::ALT_CASTABLE.0,
    Behavior::INNATE_UI.0,
    Behavior::DONT_RESUME_MOVEMENT.0,
    Behavior::SHOW_IN_GUIDES.0,
    Behavior::UNSWAPPABLE.0,
    Behavior::ATTACK.0,
    Behavior::AUTOCAST.0,
    Behavior::AFFECTED_BY_MUTE.0,
    Behavior::CAN_SELF_CAST.0,
    Behavior::DONT_ALERT_TARGET.0,
    Behavior::FORCE_KEYBIND.0,
    Behavior::HAS_DETAILS_UI.0,
    Behavior::IGNORE_PSEUDO_QUEUE.0,
    Behavior::IGNORE_SILENCE.0,
    Behavior::IS_FAKE_ITEM.0,
    Behavior::RUNE_TARGET.0,
    Behavior::UNRESTRICTED.0,
    Behavior::VECTOR_TARGETING.0,
    Behavior::IGNORE_CAST_ANGLE.0,
]);

/// Whose units an ability is aimed at: Dota's `AbilityUnitTargetTeam`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetTeam {
    Enemy,
    Friendly,
    Both,
    Custom,
}

/// Dota's `AbilityUnitTargetType` flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitTargets(u32);

impl UnitTargets {
    pub const NONE: UnitTargets = UnitTargets(0);
    pub const HERO: UnitTargets = UnitTargets(1 << 0);
    pub const CREEP: UnitTargets = UnitTargets(1 << 1);
    pub const BUILDING: UnitTargets = UnitTargets(1 << 2);
    pub const COURIER: UnitTargets = UnitTargets(1 << 4);
    pub const OTHER: UnitTargets = UnitTargets(1 << 5);
    pub const TREE: UnitTargets = UnitTargets(1 << 6);
    pub const CUSTOM: UnitTargets = UnitTargets(1 << 7);
    pub const CREEP_HERO: UnitTargets = UnitTargets(1 << 8);
    pub const SELF: UnitTargets = UnitTargets(1 << 9);
    /// Dota's `DOTA_UNIT_TARGET_BASIC`: creeps and couriers.
    pub const BASIC: UnitTargets = UnitTargets(Self::CREEP.0 | Self::COURIER.0);

    /// Both sets of flags.
    pub const fn and(self, other: UnitTargets) -> UnitTargets {
        UnitTargets(self.0 | other.0)
    }

    /// Whether the two sets are the same.
    pub const fn is(self, other: UnitTargets) -> bool {
        self.0 == other.0
    }

    /// Whether every flag of `flags` is set.
    pub const fn has(self, flags: UnitTargets) -> bool {
        self.0 & flags.0 == flags.0
    }
}

/// Dota's `AbilityUnitTargetFlags`, those an imported ability carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetFlags(u32);

impl TargetFlags {
    pub const NONE: TargetFlags = TargetFlags(0);
    pub const MAGIC_IMMUNE_ENEMIES: TargetFlags = TargetFlags(1 << 0);
    pub const FOW_VISIBLE: TargetFlags = TargetFlags(1 << 1);
    pub const NO_INVIS: TargetFlags = TargetFlags(1 << 2);
    pub const NOT_ATTACK_IMMUNE: TargetFlags = TargetFlags(1 << 3);
    pub const INVULNERABLE: TargetFlags = TargetFlags(1 << 4);
    pub const NOT_CREEP_HERO: TargetFlags = TargetFlags(1 << 5);
    pub const NOT_ANCIENTS: TargetFlags = TargetFlags(1 << 6);
    pub const NOT_ILLUSIONS: TargetFlags = TargetFlags(1 << 7);
    pub const NOT_SUMMONED: TargetFlags = TargetFlags(1 << 8);
    pub const DEAD: TargetFlags = TargetFlags(1 << 9);
    pub const OUT_OF_WORLD: TargetFlags = TargetFlags(1 << 10);
    pub const NOT_MAGIC_IMMUNE_ALLIES: TargetFlags = TargetFlags(1 << 11);
    pub const CHECK_DISABLE_HELP: TargetFlags = TargetFlags(1 << 12);

    /// Both sets of flags.
    pub const fn and(self, other: TargetFlags) -> TargetFlags {
        TargetFlags(self.0 | other.0)
    }

    /// Whether every flag of `flags` is set.
    pub const fn has(self, flags: TargetFlags) -> bool {
        self.0 & flags.0 == flags.0
    }
}

const _: () = assert_distinct_bits(&[
    UnitTargets::HERO.0,
    UnitTargets::CREEP.0,
    UnitTargets::BUILDING.0,
    UnitTargets::COURIER.0,
    UnitTargets::OTHER.0,
    UnitTargets::TREE.0,
    UnitTargets::CUSTOM.0,
    UnitTargets::CREEP_HERO.0,
    UnitTargets::SELF.0,
]);

const _: () = assert_distinct_bits(&[
    TargetFlags::MAGIC_IMMUNE_ENEMIES.0,
    TargetFlags::FOW_VISIBLE.0,
    TargetFlags::NO_INVIS.0,
    TargetFlags::NOT_ATTACK_IMMUNE.0,
    TargetFlags::INVULNERABLE.0,
    TargetFlags::NOT_CREEP_HERO.0,
    TargetFlags::NOT_ANCIENTS.0,
    TargetFlags::NOT_ILLUSIONS.0,
    TargetFlags::NOT_SUMMONED.0,
    TargetFlags::DEAD.0,
    TargetFlags::OUT_OF_WORLD.0,
    TargetFlags::NOT_MAGIC_IMMUNE_ALLIES.0,
    TargetFlags::CHECK_DISABLE_HELP.0,
]);

/// Dota's `SpellDispellableType` of an item or an ability: which dispel takes off what it puts
/// on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispel {
    /// The script names none.
    Unstated,
    /// `SPELL_DISPELLABLE_NO`: no dispel.
    No,
    /// `SPELL_DISPELLABLE_YES`: a basic dispel.
    Basic,
    /// `SPELL_DISPELLABLE_YES_STRONG`: a strong dispel only.
    Strong,
}

/// Dota's `SpellImmunityType` of an item: whether what it does to an enemy goes through spell
/// immunity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Immunity {
    /// The script names none.
    Unstated,
    /// `SPELL_IMMUNITY_ENEMIES_NO`: spell immunity keeps it off.
    Blocks,
    /// `SPELL_IMMUNITY_ENEMIES_YES`: it goes through spell immunity.
    Pierced,
}

/// When an item built of parts may be disassembled (`ItemDisassembleRule`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisassembleRule {
    /// For `DISASSEMBLY_WINDOW_TICKS` after it was combined, until it is used or leaves its
    /// owner's hands. What an item that names no rule gets.
    Window,
    /// At any time (`DOTA_ITEM_DISASSEMBLE_ALWAYS`).
    Always,
    /// Never (`DOTA_ITEM_DISASSEMBLE_NEVER`).
    Never,
}

/// Dota 7.42a `ItemShareability` classification from `items.txt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemShareability {
    NotShareable,
    PartiallyShareable,
    FullyShareable,
}

/// Dota 7.42a hero role tags from `npc_heroes.txt` `Role` / `Rolelevels`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeroRole {
    Carry,
    Disabler,
    Durable,
    Escape,
    Initiator,
    Nuker,
    Pusher,
    Support,
}

/// Tooltip formatting hint from an `AbilityValues` block's `display_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DisplayType {
    BuffPercentage,
    DebuffDuration,
    DebuffPercentage,
    DebuffValue,
    Duration,
    HealthPercentage,
    HealthPercentageAsPureDamage,
    MagicalDamage,
    MagicalDamagePercentage,
    ManaPercentage,
}

/// Damage type hint from an `AbilityValues` block's `DamageTypeTooltip`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageTypeTooltip {
    None,
    Physical,
    Magical,
    Pure,
}

/// One hero as its script has it, over `npc_dota_hero_base`'s defaults.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct HeroData {
    /// Its Dota key: `npc_dota_hero_pudge`.
    pub key: &'static str,
    /// `AttributePrimary` (`None` for Universal / `DOTA_ATTRIBUTE_ALL`).
    pub primary: Option<Attribute>,
    /// `AttributeBaseStrength` and `AttributeStrengthGain`.
    pub strength: Dec,
    pub strength_gain: Dec,
    /// `AttributeBaseAgility` and `AttributeAgilityGain`.
    pub agility: Dec,
    pub agility_gain: Dec,
    /// `AttributeBaseIntelligence` and `AttributeIntelligenceGain`.
    pub intelligence: Dec,
    pub intelligence_gain: Dec,
    /// `ArmorPhysical`, before agility.
    pub armor: Dec,
    /// `MagicalResistance`, in percent, before intelligence.
    pub magic_resist: Dec,
    /// `AttackCapabilities` is `DOTA_UNIT_CAP_MELEE_ATTACK`.
    pub melee: bool,
    /// `AttackDamageMin` and `AttackDamageMax`, before the primary attribute.
    pub damage_min: i32,
    pub damage_max: i32,
    /// `AttackRate`: the base attack time.
    pub attack_rate: Ms,
    /// `BaseAttackSpeed`: base attack speed before agility (defaults to 100).
    pub base_attack_speed: i32,
    /// `AttackAnimationPoint`.
    pub attack_point: Ms,
    /// `AttackRange`.
    pub attack_range: i32,
    /// `AttackRangeBuffer` (optional hero override over `npc_dota_hero_base`'s 250; 0 when omitted).
    pub attack_range_buffer: i32,
    /// `AttackAcquisitionRange`.
    pub acquisition: i32,
    /// `ProjectileSpeed`; zero for a melee hero.
    pub projectile_speed: i32,
    /// `StatusHealth` and `StatusHealthRegen` per second, before strength.
    pub health: i32,
    pub health_regen: PerSecond,
    /// `StatusMana` and `StatusManaRegen` per second, before intelligence.
    pub mana: i32,
    pub mana_regen: PerSecond,
    /// `MovementSpeed`.
    pub move_speed: i32,
    /// `MovementTurnRate`, in radians per 0.03 seconds.
    pub turn_rate: Dec,
    /// `VisionDaytimeRange` and `VisionNighttimeRange`.
    pub day_vision: i32,
    pub night_vision: i32,
    /// `Role` and `Rolelevels` pairs (`(role, level)` where `level` is `1..=3`).
    pub roles: &'static [(HeroRole, u8)],
    /// The abilities of its slots `Ability1` to `Ability9`, in slot order, Dota's empty
    /// `generic_hidden` slots left out.
    pub abilities: &'static [&'static str],
    /// Every key of its script's ability slots (`Ability1` to `Ability24`) in slot order, the
    /// empty ones left out: its abilities, Dota's empty `generic_hidden` fillers, which keep
    /// their place, and its eight talents. Dota seats the hero's abilities in this order.
    pub script_slots: &'static [&'static str],
    /// Its talents in `TalentSlot` order: tier by tier, the left one (Dota's odd `AbilityN`) first.
    pub talents: [&'static str; 8],
}

/// One ability as its script has it: a hero's, or a talent's of `npc_abilities.txt`.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct AbilityData {
    /// Its Dota key.
    pub key: &'static str,
    /// `AbilityBehavior`.
    pub behavior: Behavior,
    /// `AbilityType` is `ABILITY_TYPE_ULTIMATE`.
    pub ultimate: bool,
    /// `Innate`.
    pub innate: bool,
    /// `IsGrantedByScepter` and `IsGrantedByShard`: acquisition grants this ability.
    pub granted_by_scepter: bool,
    pub granted_by_shard: bool,
    /// `MaxLevel`, or Dota's default: 3 for an ultimate, 1 for a talent, 4 for any other.
    pub max_level: u8,
    /// `AbilityCastPoint` a level.
    pub cast_point: &'static [Ms],
    /// `AbilityCastRange` a level, from the ability or its values.
    pub cast_range: &'static [i32],
    /// `AbilityCastRangeBuffer` (extra buffer distance after cast begins; 0 when omitted).
    pub cast_range_buffer: i32,
    /// `AbilityChannelTime` a level, from the ability or its values.
    pub channel: &'static [Ms],
    /// `AbilityCooldown` a level, from the ability or its values.
    pub cooldown: &'static [Ms],
    /// `AbilityManaCost` a level, from the ability or its values.
    pub mana: &'static [i32],
    /// `AbilityHealthCost` a level, from the ability or its values.
    pub health_cost: &'static [i32],
    /// `AbilitySharedCooldown`: shared cooldown group key, if any.
    pub shared_cooldown: Option<&'static str>,
    /// `AbilityUnitDamageType`.
    pub damage: Option<DamageKind>,
    /// `SpellImmunityType`: whether it reaches a debuff-immune enemy.
    pub pierces_immunity: Option<bool>,
    /// `SpellDispellableType`.
    pub dispel: Dispel,
    /// `AbilityUnitTargetTeam`.
    pub target_team: Option<TargetTeam>,
    /// `AbilityUnitTargetType`.
    pub target_types: UnitTargets,
    /// `AbilityUnitTargetFlags`.
    pub target_flags: TargetFlags,
    /// `LinkedAbility`: the ability learned and levelled with this one.
    pub linked: Option<&'static str>,
    /// `IsBreakable`: whether Break suspends it, when the script says.
    pub breakable: Option<bool>,
    /// `AbilityValues`, by Dota's key; `AbilityDamage` stands among them under that key.
    pub values: &'static [AbilityValue],
}

/// One of an ability's `AbilityValues`: a number a level, and what talents and upgrades make
/// of it. Sealed to `dotaoss_data`.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct AbilityValue {
    /// Its Dota key.
    pub name: &'static str,
    /// One number a level; a shorter list holds its last number for the levels past it.
    pub levels: &'static [Dec],
    /// What a talent (`special_bonus_unique_pudge_7`), Aghanim's Scepter
    /// (`special_bonus_scepter`) or Shard (`special_bonus_shard`) makes of it, by its key.
    pub bonuses: &'static [(&'static str, Bonus)],
    /// Whether the script marks this value `affected_by_aoe_increase = 1`.
    pub aoe: bool,
    /// What [`Self::levels`] is indexed by: the ability's rank, or an Invoker orb's level.
    pub level_key: LevelKey,
    /// Optional tooltip formatting hint (`display_type`).
    pub display_type: Option<DisplayType>,
    /// Optional tooltip damage type hint (`DamageTypeTooltip`).
    pub damage_type_tooltip: Option<DamageTypeTooltip>,
}

/// The level a value list is read at (`levelkey` in a script): its ability's own rank, or the
/// level of one of Invoker's orbs, whatever ability carries the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelKey {
    Rank,
    Quas,
    Wex,
    Exort,
}

/// What a talent or an upgrade makes of a value, as a script writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bonus {
    /// `+150`, `+-10`, or a bare `-4`: so much more, a level.
    Add(&'static [Dec]),
    /// `x1.5`: so many times as much.
    Times(Dec),
    /// `=80 =120`: this instead, a level.
    Set(&'static [Dec]),
    /// `+15%`: so many percent more.
    Percent(Dec),
    /// `+10% +15%`: so many percent more, a level.
    PercentLevels(&'static [Dec]),
    /// `hero_levelup` with `levelup_interval`: `add` more for every `every` levels of the hero
    /// that holds the ability, kept under the key [`HERO_LEVELUP`].
    HeroLevels { add: Dec, every: u8 },
}

impl AbilityData {
    /// Neutral defaults for omitted fields in generated ability rows.
    pub const DEFAULT: Self = Self {
        key: "",
        behavior: Behavior::NONE,
        ultimate: false,
        innate: false,
        granted_by_scepter: false,
        granted_by_shard: false,
        max_level: 4,
        cast_point: &[Ms(0)],
        cast_range: &[0],
        cast_range_buffer: 0,
        channel: &[Ms(0)],
        cooldown: &[Ms(0)],
        mana: &[0],
        health_cost: &[0],
        shared_cooldown: None,
        damage: None,
        pierces_immunity: None,
        dispel: Dispel::Unstated,
        target_team: None,
        target_types: UnitTargets::NONE,
        target_flags: TargetFlags::NONE,
        linked: None,
        breakable: None,
        values: &[],
    };

    /// The value of `key`. Fails the build when the ability has none.
    pub const fn value(&self, key: &str) -> &'static AbilityValue {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].name, key) {
                return &self.values[at];
            }
            at += 1;
        }
        panic!("the ability has no such value");
    }

    /// The value of `key`, if the ability has one.
    pub fn find(&self, key: &str) -> Option<&'static AbilityValue> {
        self.values.iter().find(|value| value.name == key)
    }
}

/// The number of a level list at `level`, counted from zero; a shorter list holds its last.
const fn level_of(levels: &[Dec], level: usize) -> Dec {
    assert!(!levels.is_empty(), "a value without a number");
    let last = levels.len() - 1;
    levels[if level < last { level } else { last }]
}

impl AbilityValue {
    /// A value without talent or upgrade bonuses. Restricted to `dotaoss_data`.
    pub(crate) const fn plain(name: &'static str, levels: &'static [Dec]) -> Self {
        Self {
            name,
            levels,
            bonuses: &[],
            aoe: false,
            level_key: LevelKey::Rank,
            display_type: None,
            damage_type_tooltip: None,
        }
    }

    /// A value without talent or upgrade bonuses that is widened by AoE bonuses.
    pub(crate) const fn plain_aoe(name: &'static str, levels: &'static [Dec]) -> Self {
        Self {
            aoe: true,
            ..Self::plain(name, levels)
        }
    }

    /// A value with talent or upgrade bonuses. Restricted to `dotaoss_data`.
    pub(crate) const fn with(
        name: &'static str,
        levels: &'static [Dec],
        bonuses: &'static [(&'static str, Bonus)],
    ) -> Self {
        Self {
            name,
            levels,
            bonuses,
            aoe: false,
            level_key: LevelKey::Rank,
            display_type: None,
            damage_type_tooltip: None,
        }
    }

    /// A value with talent or upgrade bonuses that is widened by AoE bonuses.
    pub(crate) const fn with_aoe(
        name: &'static str,
        levels: &'static [Dec],
        bonuses: &'static [(&'static str, Bonus)],
    ) -> Self {
        Self {
            aoe: true,
            ..Self::with(name, levels, bonuses)
        }
    }

    /// The same value, read at the level of the orb `key` names.
    #[allow(dead_code, reason = "helper for orb-keyed AbilityValue declarations")]
    pub(crate) const fn keyed(self, key: LevelKey) -> Self {
        Self {
            level_key: key,
            ..self
        }
    }

    /// The number at level `level`, counted from zero.
    pub const fn at(&self, level: usize) -> Dec {
        level_of(self.levels, level)
    }

    /// The number at `level` with the bonus of every key `learned` holds for applied in the
    /// script's order: what a hero that has learned those talents gets.
    pub fn talented(&self, level: usize, learned: impl Fn(&str) -> bool) -> Dec {
        self.bonuses
            .iter()
            .filter(|(key, _)| learned(key))
            .fold(self.at(level), |value, (_, bonus)| {
                bonus.applied(value, level)
            })
    }

    /// A talent-adjusted value at a zero-based rank, with Edda's half-step at rank five of a
    /// four-rank table ([`edda_value`]).
    pub fn talented_at_rank(&self, rank: usize, learned: impl Fn(&str) -> bool) -> Dec {
        Dec(edda_value(self.ranks(), rank, |at| {
            i64::from(self.talented(at, &learned).0)
        }) as i32)
    }

    /// How many ranks the script gives the value a number for.
    pub const fn ranks(&self) -> usize {
        self.levels.len()
    }

    /// The first level's number.
    pub const fn first(&self) -> Dec {
        self.at(0)
    }

    /// The whole number a level, for `N` levels.
    pub const fn ints<const N: usize>(&self) -> [i32; N] {
        let mut out = [0; N];
        let mut level = 0;
        while level < N {
            out[level] = self.at(level).int();
            level += 1;
        }
        out
    }

    /// The span in ticks a level, for `N` levels, the number read as seconds.
    pub const fn ticks<const N: usize>(&self) -> [u32; N] {
        self.ticks_at(TickRate::DOTA)
    }

    pub const fn ticks_at<const N: usize>(&self, rate: TickRate) -> [u32; N] {
        let mut out = [0; N];
        let mut level = 0;
        while level < N {
            out[level] = self.at(level).secs().ticks_at(rate).count();
            level += 1;
        }
        out
    }

    /// The number a level as DotaOSS's fixed point, for `N` levels.
    pub const fn fixeds<const N: usize>(&self) -> [Fixed; N] {
        let mut out = [Fixed::ZERO; N];
        let mut level = 0;
        while level < N {
            out[level] = fixed(self.at(level));
            level += 1;
        }
        out
    }

    /// What `bonus` (a talent's or an upgrade's key) makes of it. Fails the build when it has
    /// no such bonus.
    pub const fn bonus(&self, bonus: &str) -> Bonus {
        let mut at = 0;
        while at < self.bonuses.len() {
            if str_eq(self.bonuses[at].0, bonus) {
                return self.bonuses[at].1;
            }
            at += 1;
        }
        panic!("the value has no such bonus");
    }
}

/// Whether the script says Break suspends an ability; one that says nothing fails the build.
pub const fn stated_breakable(ability: &AbilityData) -> bool {
    match ability.breakable {
        Some(breakable) => breakable,
        None => panic!("the script says nothing of whether Break suspends the ability"),
    }
}

/// A number of a script in tenths. Fails the build for one finer than that.
pub const fn tenths(value: Dec) -> i32 {
    assert!(value.0 % 100 == 0, "finer than tenths");
    value.0 / 100
}

impl Bonus {
    /// What it makes of `value` at `level`, counted from zero.
    pub const fn applied(self, value: Dec, level: usize) -> Dec {
        match self {
            Bonus::Add(levels) => Dec(value.0 + level_of(levels, level).0),
            Bonus::Times(factor) => Dec((value.0 as i64 * factor.0 as i64 / 1000) as i32),
            Bonus::Set(levels) => level_of(levels, level),
            Bonus::Percent(pct) => Dec(value.0 + (value.0 as i64 * pct.0 as i64 / 100_000) as i32),
            Bonus::PercentLevels(levels) => {
                let pct = level_of(levels, level);
                Dec(value.0 + (value.0 as i64 * pct.0 as i64 / 100_000) as i32)
            }
            Bonus::HeroLevels { .. } => value,
        }
    }

    /// What an [`Add`](Bonus::Add) adds at its first level. Fails the build for another kind.
    pub const fn added(self) -> Dec {
        match self {
            Bonus::Add(levels) => {
                assert!(levels.len() == 1, "an addition that differs by level");
                levels[0]
            }
            _ => panic!("not an addition"),
        }
    }

    /// The factor of a [`Times`](Bonus::Times). Fails the build for another kind.
    pub const fn factor(self) -> Dec {
        match self {
            Bonus::Times(factor) => factor,
            _ => panic!("not a factor"),
        }
    }
}

/// A script's number as DotaOSS's fixed point.
pub const fn fixed(value: Dec) -> Fixed {
    Fixed::from_ratio(value.0, 1000)
}

/// A rate a second as so much a tick.
pub const fn per_tick_of(value: Dec) -> Fixed {
    per_tick_of_at(value, TickRate::DOTA)
}

pub const fn per_tick_of_at(value: Dec, rate: TickRate) -> Fixed {
    Fixed::from_ratio(value.0, 1000 * rate.per_second() as i32)
}

/// Every span of a level list in ticks, for `N` levels.
pub const fn ticks_of<const N: usize>(levels: &[Ms]) -> [u32; N] {
    ticks_of_at(levels, TickRate::DOTA)
}

pub const fn ticks_of_at<const N: usize>(levels: &[Ms], rate: TickRate) -> [u32; N] {
    assert!(!levels.is_empty(), "a span without a number");
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        let at = if level < levels.len() {
            level
        } else {
            levels.len() - 1
        };
        out[level] = levels[at].ticks_at(rate).count();
        level += 1;
    }
    out
}

/// Every number of a level list, for `N` levels.
pub const fn ints_of<const N: usize>(levels: &[i32]) -> [i32; N] {
    assert!(!levels.is_empty(), "a list without a number");
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        out[level] = levels[if level < levels.len() {
            level
        } else {
            levels.len() - 1
        }];
        level += 1;
    }
    out
}

/// How fast a body turns, in brads a tick, at a `MovementTurnRate`.
pub const fn turn_rate_brads(rate: Dec) -> u16 {
    turn_rate_brads_at(rate, TickRate::DOTA)
}

pub const fn turn_rate_brads_at(rate: Dec, tick_rate: TickRate) -> u16 {
    assert!(rate.0 > 0, "a unit that cannot turn");
    let milli = rate.0 as u64;
    let turns_milli = if milli >= 1000 {
        2100
    } else if milli >= 600 {
        1350 + milli * 3 / 4
    } else if milli >= 500 {
        600 + milli * 2
    } else if milli >= 200 {
        731 + (milli - 200) * (1600 - 731) / 300
    } else {
        milli * 731 / 200
    };
    let divisor = 1000 * tick_rate.per_second() as u64;
    let brads = (turns_milli * 65_536 + divisor / 2) / divisor;
    assert!(
        brads <= u16::MAX as u64,
        "a turn past a whole circle a tick"
    );
    assert!(brads > 0, "a rate that turns no brad a tick");
    brads as u16
}

/// How a shop restocks an item, as the script gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockData {
    /// `ItemStockInitial`.
    pub initial: u8,
    /// `ItemStockMax`.
    pub max: u8,
    /// `ItemStockTime`: the wait for one more.
    pub every: Ms,
    /// `ItemInitialStockTime`: when the first one comes in, counted from the start of the pregame.
    pub opens: Ms,
}

/// Item script restrictions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemLimits {
    pub droppable: bool,
    pub sellable: bool,
    /// `ItemInitiallySellable`: an unsellable item refunded in full within the sell window.
    pub initially_sellable: bool,
    pub killable: bool,
    pub backpack: bool,
    /// `ItemCanBeUsedWithoutInventory`: usable while it sits in the backpack.
    pub used_from_backpack: bool,
}

impl ItemLimits {
    pub const UNRESTRICTED: Self = Self {
        droppable: true,
        sellable: true,
        initially_sellable: false,
        killable: true,
        backpack: true,
        used_from_backpack: false,
    };
    pub const UNSELLABLE: Self = Self {
        sellable: false,
        ..Self::UNRESTRICTED
    };

    pub const fn stash(self) -> bool {
        self.backpack || self.droppable
    }
}

/// One item as the script has it: numbers and Dota's internal names, nothing to show.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct ItemData {
    pub limits: ItemLimits,
    /// `CooldownPausedOutOfInventory`.
    pub cooldown_in_inventory: bool,
    /// `IsTempestDoubleClonable`.
    pub tempest_clonable: bool,
    pub id: ItemId,
    pub key: &'static str,
    pub retired: bool,
    /// `ItemCost`.
    pub cost: i32,
    /// `AbilityBehavior`.
    pub behavior: Behavior,
    /// `AbilityCastRange`, in world units.
    pub cast_range: i32,
    /// `AbilityCastPoint`.
    pub cast_point: Ms,
    /// `AbilityChannelTime`.
    pub channel: Ms,
    /// `AbilityCooldown`.
    pub cooldown: Ms,
    /// Multi-level `AbilityCooldown`; empty when single-level.
    pub cooldown_levels: &'static [Ms],
    /// `AbilityManaCost`.
    pub mana: i32,
    /// `AbilityHealthCost`.
    pub health: i32,
    /// `ItemInitialCharges`.
    pub charges: u16,
    /// `AbilityCharges`.
    pub max_charges: u8,
    /// `AbilityChargeRestoreTime`.
    pub charge_restore_time: Ms,
    /// `ItemStackableMax` / stack cap.
    pub stack: u8,
    /// Shop stock configuration.
    pub stock: Option<StockData>,
    /// `ItemPurchasable`.
    pub purchasable: bool,
    /// `SecretShop`.
    pub secret_shop: bool,
    /// `ItemAllowCombineFromGround` (defaults to `true` when omitted in `items.txt`).
    pub allow_combine_from_ground: bool,
    /// `ItemContributesToNetWorthWhenDropped` (defaults to `true` when omitted).
    pub contributes_to_net_worth_when_dropped: bool,
    /// `ItemRecipeConsumesCharges` (defaults to `false` when omitted).
    pub recipe_consumes_charges: bool,
    /// `ItemShareability` (`ITEM_NOT_SHAREABLE` by default).
    pub shareability: ItemShareability,
    /// `SpeciallyAllowedInNeutralSlot` (defaults to `false`).
    pub specially_allowed_in_neutral_slot: bool,
    /// `ItemSupport` (defaults to `false`).
    pub support: bool,
    /// `SpellDispellableType`.
    pub dispel: Dispel,
    /// `SpellImmunityType`.
    pub immunity: Immunity,
    /// `ItemDisassembleRule`.
    pub disassemble: DisassembleRule,
    /// Recipe builds.
    pub builds: &'static [&'static [ItemId]],
    /// Per-build position masks for native asterisks in `ItemRequirements`.
    pub recipe_starred_parts: &'static [u8],
    /// Keys widened by AoE bonuses (`affected_by_aoe_increase`).
    pub aoe: &'static [&'static str],
    /// Keys scaled by Item Potency (`apply_effectiveness`).
    pub potency: &'static [&'static str],
    /// `AbilitySharedCooldown`.
    pub shared_cooldown: Option<&'static str>,
    /// `AbilityUnitTargetTeam`.
    pub target_team: Option<TargetTeam>,
    /// `AbilityUnitTargetType`.
    pub target_types: UnitTargets,
    /// `AbilityUnitTargetFlags`.
    pub target_flags: TargetFlags,
    /// `AbilityValues`.
    pub values: &'static [(&'static str, &'static [Dec])],
}

impl ItemData {
    /// Neutral defaults for omitted fields in generated item rows.
    pub const DEFAULT: Self = Self {
        limits: ItemLimits::UNRESTRICTED,
        cooldown_in_inventory: false,
        tempest_clonable: true,
        disassemble: DisassembleRule::Window,
        id: ItemId(0),
        key: "",
        retired: false,
        cost: 0,
        behavior: Behavior::PASSIVE,
        cast_range: 0,
        cast_point: Ms(0),
        channel: Ms(0),
        cooldown: Ms(0),
        cooldown_levels: &[],
        mana: 0,
        health: 0,
        charges: 0,
        max_charges: 0,
        charge_restore_time: Ms(0),
        stack: 0,
        stock: None,
        purchasable: true,
        secret_shop: false,
        allow_combine_from_ground: true,
        contributes_to_net_worth_when_dropped: true,
        recipe_consumes_charges: false,
        shareability: ItemShareability::NotShareable,
        specially_allowed_in_neutral_slot: false,
        support: false,
        dispel: Dispel::Unstated,
        immunity: Immunity::Unstated,
        builds: &[],
        recipe_starred_parts: &[],
        aoe: &[],
        potency: &[],
        shared_cooldown: None,
        target_team: None,
        target_types: UnitTargets::NONE,
        target_flags: TargetFlags::NONE,
        values: &[],
    };

    /// The value of `key`, one number a level. Fails the build when the item has none.
    pub const fn value(&self, key: &str) -> &'static [Dec] {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].0, key) {
                return self.values[at].1;
            }
            at += 1;
        }
        panic!("the item has no such value");
    }

    /// The first level of the value of `key`.
    pub const fn first(&self, key: &str) -> Dec {
        self.value(key)[0]
    }

    /// Whether an AoE bonus widens the value of `key` (`affected_by_aoe_increase`).
    pub const fn widened(&self, key: &str) -> bool {
        listed(self.aoe, key)
    }

    /// Whether the Item Potency of the attack that carries it scales the value of `key`
    /// (`apply_effectiveness`).
    pub const fn potent(&self, key: &str) -> bool {
        listed(self.potency, key)
    }
}

const fn listed(keys: &[&str], key: &str) -> bool {
    let mut at = 0;
    while at < keys.len() {
        if str_eq(keys[at], key) {
            return true;
        }
        at += 1;
    }
    false
}

/// Numeric fields from a unit or ability script, in the script's own units.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct ScriptData {
    pub behavior: Behavior,
    pub key: &'static str,
    pub values: &'static [(&'static str, &'static [Dec])],
}

impl ScriptData {
    pub(crate) const fn new(
        key: &'static str,
        values: &'static [(&'static str, &'static [Dec])],
    ) -> Self {
        Self {
            key,
            values,
            behavior: Behavior::NONE,
        }
    }

    pub(crate) const fn with_behavior(mut self, behavior: Behavior) -> Self {
        self.behavior = behavior;
        self
    }

    pub const fn value(&self, key: &str) -> &'static [Dec] {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].0, key) {
                return self.values[at].1;
            }
            at += 1;
        }
        panic!("missing script field")
    }

    pub const fn first(&self, key: &str) -> Dec {
        self.value(key)[0]
    }

    pub const fn try_first(&self, key: &str) -> Option<Dec> {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].0, key) {
                return Some(self.values[at].1[0]);
            }
            at += 1;
        }
        None
    }

    /// The numbers of `key` in the row, if it has them.
    pub const fn find(&self, key: &str) -> Option<&'static [Dec]> {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].0, key) {
                return Some(self.values[at].1);
            }
            at += 1;
        }
        None
    }

    /// The first level's number, whole.
    pub const fn int(&self, key: &str) -> i32 {
        self.first(key).int()
    }

    /// The first level's whole number when present, or `default` when omitted.
    pub const fn int_or(&self, key: &str, default: i32) -> i32 {
        match self.try_first(key) {
            Some(v) => v.int(),
            None => default,
        }
    }

    /// The first level's number of seconds, in milliseconds.
    pub const fn ms(&self, key: &str) -> i32 {
        self.first(key).0
    }

    /// Whole numbers for 4 levels.
    pub const fn lv(&self, key: &str) -> [i32; 4] {
        self.lv_per(key, 1)
    }

    /// Seconds as milliseconds for 4 levels.
    pub const fn lv_ms(&self, key: &str) -> [i32; 4] {
        self.lv_per(key, 1000)
    }

    /// `per_unit` of the result for each unit of the script's number, across 4 levels.
    pub const fn lv_per(&self, key: &str, per_unit: i32) -> [i32; 4] {
        let levels = self.value(key);
        let mut out = [0; 4];
        let mut level = 0;
        while level < 4 {
            let at = if level < levels.len() {
                level
            } else {
                levels.len() - 1
            };
            let scaled = levels[at].0 as i64 * per_unit as i64;
            assert!(
                scaled % 1000 == 0,
                "a number that is not whole in the unit asked"
            );
            out[level] = (scaled / 1000) as i32;
            level += 1;
        }
        out
    }
    /// Whether the script says `IsBreakable`: a Break silences the ability.
    pub const fn breakable(&self) -> bool {
        self.first("IsBreakable").0 == 1000
    }
}

/// One number of an item's or a neutral ability's script, a number for each of its levels.
#[derive(Clone, Copy, Debug)]
pub struct ScriptValue(&'static [Dec]);

impl ScriptValue {
    /// The levels of one number of a script.
    pub const fn of(levels: &'static [Dec]) -> Self {
        assert!(!levels.is_empty(), "a number without a level");
        Self(levels)
    }

    /// The number at `level`, counted from one.
    pub const fn at(&self, level: usize) -> Dec {
        let at = if level == 0 { 0 } else { level - 1 };
        self.0[if at < self.0.len() {
            at
        } else {
            self.0.len() - 1
        }]
    }

    /// The number of the first level.
    pub const fn first(&self) -> Dec {
        self.0[0]
    }
}

/// How a unit attacks: its `AttackCapabilities`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitAttack {
    /// `DOTA_UNIT_CAP_NO_ATTACK`.
    None,
    /// `DOTA_UNIT_CAP_MELEE_ATTACK`.
    Melee,
    /// `DOTA_UNIT_CAP_RANGED_ATTACK`.
    Ranged,
}

/// How a unit moves: its `MovementCapabilities`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitMovement {
    /// `DOTA_UNIT_CAP_MOVE_GROUND`.
    Ground,
    /// `DOTA_UNIT_CAP_MOVE_FLY`.
    Fly,
}

/// The hull a unit moves with: its `BoundsHullName`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitHull {
    /// `DOTA_HULL_SIZE_SMALL`.
    Small,
    /// `DOTA_HULL_SIZE_REGULAR`.
    Regular,
    /// `DOTA_HULL_SIZE_HERO`.
    Hero,
}

/// One neutral unit as its script has it, in the script's own units.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct NeutralUnitData {
    /// Its Dota key.
    pub key: &'static str,
    /// Whether the patch the table was read from gives the unit to camps.
    pub offered: bool,
    pub creep_level: u8,
    pub attack: UnitAttack,
    pub movement: UnitMovement,
    /// `BoundsHullName`, if the unit names one.
    pub hull: Option<UnitHull>,
    /// The abilities of its slots, in slot order, empty slots left out.
    pub abilities: &'static [&'static str],
    pub armor: i32,
    pub bounty_gold: (i32, i32),
    pub bounty_xp: i32,
    pub move_speed: i32,
    pub health: i32,
    pub health_regen: PerSecond,
    pub mana: i32,
    pub mana_regen: PerSecond,
    pub day_vision: i32,
    pub night_vision: i32,
    pub acquisition: i32,
    pub attack_point: Dec,
    pub damage: (i32, i32),
    pub attack_range: i32,
    pub attack_rate: Dec,
    pub projectile_speed: Option<i32>,
    pub base_attack_speed: i32,
    pub ancient: bool,
    pub magic_resist: i32,
    pub turn_rate: Dec,
    pub attack_backswing: Dec,
}

impl NeutralUnitData {
    /// Common neutral creep defaults for omitted fields in generated unit rows.
    pub const DEFAULT: Self = Self {
        key: "",
        offered: true,
        creep_level: 1,
        attack: UnitAttack::Melee,
        movement: UnitMovement::Ground,
        hull: None,
        abilities: &[],
        armor: 0,
        bounty_gold: (0, 0),
        bounty_xp: 0,
        move_speed: 0,
        health: 0,
        health_regen: PerSecond::from_milli(500),
        mana: 0,
        mana_regen: PerSecond::from_milli(1000),
        day_vision: 800,
        night_vision: 800,
        acquisition: 500,
        attack_point: Dec(300),
        damage: (0, 0),
        attack_range: 100,
        attack_rate: Dec(2000),
        projectile_speed: None,
        base_attack_speed: 100,
        ancient: false,
        magic_resist: 0,
        turn_rate: Dec(900),
        attack_backswing: Dec(300),
    };
}

/// Raw VPK non-hero, non-neutral unit row imported from `npc_units.txt` (converted to
/// `dotaoss_core::UnitDef` in `dotaoss_core::unit_data`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct RawUnitData {
    pub template: Option<&'static str>,
    pub base_level: u8,
    pub strength: Dec,
    pub agility: Dec,
    pub intelligence: Dec,
    pub primary: Option<Attribute>,
    pub max_hp: i32,
    pub max_mana: i32,
    pub hp_regen: PerSecond,
    pub mana_regen: PerSecond,
    pub damage: i32,
    pub damage_spread: i32,
    pub attack_range: i32,
    pub acquisition: i32,
    pub attack_time: u32,
    pub attack_speed: i32,
    pub attack_point: u32,
    pub projectile_speed: Option<i32>,
    pub armor: i32,
    pub magic_resist_pct: i32,
    pub move_speed: i32,
    pub turn_rate: u16,
    pub day_vision: i32,
    pub night_vision: i32,
    pub flies: bool,
    pub collision: i32,
    pub bound: i32,
    pub ancient: bool,
    pub creep_hero: bool,
    pub can_be_dominated: bool,
    pub is_summoned: bool,
    pub bounty_gold: (i32, i32),
    pub bounty_xp: i32,
}

impl RawUnitData {
    pub const DEFAULT: Self = Self {
        template: None,
        base_level: 1,
        strength: Dec(0),
        agility: Dec(0),
        intelligence: Dec(0),
        primary: None,
        max_hp: 0,
        max_mana: 0,
        hp_regen: PerSecond::ZERO,
        mana_regen: PerSecond::ZERO,
        damage: 0,
        damage_spread: 0,
        attack_range: 0,
        acquisition: 0,
        attack_time: 0,
        attack_speed: 100,
        attack_point: 0,
        projectile_speed: None,
        armor: 0,
        magic_resist_pct: 0,
        move_speed: 0,
        turn_rate: 0,
        day_vision: 0,
        night_vision: 0,
        flies: false,
        collision: 0,
        bound: 0,
        ancient: false,
        creep_hero: false,
        can_be_dominated: true,
        is_summoned: false,
        bounty_gold: (0, 0),
        bounty_xp: 0,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_levels_bonus_scales_per_rank() {
        const PCT_LEVELS_VAL: AbilityValue = AbilityValue::with(
            "damage",
            &[Dec::of("100"), Dec::of("200"), Dec::of("300")],
            &[(
                "special_bonus_scepter",
                Bonus::PercentLevels(&[Dec::of("10"), Dec::of("15"), Dec::of("25")]),
            )],
        );
        assert_eq!(PCT_LEVELS_VAL.talented(0, |_| true), Dec::of("110"));
        assert_eq!(PCT_LEVELS_VAL.talented(1, |_| true), Dec::of("230"));
        assert_eq!(PCT_LEVELS_VAL.talented(2, |_| true), Dec::of("375"));
    }
}
