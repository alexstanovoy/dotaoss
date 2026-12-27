//! One item's block of `items.txt`, read into what DotaOSS keeps of it. A key or a behaviour this
//! tool does not know is refused: a patch that brings one shows up as a failure to look at, not
//! as a number silently left out.

use heatel::keyvalues::Kv;

use crate::ability;
use crate::coverage::{self, Fate, Policy, Reason};
use crate::dec::{self, Milli};

/// What DotaOSS keeps of one item.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub cost: i64,
    /// `AbilityBehavior` flags without their `DOTA_ABILITY_BEHAVIOR_` prefix, in file order.
    pub behavior: Vec<&'static str>,
    pub cast_range: i64,
    /// Seconds, in thousandths.
    pub cast_point: Milli,
    pub channel: Milli,
    pub cooldown: Milli,
    pub cooldown_levels: Vec<Milli>,
    pub mana: i64,
    pub health: i64,
    pub charges: i64,
    pub max_charges: i64,
    pub charge_restore_time: Milli,
    /// `ItemStackable`, with `ItemStackableMax` where it has one.
    pub stackable: bool,
    pub stack_max: Option<i64>,
    /// `ItemStockInitial`, `ItemStockMax`, `ItemStockTime` and `ItemInitialStockTime`
    /// (thousandths of seconds).
    pub stock: Option<(i64, i64, Milli, Milli)>,
    /// `ItemPurchasable`, unless `IsObsolete`: the game keeps an obsolete item's row and offers
    /// it nowhere, and so does DotaOSS, its rules kept to be offered again.
    pub purchasable: bool,
    pub secret_shop: bool,
    /// `SpellDispellableType` without its `SPELL_DISPELLABLE_` prefix: `NO`, `YES` or
    /// `YES_STRONG`; none where the item names none.
    pub dispel: Option<&'static str>,
    /// `SpellImmunityType` without its `SPELL_IMMUNITY_` prefix: `ENEMIES_NO` or `ENEMIES_YES`;
    /// none where the item names none.
    pub immunity: Option<&'static str>,
    pub droppable: bool,
    pub sellable: bool,
    /// `ItemInitiallySellable`: an unsellable item the shop still buys back while it is fresh.
    pub initially_sellable: bool,
    pub killable: bool,
    pub backpack: bool,
    /// `ItemCanBeUsedWithoutInventory`: usable while it sits in the backpack.
    pub used_from_backpack: bool,
    pub cooldown_in_inventory: bool,
    /// `IsTempestDoubleClonable`: whether a Tempest Double's bag gets a copy of it.
    pub tempest_clonable: bool,
    /// `ItemDisassembleRule` without its `DOTA_ITEM_DISASSEMBLE_` prefix: `ALWAYS` or `NEVER`;
    /// none where the item names none.
    pub disassemble: Option<&'static str>,
    /// `ItemAllowCombineFromGround` (defaults to `true`).
    pub allow_combine_from_ground: bool,
    /// `ItemContributesToNetWorthWhenDropped` (defaults to `true`).
    pub contributes_to_net_worth_when_dropped: bool,
    /// `ItemRecipeConsumesCharges` (defaults to `false`).
    pub recipe_consumes_charges: bool,
    /// `ItemShareability`: `PartiallyShareable` or `FullyShareable`; `None` for not shareable.
    pub shareability: Option<&'static str>,
    /// `SpeciallyAllowedInNeutralSlot` (defaults to `false`).
    pub specially_allowed_in_neutral_slot: bool,
    /// `ItemSupport` (defaults to `false`).
    pub support: bool,
    /// A recipe's `ItemResult` and its `ItemRequirements`, each a list of item keys.
    pub recipe: Option<Recipe>,
    /// `AbilityValues` by key, one number a level.
    pub values: Vec<(String, Vec<Milli>)>,
    /// The keys of the values `affected_by_aoe_increase` marks, in their order.
    pub aoe: Vec<String>,
    /// The keys of the values `apply_effectiveness` marks, in their order: those the Item
    /// Potency of the attack that carries them scales.
    pub potency: Vec<String>,
    pub curio: Vec<(String, i8)>,
    /// `AbilitySharedCooldown`: the name of the cooldown it shares with every item that names
    /// the same one; none where it names none.
    pub shared_cooldown: Option<String>,
    /// `AbilityUnitTargetTeam` without its `DOTA_UNIT_TARGET_TEAM_` prefix.
    pub target_team: Option<&'static str>,
    /// `AbilityUnitTargetType` flags without their `DOTA_UNIT_TARGET_` prefix.
    pub target_types: Vec<&'static str>,
    /// `AbilityUnitTargetFlags` flags without their `DOTA_UNIT_TARGET_FLAG_` prefix.
    pub target_flags: Vec<&'static str>,
}

