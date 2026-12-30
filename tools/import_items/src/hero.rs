//! One hero's script, over `npc_dota_hero_base`'s defaults, read into what DotaOSS keeps of it:
//! its body's numbers, its abilities and its talents.

use heatel::keyvalues::Kv;

use crate::ability::{self, Ability};
use crate::coverage::{self, Fate, Policy, Reason};
use crate::dec::{self, Milli};
use crate::install::HeroSource;
use crate::name;
use crate::value_policy;

/// What DotaOSS keeps of one hero.
#[derive(Clone, Debug, PartialEq)]
pub struct Hero {
    pub key: String,
    /// `AttributePrimary` without its `DOTA_ATTRIBUTE_` prefix.
    pub primary: &'static str,
    /// Each body number by its script key, in thousandths: see [`NUMBERS`].
    pub numbers: Vec<(&'static str, Milli)>,
    /// `BaseAttackSpeed` if set on the hero or base hero, else `100` (in thousandths).
    pub base_attack_speed: Milli,
    pub melee: bool,
    pub small_hull: bool,
    /// `AttackRangeBuffer` (extra attack-motion buffer over the default), when set.
    pub attack_range_buffer: i32,
    /// `Role` / `Rolelevels` pairs `(HeroRole variant name, level 1..=3)`.
    pub roles: Vec<(&'static str, u8)>,
    /// `MovementSpeedActivityModifiers` pairs `(modifier_name, min_speed)`, sorted by threshold.
    pub move_speed_modifiers: Vec<(String, i32)>,
    /// The abilities of the slots `Ability1` to `Ability9`, in slot order, plus castable
    /// unslotted summon abilities that carry a wire `AbilityId`.
    pub abilities: Vec<Ability>,
    /// Data-only unslotted summon/portal abilities emitted as `AbilityData` + `*_V` constants
    /// without entering `HeroData.abilities` or requiring a wire `AbilityId`.
    pub data_abilities: Vec<Ability>,
    /// Every key the script lists in its `Ability1` to `Ability24` slots, in slot order: the
    /// abilities, Dota's empty `generic_hidden` fillers and the talents in script order.
    pub slots: Vec<String>,
    /// The talents in DotaOSS's slot order: each tier's left talent (the odd `AbilityN`) first.
    pub talents: Vec<String>,
    /// The generic talents' own blocks, from `npc_abilities.txt`.
    pub shared_talents: Vec<Ability>,
}

/// The body numbers read, each from the hero or else the base hero.
pub const NUMBERS: [&str; 23] = [
    "AttributeBaseStrength",
    "AttributeStrengthGain",
    "AttributeBaseAgility",
    "AttributeAgilityGain",
    "AttributeBaseIntelligence",
    "AttributeIntelligenceGain",
    "ArmorPhysical",
    "MagicalResistance",
    "AttackDamageMin",
    "AttackDamageMax",
    "AttackRate",
    "AttackAnimationPoint",
    "AttackRange",
    "AttackAcquisitionRange",
    "ProjectileSpeed",
    "StatusHealth",
    "StatusHealthRegen",
    "StatusMana",
    "StatusManaRegen",
    "MovementSpeed",
    "MovementTurnRate",
    "VisionDaytimeRange",
    "VisionNighttimeRange",
];

/// The `AttributePrimary`s DotaOSS models (`ALL` = Universal).
const PRIMARIES: [&str; 4] = ["AGILITY", "ALL", "INTELLECT", "STRENGTH"];

/// The 8 Valve hero `Role` names (`npc_heroes.txt`).
const ROLES: [&str; 8] = [
    "Carry",
    "Disabler",
    "Durable",
    "Escape",
    "Initiator",
    "Nuker",
    "Pusher",
    "Support",
];

/// Default first talent slot (`Ability10`) when `AbilityTalentStart` is omitted, and highest
/// numbered ability/talent slot a hero script carries (`Ability24`).
pub(super) const DEFAULT_TALENT_START: u32 = 10;
pub(super) const MAX_SLOT: u32 = 24;

/// The hero whose keys every hero falls back on.
const BASE_HERO: &str = "npc_dota_hero_base";

/// What fills a slot Dota keeps empty.
const EMPTY_SLOT: &str = "generic_hidden";

/// Every key of a hero's block but its ability slots: read here or by [`NUMBERS`], or left out and why.
pub const POLICY: Policy = Policy {
    table: "hero",
    keys: &[
        ("AbilityDefinitions", Fate::Read),
        ("AbilityTalentStart", Fate::Read),
        ("AttackCapabilities", Fate::Read),
        ("AttributePrimary", Fate::Read),
        ("BaseAttackSpeed", Fate::Read),
        ("Facets", Fate::Read),
        ("HeroID", Fate::Read),
        ("AttributeBaseStrength", Fate::Read),
        ("AttributeStrengthGain", Fate::Read),
        ("AttributeBaseAgility", Fate::Read),
        ("AttributeAgilityGain", Fate::Read),
        ("AttributeBaseIntelligence", Fate::Read),
        ("AttributeIntelligenceGain", Fate::Read),
        ("ArmorPhysical", Fate::Read),
        ("MagicalResistance", Fate::Read),
        ("AttackDamageMin", Fate::Read),
        ("AttackDamageMax", Fate::Read),
        ("AttackRate", Fate::Read),
        ("AttackAnimationPoint", Fate::Read),
        ("AttackRange", Fate::Read),
        ("AttackAcquisitionRange", Fate::Read),
        ("ProjectileSpeed", Fate::Read),
        ("StatusHealth", Fate::Read),
        ("StatusHealthRegen", Fate::Read),
        ("StatusMana", Fate::Read),
        ("StatusManaRegen", Fate::Read),
        ("MovementSpeed", Fate::Read),
        ("MovementTurnRate", Fate::Read),
        ("VisionDaytimeRange", Fate::Read),
        ("VisionNighttimeRange", Fate::Read),
        ("ARDMDisabled", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "AbilityDraftAbilities",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("AbilityLayout", Fate::LeftOut(Reason::Presentation)),
        ("AbilityPreview", Fate::LeftOut(Reason::Presentation)),
        ("Adjectives", Fate::LeftOut(Reason::Presentation)),
        ("AlternateLoadoutScale", Fate::LeftOut(Reason::Presentation)),
        ("AttackDamageType", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "AttackRangeActivityModifiers",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("AttackRangeBuffer", Fate::Read),
        (
            "AttackSpeedActivityModifiers",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("BanSound", Fate::LeftOut(Reason::Presentation)),
        ("Bot", Fate::LeftOut(Reason::Presentation)),
        ("BotForceSelection", Fate::LeftOut(Reason::Presentation)),
        ("BotImplemented", Fate::LeftOut(Reason::Presentation)),
        ("BoundsHullName", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("CMEnabled", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("CombatClassAttack", Fate::LeftOut(Reason::Presentation)),
        ("CombatClassDefend", Fate::LeftOut(Reason::Presentation)),
        ("Complexity", Fate::LeftOut(Reason::Presentation)),
        (
            "DirectKeybindAbilities",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("Enabled", Fate::LeftOut(Reason::ModelledElsewhere)),
        (
            "ExperimentalEnabled",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("GameSoundsFile", Fate::LeftOut(Reason::Presentation)),
        ("GibTintColor", Fate::LeftOut(Reason::Presentation)),
        ("GibType", Fate::LeftOut(Reason::Presentation)),
        ("HasAggressiveStance", Fate::LeftOut(Reason::Presentation)),
        ("HealthBarOffset", Fate::LeftOut(Reason::Presentation)),
        ("HeroGlowColor", Fate::LeftOut(Reason::Presentation)),
        ("HeroOrderID", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("HeroPool1", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("HeroPool2", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("HeroSelectSoundEffect", Fate::LeftOut(Reason::Presentation)),
        ("HeroUnlockOrder", Fate::LeftOut(Reason::Presentation)),
        ("IdleExpression", Fate::LeftOut(Reason::Presentation)),
        ("IdleSoundLoop", Fate::LeftOut(Reason::Presentation)),
        ("ItemSlots", Fate::LeftOut(Reason::Presentation)),
        ("LastHitChallengeRival", Fate::LeftOut(Reason::Presentation)),
        ("Legs", Fate::LeftOut(Reason::Presentation)),
        ("LoadoutScale", Fate::LeftOut(Reason::Presentation)),
        (
            "MaxModelScaleMultiplier",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("Model", Fate::LeftOut(Reason::Presentation)),
        ("Model1", Fate::LeftOut(Reason::Presentation)),
        ("Model2", Fate::LeftOut(Reason::Presentation)),
        ("Model3", Fate::LeftOut(Reason::Presentation)),
        ("ModelScale", Fate::LeftOut(Reason::Presentation)),
        (
            "MovementCapabilities",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("MovementSpeedActivityModifiers", Fate::Read),
        ("NameAliases", Fate::LeftOut(Reason::Presentation)),
        ("NewHero", Fate::LeftOut(Reason::Presentation)),
        ("NoCombine", Fate::LeftOut(Reason::Presentation)),
        ("Persona", Fate::LeftOut(Reason::Presentation)),
        ("PickSound", Fate::LeftOut(Reason::Presentation)),
        ("Press", Fate::LeftOut(Reason::Presentation)),
        ("ProjectileModel", Fate::LeftOut(Reason::Presentation)),
        ("RandomEnabled", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("RareIdleExpression", Fate::LeftOut(Reason::Presentation)),
        ("ReleaseTimestamp", Fate::LeftOut(Reason::Presentation)),
        ("RenderablePortrait", Fate::LeftOut(Reason::Presentation)),
        ("RingRadius", Fate::LeftOut(Reason::Presentation)),
        ("Role", Fate::Read),
        ("Rolelevels", Fate::Read),
        (
            "ShowcasePlayIdleExpression",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("SimilarHeroes", Fate::LeftOut(Reason::Presentation)),
        ("SoundSet", Fate::LeftOut(Reason::Presentation)),
        ("SpectatorLoadoutScale", Fate::LeftOut(Reason::Presentation)),
        ("Team", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("TeamName", Fate::LeftOut(Reason::Presentation)),
        (
            "TransformedLoadoutScale",
            Fate::LeftOut(Reason::Presentation),
        ),
        // Verified live on Dota 7.42a build 7029 via vscript_oracle: `npc_dota_hero_lion`
        // carries a stray `TurnRate = 0.8` key in `npc_heroes.txt`, but Lion's 180° yaw trace
        // matches Axe's base `MovementTurnRate = 0.6` bit-for-bit (`21.60°/tick`); the engine
        // ignores `TurnRate`.
        ("TurnRate", Fate::LeftOut(Reason::Retired)),
        ("UnitRelationshipClass", Fate::LeftOut(Reason::Presentation)),
        ("VersusScale", Fate::LeftOut(Reason::Presentation)),
        ("VoiceFile", Fate::LeftOut(Reason::Presentation)),
        ("animation_transitions", Fate::LeftOut(Reason::Presentation)),
        (
            "new_player_enable",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("particle_folder", Fate::LeftOut(Reason::Presentation)),
        ("party_hat_effects", Fate::LeftOut(Reason::Presentation)),
        ("precache", Fate::LeftOut(Reason::Presentation)),
        ("showcase_attachments", Fate::LeftOut(Reason::Presentation)),
        ("workshop_guide_name", Fate::LeftOut(Reason::Presentation)),
    ],
};

/// The key `name` of the base hero, admitted as the base hero's when it stands there.
fn from_base<'a>(base: &'a Kv, name: &str) -> Result<Option<&'a Kv>, String> {
    let found = base.get(name);
    if found.is_some() {
        coverage::admit(&POLICY, BASE_HERO, name)?;
    }
    Ok(found)
}

/// The abilities a hero's units carry that no slot of the hero names: its summons' own.
pub(crate) fn unslotted_abilities(hero: &str) -> &'static [&'static str] {
    match hero {
        "npc_dota_hero_lycan" => &[
            "lycan_summon_wolves_hightail",
            "lycan_summon_wolves_critical_strike",
            "lycan_summon_wolves_invisibility",
        ],
        "npc_dota_hero_invoker" => &["forged_spirit_melting_strike"],
        "npc_dota_hero_chen" => &["chen_anoint", "chen_martyrdom"],
        "npc_dota_hero_lone_druid" => &["lone_druid_spirit_bear_fetch"],
        "npc_dota_hero_brewmaster" => &[
            "brewmaster_earth_hurl_boulder",
            "brewmaster_earth_pulverize",
            "brewmaster_earth_spell_immunity",
            "brewmaster_storm_dispel_magic",
            "brewmaster_storm_cyclone",
            "brewmaster_storm_wind_walk",
            "brewmaster_fire_pull",
            "brewmaster_fire_permanent_immolation",
            "brewmaster_fire_phase",
            "brewmaster_primal_split_cancel",
        ],
        "npc_dota_hero_bex" => &["bex_tendril_strike"],
        _ => &[],
    }
}

/// Passive or internal summon/portal sub-abilities imported as `AbilityData` + `*_V` data
/// constants without registering a wire `AbilityId` in `HeroData.abilities`.
pub(crate) fn data_only_abilities(hero: &str) -> &'static [&'static str] {
    match hero {
        "npc_dota_hero_warlock" => &[
            "warlock_golem_permanent_immolation",
            "warlock_golem_flaming_fists",
            "warlock_imp_explode",
        ],
        "npc_dota_hero_broodmother" => &["broodmother_poison_sting", "broodmother_spawn_spiderite"],
        "npc_dota_hero_beastmaster" => &[
            "beastmaster_thunderhide_drum",
            "special_bonus_unique_beastmaster_5",
            "special_bonus_unique_beastmaster_6",
        ],
        "npc_dota_hero_abyssal_underlord" => &["abyssal_underlord_portal_warp"],
        _ => &[],
    }
}

/// Reads the hero `key` of `source`.
pub fn read(source: &HeroSource, key: &str) -> Result<Hero, String> {
    let fail = failing(key);
    let hero = source.hero(key).ok_or_else(|| fail("not read".into()))?;
    let base = source.base();
    check_keys(hero, key)?;
    let talent_start = talent_start_of(hero).map_err(fail)?;
    let numbers = numbers_of(hero, base).map_err(fail)?;
    let base_attack_speed = base_attack_speed_of(hero, base).map_err(fail)?;
    let primary = primary_of(hero, base).map_err(fail)?;
    let melee = match inherited_text(hero, base, "AttackCapabilities").map_err(fail)? {
        "DOTA_UNIT_CAP_MELEE_ATTACK" => true,
        "DOTA_UNIT_CAP_RANGED_ATTACK" => false,
        other => return Err(fail(format!("AttackCapabilities {other:?}"))),
    };
    let small_hull = match hero.get("BoundsHullName") {
        None => false,
        Some(Kv::Text(raw)) => match raw.trim() {
            "DOTA_HULL_SIZE_HERO" => false,
            "DOTA_HULL_SIZE_SMALL" => true,
            other => return Err(fail(format!("BoundsHullName {other:?}"))),
        },
        Some(Kv::Block(_)) => return Err(fail("BoundsHullName is a block".into())),
    };
    let attack_range_buffer = attack_range_buffer_of(hero).map_err(fail)?;
    let roles = roles_of(hero).map_err(fail)?;
    let move_speed_modifiers = move_speed_modifiers_of(hero).map_err(fail)?;
    let dropped = dropped_facets(hero).map_err(fail)?;
    let mut abilities = slotted_abilities(hero, key, talent_start, &dropped)?;
    abilities.extend(named_ability_reads(
        source,
        hero,
        key,
        unslotted_abilities(key),
        &dropped,
    )?);
    let mut data_abilities =
        named_ability_reads(source, hero, key, data_only_abilities(key), &dropped)?;
    let talents = talents_of(hero, key, talent_start)?;
    for ability in abilities.iter_mut().chain(&mut data_abilities) {
        value_policy::leave_out_inert(ability, &talents)?;
    }
    let slots = slot_names(hero, key)?;
    let shared_talents = talents
        .iter()
        .filter_map(|talent| source.shared_ability(talent).map(|block| (talent, block)))
        .map(|(talent, block)| ability::read(talent, block, &[]))
        .collect::<Result<_, _>>()?;
    Ok(Hero {
        key: key.to_owned(),
        primary,
        numbers,
        base_attack_speed,
        melee,
        small_hull,
        attack_range_buffer,
        roles,
        move_speed_modifiers,
        abilities,
        data_abilities,
        slots,
        talents,
        shared_talents,
    })
}

/// Parses `AttackRangeBuffer` as a whole non-negative integer (0 when absent).
fn attack_range_buffer_of(hero: &Kv) -> Result<i32, String> {
    match hero.get("AttackRangeBuffer") {
        None => Ok(0),
        Some(Kv::Text(raw)) if raw.trim().is_empty() => Ok(0),
        Some(Kv::Text(raw)) => {
            let v = dec::whole(raw.trim()).map_err(|e| format!("AttackRangeBuffer: {e}"))?;
            i32::try_from(v)
                .ok()
                .filter(|&n| n >= 0)
                .ok_or_else(|| format!("AttackRangeBuffer out of range: {raw:?}"))
        }
        Some(Kv::Block(_)) => Err("AttackRangeBuffer is a block".into()),
    }
}

/// Parses comma-separated `Role` and `Rolelevels` into `(HeroRole variant, level 1..=3)` pairs.
fn roles_of(hero: &Kv) -> Result<Vec<(&'static str, u8)>, String> {
    let role_text = match hero.get("Role") {
        None => None,
        Some(Kv::Text(raw)) if raw.trim().is_empty() => None,
        Some(Kv::Text(raw)) => Some(raw.trim()),
        Some(Kv::Block(_)) => return Err("Role is a block".into()),
    };
    let level_text = match hero.get("Rolelevels") {
        None => None,
        Some(Kv::Text(raw)) if raw.trim().is_empty() => None,
        Some(Kv::Text(raw)) => Some(raw.trim()),
        Some(Kv::Block(_)) => return Err("Rolelevels is a block".into()),
    };
    match (role_text, level_text) {
        (None, None) => Ok(Vec::new()),
        (Some(_), None) | (None, Some(_)) => {
            Err("Role and Rolelevels must both be present or both absent".into())
        }
        (Some(roles_raw), Some(levels_raw)) => {
            let roles: Vec<&'static str> = roles_raw
                .split(',')
                .map(|part| {
                    let trimmed = part.trim();
                    ROLES
                        .iter()
                        .copied()
                        .find(|&known| known == trimmed)
                        .ok_or_else(|| format!("unknown Role {trimmed:?}"))
                })
                .collect::<Result<_, _>>()?;
            let levels: Vec<u8> = levels_raw
                .split(',')
                .map(|part| {
                    let trimmed = part.trim();
                    let v = trimmed
                        .parse::<u8>()
                        .map_err(|_| format!("invalid Rolelevels entry {trimmed:?}"))?;
                    if !(1..=3).contains(&v) {
                        return Err(format!("Rolelevels entry {v} out of range 1..=3"));
                    }
                    Ok(v)
                })
                .collect::<Result<_, _>>()?;
            if roles.len() != levels.len() {
                return Err(format!(
                    "Role ({}) and Rolelevels ({}) counts differ",
                    roles.len(),
                    levels.len()
                ));
            }
            Ok(roles.into_iter().zip(levels).collect())
        }
    }
}

/// Parses a `MovementSpeedActivityModifiers` block into `(modifier_name, min_speed)` pairs sorted
/// by ascending speed threshold.
pub(crate) fn move_speed_modifiers_of(block: &Kv) -> Result<Vec<(String, i32)>, String> {
    let Some(entry) = block.get("MovementSpeedActivityModifiers") else {
        return Ok(Vec::new());
    };
    let Some(pairs) = entry.block() else {
        return Err("MovementSpeedActivityModifiers is not a block".into());
    };
    let mut rows = Vec::with_capacity(pairs.len());
    for (name, value) in pairs {
        let Kv::Text(raw) = value else {
            return Err(format!("MovementSpeedActivityModifiers.{name} is a block"));
        };
        let speed = dec::whole(raw.trim())
            .map_err(|e| format!("MovementSpeedActivityModifiers.{name}: {e}"))?;
        let speed = i32::try_from(speed)
            .map_err(|_| format!("MovementSpeedActivityModifiers.{name} out of i32 range"))?;
        rows.push((name.clone(), speed));
    }
    rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    Ok(rows)
}

/// Prefixes an error with the hero it is about.
fn failing(key: &str) -> impl Fn(String) -> String + Copy {
    move |why| format!("{key}: {why}")
}

/// Admits every key of the hero but its ability slots to [`POLICY`], refusing unknown ones.
fn check_keys(hero: &Kv, key: &str) -> Result<(), String> {
    for (name, _) in hero
        .block()
        .ok_or_else(|| failing(key)("no block".into()))?
    {
        let slot = name
            .strip_prefix("Ability")
            .and_then(|n| n.parse::<u32>().ok());
        // Invoker's script ends with an empty `Ability25`: a slot past the last one names nothing.
        let empty_trailing_slot = slot.is_some_and(|n| n > MAX_SLOT)
            && matches!(hero.get(name), Some(Kv::Text(text)) if text.trim().is_empty());
        if !(slot.is_some_and(|n| (1..=MAX_SLOT).contains(&n)) || empty_trailing_slot) {
            coverage::admit(&POLICY, key, name)?;
        }
    }
    Ok(())
}

/// The first of the eight talent slots. Errors lack the hero's key.
fn talent_start_of(hero: &Kv) -> Result<u32, String> {
    match hero.get("AbilityTalentStart") {
        None => Ok(DEFAULT_TALENT_START),
        Some(Kv::Text(raw)) => {
            let parsed = dec::whole(raw.trim()).map_err(|e| format!("AbilityTalentStart: {e}"))?;
            u32::try_from(parsed)
                .ok()
                .filter(|&n| (DEFAULT_TALENT_START..=MAX_SLOT - 7).contains(&n))
                .ok_or_else(|| format!("AbilityTalentStart {raw:?}"))
        }
        Some(Kv::Block(_)) => Err("AbilityTalentStart is a block".into()),
    }
}

/// The text of `name` on the hero, else on the base hero. Errors lack the hero's key.
fn inherited_text<'a>(hero: &'a Kv, base: &'a Kv, name: &str) -> Result<&'a str, String> {
    match hero
        .get(name)
        .map_or_else(|| from_base(base, name), |own| Ok(Some(own)))?
    {
        Some(Kv::Text(text)) => Ok(text.trim()),
        Some(Kv::Block(_)) => Err(format!("{name} is a block")),
        None => Err(format!("no {name}, nor in the base hero")),
    }
}

/// Each of the [`NUMBERS`] of the hero. Errors lack the hero's key.
fn numbers_of(hero: &Kv, base: &Kv) -> Result<Vec<(&'static str, Milli)>, String> {
    NUMBERS
        .iter()
        .map(|name| {
            let number = dec::milli(inherited_text(hero, base, name)?)
                .map_err(|e| format!("{name}: {e}"))?;
            Ok((*name, number))
        })
        .collect()
}

/// Errors lack the hero's key.
fn base_attack_speed_of(hero: &Kv, base: &Kv) -> Result<Milli, String> {
    match hero
        .get("BaseAttackSpeed")
        .map_or_else(|| from_base(base, "BaseAttackSpeed"), |own| Ok(Some(own)))?
    {
        Some(Kv::Text(raw)) => dec::milli(raw.trim()).map_err(|e| format!("BaseAttackSpeed: {e}")),
        Some(Kv::Block(_)) => Err("BaseAttackSpeed is a block".into()),
        None => Ok(100_000),
    }
}

/// `AttributePrimary` without its prefix. Errors lack the hero's key.
fn primary_of(hero: &Kv, base: &Kv) -> Result<&'static str, String> {
    let primary = inherited_text(hero, base, "AttributePrimary")?;
    PRIMARIES
        .iter()
        .find(|p| primary.strip_prefix("DOTA_ATTRIBUTE_") == Some(**p))
        .copied()
        .ok_or_else(|| format!("AttributePrimary {primary:?}"))
}

/// What the slot `n` names goes into the table as it is: a name, or the import fails.
fn slot_name(hero: &Kv, key: &str, n: u32) -> Result<Option<String>, String> {
    match hero.get(&format!("Ability{n}")) {
        Some(Kv::Text(text)) if !text.trim().is_empty() => name::checked(text.trim())
            .map(|name| Some(name.to_owned()))
            .map_err(|e| failing(key)(format!("Ability{n}: {e}"))),
        _ => Ok(None),
    }
}

/// Every key of the slots `Ability1` to `Ability24`, in slot order, the empty ones left out: the
/// list Dota builds the hero's ability slots from, `generic_hidden` fillers and talents among them.
fn slot_names(hero: &Kv, key: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for n in 1..=MAX_SLOT {
        names.extend(slot_name(hero, key, n)?);
    }
    Ok(names)
}

/// The abilities of the slots outside the talents, in slot order.
fn slotted_abilities(
    hero: &Kv,
    key: &str,
    talent_start: u32,
    dropped: &[String],
) -> Result<Vec<Ability>, String> {
    let definitions = hero.get("AbilityDefinitions");
    let mut abilities = Vec::new();
    for n in (1..talent_start).chain((talent_start + 8)..=MAX_SLOT) {
        let Some(name) = slot_name(hero, key, n)?.filter(|name| name != EMPTY_SLOT) else {
            continue;
        };
        let block = definitions
            .and_then(|defs| defs.get(&name))
            .ok_or_else(|| failing(key)(format!("{name} has no AbilityDefinitions block")))?;
        abilities.push(ability::read(&name, block, dropped)?);
    }
    Ok(abilities)
}

/// Reads a named list of unslotted abilities from the hero's `AbilityDefinitions` or shared
/// `npc_abilities.txt`.
fn named_ability_reads(
    source: &HeroSource,
    hero: &Kv,
    key: &str,
    names: &[&str],
    dropped: &[String],
) -> Result<Vec<Ability>, String> {
    let definitions = hero.get("AbilityDefinitions");
    let mut abilities = Vec::new();
    for &name in names {
        let block = definitions
            .and_then(|defs| defs.get(name))
            .or_else(|| source.shared_ability(name))
            .ok_or_else(|| failing(key)(format!("{name} has no ability definition")))?;
        abilities.push(ability::read(name, block, dropped)?);
    }
    Ok(abilities)
}

/// The eight talents in DotaOSS's slot order: see [`Hero::talents`].
fn talents_of(hero: &Kv, key: &str, talent_start: u32) -> Result<Vec<String>, String> {
    let mut talents = Vec::new();
    for tier in 0..4 {
        for side in [1, 0] {
            let n = talent_start + 2 * tier + side;
            talents.push(
                slot_name(hero, key, n)?
                    .ok_or_else(|| failing(key)(format!("no talent in Ability{n}")))?,
            );
        }
    }
    Ok(talents)
}

/// The facets the hero marks `Deprecated` (plus any orphaned `special_bonus_facet_*` keys in
/// `AbilityDefinitions` whose facet block was already removed from `Facets`): DotaOSS plays none,
/// and a bonus of one of these is left out. A live facet in `Facets` fails the import.
fn dropped_facets(hero: &Kv) -> Result<Vec<String>, String> {
    let mut dropped = Vec::new();
    let facet_entries = match hero.get("Facets") {
        Some(facets) => facets.block().ok_or("Facets is no block")?,
        None => &[],
    };
    for (name, facet) in facet_entries {
        match facet.get("Deprecated") {
            Some(Kv::Text(flag))
                if flag.trim().eq_ignore_ascii_case("true") || flag.trim() == "1" =>
            {
                dropped.push(name::checked(name)?.to_owned());
            }
            _ => return Err(format!("the live facet {name:?}: DotaOSS plays no facet")),
        }
    }
    if let Some(defs) = hero.get("AbilityDefinitions").and_then(Kv::block) {
        for (_, ab_block) in defs {
            let Some(vals) = ab_block.get("AbilityValues").and_then(Kv::block) else {
                continue;
            };
            for (_, val) in vals {
                let Some(inner) = val.block() else {
                    continue;
                };
                for (ik, _) in inner {
                    if let Some(facet) = ik.strip_prefix("special_bonus_facet_")
                        && !facet_entries.iter().any(|(fname, _)| fname == facet)
                        && !dropped.iter().any(|d| d == facet)
                    {
                        dropped.push(name::checked(facet)?.to_owned());
                    }
                }
            }
        }
    }
    Ok(dropped)
}

#[cfg(test)]
mod tests {
    use crate::install::HeroSource;

    /// A slot that names anything but a name is refused, saying which slot: it would go into
    /// the generated table as it is.
    #[test]
    fn a_slot_naming_no_name_is_refused() {
        let numbers: String = super::NUMBERS
            .iter()
            .map(|key| format!("\"{key}\" \"1\" "))
            .collect();
        let base = format!(
            r#""DOTAHeroes" {{ "npc_dota_hero_base" {{ {numbers} "AttributePrimary" "DOTA_ATTRIBUTE_STRENGTH" "AttackCapabilities" "DOTA_UNIT_CAP_MELEE_ATTACK" }} }}"#
        );
        let hero = r#""DOTAHeroes" { "npc_dota_hero_x" { "Ability1" "x\"}; panic!(); {\"" } }"#;
        let abilities = r#""DOTAAbilities" { }"#;
        let source = HeroSource::new(
            "fixture".into(),
            &base,
            &[("npc_dota_hero_x", hero)],
            abilities,
        )
        .expect("parses");
        let refused = super::read(&source, "npc_dota_hero_x").expect_err("a hostile slot");
        assert!(refused.contains("Ability1: "), "{refused}");
        assert!(refused.contains("a name is ASCII letters"), "{refused}");
    }

    /// Heroes with `AbilityTalentStart` > 10, extra ability slots after the talents,
    /// `"Deprecated" "True"` facets, orphaned facet bonuses, and cosmetic keys like `"Press"`
    /// read cleanly.
    #[test]
    fn custom_talent_start_extra_slots_and_case_insensitive_deprecated_facets_are_read() {
        let numbers: String = super::NUMBERS
            .iter()
            .map(|key| format!("\"{key}\" \"1\" "))
            .collect();
        let base = format!(
            r#""DOTAHeroes" {{ "npc_dota_hero_base" {{ {numbers} "AttributePrimary" "DOTA_ATTRIBUTE_STRENGTH" "AttackCapabilities" "DOTA_UNIT_CAP_MELEE_ATTACK" }} }}"#
        );
        let hero = r#""DOTAHeroes" {
            "npc_dota_hero_x" {
                "HeroID" "1"
                "Press" "1"
                "AbilityTalentStart" "11"
                "Ability1" "x_one"
                "Ability10" "x_ten"
                "Ability11" "special_bonus_unique_x_1"
                "Ability12" "special_bonus_unique_x_2"
                "Ability13" "special_bonus_unique_x_3"
                "Ability14" "special_bonus_unique_x_4"
                "Ability15" "special_bonus_unique_x_5"
                "Ability16" "special_bonus_unique_x_6"
                "Ability17" "special_bonus_unique_x_7"
                "Ability18" "special_bonus_unique_x_8"
                "Ability19" "x_after"
                "Facets" {
                    "x_facet_old" { "Deprecated" "True" }
                }
                "AbilityDefinitions" {
                    "x_one" {
                        "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_NO_TARGET"
                        "AbilityValues" {
                            "damage" {
                                "value" "100"
                                "special_bonus_facet_x_facet_old" "+50"
                                "special_bonus_facet_x_orphan" "+25"
                            }
                        }
                    }
                    "x_ten" { "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_PASSIVE" }
                    "x_after" { "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_PASSIVE" }
                }
            }
        }"#;
        let abilities = r#""DOTAAbilities" { }"#;
        let source = HeroSource::new(
            "fixture".into(),
            &base,
            &[("npc_dota_hero_x", hero)],
            abilities,
        )
        .expect("parses");
        let parsed = super::read(&source, "npc_dota_hero_x").expect("reads hero");
        let ab_keys: Vec<&str> = parsed.abilities.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(ab_keys, vec!["x_one", "x_ten", "x_after"]);
        assert_eq!(parsed.talents.len(), 8);
        assert_eq!(parsed.talents[0], "special_bonus_unique_x_2");
        assert_eq!(parsed.talents[1], "special_bonus_unique_x_1");
    }

    /// Dota seats a hero's abilities in the order its script lists them: an empty `generic_hidden`
    /// slot holds its place, a slot the script leaves out or leaves blank takes none, and the
    /// talents stand where the script puts them, whatever `AbilityTalentStart` is.
    #[test]
    fn slot_list_keeps_fillers_and_talents_in_script_order_and_skips_blank_and_missing_slots() {
        let numbers: String = super::NUMBERS
            .iter()
            .map(|key| format!("\"{key}\" \"1\" "))
            .collect();
        let base = format!(
            r#""DOTAHeroes" {{ "npc_dota_hero_base" {{ {numbers} "AttributePrimary" "DOTA_ATTRIBUTE_STRENGTH" "AttackCapabilities" "DOTA_UNIT_CAP_MELEE_ATTACK" }} }}"#
        );
        let hero = r#""DOTAHeroes" {
            "npc_dota_hero_x" {
                "HeroID" "1"
                "Ability1" "x_one"
                "Ability2" "generic_hidden"
                "Ability3" "generic_hidden"
                "Ability4" "x_four"
                "Ability5" ""
                "Ability10" "special_bonus_unique_x_1"
                "Ability11" "special_bonus_unique_x_2"
                "Ability12" "special_bonus_unique_x_3"
                "Ability13" "special_bonus_unique_x_4"
                "Ability14" "special_bonus_unique_x_5"
                "Ability15" "special_bonus_unique_x_6"
                "Ability16" "special_bonus_unique_x_7"
                "Ability17" "special_bonus_unique_x_8"
                "Ability18" "x_after"
                "AbilityDefinitions" {
                    "x_one" { "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_PASSIVE" }
                    "x_four" { "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_PASSIVE" }
                    "x_after" { "AbilityBehavior" "DOTA_ABILITY_BEHAVIOR_PASSIVE" }
                }
            }
        }"#;
        let abilities = r#""DOTAAbilities" { }"#;
        let source = HeroSource::new(
            "fixture".into(),
            &base,
            &[("npc_dota_hero_x", hero)],
            abilities,
        )
        .expect("parses");
        let parsed = super::read(&source, "npc_dota_hero_x").expect("reads hero");
        assert_eq!(
            parsed.slots,
            [
                "x_one",
                "generic_hidden",
                "generic_hidden",
                "x_four",
                "special_bonus_unique_x_1",
                "special_bonus_unique_x_2",
                "special_bonus_unique_x_3",
                "special_bonus_unique_x_4",
                "special_bonus_unique_x_5",
                "special_bonus_unique_x_6",
                "special_bonus_unique_x_7",
                "special_bonus_unique_x_8",
                "x_after",
            ]
        );
    }
}
