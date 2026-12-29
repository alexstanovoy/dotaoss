//! Permanent hero upgrades from consumed items, and the ability rules they affect.

use dotaoss_proto::{AbilityId, AbilityView, EffectId, HeroUpgrades, ItemId};

pub const SCEPTER_ITEM: ItemId = upgrade_row("item_ultimate_scepter").id;
pub const SHARD_ITEM: ItemId = upgrade_row("item_aghanims_shard").id;
const SHARD_COST: i32 = upgrade_row("item_aghanims_shard").cost;
const BLESSING_COST: i32 = upgrade_row("item_ultimate_scepter_2").cost;
const MOON_SHARD_COST: i32 = upgrade_row("item_moon_shard").cost;

pub const MOON_SHARD_ITEM: ItemId = upgrade_row("item_moon_shard").id;
/// What a unit whose seat has eaten a Moon Shard shows of it.
pub const MOON_SHARD_EFFECT: EffectId = EffectId::MOON_SHARD_CONSUMED;

/// Consumed Moon Shard permanent bonuses (from `item_moon_shard` VPK values).
pub const MOON_SHARD_CONSUMED_AS: i32 = upgrade_val("item_moon_shard", "consumed_bonus");
pub const MOON_SHARD_CONSUMED_NIGHT_VISION: i32 =
    upgrade_val("item_moon_shard", "consumed_bonus_night_vision");

const fn upgrade_val(item_key: &str, val_key: &str) -> i32 {
    let row = upgrade_row(item_key);
    let mut i = 0;
    while i < row.values.len() {
        if crate::item_data::str_eq(row.values[i].0, val_key) {
            return row.values[i].1[0].int();
        }
        i += 1;
    }
    panic!("missing upgrade value")
}

const fn upgrade_row(key: &str) -> &'static crate::ItemDef {
    let mut index = 0;
    while index < crate::data::ITEM_ROWS.len() {
        let row = &crate::data::ITEM_ROWS[index];
        if crate::item_data::str_eq(row.key, key) {
            return row;
        }
        index += 1;
    }
    panic!("missing upgrade row")
}

