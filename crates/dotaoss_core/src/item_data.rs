//! Items as Dota's `scripts/npc/items.txt` gives them, in its own units: the shape of the
//! generated table `data/items.rs`, and the one conversion of its numbers into DotaOSS's.

/// Namespace for imported per-value Curio flags in the item catalogue.
pub const ITEM_CURIO_PREFIX: &str = "apply_curio_bonus_";

use dotaoss_proto::{GameSpan, ItemId, TickRate, Ticks};

use crate::{TargetFlags, TargetTeam, UnitTargets};

/// A number as Dota's scripts write it, in thousandths: `Dec::of("0.25")` is 250.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dec(pub i32);

impl Dec {
    /// The number a script writes as `text`: an optional minus, digits, and at most three
    /// decimal places. Anything else fails the build.
    pub const fn of(text: &str) -> Dec {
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

    /// The whole number it is. Fails the build for one with a fraction. A value read at a rank while a match runs may have
    /// one, at the rank Eldwurm's Edda adds: [`Self::trunc`] reads that.
    pub const fn int(self) -> i32 {
        assert!(self.0 % 1000 == 0, "not a whole number");
        self.0 / 1000
    }

    /// The integer part of a runtime value, discarding any fractional part.
    pub const fn trunc(self) -> i32 {
        self.0 / 1000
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

const _: () = crate::assert_distinct_bits_u64(&[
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

/// How a shop restocks an item, as the script gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockData {
    /// `ItemStockInitial`.
    pub initial: u8,
    /// `ItemStockMax`.
    pub max: u8,
    /// `ItemStockTime`: the wait for one more.
    pub every: Ms,
    /// `ItemInitialStockTime`: when the first one comes in, counted from the start of the
    /// pregame; zero for one stocked from the start.
    pub opens: Ms,
}

/// One item as the script has it: numbers and Dota's internal names, nothing to show.
#[derive(Clone, Copy, Debug)]
pub struct ItemData {
    /// Script restrictions, applied by catalogue rows that declare these mechanics.
    pub limits: ItemLimits,
    /// `CooldownPausedOutOfInventory`.
    pub cooldown_in_inventory: bool,
    /// `IsTempestDoubleClonable`: whether a Tempest Double's bag gets a copy of it.
    pub tempest_clonable: bool,
    /// Its id, its line of the id registry.
    pub id: ItemId,
    /// Its Dota key.
    pub key: &'static str,
    /// Whether the registry has retired it.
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
    /// Multi-level `AbilityCooldown` (e.g. Aeon Disk's escalating cooldowns); empty when single-level.
    pub cooldown_levels: &'static [Ms],
    /// `AbilityManaCost`.
    pub mana: i32,
    /// `AbilityHealthCost`.
    pub health: i32,
    /// `ItemInitialCharges`.
    pub charges: u16,
    /// `AbilityCharges`: maximum recharge-based charges (e.g. Hand of Midas, Consecrated Wraps).
    pub max_charges: u8,
    /// `AbilityChargeRestoreTime`: time to restore one recharge-based charge.
    pub charge_restore_time: Ms,
    /// How many charges one stack holds: `ItemStackableMax`, every one a byte holds for a
    /// stackable item without it, none for one that does not stack.
    pub stack: u8,
    /// `ItemStockInitial`, `ItemStockMax` and `ItemStockTime`, for an item sold from a stock.
    pub stock: Option<StockData>,
    /// `ItemPurchasable`.
    pub purchasable: bool,
    /// `SecretShop`: sold only through a secret-shop zone.
    pub secret_shop: bool,
    /// `SpellDispellableType`: what dispel takes off what the item puts on.
    pub dispel: Dispel,
    /// `SpellImmunityType`: whether what the item does to enemies goes through spell immunity.
    pub immunity: Immunity,
    /// `ItemDisassembleRule`: when a build of it may be taken apart, the combining window where
    /// the script names no rule.
    pub disassemble: crate::DisassembleRule,
    /// The ways it is built, each the parts a recipe asks for and the recipe scroll where that
    /// costs gold. Empty for one bought whole.
    pub builds: &'static [&'static [ItemId]],
    /// Per-build position masks for the native asterisks in `ItemRequirements`.
    pub recipe_starred_parts: &'static [u8],
    /// The keys of the values an AoE bonus widens (`affected_by_aoe_increase`).
    pub aoe: &'static [&'static str],
    /// The keys of the values the Item Potency of the attack that carries them scales
    /// (`apply_effectiveness`).
    pub potency: &'static [&'static str],
    /// `AbilitySharedCooldown`: the cooldown it shares with every item naming the same one.
    pub shared_cooldown: Option<&'static str>,
    /// `AbilityUnitTargetTeam`: whose units the item is aimed at.
    pub target_team: Option<TargetTeam>,
    /// `AbilityUnitTargetType`: which kinds of unit the item is aimed at.
    pub target_types: UnitTargets,
    /// `AbilityUnitTargetFlags`: the extra conditions a unit must meet to be aimed at.
    pub target_flags: TargetFlags,
    /// `AbilityValues`: each a number a level, by Dota's key.
    pub values: &'static [(&'static str, &'static [Dec])],
}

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

impl ItemData {
    /// Neutral defaults for omitted fields in generated item rows.
    pub const DEFAULT: Self = Self {
        limits: ItemLimits::UNRESTRICTED,
        cooldown_in_inventory: false,
        tempest_clonable: true,
        disassemble: crate::DisassembleRule::Window,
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

/// Whether `keys` holds `key`.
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

/// Whether two strings are the same, in a const context.
pub(crate) const fn str_eq(a: &str, b: &str) -> bool {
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

/// Numeric fields from a unit or ability script, in the script's own units.
#[derive(Clone, Copy, Debug)]
pub struct ScriptData {
    pub behavior: Behavior,
    pub key: &'static str,
    pub values: &'static [(&'static str, &'static [Dec])],
}
impl ScriptData {
    pub const fn new(key: &'static str, values: &'static [(&'static str, &'static [Dec])]) -> Self {
        Self {
            key,
            values,
            behavior: Behavior::NONE,
        }
    }
    pub const fn with_behavior(mut self, behavior: Behavior) -> Self {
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
}

/// One number of an item's or a neutral ability's script, a number for each of its levels: what
/// a rule reads in place of the number's key. `tools/import_items` writes one beside every row
/// (`ITEM_X_V`, `ABILITY_V`), a field for each key, so a number is named by a field the compiler
/// checks.
#[derive(Clone, Copy, Debug)]
pub struct ScriptValue(&'static [Dec]);

impl ScriptValue {
    /// The levels of one number of a script.
    pub const fn of(levels: &'static [Dec]) -> Self {
        assert!(!levels.is_empty(), "a number without a level");
        Self(levels)
    }

    /// The number at `level`, counted from one: the last level's for a level beyond them, as
    /// Dota's scripts hold it, and the first for level zero.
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

/// Item script restrictions. Catalogue rows opt into these mechanics explicitly so adding a
/// row does not change any previously published catalogue prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemLimits {
    pub droppable: bool,
    pub sellable: bool,
    /// `ItemInitiallySellable`: an unsellable item the shop still buys back in full within
    /// [`crate::rules::SELL_REFUND_TICKS`] of its purchase, untouched (Gem of True Sight).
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

    /// Whether the stash keeps the item, whichever way it arrives: bought, built there, swapped
    /// in at the shop or returned by a courier. `AllowedInBackpack 0` bars the hero's backpack
    /// alone, so a Gem or a Divine Rapier waits in the stash like any purchase. An item that never
    /// leaves its holder (`ItemDroppable 0`, the Aegis) is kept out unless the backpack takes it.
    pub const fn stash(self) -> bool {
        self.backpack || self.droppable
    }
}
