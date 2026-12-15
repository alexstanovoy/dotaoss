//! Pure integer rule facts for abilities and linear projectiles.
//!
//! Reads only static rule catalogues and integer/fixed-point inputs, with zero
//! floating-point arithmetic so both simulation-adjacent tools and bots share
//! one deterministic source of truth.

use crate::{
    AbilityData, AbilityValue, Act, Behavior, Dec, NeutralAbility, Spell, Strike, TargetTeam,
    UseSpec, ability_channel_time, ability_cooldown, ability_data, ability_def, at_level, item_def,
    point_ahead, rules,
};
use dotaoss_proto::{AbilityId, AbilityView, Angle, DamageKind, Fixed, Inflictor, UnitKind, Vec2};

/// Default collision radius in world units for linear projectiles whose ability data carries no
/// explicit width or radius key.
const DEFAULT_LINEAR_PROJECTILE_RADIUS: i32 = 100;

/// Ability data keys naming a linear projectile's collision width/radius, in priority order.
const LINEAR_RADIUS_KEYS: &[&str] = &[
    "arrow_width",
    "spear_width",
    "hook_width",
    "dragon_slave_width_initial",
    "blast_width_initial",
    "requiem_line_width_start",
    "wave_width",
    "shock_width",
    "dagger_width",
    "axe_width",
    "ghostship_width",
    "crack_width",
    "projectile_width",
    "missile_width",
    "start_width",
    "width",
    "start_radius",
    "radius_start",
    "starting_aoe",
    "collision_radius",
    "latch_radius",
    "dagger_radius",
    "twister_radius",
    "path_radius",
    "radius",
];

/// Ability data keys naming a linear projectile's travel speed, in priority order.
const LINEAR_SPEED_KEYS: &[&str] = &[
    "arrow_speed",
    "spear_speed",
    "hook_speed",
    "dragon_slave_speed",
    "orb_speed",
    "wave_speed",
    "shock_speed",
    "dagger_speed",
    "axe_speed",
    "blast_speed",
    "ghostship_speed",
    "requiem_line_speed",
    "projectile_speed",
    "travel_speed",
    "speed",
];

/// Ability data keys naming a primary effect or disable duration in seconds.
const DURATION_KEYS: &[&str] = &[
    "stun_duration",
    "duration",
    "slow_duration",
    "debuff_duration",
    "buff_duration",
    "silence_duration",
    "root_duration",
    "hex_duration",
    "AbilityDuration",
];

/// Static and context-evaluated tactical properties of one ability at a given level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityTacticalFacts {
    pub damage_kind: Option<DamageKind>,
    pub base_damage: i32,
    pub cast_point_ms: u32,
    pub channel_time_ms: u32,
    pub full_cooldown_ms: u32,
    pub aoe_radius: i32,
    pub duration_ms: u32,
    pub is_aoe: bool,
    pub is_channelled: bool,
    pub is_immediate: bool,
    pub is_toggle: bool,
    pub is_passive: bool,
    pub is_ultimate: bool,
    pub root_disables: bool,
    pub pierces_bkb: bool,
    pub targets_allies: bool,
    pub targets_enemies: bool,
}

/// Zero-based rank index of `inflictor`'s ability in `abilities` (clamped to rank 0 when absent or
/// unlearned).
#[must_use]
pub fn projectile_level_idx(
    inflictor: Option<Inflictor>,
    abilities: Option<&[AbilityView]>,
) -> usize {
    let Some(Inflictor::Ability(id)) = inflictor else {
        return 0;
    };
    abilities
        .and_then(|book| book.iter().find(|ab| ab.id == id))
        .map_or(0, |ab| usize::from(ab.level.unwrap_or(0).saturating_sub(1)))
}

/// First strictly positive thousandth-scaled value matching `keys` in `id`'s static ability data
/// at zero-based `level_idx` (clamped to the last rank).
#[must_use]
fn ability_first_positive_value(id: AbilityId, level_idx: usize, keys: &[&str]) -> Option<Dec> {
    let def = ability_def(id)?;
    let data = ability_data(def.key)?;
    for &key in keys {
        let Some(entry) = data.find(key) else {
            continue;
        };
        if entry.levels.is_empty() {
            continue;
        }
        let dec = entry.levels[level_idx.min(entry.levels.len() - 1)];
        if dec.0 > 0 {
            return Some(dec);
        }
    }
    None
}