pub const fn consumed_upgrade_value(upgrades: HeroUpgrades) -> i32 {
    let shard = if upgrades.shard { SHARD_COST } else { 0 };
    let scepter = if upgrades.scepter_blessing {
        BLESSING_COST
    } else {
        0
    };
    let moon_shard = if upgrades.moon_shard {
        MOON_SHARD_COST
    } else {
        0
    };
    shard + scepter + moon_shard
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroUpgrade {
    Shard,
    Scepter,
    MoonShard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeOn {
    Purchase,
    Assemble,
    RecipePart,
    Use,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermanentItem {
    pub upgrade: HeroUpgrade,
    pub on: UpgradeOn,
}

impl HeroUpgrade {
    pub const fn held(self, upgrades: HeroUpgrades) -> bool {
        match self {
            Self::Shard => upgrades.shard,
            Self::Scepter => upgrades.scepter_blessing,
            Self::MoonShard => upgrades.moon_shard,
        }
    }

    /// Whether a hero that already holds this upgrade is refused another item granting it, to buy
    /// or to use. A consumed Moon Shard leaves the item an ordinary one: a second is bought, held
    /// for its carried bonus, or given to an ally who lacks it.
    pub const fn refuses_another(self, upgrades: HeroUpgrades) -> bool {
        !matches!(self, Self::MoonShard) && self.held(upgrades)
    }

    pub fn grant(self, upgrades: &mut HeroUpgrades) -> bool {
        let held = match self {
            Self::Shard => &mut upgrades.shard,
            Self::Scepter => &mut upgrades.scepter_blessing,
            Self::MoonShard => &mut upgrades.moon_shard,
        };
        !std::mem::replace(held, true)
    }
}

pub fn ability_range(id: AbilityId, upgrades: HeroUpgrades) -> i32 {
    ability_range_for(id, upgrades, false)
}

/// Effective wire aim of an ability given Aghanim upgrades.
pub fn ability_aim(id: AbilityId, upgrades: HeroUpgrades) -> dotaoss_proto::Aim {
    crate::ability_def(id).map_or(dotaoss_proto::Aim::Own, |def| {
        crate::effective_targeting(def, upgrades, false, |_| false).aim
    })
}

/// Whether an ability has no active cast with these Aghanim upgrades.
pub fn ability_passive(id: AbilityId, upgrades: HeroUpgrades) -> bool {
    match id {
        AbilityId::BRISTLEBACK | AbilityId::REACTIVE_ARMOR => !upgrades.scepter_blessing,
        AbilityId::BERSERKERS_BLOOD
        | AbilityId::DISPERSION
        | AbilityId::JUXTAPOSE
        | AbilityId::DIVIDED_WE_STAND
        | AbilityId::LIQUID_COURAGE => !upgrades.shard,
        AbilityId::OVERLOAD | AbilityId::GRAVEKEEPERS_CLOAK if upgrades.shard => false,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION => !upgrades.shard,
        _ => crate::ability_def(id).is_some_and(|def| def.passive),
    }
}

/// Public ability rank encoded in a visible unit's `look` variant (Tiny Grow rank `1..=3`,
/// Dragon Knight Elder Dragon Form rank `1..=4` while transformed; `None` otherwise).
#[must_use]
pub fn public_ability_level(unit_look: u8, ability: AbilityId) -> Option<u8> {
    if unit_look == 0 {
        return None;
    }
    match ability {
        AbilityId::TINY_GROW | AbilityId::ELDER_DRAGON_FORM => Some(unit_look),
        _ => None,
    }
}

/// Public ability state shared by live views and projected spectator recordings, preserving any
/// rank already visible from the unit's public `look` variant.
pub fn redact_enemy_ability_for_look(ability: &mut AbilityView, unit_look: u8) {
    let upgrades = HeroUpgrades::default();
    if let Some(def) = crate::ability_def(ability.id) {
        ability.max_level = def.max_level;
    }
    ability.own = None;
    ability.level = public_ability_level(unit_look, ability.id);
    if let Some(level) = ability.level {
        ability.max_level = ability.max_level.max(level);
    }
    ability.aim = ability_aim(ability.id, upgrades);
    ability.passive = ability_passive(ability.id, upgrades);
    ability.on &= crate::is_public_ability_toggle(ability.id);
}

/// Public ability state shared by live views and projected spectator recordings.
pub fn redact_enemy_ability(ability: &mut AbilityView) {
    redact_enemy_ability_for_look(ability, 0);
}

/// Effective cast range of an ability given upgrades and whether the target is an ally.
pub fn ability_range_for(id: AbilityId, upgrades: HeroUpgrades, allied_target: bool) -> i32 {
    if id == AbilityId::DISMEMBER && upgrades.shard && allied_target {
        return crate::rules::DISMEMBER_SHARD_ALLY_RANGE;
    }
    if id == AbilityId::STORM_BOLT {
        return crate::storm_bolt_range(upgrades.scepter_blessing);
    }
    if id == AbilityId::GUSH && upgrades.scepter_blessing {
        return crate::rules::GUSH_SCEPTER_RANGE;
    }
    if id == AbilityId::SPELL_STEAL && upgrades.scepter_blessing {
        return crate::heroes::rubick::data::RUBICK_SPELL_STEAL
            .value("cast_range_scepter")
            .talented(0, |bonus| bonus == "special_bonus_scepter")
            .int();
    }
    if id == AbilityId::LIQUID_COURAGE && upgrades.shard {
        return crate::heroes::brewmaster::data::BREWMASTER_LIQUID_COURAGE
            .value("AbilityCastRange")
            .talented(0, |bonus| bonus == "special_bonus_shard")
            .int();
    }
    if id == AbilityId::ELECTRIC_VORTEX && upgrades.scepter_blessing {
        return crate::heroes::storm_spirit::data::STORM_SPIRIT_ELECTRIC_VORTEX
            .value("radius_scepter")
            .talented(0, |bonus| bonus == "special_bonus_scepter")
            .int();
    }
    if id == AbilityId::ICE_WALL && upgrades.scepter_blessing && upgrades.scepter_option == 1 {
        return crate::heroes::invoker::data::INVOKER_ICE_WALL
            .value("vector_cast_range")
            .talented(0, |bonus| bonus == "special_bonus_scepter_1")
            .int();
    }
    let base = crate::ability_def(id).map_or(0, |def| def.range);
    if id == AbilityId::MEAT_HOOK && upgrades.shard {
        base + crate::rules::HOOK_SHARD_RANGE
    } else {
        base
    }
}

/// Target facts checked by [`shard_ally_dismember`].
#[derive(Clone, Copy, Debug)]
pub struct AllySwallowTarget {
    pub allied: bool,
    pub self_target: bool,
    pub kind: dotaoss_proto::UnitKind,
    pub alive: bool,
    pub illusion: bool,
    pub invulnerable: bool,
}

/// Single source of truth for whether a unit-targeted cast is a valid Aghanim's Shard
/// allied-hero Dismember swallow.
pub const fn shard_ally_dismember(
    ability: AbilityId,
    has_shard: bool,
    target: AllySwallowTarget,
) -> bool {
    ability.0 == AbilityId::DISMEMBER.0
        && has_shard
        && target.allied
        && !target.self_target
        && matches!(target.kind, dotaoss_proto::UnitKind::Hero)
        && target.alive
        && !target.illusion
        && !target.invulnerable
}
