//! One ability's block of a hero script or of `npc_abilities.txt`, read into what DotaOSS keeps of
//! it. As with items, a key, a flag or a bonus this tool does not know is refused: a patch that
//! brings one shows up as a failure to look at, not as a number silently left out.

use heatel::keyvalues::Kv;

use crate::coverage::{self, Fate, Policy, Reason};
use crate::dec::{self, Milli};
use crate::name;
use crate::value_policy;

const CHARGE_CAPACITY: &str = "AbilityCharges";
const CHARGE_RESTORE_TIME: &str = "AbilityChargeRestoreTime";

/// What DotaOSS keeps of one ability.
#[derive(Clone, Debug, PartialEq)]
pub struct Ability {
    pub key: String,
    /// `AbilityBehavior` flags without their `DOTA_ABILITY_BEHAVIOR_` prefix, in file order.
    pub behavior: Vec<&'static str>,
    pub kind: Kind,
    pub innate: bool,
    pub granted_by_scepter: bool,
    pub granted_by_shard: bool,
    /// `MaxLevel`, or Dota's default for the kind.
    pub max_level: i64,
    /// Seconds in thousandths, or world units, a level.
    pub cast_point: Vec<Milli>,
    pub cast_range: Vec<Milli>,
    /// `AbilityCastRangeBuffer`: extra cast-range motion buffer when explicitly set.
    pub cast_range_buffer: i64,
    pub channel: Vec<Milli>,
    pub cooldown: Vec<Milli>,
    pub mana: Vec<Milli>,
    /// `AbilityHealthCost`: HP spent per level, when set.
    pub health_cost: Vec<Milli>,
    /// `AbilitySharedCooldown`: cooldown group shared with sibling abilities, when set.
    pub shared_cooldown: Option<String>,
    /// `AbilityUnitDamageType` without its `DAMAGE_TYPE_` prefix.
    pub damage: Option<&'static str>,
    /// `SpellImmunityType`: whether it reaches a debuff-immune enemy.
    pub pierces_immunity: Option<bool>,
    /// `SpellDispellableType` without its `SPELL_DISPELLABLE_` prefix.
    pub dispel: Option<&'static str>,
    /// `AbilityUnitTargetTeam` without its `DOTA_UNIT_TARGET_TEAM_` prefix.
    pub target_team: Option<&'static str>,
    /// `AbilityUnitTargetType` flags without their `DOTA_UNIT_TARGET_` prefix.
    pub target_types: Vec<&'static str>,
    /// `AbilityUnitTargetFlags` flags without their `DOTA_UNIT_TARGET_FLAG_` prefix.
    pub target_flags: Vec<&'static str>,
    /// `LinkedAbility`: the ability learned and levelled with this one.
    pub linked: Option<String>,
    /// `IsBreakable`: whether Break suspends it, when the script says.
    pub breakable: Option<bool>,
    pub values: Vec<Value>,
}

/// `AbilityType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Basic,
    Ultimate,
    /// `ABILITY_TYPE_ATTRIBUTES`: a talent.
    Talent,
}

/// One of `AbilityValues`.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub name: String,
    /// One number a level; a value only an upgrade gives is zero.
    pub levels: Vec<Milli>,
    /// What each talent or upgrade makes of it, by its key, in file order.
    pub bonuses: Vec<(String, Bonus)>,
    /// Whether `affected_by_aoe_increase` is `"1"` in the script.
    pub aoe: bool,
    /// `display_type` tooltip formatting tag (`DisplayType` variant name), when set.
    pub display_type: Option<&'static str>,
    /// `DamageTypeTooltip` tooltip damage-type tag (`DamageTypeTooltip` variant name), when set.
    pub damage_type_tooltip: Option<&'static str>,
    /// The Invoker orb whose level indexes [`Self::levels`] (`levelkey`), else the ability's rank.
    pub level_key: Option<&'static str>,
    /// Whether the row's typed values hold it: not when [`value_policy`] leaves it out, which
    /// keeps it among the row's values, where talents and upgrades still name it.
    pub typed: bool,
    /// Exact single-level raw script text when the script carries more than three significant
    /// fractional digits that `Dec` rounds (e.g. `vision_cone = "0.08715"`).
    pub raw_precise: Option<String>,
}

/// The `levelkey`s a value may be indexed by: the levels of Invoker's three orbs.
const LEVEL_KEYS_OF_VALUES: [(&str, &str); 3] = [
    ("quaslevel", "Quas"),
    ("wexlevel", "Wex"),
    ("exortlevel", "Exort"),
];

/// What a talent or an upgrade makes of a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Bonus {
    Add(Vec<Milli>),
    Times(Milli),
    Set(Vec<Milli>),
    Percent(Milli),
    PercentLevels(Vec<Milli>),
    /// `hero_levelup` with `levelup_interval`: so much more every so many hero levels.
    HeroLevels {
        add: Milli,
        every: i64,
    },
}

/// The key a value's growth with its hero's level is kept under among its bonuses.
pub const HERO_LEVELUP: &str = "hero_levelup";
/// The highest hero level: a `levelup_interval` is between one level and this many.
const MAX_HERO_LEVEL: i64 = 30;

/// The `AbilityBehavior` flags an ability may carry.
pub const BEHAVIORS: [&str; 45] = [
    "AFFECTED_BY_MUTE",
    "ALT_CASTABLE",
    "AOE",
    "ATTACK",
    "AURA",
    "AUTOCAST",
    "CAN_SELF_CAST",
    "CHANNELLED",
    "DIRECTIONAL",
    "DONT_ALERT_TARGET",
    "DONT_CANCEL_CHANNEL",
    "DONT_CANCEL_MOVEMENT",
    "DONT_PROC_OTHER_ABILITIES",
    "DONT_RESUME_ATTACK",
    "DONT_RESUME_MOVEMENT",
    "FORCE_KEYBIND",
    "FORCE_NO_INNATE_UI",
    "HAS_DETAILS_UI",
    "HIDDEN",
    "IGNORE_BACKSWING",
    "IGNORE_CHANNEL",
    "IGNORE_CAST_ANGLE",
    "IGNORE_INVISIBLE",
    "IGNORE_PSEUDO_QUEUE",
    "IGNORE_SILENCE",
    "IMMEDIATE",
    "INNATE_UI",
    "IS_FAKE_ITEM",
    "NORMAL_WHEN_STOLEN",
    "NOT_LEARNABLE",
    "NO_TARGET",
    "OPTIONAL_UNIT_TARGET",
    "OVERSHOOT",
    "PASSIVE",
    "POINT",
    "ROOT_DISABLES",
    "RUNE_TARGET",
    "SHOW_IN_GUIDES",
    "SKIP_FOR_KEYBINDS",
    "SUPPRESS_ASSOCIATED_CONSUMABLE",
    "TOGGLE",
    "UNIT_TARGET",
    "UNRESTRICTED",
    "UNSWAPPABLE",
    "VECTOR_TARGETING",
];

