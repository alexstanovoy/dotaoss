//! Earthshaker's numbers, as of Dota 7.42: read from
//! `scripts/npc/heroes/npc_dota_hero_earthshaker.txt` through the generated `data.rs`.

use super::data::{
    EARTHSHAKER_AFTERSHOCK, EARTHSHAKER_ECHO_SLAM, EARTHSHAKER_ENCHANT_TOTEM, EARTHSHAKER_FISSURE,
    EARTHSHAKER_SLUGGER, NPC_DOTA_HERO_EARTHSHAKER,
};
use crate::{AbilityValue, Bonus, Dec, HERO_LEVELUP, ints_of, ticks_of, turn_rate_brads};

/// How fast Earthshaker turns, in brads per tick: his `MovementTurnRate`.
pub const EARTHSHAKER_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_EARTHSHAKER.turn_rate);

/// Mana Fissure costs, by level.
pub const FISSURE_MANA: [i32; 4] = ints_of(EARTHSHAKER_FISSURE.mana);
/// Ticks between Fissures, by level (before Shard `-2s`).
pub const FISSURE_COOLDOWN: [u32; 4] = ticks_of(EARTHSHAKER_FISSURE.cooldown);
/// Milliseconds of Fissure's cast point (`0.69s`).
pub const FISSURE_CAST_POINT_MS: u32 = EARTHSHAKER_FISSURE.cast_point[0].0;
/// Base cast range of Fissure (`1600`, `+200` with L15R talent).
pub const FISSURE_RANGE: i32 = EARTHSHAKER_FISSURE.cast_range[0];
/// Imported Fissure cast range value (with L15R talent).
pub const FISSURE_RANGE_VALUE: &AbilityValue = EARTHSHAKER_FISSURE.value("AbilityCastRange");
/// Fissure hit/stun radius (`225`).
pub const FISSURE_RADIUS: i32 = EARTHSHAKER_FISSURE.value("fissure_radius").first().int();
/// Fissure impassable wall half-width (`54`, placing standard `27`-hull heroes `81` units off the line).
pub const FISSURE_WALL_RADIUS: i32 = 54;
/// Maximum distance Fissure pushes a blocking unit aside (`300`).
pub const FISSURE_MAX_PUSH: i32 = EARTHSHAKER_FISSURE
    .value("fissure_max_distance_moved")
    .first()
    .int();
/// Fissure wall duration, by level, in ticks (`6.5/7.0/7.5/8.0s`).
pub const FISSURE_DURATION_TICKS: [u32; 4] = EARTHSHAKER_FISSURE.value("fissure_duration").ticks();
/// Fissure stun duration, by level, in ticks (`1.0/1.2/1.4/1.6s`).
pub const FISSURE_STUN_TICKS: [u32; 4] = EARTHSHAKER_FISSURE.value("stun_duration").ticks();
/// Imported Fissure damage value (`100/160/220/280`, `+75` with L10L talent).
pub const FISSURE_DAMAGE_VALUE: &AbilityValue = EARTHSHAKER_FISSURE.value("fissure_damage");
/// Aghanim's Shard free pathing linger duration in ticks (`1.0s` = 30 ticks).
pub const FISSURE_SHARD_LINGER_TICKS: u32 = EARTHSHAKER_FISSURE
    .value("free_pathing_linger_duration")
    .bonus("special_bonus_shard")
    .applied(Dec::ZERO, 0)
    .secs()
    .ticks();
/// Aghanim's Shard Aftershock stun duration percent along Fissure (`50%`).
pub const FISSURE_SHARD_AFTERSHOCK_STUN_PCT: i32 = EARTHSHAKER_FISSURE
    .value("shard_aftershock_stun_duration_pct")
    .bonus("special_bonus_shard")
    .applied(Dec::ZERO, 0)
    .int();