/// Static collision radius (in thousandths of a world unit) for a linear projectile from
/// `inflictor` at zero-based ability `level_idx`.
#[must_use]
pub fn linear_projectile_radius_dec_at(inflictor: Option<Inflictor>, level_idx: usize) -> Dec {
    let default = Dec(DEFAULT_LINEAR_PROJECTILE_RADIUS * 1000);
    match inflictor {
        Some(Inflictor::Ability(id)) => {
            ability_first_positive_value(id, level_idx, LINEAR_RADIUS_KEYS).unwrap_or(default)
        }
        Some(Inflictor::Item(id)) => item_def(id)
            .and_then(|def| match def.effect {
                UseSpec::Grenade(grenade) if grenade.radius > 0 => {
                    Some(Dec(grenade.radius.saturating_mul(1000)))
                }
                _ => None,
            })
            .unwrap_or(default),
        _ => default,
    }
}

/// Static travel speed (in thousandths of a world unit per second) for a linear projectile from
/// `inflictor` at zero-based ability `level_idx`, if known from static data.
#[must_use]
fn linear_projectile_speed_dec_at(inflictor: Option<Inflictor>, level_idx: usize) -> Option<Dec> {
    match inflictor {
        Some(Inflictor::Ability(id)) => {
            ability_first_positive_value(id, level_idx, LINEAR_SPEED_KEYS)
        }
        Some(Inflictor::Item(id)) => item_def(id).and_then(|def| match def.effect {
            UseSpec::Grenade(grenade) if grenade.speed > 0 => {
                Some(Dec(grenade.speed.saturating_mul(1000)))
            }
            _ => None,
        }),
        _ => None,
    }
}

/// Converts a positive thousandth-scaled scalar into [`Fixed`] (16.16) using round-half-to-even.
#[must_use]
fn positive_dec_to_fixed(dec: Dec) -> Fixed {
    if dec.0 <= 0 {
        return Fixed::ZERO;
    }
    let numerator = i64::from(dec.0) * 65_536;
    let quotient = numerator / 1000;
    let remainder = numerator % 1000;
    let rounded = quotient + i64::from(remainder > 500 || (remainder == 500 && quotient & 1 != 0));
    Fixed {
        raw: rounded.clamp(0, i64::from(i32::MAX)) as i32,
    }
}

/// Static linear projectile velocity vector (in fixed-point world units per second) projected along
/// `facing`, or [`Vec2::ZERO`] if `inflictor` carries no positive static speed.
#[must_use]
pub fn linear_projectile_static_velocity(
    inflictor: Option<Inflictor>,
    level_idx: usize,
    facing: Angle,
) -> Vec2 {
    let Some(speed) = linear_projectile_speed_dec_at(inflictor, level_idx) else {
        return Vec2::ZERO;
    };
    let fixed_speed = positive_dec_to_fixed(speed);
    if fixed_speed.raw <= 0 {
        return Vec2::ZERO;
    }
    point_ahead(Vec2::ZERO, facing, fixed_speed)
}

/// Selects the primary damage value from an imported hero [`AbilityData`].
#[must_use]
pub fn primary_damage_value(data: &AbilityData) -> Option<&'static AbilityValue> {
    for candidate in [
        "damage",
        "AbilityDamage",
        "base_damage",
        "strike_damage",
        "damage_per_second",
    ] {
        if let Some(val) = data.find(candidate) {
            return Some(val);
        }
    }
    if let Some(val) = data
        .values
        .iter()
        .find(|v| v.name.ends_with("_initial_damage"))
    {
        return Some(val);
    }
    data.values.iter().find(|v| {
        v.name.ends_with("_damage")
            && !v.name.starts_with("bonus_")
            && !v.name.starts_with("scepter_")
            && !v.name.starts_with("shard_")
            && !v.name.starts_with("stack_")
            && !v.name.starts_with("bounce_")
            && !v.name.starts_with("strength_")
            && !v.name.starts_with("duration_")
            && !v.name.starts_with("cleave_")
            && !v.name.contains("_bonus_")
            && !v.name.contains("_echo_")
            && !v.name.contains("_per_")
    })
}