/// The `AbilityUnitDamageType`s.
const DAMAGE_TYPES: [&str; 3] = ["MAGICAL", "PHYSICAL", "PURE"];
/// The `SpellDispellableType`s.
const DISPELS: [&str; 3] = ["NO", "YES", "YES_STRONG"];
/// The `AbilityUnitTargetTeam`s.
const TEAMS: [&str; 4] = ["BOTH", "CUSTOM", "ENEMY", "FRIENDLY"];
/// The `AbilityUnitTargetType` flags.
pub const TARGET_TYPES: [&str; 10] = [
    "BASIC",
    "BUILDING",
    "COURIER",
    "CREEP",
    "CREEP_HERO",
    "CUSTOM",
    "HERO",
    "OTHER",
    "SELF",
    "TREE",
];
/// The `AbilityUnitTargetFlags` an imported ability carries.
pub const TARGET_FLAGS: [&str; 13] = [
    "CHECK_DISABLE_HELP",
    "DEAD",
    "FOW_VISIBLE",
    "INVULNERABLE",
    "MAGIC_IMMUNE_ENEMIES",
    "NOT_ANCIENTS",
    "NOT_ATTACK_IMMUNE",
    "NOT_CREEP_HERO",
    "NOT_ILLUSIONS",
    "NOT_MAGIC_IMMUNE_ALLIES",
    "NOT_SUMMONED",
    "NO_INVIS",
    "OUT_OF_WORLD",
];