/// A recipe's result and the ways to build it, each a list of item keys.
pub type Recipe = (String, Vec<Vec<String>>);

/// The `AbilityBehavior` flags an item may carry.
pub const BEHAVIORS: [&str; 22] = [
    "AOE",
    "CHANNELLED",
    "DIRECTIONAL",
    "DONT_CANCEL_CHANNEL",
    "DONT_CANCEL_MOVEMENT",
    "DONT_PROC_OTHER_ABILITIES",
    "DONT_RESUME_ATTACK",
    "DONT_RESUME_MOVEMENT",
    "IGNORE_BACKSWING",
    "IGNORE_CHANNEL",
    "IMMEDIATE",
    "NO_TARGET",
    "OPTIONAL_UNIT_TARGET",
    "OVERSHOOT",
    "PASSIVE",
    "POINT",
    "ROOT_DISABLES",
    "SUPPRESS_ASSOCIATED_CONSUMABLE",
    "UNIT_TARGET",
    "UNSWAPPABLE",
    "TOGGLE",
    "IGNORE_INVISIBLE",
];

/// Every key of an item's block: read into [`Item`], or left out and why.
pub const POLICY: Policy = Policy {
    table: "item",
    keys: &[
        ("AbilityBehavior", Fate::Read),
        ("AbilityCastPoint", Fate::Read),
        ("AbilityCastRange", Fate::Read),
        ("AbilityChannelTime", Fate::Read),
        ("AbilityChargeRestoreTime", Fate::Read),
        ("AbilityCharges", Fate::Read),
        ("AbilityCooldown", Fate::Read),
        ("AbilityHealthCost", Fate::Read),
        ("AbilityManaCost", Fate::Read),
        ("AbilitySharedCooldown", Fate::Read),
        ("AbilityUnitTargetFlags", Fate::Read),
        ("AbilityUnitTargetTeam", Fate::Read),
        ("AbilityUnitTargetType", Fate::Read),
        ("AbilityValues", Fate::Read),
        ("ItemBaseLevel", Fate::Read),
        ("ItemCost", Fate::Read),
        ("ItemInitialCharges", Fate::Read),
        ("ItemInitialStockTime", Fate::Read),
        ("ItemPurchasable", Fate::Read),
        ("ItemDroppable", Fate::Read),
        ("ItemSellable", Fate::Read),
        ("ItemInitiallySellable", Fate::Read),
        ("ItemDisassembleRule", Fate::Read),
        ("ItemKillable", Fate::Read),
        ("AllowedInBackpack", Fate::Read),
        ("ItemCanBeUsedWithoutInventory", Fate::Read),
        ("IsObsolete", Fate::Read),
        ("CooldownPausedOutOfInventory", Fate::Read),
        ("IsTempestDoubleClonable", Fate::Read),
        ("ItemRequirements", Fate::Read),
        ("ItemResult", Fate::Read),
        ("ItemStackable", Fate::Read),
        ("ItemStackableMax", Fate::Read),
        ("ItemStockInitial", Fate::Read),
        ("ItemStockMax", Fate::Read),
        ("ItemStockTime", Fate::Read),
        ("SecretShop", Fate::Read),
        ("SpellDispellableType", Fate::Read),
        ("SpellImmunityType", Fate::Read),
        ("AbilitySound", Fate::LeftOut(Reason::Presentation)),
        ("ActiveDescriptionLine", Fate::LeftOut(Reason::Presentation)),
        (
            "AbilityUnitDamageType",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        (
            "DisplayOverheadAlertOnReceived",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("Effect", Fate::LeftOut(Reason::Presentation)),
        (
            "EnableChargeDisplayOverride",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("FightRecapLevel", Fate::LeftOut(Reason::Presentation)),
        ("HasSubAbility", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("ItemAllowCombineFromGround", Fate::Read),
        ("ItemAlertable", Fate::LeftOut(Reason::Presentation)),
        ("ItemCastOnPickup", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("AutoPickup", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "ItemCanBeConsumed",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("ItemContributesToNetWorthWhenDropped", Fate::Read),
        ("ItemDeclarations", Fate::LeftOut(Reason::Presentation)),
        ("ItemDisplayCharges", Fate::LeftOut(Reason::Presentation)),
        ("ItemHideCharges", Fate::LeftOut(Reason::Presentation)),
        (
            "ItemInitialStockTimeTurbo",
            Fate::LeftOut(Reason::UnsupportedMode),
        ),
        (
            "ItemIsNeutralActiveDrop",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        (
            "ItemIsNeutralPassiveDrop",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("ItemPermanent", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("ItemQuality", Fate::LeftOut(Reason::Presentation)),
        ("ItemRecipe", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("ItemRecipeConsumesCharges", Fate::Read),
        (
            "ItemRequiresCharges",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("ItemShareability", Fate::Read),
        ("ItemShopTags", Fate::LeftOut(Reason::Presentation)),
        ("ItemSupport", Fate::Read),
        ("MaxLevel", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("MaxUpgradeLevel", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("Model", Fate::LeftOut(Reason::Presentation)),
        ("ModelAlternate", Fate::LeftOut(Reason::Presentation)),
        ("ModelScale", Fate::LeftOut(Reason::Presentation)),
        (
            "ShouldNotSuggestMainGame",
            Fate::LeftOut(Reason::Presentation),
        ),
        (
            "ShowGiveIndicatorOnTargetCast",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("SpeciallyAllowedInNeutralSlot", Fate::Read),
        // Deprecated Meepo Pack Rat facet flag (all hero facets are deprecated in 7.42a).
        (
            "SpeciallyBannedFromNeutralSlot",
            Fate::LeftOut(Reason::Retired),
        ),
        ("SubAbilityNames", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("SuggestEarlygame", Fate::LeftOut(Reason::Presentation)),
        ("SuggestLategame", Fate::LeftOut(Reason::Presentation)),
        ("SuggestPregame", Fate::LeftOut(Reason::Presentation)),
        ("UIDropSound", Fate::LeftOut(Reason::Presentation)),
        ("UIPickupSound", Fate::LeftOut(Reason::Presentation)),
        ("UpgradeRecipe", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("UpgradesItems", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("WorldDropSound", Fate::LeftOut(Reason::Presentation)),
    ],
};

/// The flag of a value's block that says an AoE bonus widens it.
const AOE_FLAG: &str = "affected_by_aoe_increase";
/// The flag of a value's block that says the attack's Item Potency scales it.
const POTENCY_FLAG: &str = "apply_effectiveness";
/// The flag of a value's block that says a neutral item's enchantment (Dormant Curio) raises it.
const CURIO_FLAG: &str = "apply_curio_bonus";
/// The flag of a value's block that marks a runtime-computed tooltip field.
const DYNAMIC_VALUE_FLAG: &str = "dynamic_value";
/// Keys of a value's own block beside its `value`: how other things scale it.
const VALUE_MODIFIERS: [&str; 4] = [AOE_FLAG, POTENCY_FLAG, CURIO_FLAG, DYNAMIC_VALUE_FLAG];

/// The keys of the values whose block sets `flag` to 1, in their order.
fn marked(block: &Kv, flag: &str) -> Result<Vec<String>, String> {
    let Some(values) = block.get("AbilityValues").and_then(Kv::block) else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::new();
    for (name, value) in values {
        match value.get(flag) {
            None => {}
            Some(Kv::Text(set)) if set.trim() == "1" => keys.push(name.clone()),
            Some(Kv::Text(set)) if set.trim() == "0" => {}
            Some(_) => return Err(format!("{name}: {flag} must be 0 or 1")),
        }
    }
    Ok(keys)
}

/// Curio uses a signed mark. Some item scripts spell the positive mark as "true".
fn curio_marks(block: &Kv) -> Result<Vec<(String, i8)>, String> {
    let Some(values) = block.get("AbilityValues").and_then(Kv::block) else {
        return Ok(Vec::new());
    };
    let mut marks = Vec::new();
    for (name, value) in values {
        let direction = match value.get(CURIO_FLAG) {
            None => 0,
            Some(Kv::Text(mark)) => match mark.trim() {
                "0" | "false" => 0,
                "1" | "true" => 1,
                "-1" => -1,
                _ => {
                    return Err(format!(
                        "{name}: {CURIO_FLAG} must be -1, 0, 1, or a boolean"
                    ));
                }
            },
            Some(Kv::Block(_)) => return Err(format!("{name}: {CURIO_FLAG} must be a value")),
        };
        if direction != 0 {
            marks.push((name.clone(), direction));
        }
    }
    Ok(marks)
}

/// Reads the block of the item `key`.
pub fn read(key: &str, block: &Kv) -> Result<Item, String> {
    let key = crate::name::checked(key)?;
    let fail = |why: String| format!("{key}: {why}");
    let items = block.block().ok_or_else(|| fail("no block".into()))?;
    for (name, _) in items {
        coverage::admit(&POLICY, key, name)?;
    }
    let script = Script(block);
    let bundle = key == "item_madstone_bundle";
    let food = matches!(
        key,
        "item_foragers_health" | "item_foragers_stats" | "item_foragers_mana"
    );
    for (flag, expected) in [("ItemCastOnPickup", bundle), ("AutoPickup", bundle || food)] {
        let expected = i64::from(expected);
        if script.whole(flag, 0).map_err(fail)? != expected {
            return Err(fail(format!(
                "expected {flag} = {expected} for the implemented pickup rules"
            )));
        }
    }
    let item = fields(key, script).map_err(fail)?;
    if bundle {
        // Pickup consumes the bundle and awards Madstone before inventory insertion.
        // Its inventory row has no active cast, charges or carried bonuses.
        let empty = Kv::Block(Default::default());
        return Ok(Item {
            cost: item.cost,
            purchasable: item.purchasable,
            behavior: vec!["PASSIVE"],
            sellable: false,
            tempest_clonable: false,
            ..fields(key, Script(&empty)).map_err(fail)?
        });
    }
    Ok(item)
}

/// The keys of one item's block, read one at a time; an error names the key, not the item.
#[derive(Clone, Copy)]
struct Script<'a>(&'a Kv);

impl<'a> Script<'a> {
    fn text(self, name: &str) -> Result<Option<&'a str>, String> {
        match self.0.get(name) {
            None => Ok(None),
            Some(Kv::Text(text)) => Ok(Some(text.trim())),
            Some(Kv::Block(_)) => Err(format!("{name} is a block")),
        }
    }

    fn whole(self, name: &str, default: i64) -> Result<i64, String> {
        self.text(name)?.map_or(Ok(default), |t| {
            dec::whole(t).map_err(|e| format!("{name}: {e}"))
        })
    }

    /// Whether a flag is set, `default` where the block leaves it out.
    fn flag(self, name: &str, default: bool) -> Result<bool, String> {
        Ok(self.whole(name, i64::from(default))? == 1)
    }

    fn seconds(self, name: &str) -> Result<Milli, String> {
        self.text(name)?
            .map_or(Ok(0), |t| dec::milli(t).map_err(|e| format!("{name}: {e}")))
    }

    /// The level `level_index` of a whole number given a level at a time.
    fn whole_at_level(self, name: &str, default: i64, level_index: usize) -> Result<i64, String> {
        let Some(t) = self.text(name)? else {
            return Ok(default);
        };
        let levels = dec::levels(t).map_err(|e| format!("{name}: {e}"))?;
        let value = levels[level_index.min(levels.len() - 1)];
        if value % 1000 != 0 {
            return Err(format!("{name}: {t:?} is no whole number"));
        }
        Ok(value / 1000)
    }

    /// One of `known` names, written with or without `prefix`; none where the block has none.
    fn one_of(
        self,
        name: &str,
        prefix: &str,
        known: &[&'static str],
    ) -> Result<Option<&'static str>, String> {
        self.text(name)?
            .map(|value| {
                let bare = value.strip_prefix(prefix).unwrap_or(value);
                known
                    .iter()
                    .find(|k| **k == bare)
                    .copied()
                    .ok_or_else(|| format!("unknown {name} {value:?}"))
            })
            .transpose()
    }

    /// `AbilityCooldown` at `level_index`, and every level's where it has more than one.
    fn cooldowns(self, level_index: usize) -> Result<(Milli, Vec<Milli>), String> {
        let cooldowns = self
            .text("AbilityCooldown")?
            .map(|t| dec::levels(t).map_err(|e| format!("AbilityCooldown: {e}")))
            .transpose()?
            .unwrap_or_default();
        let cooldown = cooldowns
            .get(level_index.min(cooldowns.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0);
        let levels = if cooldowns.len() > 1 {
            cooldowns
        } else {
            Vec::new()
        };
        Ok((cooldown, levels))
    }

    fn stock(self) -> Result<Option<(i64, i64, Milli, Milli)>, String> {
        if self.text("ItemStockMax")?.is_none() {
            return Ok(None);
        }
        let max = self.whole("ItemStockMax", 0)?;
        Ok(Some((
            self.whole("ItemStockInitial", max)?,
            max,
            self.seconds("ItemStockTime")?,
            self.seconds("ItemInitialStockTime")?,
        )))
    }

    fn recipe(self) -> Result<Option<Recipe>, String> {
        self.text("ItemResult")?
            .map(|result| Ok((result.to_owned(), requirements(self.0)?)))
            .transpose()
    }

    fn secret_shop(self) -> Result<bool, String> {
        match self.whole("SecretShop", 0)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("SecretShop must be 0 or 1".to_owned()),
        }
    }
}

/// What DotaOSS keeps of the item `key`, read from its block.
fn fields(key: &str, script: Script) -> Result<Item, String> {
    let level_index = usize::try_from(script.whole("ItemBaseLevel", 1)?.max(1) - 1).unwrap_or(0);
    let (cooldown, cooldown_levels) = script.cooldowns(level_index)?;
    let (target_team, target_types, target_flags) = targeting(script.0)?;
    Ok(Item {
        key: key.to_owned(),
        cost: script.whole("ItemCost", 0)?,
        behavior: behavior(script.text("AbilityBehavior")?.unwrap_or(""))?,
        cast_range: script.whole("AbilityCastRange", 0)?,
        cast_point: script.seconds("AbilityCastPoint")?,
        channel: script.seconds("AbilityChannelTime")?,
        cooldown,
        cooldown_levels,
        mana: script.whole_at_level("AbilityManaCost", 0, level_index)?,
        health: script.whole("AbilityHealthCost", 0)?,
        charges: script.whole("ItemInitialCharges", 0)?,
        max_charges: script.whole("AbilityCharges", 0)?,
        charge_restore_time: script.seconds("AbilityChargeRestoreTime")?,
        stackable: script.flag("ItemStackable", false)?,
        stack_max: script
            .text("ItemStackableMax")?
            .map(dec::whole)
            .transpose()?,
        stock: script.stock()?,
        purchasable: script.flag("ItemPurchasable", true)? && script.whole("IsObsolete", 0)? == 0,
        secret_shop: script.secret_shop()?,
        dispel: script.one_of(
            "SpellDispellableType",
            "SPELL_DISPELLABLE_",
            &["NO", "YES", "YES_STRONG"],
        )?,
        immunity: script.one_of(
            "SpellImmunityType",
            "SPELL_IMMUNITY_",
            &["ENEMIES_NO", "ENEMIES_YES"],
        )?,
        droppable: script.flag("ItemDroppable", true)?,
        sellable: script.flag("ItemSellable", true)?,
        initially_sellable: script.flag("ItemInitiallySellable", false)?,
        killable: script.flag("ItemKillable", true)?,
        backpack: script.flag("AllowedInBackpack", true)?,
        used_from_backpack: script.flag("ItemCanBeUsedWithoutInventory", false)?,
        cooldown_in_inventory: script.flag("CooldownPausedOutOfInventory", false)?,
        tempest_clonable: script.flag("IsTempestDoubleClonable", true)?,
        disassemble: script.one_of(
            "ItemDisassembleRule",
            "DOTA_ITEM_DISASSEMBLE_",
            &["ALWAYS", "NEVER"],
        )?,
        allow_combine_from_ground: script.flag("ItemAllowCombineFromGround", true)?,
        contributes_to_net_worth_when_dropped: script
            .flag("ItemContributesToNetWorthWhenDropped", true)?,
        recipe_consumes_charges: script.flag("ItemRecipeConsumesCharges", false)?,
        shareability: match script.text("ItemShareability")? {
            None | Some("") | Some("ITEM_NOT_SHAREABLE") => None,
            Some("ITEM_PARTIALLY_SHAREABLE") => Some("PartiallyShareable"),
            Some("ITEM_FULLY_SHAREABLE") => Some("FullyShareable"),
            Some(other) => return Err(format!("unknown ItemShareability {other:?}")),
        },
        specially_allowed_in_neutral_slot: script.flag("SpeciallyAllowedInNeutralSlot", false)?,
        support: script.flag("ItemSupport", false)?,
        recipe: script.recipe()?,
        values: values(script.0)?,
        aoe: marked(script.0, AOE_FLAG)?,
        potency: marked(script.0, POTENCY_FLAG)?,
        curio: curio_marks(script.0)?,
        shared_cooldown: script.text("AbilitySharedCooldown")?.map(str::to_owned),
        target_team,
        target_types,
        target_flags,
    })
}

/// An item's aim: its `AbilityUnitTargetTeam`, `AbilityUnitTargetType` and
/// `AbilityUnitTargetFlags`, each prefix dropped and each flag known.
type Targeting = (Option<&'static str>, Vec<&'static str>, Vec<&'static str>);

fn targeting(block: &Kv) -> Result<Targeting, String> {
    let text = |name: &str| match block.get(name) {
        None => Ok(""),
        Some(Kv::Text(text)) => Ok(text.trim()),
        Some(Kv::Block(_)) => Err(format!("{name} is a block")),
    };
    let team = match text("AbilityUnitTargetTeam")? {
        "" => None,
        team => Some(ability::team(team).map_err(|e| format!("AbilityUnitTargetTeam: {e}"))?),
    };
    let types = ability::flags(
        text("AbilityUnitTargetType")?,
        "DOTA_UNIT_TARGET_",
        &ability::TARGET_TYPES,
    )
    .map_err(|e| format!("AbilityUnitTargetType: {e}"))?;
    let flags = ability::flags(
        text("AbilityUnitTargetFlags")?,
        "DOTA_UNIT_TARGET_FLAG_",
        &ability::TARGET_FLAGS,
    )
    .map_err(|e| format!("AbilityUnitTargetFlags: {e}"))?;
    Ok((team, types, flags))
}

/// The flags of an `AbilityBehavior`, each one known.
fn behavior(text: &str) -> Result<Vec<&'static str>, String> {
    text.split('|')
        .map(str::trim)
        .filter(|flag| !flag.is_empty())
        .map(|flag| {
            let name = flag.strip_prefix("DOTA_ABILITY_BEHAVIOR_").unwrap_or(flag);
            BEHAVIORS
                .iter()
                .find(|known| **known == name)
                .copied()
                .ok_or(format!("unknown behaviour {flag:?}"))
        })
        .collect()
}

/// A recipe's ways to build, in file order, with native asterisks intact. One semicolon may end the list
/// (7.41f's Octarine Core: `"item_soul_booster;item_tiara_of_selemene;"`); an empty list or an
/// empty part anywhere else is refused.
fn requirements(block: &Kv) -> Result<Vec<Vec<String>>, String> {
    let ways = block
        .get("ItemRequirements")
        .and_then(Kv::block)
        .ok_or("a recipe without ItemRequirements")?;
    ways.iter()
        .map(|(key, way)| match way {
            Kv::Text(parts) => parts_of(parts).map_err(|why| format!("requirement {key:?}: {why}")),
            Kv::Block(_) => Err("a requirement is a block".to_owned()),
        })
        .collect()
}

/// The parts one way to build names, its single terminal semicolon allowed.
fn parts_of(list: &str) -> Result<Vec<String>, String> {
    let list = list.trim();
    let list = list.strip_suffix(';').unwrap_or(list);
    let parts: Vec<String> = list.split(';').map(|part| part.trim().to_owned()).collect();
    if parts
        .iter()
        .any(|part| part.trim_end_matches('*').is_empty())
    {
        return Err(format!("{list:?} names an empty part"));
    }
    Ok(parts)
}

/// `AbilityValues`: each a number a level, written alone or as the `value` of a block.
pub(crate) fn values(block: &Kv) -> Result<Vec<(String, Vec<Milli>)>, String> {
    let Some(values) = block.get("AbilityValues") else {
        return Ok(Vec::new());
    };
    let values = values.block().ok_or("AbilityValues is no block")?;
    values
        .iter()
        .map(|(name, value)| {
            let text = match value {
                Kv::Text(text) => text.as_str(),
                Kv::Block(_) => {
                    for (inner, _) in value.block().unwrap_or(&[]) {
                        if inner != "value" && !VALUE_MODIFIERS.contains(&inner.as_str()) {
                            return Err(format!("{name}: unknown key {inner:?}"));
                        }
                    }
                    match value.get("value") {
                        Some(Kv::Text(text)) => text.as_str(),
                        _ => return Err(format!("{name}: no value")),
                    }
                }
            };
            Ok((
                crate::name::checked(name)?.to_owned(),
                dec::levels(text).map_err(|e| format!("{name}: {e}"))?,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::install::Source;

    use super::{read, requirements};

    #[test]
    fn pickup_flags_must_match_the_implemented_madstone_transaction() {
        for (key, flags, changed) in [
            (
                "item_madstone_bundle",
                r#""ItemCastOnPickup" "0" "AutoPickup" "1""#,
                "ItemCastOnPickup",
            ),
            (
                "item_madstone_bundle",
                r#""ItemCastOnPickup" "1""#,
                "AutoPickup",
            ),
            (
                "item_other",
                r#""ItemCastOnPickup" "1""#,
                "ItemCastOnPickup",
            ),
            ("item_other", r#""AutoPickup" "1""#, "AutoPickup"),
        ] {
            let text =
                format!(r#""DOTAAbilities" {{ "{key}" {{ "ItemPurchasable" "0" {flags} }} }}"#);
            let source = Source::new("fixture".into(), &text).unwrap();
            let error = read(key, source.items().get(key).unwrap()).expect_err(changed);
            assert!(error.contains(key) && error.contains(changed), "{error}");
        }
    }

    #[test]
    fn leading_interior_and_repeated_terminal_recipe_delimiters_are_refused() {
        for (parts, normalized) in [
            (";item_a", ";item_a"),
            ("item_a;;item_b", "item_a;;item_b"),
            ("item_a;;", "item_a;"),
            ("item_a; ;item_b", "item_a; ;item_b"),
        ] {
            let text = format!(
                r#""DOTAAbilities" {{ "item_recipe_x" {{ "ItemResult" "item_x" "ItemRequirements" {{ "01" "{parts}" }} }} }}"#
            );
            let source = Source::new("fixture".into(), &text).expect("KV");
            let error = read(
                "item_recipe_x",
                source.items().get("item_recipe_x").expect("recipe"),
            )
            .expect_err(parts);
            assert_eq!(
                error,
                format!("item_recipe_x: requirement \"01\": {normalized:?} names an empty part"),
                "{parts}"
            );
        }
    }

    #[test]
    fn an_empty_recipe_requirement_is_refused_instead_of_building_from_nothing() {
        let source = Source::new("fixture".into(), r#""DOTAAbilities" { "item_recipe_x" { "ItemResult" "item_x" "ItemRequirements" { "01" "; ; " } } }"#).expect("KV");
        let error = read(
            "item_recipe_x",
            source.items().get("item_recipe_x").expect("recipe"),
        )
        .expect_err("empty components");
        assert_eq!(
            error,
            "item_recipe_x: requirement \"01\": \"; \" names an empty part"
        );
    }

    #[test]
    fn a_trailing_recipe_separator_does_not_create_an_empty_component() {
        let source = Source::new("fixture".into(), r#""DOTAAbilities" { "item_recipe_x" { "ItemResult" "item_x" "ItemRequirements" { "01" "item_a;item_b;" } } }"#).expect("KV");
        let parsed = read(
            "item_recipe_x",
            source.items().get("item_recipe_x").expect("recipe"),
        )
        .expect("recipe data");
        assert_eq!(
            parsed.recipe.expect("build").1,
            vec![vec!["item_a".to_owned(), "item_b".to_owned()]]
        );
    }

    #[test]
    fn support_item_alert_metadata_does_not_change_simulation_data() {
        let parse = |body: &str| {
            let source = Source::new(
                "fixture".into(),
                &format!("\"DOTAAbilities\" {{ \"item_x\" {{ {body} }} }}"),
            )
            .expect("KV");
            read("item_x", source.items().get("item_x").expect("item"))
        };
        let alertable =
            parse(r#""ItemCost" "50" "ItemAlertable" "1""#).expect("support notification metadata");
        let plain = parse(r#""ItemCost" "50""#).expect("ordinary item");
        assert_eq!(alertable, plain);
    }

    #[test]
    fn secret_shop_flag_is_read_and_rejects_values_other_than_zero_or_one() {
        let parse = |value: &str| {
            let source = Source::new(
                "fixture".into(),
                &format!(r#""DOTAAbilities" {{ "item_x" {{ {value} }} }}"#),
            )
            .expect("KV");
            read("item_x", source.items().get("item_x").expect("item"))
        };
        assert!(!parse("").expect("default base shop").secret_shop);
        assert!(!parse(r#""SecretShop" "0""#).expect("base shop").secret_shop);
        assert!(
            parse(r#""SecretShop" "1""#)
                .expect("secret shop")
                .secret_shop
        );
        assert_eq!(
            parse(r#""SecretShop" "2""#).expect_err("invalid flag"),
            "item_x: SecretShop must be 0 or 1"
        );
    }

    /// An item the game marks `IsObsolete` keeps its row and every number, and nobody can buy
    /// it: Javelin in 7.42.
    #[test]
    fn an_obsolete_item_keeps_its_numbers_and_is_not_purchasable() {
        let parse = |value: &str| {
            let source = Source::new(
                "fixture".into(),
                &format!(
                    r#""DOTAAbilities" {{ "item_x" {{ "ItemCost" "900" {value} "AbilityValues" {{ "chance" "25" }} }} }}"#
                ),
            )
            .expect("KV");
            read("item_x", source.items().get("item_x").expect("item")).expect("an item")
        };
        assert!(parse("").purchasable);
        let obsolete = parse(r#""IsObsolete" "1""#);
        assert!(!obsolete.purchasable);
        assert_eq!(obsolete.cost, 900);
        assert_eq!(obsolete.values, vec![("chance".to_owned(), vec![25_000])]);
    }

    /// 7.42's item scripts mark the values an attack's Item Potency scales
    /// (`apply_effectiveness`) and an item used from the backpack
    /// (`ItemCanBeUsedWithoutInventory`) alongside the neutral artifact's Curio marks.
    #[test]
    fn potency_marks_and_use_from_the_backpack_are_read() {
        let source = Source::new(
            "fixture".into(),
            r#""DOTAAbilities" { "item_x" { "ItemCanBeUsedWithoutInventory" "1" "AbilityValues" {
                "chance" { "value" "25" "apply_effectiveness" "1" }
                "damage" { "value" "60" "apply_curio_bonus" "true" }
                "penalty" { "value" "120" "apply_curio_bonus" "-1" }
                "range" { "value" "300" "apply_effectiveness" "0" } } } }"#,
        )
        .expect("KV");
        let item = read("item_x", source.items().get("item_x").expect("item")).expect("an item");
        assert_eq!(item.potency, vec!["chance".to_owned()]);
        assert!(item.used_from_backpack);
        assert_eq!(
            item.curio,
            vec![("damage".to_owned(), 1), ("penalty".to_owned(), -1)]
        );
        assert_eq!(item.values.len(), 4);
    }

    /// A requirement list may end in one semicolon (7.41f's Octarine Core recipe:
    /// `"item_soul_booster;item_tiara_of_selemene;"`): no part is named after it. An empty part
    /// anywhere else, or an empty list, is refused by name rather than dropped.
    #[test]
    fn a_trailing_semicolon_names_no_part_and_an_empty_part_elsewhere_is_refused() {
        let parse = |list: &str| {
            let text = format!(
                r#""DOTAAbilities" {{ "item_recipe_x" {{ "ItemRequirements" {{ "01" "{list}" }} }} }}"#
            );
            let source = Source::new("fixture".into(), &text).expect("KV");
            requirements(source.items().get("item_recipe_x").expect("a recipe"))
        };
        let both = Ok(vec![vec!["item_a".to_owned(), "item_b".to_owned()]]);
        assert_eq!(
            parse("item_a;item_b*;"),
            Ok(vec![vec!["item_a".to_owned(), "item_b*".to_owned()]])
        );
        assert_eq!(parse("item_a;item_b"), both);
        for (list, empty) in [
            ("item_a;;item_b", "item_a;;item_b"),
            (";item_a", ";item_a"),
            ("item_a;;", "item_a;"),
            ("", ""),
            (";", ""),
        ] {
            assert_eq!(
                parse(list),
                Err(format!(
                    r#"requirement "01": "{empty}" names an empty part"#
                )),
                "{list:?}"
            );
        }
    }

    /// `ItemDisassembleRule` is read without its prefix, absent where the item names none, and
    /// a rule this tool does not know is refused.
    #[test]
    fn the_disassemble_rule_is_read_and_an_unknown_one_refused() {
        let parse = |body: &str| {
            let text = format!(r#""DOTAAbilities" {{ "item_x" {{ "ItemCost" "50" {body} }} }}"#);
            let source = Source::new("fixture".into(), &text).expect("KV");
            read("item_x", source.items().get("item_x").expect("item"))
        };
        let rule = |body: &str| parse(body).expect("an item").disassemble;
        assert_eq!(rule(""), None);
        assert_eq!(
            rule(r#""ItemDisassembleRule" "DOTA_ITEM_DISASSEMBLE_NEVER""#),
            Some("NEVER")
        );
        assert_eq!(
            rule(r#""ItemDisassembleRule" "DOTA_ITEM_DISASSEMBLE_ALWAYS""#),
            Some("ALWAYS")
        );
        assert_eq!(
            parse(r#""ItemDisassembleRule" "DOTA_ITEM_DISASSEMBLE_SOMETIMES""#)
                .expect_err("an unknown rule"),
            "item_x: unknown ItemDisassembleRule \"DOTA_ITEM_DISASSEMBLE_SOMETIMES\""
        );
    }

    /// Gem of True Sight's `ItemSellable` 0 beside `ItemInitiallySellable` 1: both are kept.
    #[test]
    fn initial_sellability_is_read_beside_sellability() {
        let source = Source::new(
            "fixture".into(),
            r#""DOTAAbilities" { "item_x" { "ItemSellable" "0" "ItemInitiallySellable" "1" } }"#,
        )
        .expect("KV");
        let item = read("item_x", source.items().get("item_x").expect("item")).expect("an item");
        assert!(!item.sellable);
        assert!(item.initially_sellable);
    }

    /// Observer Ward's `IsTempestDoubleClonable` 0 is kept; an item naming none is clonable.
    #[test]
    fn tempest_double_clonability_is_read_and_defaults_to_clonable() {
        let clonable = |body: &str| {
            let source = Source::new(
                "fixture".into(),
                &format!("\"DOTAAbilities\" {{ \"item_x\" {{ {body} }} }}"),
            )
            .expect("KV");
            read("item_x", source.items().get("item_x").expect("item"))
                .expect("an item")
                .tempest_clonable
        };
        assert!(!clonable(r#""IsTempestDoubleClonable" "0""#));
        assert!(clonable(r#""IsTempestDoubleClonable" "1""#));
        assert!(clonable(r#""ItemCost" "50""#));
    }

    /// A patch that brings a key or a behaviour this tool does not know fails the import.
    #[test]
    fn an_unknown_key_or_behaviour_is_refused() {
        let item = |body: &str| {
            let source = Source::new(
                "fixture".into(),
                &format!("\"DOTAAbilities\" {{ \"item_x\" {{ {body} }} }}"),
            )
            .expect("parses");
            read("item_x", source.items().get("item_x").expect("an item"))
        };
        assert!(item(r#""ItemCost" "50" "AbilityValues" { "range" { "value" "300" } }"#).is_ok());
        let refused = [
            r#""ItemCost" "50" "ItemFlavour" "1""#,
            r#""AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_ATTACK""#,
            r#""AbilityValues" { "range" { "value" "300" "RequiresFacet" "x" } }"#,
            r#""AbilityCooldown" "1e3""#,
            r#""AbilityValues" { "x\"),(\"" "5" }"#,
        ];
        for body in refused {
            assert!(item(body).is_err(), "{body}");
        }
    }
}
