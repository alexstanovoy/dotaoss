//! One hero's script, over `npc_dota_hero_base`'s defaults, read into what bota keeps of it:
//! its body's numbers, its abilities and its talents.

use heatel::keyvalues::Kv;

use crate::ability::{self, Ability};
use crate::coverage::{self, Fate, Policy, Reason};
use crate::dec::{self, Milli};
use crate::install::HeroSource;
use crate::name;

/// What bota keeps of one hero.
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
    /// The abilities of the slots `Ability1` to `Ability9`, in slot order.
    pub abilities: Vec<Ability>,
    /// The talents in bota's slot order: each tier's left talent (the odd `AbilityN`) first.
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

/// The `AttributePrimary`s bota models (`ALL` = Universal).
const PRIMARIES: [&str; 4] = ["AGILITY", "ALL", "INTELLECT", "STRENGTH"];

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
        ("AttackRangeBuffer", Fate::LeftOut(Reason::Unmodelled)),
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
        (
            "MovementSpeedActivityModifiers",
            Fate::LeftOut(Reason::Presentation),
        ),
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
        ("Role", Fate::LeftOut(Reason::Presentation)),
        ("Rolelevels", Fate::LeftOut(Reason::Presentation)),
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
        ("TurnRate", Fate::LeftOut(Reason::Presentation)),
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

/// Reads the hero `key` of `source`.
pub fn read(source: &HeroSource, key: &str) -> Result<Hero, String> {
    let fail = |why: String| format!("{key}: {why}");
    let hero = source.hero(key).ok_or_else(|| fail("not read".into()))?;
    let base = source.base();
    for (name, _) in hero.block().ok_or_else(|| fail("no block".into()))? {
        let slot = name
            .strip_prefix("Ability")
            .and_then(|n| n.parse::<u32>().ok());
        if !slot.is_some_and(|n| (1..=MAX_SLOT).contains(&n)) {
            coverage::admit(&POLICY, key, name)?;
        }
    }
    let talent_start = match hero.get("AbilityTalentStart") {
        None => DEFAULT_TALENT_START,
        Some(Kv::Text(raw)) => {
            let parsed =
                dec::whole(raw.trim()).map_err(|e| fail(format!("AbilityTalentStart: {e}")))?;
            u32::try_from(parsed)
                .ok()
                .filter(|&n| (DEFAULT_TALENT_START..=MAX_SLOT - 7).contains(&n))
                .ok_or_else(|| fail(format!("AbilityTalentStart {raw:?}")))?
        }
        Some(Kv::Block(_)) => return Err(fail("AbilityTalentStart is a block".into())),
    };
    let talent_slots = talent_start..=(talent_start + 7);
    let text = |name: &str| -> Result<&str, String> {
        match hero
            .get(name)
            .map_or_else(|| from_base(base, name), |own| Ok(Some(own)))?
        {
            Some(Kv::Text(text)) => Ok(text.trim()),
            Some(Kv::Block(_)) => Err(fail(format!("{name} is a block"))),
            None => Err(fail(format!("no {name}, nor in the base hero"))),
        }
    };
    let numbers = NUMBERS
        .iter()
        .map(|name| {
            let number = dec::milli(text(name)?).map_err(|e| fail(format!("{name}: {e}")))?;
            Ok((*name, number))
        })
        .collect::<Result<_, String>>()?;
    let base_attack_speed = match hero
        .get("BaseAttackSpeed")
        .map_or_else(|| from_base(base, "BaseAttackSpeed"), |own| Ok(Some(own)))?
    {
        Some(Kv::Text(raw)) => {
            dec::milli(raw.trim()).map_err(|e| fail(format!("BaseAttackSpeed: {e}")))?
        }
        Some(Kv::Block(_)) => return Err(fail("BaseAttackSpeed is a block".into())),
        None => 100_000,
    };
    let primary = text("AttributePrimary")?;
    let primary = PRIMARIES
        .iter()
        .find(|p| primary.strip_prefix("DOTA_ATTRIBUTE_") == Some(**p))
        .copied()
        .ok_or_else(|| fail(format!("AttributePrimary {primary:?}")))?;
    let melee = match text("AttackCapabilities")? {
        "DOTA_UNIT_CAP_MELEE_ATTACK" => true,
        "DOTA_UNIT_CAP_RANGED_ATTACK" => false,
        other => return Err(fail(format!("AttackCapabilities {other:?}"))),
    };
    let dropped = dropped_facets(hero).map_err(fail)?;
    let definitions = hero.get("AbilityDefinitions");
    // What a slot names goes into the table as it is: a name, or the import fails.
    let slot = |n: u32| -> Result<Option<String>, String> {
        match hero.get(&format!("Ability{n}")) {
            Some(Kv::Text(text)) if !text.trim().is_empty() => name::checked(text.trim())
                .map(|name| Some(name.to_owned()))
                .map_err(|e| fail(format!("Ability{n}: {e}"))),
            _ => Ok(None),
        }
    };
    let mut abilities = Vec::new();
    for n in (1..talent_start).chain((talent_start + 8)..=MAX_SLOT) {
        let Some(name) = slot(n)?.filter(|name| name != EMPTY_SLOT) else {
            continue;
        };
        let block = definitions
            .and_then(|defs| defs.get(&name))
            .ok_or_else(|| fail(format!("{name} has no AbilityDefinitions block")))?;
        abilities.push(ability::read(&name, block, &dropped)?);
    }
    if key == "npc_dota_hero_lycan" {
        for name in [
            "lycan_summon_wolves_hightail",
            "lycan_summon_wolves_critical_strike",
            "lycan_summon_wolves_invisibility",
        ] {
            let block = definitions
                .and_then(|defs| defs.get(name))
                .or_else(|| source.shared_ability(name))
                .ok_or_else(|| fail(format!("{name} has no ability definition")))?;
            abilities.push(ability::read(name, block, &dropped)?);
        }
    }
    let mut talents = Vec::new();
    for tier in 0..4 {
        for side in [1, 0] {
            let n = talent_slots.start() + 2 * tier + side;
            talents.push(slot(n)?.ok_or_else(|| fail(format!("no talent in Ability{n}")))?);
        }
    }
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
        abilities,
        talents,
        shared_talents,
    })
}

/// The facets the hero marks `Deprecated` (plus any orphaned `special_bonus_facet_*` keys in
/// `AbilityDefinitions` whose facet block was already removed from `Facets`): bota plays none,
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
            _ => return Err(format!("the live facet {name:?}: bota plays no facet")),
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
}