/// Every key of an ability's block: read into [`Ability`], or left out and why.
pub const POLICY: Policy = Policy {
    table: "ability",
    keys: &[
        ("AbilityBehavior", Fate::Read),
        ("AbilityCastPoint", Fate::Read),
        ("AbilityCastRange", Fate::Read),
        ("AbilityChannelTime", Fate::Read),
        (CHARGE_RESTORE_TIME, Fate::Read),
        (CHARGE_CAPACITY, Fate::Read),
        ("AbilityCooldown", Fate::Read),
        ("AbilityDamage", Fate::Read),
        ("AbilityDuration", Fate::Read),
        ("AbilityManaCost", Fate::Read),
        ("AbilityType", Fate::Read),
        ("AbilityUnitDamageType", Fate::Read),
        ("AbilityUnitTargetFlag", Fate::Read),
        ("AbilityUnitTargetFlags", Fate::Read),
        ("AbilityUnitTargetTeam", Fate::Read),
        ("AbilityUnitTargetType", Fate::Read),
        ("AbilityValues", Fate::Read),
        ("Innate", Fate::Read),
        ("IsBreakable", Fate::Read),
        ("LinkedAbility", Fate::Read),
        ("MaxLevel", Fate::Read),
        ("SpellDispellableType", Fate::Read),
        ("SpellImmunityType", Fate::Read),
        ("AbilityCastAnimation", Fate::LeftOut(Reason::Presentation)),
        (
            "AbilityCastGestureSlot",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("AbilityCastRangeBuffer", Fate::Read),
        (
            "AbilityChannelAnimation",
            Fate::LeftOut(Reason::Presentation),
        ),
        // Kez's Raven's Veil misspells `AbilityUnitDamageType`, the key the damage is read from.
        (
            "AbilityDamageType",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        (
            "AbilityDraftExtraAbilities",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        (
            "AbilityDraftUltShardAbility",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("AbilityHealthCost", Fate::Read),
        ("AbilityModifierSupportBonus", Fate::LeftOut(Reason::AiHint)),
        ("AbilityModifierSupportValue", Fate::LeftOut(Reason::AiHint)),
        ("AbilitySharedCooldown", Fate::Read),
        ("AbilitySound", Fate::LeftOut(Reason::Presentation)),
        ("AbilityTextureName", Fate::LeftOut(Reason::Presentation)),
        (
            "AnimationIgnoresModelScale",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("AnimationPlaybackRate", Fate::LeftOut(Reason::Presentation)),
        ("BaseClass", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "DependentOnAbility",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        (
            "DisplayAdditionalHeroes",
            Fate::LeftOut(Reason::Presentation),
        ),
        (
            "EnableChargeDisplayOverride",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("FakeSubAbilityNames", Fate::LeftOut(Reason::Presentation)),
        ("FightRecapLevel", Fate::LeftOut(Reason::Presentation)),
        (
            "HasScepterUpgrade",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("HasShardUpgrade", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("HotKeyOverride", Fate::LeftOut(Reason::Presentation)),
        (
            "InitialAbilityCharges",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        // Used by hidden/object-clickable abilities (`abyssal_underlord_portal_warp`,
        // `templar_assassin_trap`) whose castability while hidden is handled in `dotaoss_world`.
        (
            "IsCastableWhileHidden",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("IsGrantedByScepter", Fate::Read),
        ("IsGrantedByShard", Fate::Read),
        ("IsShardUpgrade", Fate::LeftOut(Reason::ModelledElsewhere)),
        // With `RequiredLevel`, the one learn schedule Dota's heroes override (Divided We
        // Stand's), which `dotaoss_core::ability` states with its source.
        (
            "LevelsBetweenUpgrades",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("OnCastbar", Fate::LeftOut(Reason::Presentation)),
        ("OnLearnbar", Fate::LeftOut(Reason::Presentation)),
        ("RequiredLevel", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "RestrictValuesToMaxLevel",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("ScepterUpgradeID", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("ShardUpgradeID", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "ShowCooldownInTooltips",
            Fate::LeftOut(Reason::Presentation),
        ),
        (
            "SpecialBonusIntrinsicModifier",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("SubAbilityNames", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "TooltipSummaryProperties",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("precache", Fate::LeftOut(Reason::Presentation)),
    ],
};

/// The level-list keys that may stand among the values instead of beside them.
const LEVEL_KEYS: [&str; 4] = [
    "AbilityCastRange",
    "AbilityChannelTime",
    "AbilityCooldown",
    "AbilityManaCost",
];

/// Keys of a value's own block beside its `value`, `affected_by_aoe_increase`, `display_type`,
/// `DamageTypeTooltip`, and its bonuses: how the client shows it.
const VALUE_MODIFIERS: [&str; 6] = [
    "CalculateSpellDamageTooltip",
    "RequiresScepter",
    "RequiresShard",
    "dynamic_value",
    "show_absolute_values",
    "var_type",
];

/// Known `display_type` KV values mapped to `dotaoss_data::DisplayType` variant names.
const DISPLAY_TYPES: [(&str, &str); 10] = [
    ("kBuffPercentage", "BuffPercentage"),
    ("kDebuffDuration", "DebuffDuration"),
    ("kDebuffPercentage", "DebuffPercentage"),
    ("kDebuffValue", "DebuffValue"),
    ("kDuration", "Duration"),
    ("kHealthPercentage", "HealthPercentage"),
    (
        "kHealthPercentageAsPureDamage",
        "HealthPercentageAsPureDamage",
    ),
    ("kMagicalDamage", "MagicalDamage"),
    ("kMagicalDamagePercentage", "MagicalDamagePercentage"),
    ("kManaPercentage", "ManaPercentage"),
];

/// Known `DamageTypeTooltip` KV values mapped to `dotaoss_data::DamageTypeTooltip` variant names.
const TOOLTIP_DAMAGE_TYPES: [(&str, &str); 4] = [
    ("DAMAGE_TYPE_MAGICAL", "Magical"),
    ("DAMAGE_TYPE_PHYSICAL", "Physical"),
    ("DAMAGE_TYPE_PURE", "Pure"),
    ("DAMAGE_TYPE_NONE", "None"),
];

/// The key of a value the client works out while the game runs, for its tooltip alone: such a
/// value has no number in the script and is left out.
const DYNAMIC_VALUE: &str = "dynamic_value";

/// Reads the block of the ability `key`. A bonus of a facet in `dropped_facets` (one the hero no
/// longer has) is left out; any other facet's is refused, since DotaOSS plays no facet.
pub fn read(key: &str, block: &Kv, dropped_facets: &[String]) -> Result<Ability, String> {
    let key = name::checked(key)?;
    read_block(key, block, dropped_facets).map_err(|why| format!("{key}: {why}"))
}

/// The body of [`read`]: its errors lack the ability's key, which `read` puts in front.
fn read_block(key: &str, block: &Kv, dropped_facets: &[String]) -> Result<Ability, String> {
    let items = block.block().ok_or("no block")?;
    for (name, _) in items {
        coverage::admit(&POLICY, key, name)?;
    }
    validate_draft_extras(block)?;
    let kind = kind_of(block)?;
    let values = values_with_extras(block, dropped_facets)?;
    let levels = |name: &str| levels_of(block, &values, name);
    // Divided We Stand names the rank cap in AbilityValues.
    let max_level = if key == "meepo_divided_we_stand"
        && let Some(cap) = values.iter().find(|value| value.name == "max_level")
    {
        match cap.levels.as_slice() {
            [rank] if (1_000..=8_000).contains(rank) && rank % 1_000 == 0 => rank / 1_000,
            _ => return Err("expected one whole rank cap in max_level".into()),
        }
    } else {
        max_level_of(block, kind)?
    };
    let target_flags_raw = target_flags_of(block)?;
    Ok(Ability {
        key: key.to_owned(),
        behavior: behavior_flags(text_of(block, "AbilityBehavior")?.unwrap_or(""))
            .map_err(|e| format!("AbilityBehavior: {e}"))?,
        kind,
        innate: innate_of(block)?,
        granted_by_scepter: boolean_of(block, "IsGrantedByScepter")?,
        granted_by_shard: boolean_of(block, "IsGrantedByShard")?,
        max_level,
        cast_point: text_of(block, "AbilityCastPoint")?
            .map_or(Ok(vec![0]), ability_levels)
            .map_err(|e| format!("AbilityCastPoint: {e}"))?,
        cast_range: levels("AbilityCastRange")?,
        cast_range_buffer: match text_of(block, "AbilityCastRangeBuffer")? {
            None | Some("") => 0,
            Some(t) => dec::whole(t).map_err(|e| format!("AbilityCastRangeBuffer: {e}"))?,
        },
        channel: levels("AbilityChannelTime")?,
        cooldown: levels("AbilityCooldown")?,
        mana: levels("AbilityManaCost")?,
        health_cost: text_of(block, "AbilityHealthCost")?
            .filter(|t| !t.is_empty())
            .map_or(Ok(vec![0]), ability_levels)
            .map_err(|e| format!("AbilityHealthCost: {e}"))?,
        shared_cooldown: text_of(block, "AbilitySharedCooldown")?
            .filter(|t| !t.is_empty())
            .map(|cd| name::checked(cd).map(str::to_owned))
            .transpose()
            .map_err(|e| format!("AbilitySharedCooldown: {e}"))?,
        damage: match text_of(block, "AbilityUnitDamageType")? {
            None | Some("DAMAGE_TYPE_NONE") => None,
            Some(_) => one_of(
                block,
                "AbilityUnitDamageType",
                "DAMAGE_TYPE_",
                &DAMAGE_TYPES,
            )?,
        },
        pierces_immunity: pierces_immunity_of(block)?,
        dispel: one_of(
            block,
            "SpellDispellableType",
            "SPELL_DISPELLABLE_",
            &DISPELS,
        )?,
        target_team: target_team_of(block)?,
        target_types: flags(
            text_of(block, "AbilityUnitTargetType")?.unwrap_or(""),
            "DOTA_UNIT_TARGET_",
            &TARGET_TYPES,
        )
        .map_err(|e| format!("AbilityUnitTargetType: {e}"))?,
        target_flags: flags(target_flags_raw, "DOTA_UNIT_TARGET_FLAG_", &TARGET_FLAGS)
            .map_err(|e| format!("AbilityUnitTargetFlags: {e}"))?,
        linked: text_of(block, "LinkedAbility")?
            .map(|linked| name::checked(linked).map(str::to_owned))
            .transpose()
            .map_err(|e| format!("LinkedAbility: {e}"))?,
        breakable: breakable_of(block)?,
        values: kept_values(key, values)?,
    })
}

fn validate_draft_extras(block: &Kv) -> Result<(), String> {
    let Some(extras) = block.get("AbilityDraftExtraAbilities") else {
        return Ok(());
    };
    for (key, grant) in extras
        .block()
        .ok_or("AbilityDraftExtraAbilities is not a block")?
    {
        name::checked(key)?;
        if !matches!(grant.as_str(), Some("" | "hidden" | "scepter" | "shard")) {
            return Err(format!(
                "unknown Ability Draft grant for {key}: {:?}",
                grant.as_str()
            ));
        }
    }
    Ok(())
}

/// The values of the ability `key` its row keeps: not a level list written among them without
/// a bonus (its field holds it). One [`value_policy`] leaves out stays, untyped.
fn kept_values(key: &str, values: Vec<Value>) -> Result<Vec<Value>, String> {
    let mut kept = Vec::with_capacity(values.len());
    for mut value in values {
        if LEVEL_KEYS.contains(&value.name.as_str()) && value.bonuses.is_empty() {
            continue;
        }
        value.typed = !value_policy::left_out(key, &value.name)?;
        kept.push(value);
    }
    Ok(kept)
}

/// The text of the key `name` of `block`, if it has one.
fn text_of<'a>(block: &'a Kv, name: &str) -> Result<Option<&'a str>, String> {
    match block.get(name) {
        None => Ok(None),
        Some(Kv::Text(text)) => Ok(Some(text.trim())),
        Some(Kv::Block(_)) => Err(format!("{name} is a block")),
    }
}

fn kind_of(block: &Kv) -> Result<Kind, String> {
    match text_of(block, "AbilityType")? {
        None | Some("ABILITY_TYPE_BASIC") => Ok(Kind::Basic),
        Some("ABILITY_TYPE_ULTIMATE") => Ok(Kind::Ultimate),
        Some("ABILITY_TYPE_ATTRIBUTES") => Ok(Kind::Talent),
        Some(other) => Err(format!("unknown AbilityType {other:?}")),
    }
}

/// The `AbilityValues`, then the values some abilities write beside them as plain keys.
fn values_with_extras(block: &Kv, dropped_facets: &[String]) -> Result<Vec<Value>, String> {
    let mut values = values(block, dropped_facets)?;
    for extra in [
        "AbilityDamage",
        "AbilityDuration",
        CHARGE_CAPACITY,
        CHARGE_RESTORE_TIME,
    ] {
        if let Some(raw) = text_of(block, extra)? {
            if values.iter().any(|v| v.name == extra) {
                return Err(format!("{extra} stands beside and among the values"));
            }
            values.push(Value {
                name: extra.to_owned(),
                levels: ability_levels(raw).map_err(|e| format!("{extra}: {e}"))?,
                bonuses: Vec::new(),
                aoe: false,
                display_type: None,
                damage_type_tooltip: None,
                level_key: None,
                typed: true,
                raw_precise: sub_milli_single(raw),
            });
        }
    }
    Ok(values)
}

/// The levels of `name`, written beside the values or among them, not both.
fn levels_of(block: &Kv, values: &[Value], name: &str) -> Result<Vec<Milli>, String> {
    let beside = text_of(block, name)?
        .map(|t| ability_levels(t).map_err(|e| format!("{name}: {e}")))
        .transpose()?;
    let among = values
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.levels.clone());
    match (beside, among) {
        (Some(b), Some(levels)) if b == [0] => Ok(levels),
        (Some(_), Some(_)) => Err(format!("{name} stands beside and among the values")),
        (Some(levels), None) | (None, Some(levels)) => Ok(levels),
        (None, None) => Ok(vec![0]),
    }
}

fn one_of(
    block: &Kv,
    name: &str,
    prefix: &str,
    known: &[&'static str],
) -> Result<Option<&'static str>, String> {
    text_of(block, name)?
        .map(|t| flag(t, prefix, known).map_err(|e| format!("{name}: {e}")))
        .transpose()
}

fn max_level_of(block: &Kv, kind: Kind) -> Result<i64, String> {
    match text_of(block, "MaxLevel")? {
        Some(t) => dec::whole(t).map_err(|e| format!("MaxLevel: {e}")),
        None => Ok(match kind {
            Kind::Basic => 4,
            Kind::Ultimate => 3,
            Kind::Talent => 1,
        }),
    }
}

/// The target flags text, from whichever of the two spellings the script uses.
fn target_flags_of(block: &Kv) -> Result<&str, String> {
    match (
        text_of(block, "AbilityUnitTargetFlags")?,
        text_of(block, "AbilityUnitTargetFlag")?,
    ) {
        (Some(_), Some(_)) => {
            Err("AbilityUnitTargetFlags and AbilityUnitTargetFlag both set".into())
        }
        (Some(t), None) | (None, Some(t)) => Ok(t),
        (None, None) => Ok(""),
    }
}

fn innate_of(block: &Kv) -> Result<bool, String> {
    boolean_of(block, "Innate")
}

fn boolean_of(block: &Kv, key: &str) -> Result<bool, String> {
    match text_of(block, key)? {
        None | Some("0") => Ok(false),
        Some("1") => Ok(true),
        Some(other) => Err(format!("{key} {other:?}")),
    }
}

fn pierces_immunity_of(block: &Kv) -> Result<Option<bool>, String> {
    match text_of(block, "SpellImmunityType")? {
        None => Ok(None),
        Some("SPELL_IMMUNITY_ENEMIES_YES" | "SPELL_IMMUNITY_ALLIES_YES") => Ok(Some(true)),
        Some(
            "SPELL_IMMUNITY_ENEMIES_NO"
            | "SPELL_IMMUNITY_ALLIES_NO"
            | "SPELL_IMMUNITY_ALLIES_YES_ENEMIES_NO",
        ) => Ok(Some(false)),
        Some(other) => Err(format!("unknown SpellImmunityType {other:?}")),
    }
}

fn target_team_of(block: &Kv) -> Result<Option<&'static str>, String> {
    let Some(t) = text_of(block, "AbilityUnitTargetTeam")? else {
        return Ok(None);
    };
    team(t)
        .map(Some)
        .map_err(|e| format!("AbilityUnitTargetTeam: {e}"))
}

fn breakable_of(block: &Kv) -> Result<Option<bool>, String> {
    match text_of(block, "IsBreakable")? {
        None => Ok(None),
        Some("0") => Ok(Some(false)),
        Some("1") => Ok(Some(true)),
        Some(other) => Err(format!("IsBreakable {other:?}")),
    }
}

/// The `AbilityUnitTargetTeam` `text` names: one team, or both where it lists friendly and enemy.
/// `CUSTOM` beside a real team (Force Staff's `BOTH | CUSTOM`) only asks the script to narrow
/// that team further, so the team it narrows is the one kept.
pub(crate) fn team(text: &str) -> Result<&'static str, String> {
    let mut parts = flags(text, "DOTA_UNIT_TARGET_TEAM_", &TEAMS)?;
    if parts.len() > 1 {
        parts.retain(|part| *part != "CUSTOM");
    }
    match parts.as_slice() {
        [one] => Ok(one),
        parts if parts.contains(&"ENEMY") && parts.contains(&"FRIENDLY") => Ok("BOTH"),
        _ => Err(format!("unknown {text:?}")),
    }
}

/// The one known flag `text` names, its `prefix` dropped.
fn flag(text: &str, prefix: &str, known: &[&'static str]) -> Result<&'static str, String> {
    let name = text.trim().strip_prefix(prefix).unwrap_or(text.trim());
    known
        .iter()
        .find(|k| **k == name)
        .copied()
        .ok_or(format!("unknown {text:?}"))
}

/// The flags of a `|`- or whitespace-joined list, each one known, in file order.
pub(crate) fn flags(
    text: &str,
    prefix: &str,
    known: &[&'static str],
) -> Result<Vec<&'static str>, String> {
    text.split(|c: char| c == '|' || c.is_ascii_whitespace())
        .filter(|f| !f.is_empty())
        .map(|f| flag(f, prefix, known))
        .collect()
}

/// The `AbilityBehavior` flags of `text`, filtering out any known `DOTA_UNIT_TARGET_FLAG_*`
/// misplaced in `AbilityBehavior` by a script typo.
pub(crate) fn behavior_flags(text: &str) -> Result<Vec<&'static str>, String> {
    text.split(|c: char| c == '|' || c.is_ascii_whitespace())
        .filter(|f| !f.is_empty())
        .filter(|f| {
            !f.trim()
                .strip_prefix("DOTA_UNIT_TARGET_FLAG_")
                .is_some_and(|tf| TARGET_FLAGS.contains(&tf))
        })
        .map(|f| flag(f, "DOTA_ABILITY_BEHAVIOR_", &BEHAVIORS))
        .collect()
}

/// Parses an ability decimal in thousandths, allowing a trailing decimal point (`"0."`) or
/// rounding 4–6 fractional digits half-away-from-zero to the nearest thousandth.
pub(crate) fn ability_milli(text: &str) -> Result<Milli, String> {
    if let Some(stripped) = text.strip_suffix('.')
        && !stripped.is_empty()
        && stripped
            .trim_start_matches('-')
            .bytes()
            .all(|b| b.is_ascii_digit())
    {
        return dec::milli(stripped);
    }
    if let Ok(m) = dec::milli(text) {
        return Ok(m);
    }
    let bad = || format!("{text:?} is no number of at most three decimal places");
    if text.is_empty() || text.len() > 16 {
        return Err(bad());
    }
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let Some((whole, fraction)) = digits.split_once('.') else {
        return Err(bad());
    };
    if (whole.is_empty() && fraction.is_empty())
        || fraction.len() <= 3
        || fraction.len() > 6
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    let whole: Milli = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| bad())?
    };
    let (first_three, rest) = fraction.split_at(3);
    let mut thousandths: Milli = first_three.parse().map_err(|_| bad())?;
    if rest.as_bytes()[0] >= b'5' {
        thousandths += 1;
    }
    let value = whole * 1000 + thousandths;
    Ok(if negative { -value } else { value })
}

/// The most levels an ability value lists: eight ranks, plus the ninth that Aghanim's Scepter
/// gives Invoker's orbs.
const MAX_VALUE_LEVELS: usize = 9;

/// Parses a whitespace-separated list of 1..=[`MAX_VALUE_LEVELS`] ability level numbers.
fn ability_levels(text: &str) -> Result<Vec<Milli>, String> {
    let levels: Vec<Milli> = text
        .split_whitespace()
        .map(ability_milli)
        .collect::<Result<_, _>>()?;
    if levels.is_empty() || levels.len() > MAX_VALUE_LEVELS {
        return Err(format!("{text:?} is no list of one to nine levels"));
    }
    Ok(levels)
}

/// `AbilityValues`: each a number a level, written alone or as the `value` of a block, with
/// its bonuses.
fn values(block: &Kv, dropped_facets: &[String]) -> Result<Vec<Value>, String> {
    let Some(values) = block.get("AbilityValues") else {
        return Ok(Vec::new());
    };
    let values = values.block().ok_or("AbilityValues is no block")?;
    let mut out = Vec::new();
    for (name, value) in values {
        if is_dynamic(value) {
            continue;
        }
        if let Some(read) = read_value(name, value, dropped_facets)? {
            out.push(read);
        }
    }
    Ok(out)
}

/// Whether a value's block is one the client works out ([`DYNAMIC_VALUE`]): it holds that key
/// and no number.
fn is_dynamic(value: &Kv) -> bool {
    value.get(DYNAMIC_VALUE).is_some() && value.get("value").is_none()
}

fn read_value(name: &str, value: &Kv, dropped_facets: &[String]) -> Result<Option<Value>, String> {
    let name = name::checked(name)?;
    let fail = |why: String| format!("{name}: {why}");
    let inner = match value {
        Kv::Text(text) => return plain_value(name, text).map(Some),
        Kv::Block(_) => value.block().unwrap_or(&[]),
    };
    if inner.is_empty() {
        return Ok(None);
    }
    let mut levels = None;
    let mut raw_precise = None;
    let mut bonuses = Vec::new();
    let mut aoe = false;
    let mut display_type = None;
    let mut damage_type_tooltip = None;
    let mut level_key = None;
    let mut skipped_dropped_facet = false;
    for (key, entry) in inner {
        if let Some(facet) = key.strip_prefix("special_bonus_facet_") {
            if !dropped_facets.iter().any(|dropped| dropped == facet) {
                return Err(fail(format!("a bonus of the live facet {facet:?}")));
            }
            skipped_dropped_facet = true;
            continue;
        }
        let Kv::Text(text) = entry else {
            return Err(fail(format!("{key} is a block")));
        };
        if key == "value" {
            let raw = text.trim();
            if !raw.is_empty() {
                let trimmed = raw.strip_prefix(['+', '=']).unwrap_or(raw);
                raw_precise = sub_milli_single(trimmed);
                levels = Some(ability_levels(trimmed).map_err(fail)?);
            }
        } else if key == "affected_by_aoe_increase" {
            aoe = text.trim() == "1";
        } else if key == "display_type" {
            let raw = text.trim();
            if !raw.is_empty() {
                display_type = Some(
                    DISPLAY_TYPES
                        .iter()
                        .find(|(script, _)| *script == raw)
                        .map(|(_, variant)| *variant)
                        .ok_or_else(|| fail(format!("unknown display_type {raw:?}")))?,
                );
            }
        } else if key == "DamageTypeTooltip" {
            let raw = text.trim();
            if !raw.is_empty() {
                damage_type_tooltip = Some(
                    TOOLTIP_DAMAGE_TYPES
                        .iter()
                        .find(|(script, _)| *script == raw)
                        .map(|(_, variant)| *variant)
                        .ok_or_else(|| fail(format!("unknown DamageTypeTooltip {raw:?}")))?,
                );
            }
        } else if key == "levelkey" {
            level_key = Some(orb_level_key(text).map_err(fail)?);
        } else if key == HERO_LEVELUP {
            let bonus = hero_levelup_bonus(value, text).map_err(fail)?;
            bonuses.push((HERO_LEVELUP.to_owned(), bonus));
        } else if key == "levelup_interval" {
            if inner.iter().all(|(other, _)| other != HERO_LEVELUP) {
                return Err(fail(format!("levelup_interval without {HERO_LEVELUP}")));
            }
        } else if VALUE_MODIFIERS.contains(&key.as_str()) {
            continue;
        } else if key.starts_with("special_bonus_") {
            bonuses.push(named_bonus(key, text).map_err(fail)?);
        } else {
            return Err(fail(format!("unknown key {key:?}")));
        }
    }
    let levels = match levels {
        Some(levels)
            if skipped_dropped_facet && bonuses.is_empty() && levels.iter().all(|&m| m == 0) =>
        {
            return Ok(None);
        }
        Some(levels) => levels,
        None if !bonuses.is_empty() => vec![0],
        None if skipped_dropped_facet => return Ok(None),
        None => return Err(fail("no value".into())),
    };
    Ok(Some(Value {
        name: name.to_owned(),
        levels,
        bonuses,
        aoe,
        display_type,
        damage_type_tooltip,
        level_key,
        typed: true,
        raw_precise,
    }))
}

/// Returns `Some(text)` if `text` is a single decimal token carrying more than 3 significant
/// fractional digits (beyond milli precision).
fn sub_milli_single(text: &str) -> Option<String> {
    if text.split_whitespace().count() != 1 {
        return None;
    }
    let (_, frac) = text.split_once('.')?;
    let trimmed = frac.trim_end_matches('0');
    (trimmed.len() > 3).then(|| text.to_owned())
}

/// A value written alone, as its levels.
fn plain_value(name: &str, text: &str) -> Result<Value, String> {
    let text = text.trim().strip_prefix('+').unwrap_or(text.trim());
    Ok(Value {
        name: name.to_owned(),
        levels: ability_levels(text).map_err(|e| format!("{name}: {e}"))?,
        bonuses: Vec::new(),
        aoe: false,
        display_type: None,
        damage_type_tooltip: None,
        level_key: None,
        typed: true,
        raw_precise: sub_milli_single(text),
    })
}

/// The orb a `levelkey` script text names. Errors lack the value's name.
fn orb_level_key(text: &str) -> Result<&'static str, String> {
    LEVEL_KEYS_OF_VALUES
        .iter()
        .find(|(script, _)| *script == text.trim())
        .map(|(_, orb)| *orb)
        .ok_or_else(|| format!("levelkey {:?} is no orb level", text.trim()))
}

/// The per-hero-level bonus of `add_text`, spaced by the `levelup_interval` beside it in `value`.
/// Errors lack the value's name.
fn hero_levelup_bonus(value: &Kv, add_text: &str) -> Result<Bonus, String> {
    let every = match value.get("levelup_interval") {
        Some(Kv::Text(every)) => dec::whole(every)?,
        Some(Kv::Block(_)) => return Err("levelup_interval is a block".into()),
        None => 1,
    };
    let add = add_text.trim().strip_prefix('+').unwrap_or(add_text.trim());
    if !(1..=MAX_HERO_LEVEL).contains(&every) {
        return Err(format!(
            "levelup_interval {every} is no number of hero levels (1 to {MAX_HERO_LEVEL})"
        ));
    }
    Ok(Bonus::HeroLevels {
        add: ability_milli(add)?,
        every,
    })
}

/// The bonus of the `special_bonus_*` key `key`, under its checked name. Errors lack the value's
/// name.
fn named_bonus(key: &str, text: &str) -> Result<(String, Bonus), String> {
    let key = name::checked(key)?;
    let bonus = bonus(text).map_err(|e| format!("{key}: {e}"))?;
    Ok((key.to_owned(), bonus))
}

/// A bonus as a script writes it: `x1.5`, `=80 =120`, `+15%`, `+150`, `+10 +20 +30`, `+-10` or a bare `-4`.
fn bonus(text: &str) -> Result<Bonus, String> {
    let text = text.trim();
    if let Some(factor) = text.strip_prefix('x') {
        return Ok(Bonus::Times(ability_milli(factor)?));
    }
    if text.starts_with('=') {
        let set = text
            .split_whitespace()
            .map(|level| {
                level
                    .strip_prefix('=')
                    .ok_or(format!("{text:?} mixes = with plain levels"))
                    .and_then(ability_milli)
            })
            .collect::<Result<_, _>>()?;
        return Ok(Bonus::Set(set));
    }
    let added = text.strip_prefix('+').unwrap_or(text);
    if added.ends_with('%') {
        let pcts = text
            .split_whitespace()
            .map(|level| {
                level
                    .strip_prefix('+')
                    .unwrap_or(level)
                    .strip_suffix('%')
                    .ok_or_else(|| format!("{text:?} mixes % with plain levels"))
                    .and_then(ability_milli)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if pcts.is_empty() || pcts.len() > MAX_VALUE_LEVELS {
            return Err(format!("{text:?} is no list of one to nine levels"));
        }
        if pcts.iter().all(|v| *v == pcts[0]) {
            return Ok(Bonus::Percent(pcts[0]));
        }
        return Ok(Bonus::PercentLevels(pcts));
    }
    let levels: Vec<Milli> = text
        .split_whitespace()
        .map(|level| ability_milli(level.strip_prefix('+').unwrap_or(level)))
        .collect::<Result<_, _>>()?;
    if levels.is_empty() || levels.len() > MAX_VALUE_LEVELS {
        return Err(format!("{text:?} is no list of one to nine levels"));
    }
    Ok(Bonus::Add(levels))
}

#[cfg(test)]
mod tests {
    use heatel::keyvalues::parse_kv;

    use super::*;

    fn ability(body: &str) -> Result<Ability, String> {
        let root = parse_kv(&format!("\"x\" {{ {body} }}")).expect("parses");
        read("x", root.get("x").expect("the block"), &["gone".to_owned()])
    }

    #[test]
    fn build_6997_pools_and_upgrade_grants_parse() {
        for row in [
            r#""AbilityValues" {
                "AbilityCharges" { "special_bonus_unique_dark_seer_14" "+2" }
            }"#,
            r#""AbilityDraftExtraAbilities" {
                "abyssal_underlord_dark_portal" "scepter"
            }"#,
            r#""AbilityDraftExtraAbilities" {
                "phantom_assassin_blur" ""
                "phantom_assassin_fan_of_knives" "scepter"
            }"#,
            r#""AbilityDraftExtraAbilities" {
                "snapfire_gobble_up" "scepter"
                "snapfire_spit_creep" "scepter"
            }"#,
        ] {
            assert!(ability(row).is_ok(), "{row}");
        }
        assert!(
            ability(r#""AbilityDraftExtraAbilities" { "snapfire_gobble_up" "talent" }"#).is_err()
        );
    }

    #[test]
    fn upgrade_grant_flags_are_read_and_reject_invalid_values() {
        let scepter = ability(r#""IsGrantedByScepter" "1""#).unwrap();
        assert!(scepter.granted_by_scepter);
        assert!(!scepter.granted_by_shard);
        let shard = ability(r#""IsGrantedByShard" "1""#).unwrap();
        assert!(shard.granted_by_shard);
        assert!(!shard.granted_by_scepter);
        assert_eq!(
            ability(r#""IsGrantedByShard" "2""#).unwrap_err(),
            "x: IsGrantedByShard \"2\""
        );
    }

    /// Every way a script writes a talent's or an upgrade's bonus reads as what it does.
    #[test]
    fn every_bonus_a_script_writes_reads_as_what_it_does() {
        let read = ability(
            r#""AbilityValues" {
                "damage" { "value" "150 220" "special_bonus_unique_x_7" "+150"
                           "special_bonus_facet_gone" "=80 =120" }
                "slow" { "value" "-14" "special_bonus_unique_x_4" "+-10" }
                "AbilityCooldown" { "value" "18 16" "special_bonus_unique_x_5" "-4" }
                "AbilityCastRange" { "value" "1300" "special_bonus_scepter" "+15%" }
                "block" { "value" "8" "special_bonus_unique_x_1" "x1.5" }
                "shard_only" { "special_bonus_shard" "20" }
            }"#,
        )
        .expect("a known ability");
        let bonus = |name: &str| {
            let value = read.values.iter().find(|v| v.name == name).expect(name);
            (value.levels.clone(), value.bonuses.clone())
        };
        let named = |key: &str, b: Bonus| vec![(key.to_owned(), b)];
        assert_eq!(
            bonus("damage"),
            (
                vec![150_000, 220_000],
                named("special_bonus_unique_x_7", Bonus::Add(vec![150_000]))
            ),
            "an addition, the gone facet's bonus left out"
        );
        assert_eq!(
            bonus("slow").1,
            named("special_bonus_unique_x_4", Bonus::Add(vec![-10_000]))
        );
        assert_eq!(
            read.cooldown,
            vec![18_000, 16_000],
            "a level key among the values"
        );
        assert_eq!(
            bonus("AbilityCooldown").1,
            named("special_bonus_unique_x_5", Bonus::Add(vec![-4_000])),
            "and kept there for its bonus"
        );
        assert_eq!(
            bonus("AbilityCastRange").1,
            named("special_bonus_scepter", Bonus::Percent(15_000))
        );
        assert_eq!(
            bonus("block").1,
            named("special_bonus_unique_x_1", Bonus::Times(1_500))
        );
        assert_eq!(bonus("shard_only").0, vec![0], "only an upgrade gives it");
    }

    /// Multi-level additive/percent bonuses, nested blocks under a dropped facet, Valve's
    /// target-flag-in-behavior typo, singular `AbilityUnitTargetFlag`, `DAMAGE_TYPE_NONE`,
    /// empty value blocks, `=0` values, empty default charge values with a talent bonus,
    /// 4–5 decimal place numbers, and `"0"` beside an `AbilityValues` level key all parse cleanly.
    #[test]
    fn hero_script_quirks_across_all_118_heroes_are_handled() {
        let read = ability(
            r#""AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_NO_TARGET | DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE | DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES"
            "AbilityUnitTargetFlag" "DOTA_UNIT_TARGET_FLAG_INVULNERABLE | DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO"
            "AbilityUnitDamageType" "DAMAGE_TYPE_NONE"
            "AbilityCastPoint" "0."
            "AbilityDuration" "0.6875"
            "AbilityCooldown" "0"
            "AbilityValues" {
                "beams" { "value" "6 9 12" "special_bonus_scepter" "+0 +3 +6" }
                "pct_multi" { "value" "10 20" "special_bonus_scepter" "+10% +15%" }
                "attacks_to_proc" {
                    "value" "6"
                    "special_bonus_facet_gone" {
                        "value" "6"
                        "special_bonus_unique_x_2" "-1"
                    }
                }
                "empty_block" { }
                "stepping_stone" { "value" "=0" }
                "AbilityCharges" { "value" "" "special_bonus_unique_x_1" "+2" }
                "AbilityCooldown" { "value" "12" "special_bonus_unique_x_3" "-3" }
                "crack_time" "2.7182"
                "vision_cone" "0.08715"
            }"#,
        )
        .expect("118-hero quirks parse");
        assert_eq!(read.behavior, vec!["NO_TARGET", "IGNORE_SILENCE"]);
        assert_eq!(read.target_flags, vec!["INVULNERABLE", "NOT_CREEP_HERO"]);
        assert_eq!(read.damage, None);
        assert_eq!(read.cast_point, vec![0]);
        assert_eq!(read.cooldown, vec![12_000]);
        let value = |name: &str| read.values.iter().find(|v| v.name == name).cloned();
        assert_eq!(value("AbilityDuration").map(|v| v.levels), Some(vec![688]));
        assert_eq!(
            value("beams").map(|v| v.bonuses),
            Some(vec![(
                "special_bonus_scepter".to_owned(),
                Bonus::Add(vec![0, 3_000, 6_000])
            )])
        );
        assert_eq!(
            value("pct_multi").map(|v| v.bonuses),
            Some(vec![(
                "special_bonus_scepter".to_owned(),
                Bonus::PercentLevels(vec![10_000, 15_000])
            )])
        );
        assert!(ability(r#""AbilityValues" { "x" { "value" "+" } }"#).is_err());
        assert!(ability(r#""AbilityValues" { "x" { "value" "=" } }"#).is_err());
        assert_eq!(
            value("attacks_to_proc").map(|v| (v.levels, v.bonuses)),
            Some((vec![6_000], Vec::new()))
        );
        assert_eq!(value("empty_block"), None);
        assert_eq!(value("stepping_stone").map(|v| v.levels), Some(vec![0]));
        assert_eq!(
            value("AbilityCharges").map(|v| (v.levels, v.bonuses)),
            Some((
                vec![0],
                vec![(
                    "special_bonus_unique_x_1".to_owned(),
                    Bonus::Add(vec![2_000])
                )]
            ))
        );
        assert_eq!(value("crack_time").map(|v| v.levels), Some(vec![2_718]));
        assert_eq!(value("vision_cone").map(|v| v.levels), Some(vec![87]));
    }

    /// What Shadow Fiend's script says beyond levels and bonuses is read: the raze it levels with,
    /// whether Break suspends it, a damage beside the values, a value's growth with the hero's
    /// level; a value the client works out for its tooltip is left out.
    #[test]
    fn links_breakability_damage_and_hero_level_growth_are_read() {
        let read = ability(
            r#""LinkedAbility" "x_next" "IsBreakable" "1" "AbilityDamage" "80 120 160"
            "AbilityValues" {
                "per_soul" { "value" "1" "hero_levelup" "+0.8" "levelup_interval" "6" }
                "tooltip" { "dynamic_value" "true" }
            }"#,
        )
        .expect("a known ability");
        assert_eq!(read.linked.as_deref(), Some("x_next"));
        assert_eq!(read.breakable, Some(true));
        let value = |name: &str| read.values.iter().find(|v| v.name == name).cloned();
        assert_eq!(
            value("AbilityDamage").map(|v| v.levels),
            Some(vec![80_000, 120_000, 160_000])
        );
        assert_eq!(
            value("per_soul").map(|v| v.bonuses),
            Some(vec![(
                HERO_LEVELUP.to_owned(),
                Bonus::HeroLevels { add: 800, every: 6 }
            )])
        );
        assert_eq!(value("tooltip"), None, "worked out by the client");
        for refused in [
            r#""AbilityValues" { "x" { "value" "1" "levelup_interval" "6" } }"#,
            r#""AbilityValues" { "x" { "value" "1" "hero_levelup" "+1" "levelup_interval" "0" } }"#,
            r#""IsBreakable" "2""#,
            r#""AbilityDamage" "5" "AbilityValues" { "AbilityDamage" "5" }"#,
        ] {
            let why = ability(refused).expect_err(refused);
            assert!(!why.is_empty(), "{refused}");
        }
    }

    /// Values whose only non-zero contribution comes from a deprecated facet are omitted rather
    /// than emitting a dead all-zero entry, while live non-zero values and live upgrades stay.
    #[test]
    fn deprecated_facet_only_zero_keys_are_omitted_while_live_keys_are_emitted() {
        let read = ability(
            r#""AbilityValues" {
                "facet_zero_single" { "value" "0" "special_bonus_facet_gone" "+50" }
                "facet_zero_levels" { "value" "0 0 0 0" "special_bonus_facet_gone" "=10 =20 =30 =40" }
                "facet_zero_decimal" { "value" "0.0" "special_bonus_facet_gone" "+0.2" }
                "facet_missing_base" { "special_bonus_facet_gone" "+1" }
                "facet_with_live_base" { "value" "100 150" "special_bonus_facet_gone" "+50" }
                "facet_zero_with_live_shard" {
                    "value" "0"
                    "special_bonus_shard" "+20"
                    "special_bonus_facet_gone" "+50"
                }
                "plain_zero_without_facet" { "value" "0" }
            }"#,
        )
        .expect("parses cleanly");
        let value = |name: &str| read.values.iter().find(|v| v.name == name).cloned();
        assert_eq!(value("facet_zero_single"), None);
        assert_eq!(value("facet_zero_levels"), None);
        assert_eq!(value("facet_zero_decimal"), None);
        assert_eq!(value("facet_missing_base"), None);
        assert_eq!(
            value("facet_with_live_base").map(|v| (v.levels, v.bonuses)),
            Some((vec![100_000, 150_000], Vec::new()))
        );
        assert_eq!(
            value("facet_zero_with_live_shard").map(|v| (v.levels, v.bonuses)),
            Some((
                vec![0],
                vec![("special_bonus_shard".to_owned(), Bonus::Add(vec![20_000]))]
            ))
        );
        assert_eq!(
            value("plain_zero_without_facet").map(|v| v.levels),
            Some(vec![0])
        );
    }

    /// A patch that brings a key, a flag or a bonus this tool does not know fails the import.
    #[test]
    fn an_unknown_key_flag_or_bonus_is_refused() {
        assert!(ability(r#""AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_POINT""#).is_ok());
        assert!(ability(r#""AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_VECTOR_TARGETING""#).is_ok());
        assert!(ability(r#""AbilityUnitTargetType" "DOTA_UNIT_TARGET_TREE""#).is_ok());
        let refused = [
            r#""AbilityFlavour" "1""#,
            r#""AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_BOGUS_FLAG""#,
            r#""AbilityUnitTargetType" "DOTA_UNIT_TARGET_BOGUS_TYPE""#,
            r#""AbilityValues" { "range" { "value" "300" "RequiresFacet" "x" } }"#,
            r#""AbilityValues" { "range" { "value" "300" "special_bonus_facet_live" "+1" } }"#,
            r#""AbilityValues" { "range" { "value" "300" "special_bonus_x" "1e3" } }"#,
            r#""AbilityCooldown" "5" "AbilityValues" { "AbilityCooldown" "5" }"#,
            r#""AbilityValues" { "x\", \"" "5" }"#,
            r#""AbilityValues" { "range" { "value" "1" "special_bonus_}{" "+1" } }"#,
        ];
        for body in refused {
            assert!(ability(body).is_err(), "{body}");
        }
    }
}