/// Mana Enchant Totem costs, by level.
pub const ENCHANT_TOTEM_MANA: [i32; 4] = ints_of(EARTHSHAKER_ENCHANT_TOTEM.mana);
/// Ticks between Enchant Totems (`5.0s`, `-1.5s` with L25L talent).
pub const ENCHANT_TOTEM_COOLDOWN: [u32; 4] = {
    let base = ticks_of::<1>(EARTHSHAKER_ENCHANT_TOTEM.cooldown)[0];
    [base; 4]
};
/// Milliseconds of Enchant Totem's cast point (`0.5s`).
pub const ENCHANT_TOTEM_CAST_POINT_MS: u32 = EARTHSHAKER_ENCHANT_TOTEM.cast_point[0].0;
/// Duration of Enchant Totem buff in ticks (`14.0s` = 420 ticks).
pub const ENCHANT_TOTEM_DURATION_TICKS: u32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("AbilityDuration")
    .ticks::<1>()[0];
/// Imported Enchant Totem base damage percent (`100/200/300/400%`, `+65%` with L20L talent).
pub const ENCHANT_TOTEM_DAMAGE_PCT_VALUE: &AbilityValue =
    EARTHSHAKER_ENCHANT_TOTEM.value("totem_damage_percentage");
/// Bonus melee attack range while Enchant Totem is active (`+100`).
pub const ENCHANT_TOTEM_BONUS_RANGE: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("bonus_attack_range")
    .first()
    .int();
/// Aghanim's Scepter leap distance (`950`).
pub const ENCHANT_TOTEM_SCEPTER_DISTANCE: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("distance_scepter")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter leap duration in ticks (`0.8s` = 24 ticks).
pub const ENCHANT_TOTEM_SCEPTER_LEAP_TICKS: u32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_leap_duration")
    .ticks::<1>()[0];
/// Aghanim's Scepter leap arc height (`950`).
pub const ENCHANT_TOTEM_SCEPTER_HEIGHT: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_height")
    .first()
    .int();
/// Aghanim's Scepter cleave percent (`50%`).
pub const ENCHANT_TOTEM_SCEPTER_CLEAVE_PCT: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_cleave_pct")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter cleave starting width (`150`, widened by AoE).
pub const ENCHANT_TOTEM_SCEPTER_CLEAVE_START: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_cleave_starting_width")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter cleave ending width (`360`, widened by AoE).
pub const ENCHANT_TOTEM_SCEPTER_CLEAVE_END: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_cleave_ending_width")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter cleave distance (`650`, widened by AoE).
pub const ENCHANT_TOTEM_SCEPTER_CLEAVE_DISTANCE: i32 = EARTHSHAKER_ENCHANT_TOTEM
    .value("scepter_cleave_distance")
    .bonus("special_bonus_scepter")
    .added()
    .int();

/// Aftershock base radius (`350`, widened by AoE).
pub const AFTERSHOCK_RANGE: i32 = EARTHSHAKER_AFTERSHOCK
    .value("aftershock_range")
    .first()
    .int();
/// Imported Aftershock damage (`65/90/115/140`, `+50` with L15L talent).
pub const AFTERSHOCK_DAMAGE_VALUE: &AbilityValue =
    EARTHSHAKER_AFTERSHOCK.value("aftershock_damage");
/// Aftershock stun duration, by level, in ticks (`1.0/1.1/1.2/1.3s`).
pub const AFTERSHOCK_STUN_TICKS: [u32; 4] = EARTHSHAKER_AFTERSHOCK.value("AbilityDuration").ticks();