/// The base damage reported by an ability's catalogue, without caster-dependent bonuses.
#[must_use]
pub fn ability_base_damage(id: AbilityId, level: u8) -> i32 {
    let Some(def) = ability_def(id) else {
        return 0;
    };
    if let Some(ability) = NeutralAbility::of(id) {
        return match *ability.spell() {
            Spell::Cast {
                act:
                    Act::Stomp { damage, .. }
                    | Act::Chain { damage, .. }
                    | Act::Smash { damage, .. }
                    | Act::Pulses { damage, .. }
                    | Act::Ricochet { damage, .. }
                    | Act::Spikes { damage, .. },
                ..
            } => at_level(&damage, level),
            Spell::Cast {
                act: Act::Bolt { hero_damage, .. },
                ..
            } => hero_damage,
            Spell::Cast {
                act: Act::Roar(spec),
                ..
            } => spec.damage,
            Spell::Cast {
                act: Act::Grab(spec),
                ..
            } => spec.damage,
            Spell::Storm { near_dps, .. } => near_dps,
            Spell::Strike(Strike::Bash { damage, .. }) => at_level(&damage, level),
            Spell::Strike(Strike::Lay { dps, .. }) => at_level(&dps, level),
            Spell::Strike(Strike::Petrify { dps, .. }) => dps,
            _ => 0,
        };
    }
    let Some(data) = ability_data(def.key) else {
        return 0;
    };
    if data.damage.is_none() {
        return 0;
    }
    let rank = usize::from(level.saturating_sub(1));
    primary_damage_value(data).map_or(0, |val| val.at(rank).0 / 1000)
}

/// Whether an `aoe`-flagged [`AbilityValue`] name represents a primary AoE radius.
#[must_use]
pub fn is_primary_aoe_value(name: &str) -> bool {
    !name.contains("vision")
        && !name.contains("cleave")
        && !name.starts_with("knockback_")
        && !name.contains("_line_width_")
        && !name.ends_with("_width_creep")
        && !name.ends_with("_width_hero")
}

/// Primary area-of-effect radius for a hero ability at `level`, evaluating each candidate
/// [`AbilityValue`] through `eval_int(val, rank)`.
#[must_use]
pub fn ability_area_radius_with(
    id: AbilityId,
    level: u8,
    mut eval_int: impl FnMut(&AbilityValue, usize) -> i32,
) -> i32 {
    let Some(def) = ability_def(id) else {
        return 0;
    };
    let Some(data) = ability_data(def.key) else {
        return 0;
    };
    let rank = usize::from(level.saturating_sub(1));

    // Tier 1: primary `aoe`-flagged radius/area values.
    let mut best_primary = 0;
    let mut has_gated_primary = false;
    for val in data
        .values
        .iter()
        .filter(|v| v.aoe && is_primary_aoe_value(v.name))
    {
        let evaluated = eval_int(val, rank);
        if evaluated > best_primary {
            best_primary = evaluated;
        } else if evaluated == 0 && !val.bonuses.is_empty() {
            has_gated_primary = true;
        }
    }
    if best_primary > 0 {
        return best_primary;
    }
    if has_gated_primary {
        return 0;
    }

    // Tier 2: non-`aoe`-flagged `*_radius` fields (e.g. Earthshaker Fissure's `fissure_radius`).
    if let Some(val) = data.values.iter().find(|v| {
        v.name.ends_with("_radius")
            && !v.name.contains("vision")
            && !v.name.starts_with("projectile_body_")
            && !v.name.starts_with("spread_")
            && !v.name.starts_with("soul_collection_")
    }) {
        let evaluated = eval_int(val, rank);
        if evaluated > 0 {
            return evaluated;
        }
    }

    // Tier 3: cleave/cone `aoe`-flagged distance values.
    let mut best_cleave = 0;
    for val in data
        .values
        .iter()
        .filter(|v| v.aoe && v.name.contains("cleave") && v.name.ends_with("_distance"))
    {
        let evaluated = eval_int(val, rank);
        if evaluated > best_cleave {
            best_cleave = evaluated;
        }
    }
    best_cleave
}