/// Mana Echo Slam costs, by level.
pub const ECHO_SLAM_MANA: [i32; 3] = ints_of(EARTHSHAKER_ECHO_SLAM.mana);
/// Ticks between Echo Slams, by level (`125/115/105s`, `-50%` with L25R talent).
pub const ECHO_SLAM_COOLDOWN: [u32; 3] = ticks_of(EARTHSHAKER_ECHO_SLAM.cooldown);
/// Milliseconds of Echo Slam's cast point (`0.0s` instant).
pub const ECHO_SLAM_CAST_POINT_MS: u32 = EARTHSHAKER_ECHO_SLAM.cast_point[0].0;
/// Echo Slam initial damage radius (`700`, widened by AoE).
pub const ECHO_SLAM_DAMAGE_RANGE: i32 = EARTHSHAKER_ECHO_SLAM
    .value("echo_slam_damage_range")
    .first()
    .int();
/// Echo Slam echo search radius (`700`, widened by AoE).
pub const ECHO_SLAM_SEARCH_RANGE: i32 = EARTHSHAKER_ECHO_SLAM
    .value("echo_slam_echo_search_range")
    .first()
    .int();
/// Echo Slam echo bounce radius (`700`, widened by AoE).
pub const ECHO_SLAM_ECHO_RANGE: i32 = EARTHSHAKER_ECHO_SLAM
    .value("echo_slam_echo_range")
    .first()
    .int();
/// Echo Slam initial Magical damage, by level (`100/140/180`).
pub const ECHO_SLAM_INITIAL_DAMAGE: [i32; 3] = EARTHSHAKER_ECHO_SLAM
    .value("echo_slam_initial_damage")
    .ints();
/// Imported Echo Slam echo damage (`60/80/100`, `+45` with L20R talent).
pub const ECHO_SLAM_ECHO_DAMAGE_VALUE: &AbilityValue =
    EARTHSHAKER_ECHO_SLAM.value("echo_slam_echo_damage");
/// Echo Slam tracking projectile speed (live Dota 7.42: `650`).
pub const ECHO_SLAM_PROJECTILE_SPEED: i32 = 650;

/// Slugger flying-body projectile speed (`1600`).
pub const SLUGGER_SPEED: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_speed")
    .first()
    .int();
/// Slugger flying-body travel distance (`1200`).
pub const SLUGGER_DISTANCE: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_distance")
    .first()
    .int();
/// Slugger flying-body width (`175`, widened by AoE).
pub const SLUGGER_WIDTH: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_width_creep")
    .first()
    .int();
/// Slugger initial impact radius at death point (`225`).
pub const SLUGGER_INITIAL_RADIUS: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_initial_impact_radius")
    .first()
    .int();
/// Slugger flying-body vision radius (`175`, widened by AoE).
pub const SLUGGER_VISION: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_vision")
    .first()
    .int();
/// Slugger base damage for a slain creep (`27`).
pub const SLUGGER_CREEP_BASE: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_damage_creep")
    .first()
    .int();
/// Slugger per-level bonus for a slain creep (`+3` per hero level).
pub const SLUGGER_CREEP_PER_LEVEL: i32 = match EARTHSHAKER_SLUGGER
    .value("projectile_body_damage_creep")
    .bonus(HERO_LEVELUP)
{
    Bonus::HeroLevels { add, .. } => add.int(),
    _ => panic!("slugger creep damage grows with hero level"),
};
/// Slugger base damage for a slain hero (`135`).
pub const SLUGGER_HERO_BASE: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_damage_hero")
    .first()
    .int();
/// Slugger per-level bonus for a slain hero (`+15` per hero level).
pub const SLUGGER_HERO_PER_LEVEL: i32 = match EARTHSHAKER_SLUGGER
    .value("projectile_body_damage_hero")
    .bonus(HERO_LEVELUP)
{
    Bonus::HeroLevels { add, .. } => add.int(),
    _ => panic!("slugger hero damage grows with hero level"),
};
/// Slugger bonus damage percent of slain unit's max HP (`7%`).
pub const SLUGGER_MAX_HP_PCT: i32 = EARTHSHAKER_SLUGGER
    .value("projectile_body_damage_additional_percent_health")
    .first()
    .int();
const _: Dec = EARTHSHAKER_SLUGGER.value("projectile_body_on_kill").first();