/// Static primary area-of-effect radius for a hero ability at `level`, without caster upgrades.
#[must_use]
fn ability_static_area_radius(id: AbilityId, level: u8) -> i32 {
    ability_area_radius_with(id, level, |val, rank| val.at(rank).0 / 1000)
}

fn ability_static_duration_ms(
    def: &crate::AbilityDef,
    data: Option<&AbilityData>,
    rank: usize,
) -> u32 {
    data.and_then(|d| {
        DURATION_KEYS
            .iter()
            .find_map(|&key| {
                let dec = d.find(key)?.at(rank);
                (dec.0 > 0).then_some(dec.0 as u32)
            })
            .or_else(|| {
                d.values.iter().find_map(|entry| {
                    (entry.name.ends_with("_duration") && entry.name != "fade_duration")
                        .then(|| entry.at(rank))
                        .and_then(|dec| (dec.0 > 0).then_some(dec.0 as u32))
                })
            })
    })
    .unwrap_or_else(|| def.duration.saturating_mul(1000) / rules::TICKS_PER_SECOND)
}

/// Static tactical summary of `id` at `level`, without caster upgrades or talents.
/// When `level == 0`, level-indexed values evaluate at rank 1.
#[must_use]
pub fn ability_static_facts(id: AbilityId, level: u8) -> Option<AbilityTacticalFacts> {
    let def = ability_def(id)?;
    let eval_level = level.max(1);
    let rank = usize::from(eval_level - 1);
    let data = ability_data(def.key);

    let damage_kind = def.damage.or_else(|| data.and_then(|d| d.damage));
    let base_damage = ability_base_damage(id, eval_level).max(0);
    let cast_point_ms = data
        .and_then(|d| d.cast_point.get(rank).or_else(|| d.cast_point.last()))
        .map_or(def.point, |ms| ms.0);
    let channel_time_ms = ability_channel_time(id, eval_level).map_or(0, |ms| ms.0);
    let full_cooldown_ms = data
        .and_then(|d| d.cooldown.get(rank).or_else(|| d.cooldown.last()))
        .map(|ms| ms.0)
        .filter(|&ms| ms > 0)
        .unwrap_or_else(|| {
            let ticks = ability_cooldown(id, eval_level);
            ticks.saturating_mul(1000) / rules::TICKS_PER_SECOND
        });
    let aoe_radius = ability_static_area_radius(id, eval_level).max(0);
    let duration_ms = ability_static_duration_ms(def, data, rank);

    let behavior = def.behavior;
    let target_team = def.target_team.or_else(|| data.and_then(|d| d.target_team));
    let targets_allies = matches!(target_team, Some(TargetTeam::Friendly | TargetTeam::Both));
    let targets_enemies = matches!(target_team, Some(TargetTeam::Enemy | TargetTeam::Both))
        || (target_team.is_none() && def.at_an_enemy);
    let pierces_bkb = def.pierces.reaches(Some(UnitKind::Hero))
        || data.and_then(|d| d.pierces_immunity).unwrap_or(false);

    Some(AbilityTacticalFacts {
        damage_kind,
        base_damage,
        cast_point_ms,
        channel_time_ms,
        full_cooldown_ms,
        aoe_radius,
        duration_ms,
        is_aoe: behavior.has(Behavior::AOE) || aoe_radius > 0,
        is_channelled: behavior.has(Behavior::CHANNELLED) || channel_time_ms > 0,
        is_immediate: behavior.has(Behavior::IMMEDIATE),
        is_toggle: behavior.has(Behavior::TOGGLE),
        is_passive: def.passive || behavior.has(Behavior::PASSIVE),
        is_ultimate: def.ultimate,
        root_disables: behavior.has(Behavior::ROOT_DISABLES),
        pierces_bkb,
        targets_allies,
        targets_enemies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::ItemId;

    #[test]
    fn linear_projectile_static_facts_cover_abilities_and_grenades() {
        let hook = Some(Inflictor::Ability(AbilityId::MEAT_HOOK));
        assert!(linear_projectile_radius_dec_at(hook, 3).0 > 0);
        let speed = linear_projectile_speed_dec_at(hook, 3).expect("hook speed");
        assert!(speed.0 > 0);
        let vel = linear_projectile_static_velocity(hook, 3, Angle { brads: 0 });
        assert_eq!(vel.y, Fixed::ZERO);
        assert!(vel.x.raw > 0);

        let grenade = Some(Inflictor::Item(ItemId::BLOOD_GRENADE));
        assert!(linear_projectile_radius_dec_at(grenade, 0).0 > 0);
        assert!(linear_projectile_speed_dec_at(grenade, 0).is_some());
        assert_eq!(
            linear_projectile_radius_dec_at(None, 0),
            Dec(DEFAULT_LINEAR_PROJECTILE_RADIUS * 1000)
        );
    }

    #[test]
    fn ability_static_facts_read_catalogue_properties() {
        let hook = ability_static_facts(AbilityId::MEAT_HOOK, 4).expect("meat hook");
        assert_eq!(hook.damage_kind, Some(DamageKind::Pure));
        assert!(hook.base_damage > 0);
        assert!(hook.pierces_bkb);
        assert!(!hook.is_passive);

        let bolt = ability_static_facts(AbilityId::STORM_BOLT, 4).expect("storm bolt");
        assert_eq!(bolt.damage_kind, Some(DamageKind::Magical));
        assert!(bolt.is_aoe);
        assert!(bolt.aoe_radius > 0);
        assert!(bolt.duration_ms > 0);
        assert!(bolt.targets_enemies);
    }

    #[test]
    fn key_tables_exist_in_catalogue_and_pin_default_radius_fallbacks() {
        for table in [LINEAR_RADIUS_KEYS, LINEAR_SPEED_KEYS, DURATION_KEYS] {
            for &key in table {
                let exists = crate::ABILITIES
                    .iter()
                    .filter_map(|def| ability_data(def.key))
                    .any(|data| data.find(key).is_some());
                assert!(
                    exists,
                    "stale tactics key not present in any ability: {key}"
                );
            }
        }
        // Abilities with a positive linear-projectile speed whose data declares a width/radius key
        // not covered by `LINEAR_RADIUS_KEYS` fall back to `DEFAULT_LINEAR_PROJECTILE_RADIUS` (100).
        const EXPECTED_DEFAULT_FALLBACKS: &[&str] = &[
            "alchemist_unstable_concoction_throw",
            "bex_shriek",
            "bounty_hunter_shuriken_toss",
            "dark_willow_bedlam",
            "dawnbreaker_celestial_hammer",
            "grimstroke_ink_creature",
            "hoodwink_bushwhack",
            "hoodwink_decoy",
            "kez_ravens_veil",
            "lich_chain_frost",
            "rattletrap_power_cogs",
            "ringmaster_wheel",
            "shadow_shaman_urnaconda",
            "skywrath_mage_concussive_shot",
            "snapfire_firesnap_cookie",
            "tiny_toss_tree",
            "tiny_tree_channel",
            "venomancer_noxious_plague",
            "winter_wyvern_splinter_blast",
        ];
        let mut missed: Vec<&'static str> = Vec::new();
        for def in crate::ABILITIES {
            if ability_first_positive_value(def.id, 0, LINEAR_SPEED_KEYS).is_none()
                || ability_first_positive_value(def.id, 0, LINEAR_RADIUS_KEYS).is_some()
            {
                continue;
            }
            let Some(data) = ability_data(def.key) else {
                continue;
            };
            let has_unlisted = data.values.iter().any(|v| {
                v.levels.iter().any(|d| d.0 > 0)
                    && (v.name.ends_with("_width") || v.name.ends_with("_radius"))
            });
            if has_unlisted {
                missed.push(def.key);
            }
        }
        missed.sort_unstable();
        assert_eq!(
            missed.as_slice(),
            EXPECTED_DEFAULT_FALLBACKS,
            "speed-bearing abilities with unlisted width/radius keys hitting default 100 radius changed"
        );
    }
}
