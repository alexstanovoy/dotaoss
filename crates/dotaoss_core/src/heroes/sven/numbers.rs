//! Sven's numbers, as of Dota 7.42: read from the install's
//! `scripts/npc/heroes/npc_dota_hero_sven.txt` through the generated
//! `heroes_data.rs`, by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_SVEN, SVEN_GODS_STRENGTH, SVEN_GREAT_CLEAVE, SVEN_STORM_BOLT, SVEN_WARCRY,
    SVEN_WRATH_OF_GOD,
};
use crate::{AbilityValue, Bonus, HERO_LEVELUP, ints_of, ticks_of, turn_rate_brads};

/// How fast Sven turns, in brads per tick: his `MovementTurnRate`.
pub const SVEN_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_SVEN.turn_rate);

/// Mana Storm Hammer costs, by level.
pub const STORM_BOLT_MANA: [i32; 4] = ints_of(SVEN_STORM_BOLT.mana);
/// Ticks between Storm Hammers, by level.
pub const STORM_BOLT_COOLDOWN: [u32; 4] = ticks_of(SVEN_STORM_BOLT.cooldown);
/// Milliseconds of Storm Hammer's cast point.
pub const STORM_BOLT_CAST_POINT_MS: u32 = SVEN_STORM_BOLT.cast_point[0].0;
/// Base cast range of Storm Hammer, in world units.
pub const STORM_BOLT_RANGE: i32 = SVEN_STORM_BOLT.cast_range[0];
/// Percent cast range added to Storm Hammer by Aghanim's Scepter.
pub const STORM_BOLT_SCEPTER_RANGE_PCT: i32 = match SVEN_STORM_BOLT
    .value("AbilityCastRange")
    .bonus("special_bonus_scepter")
{
    Bonus::Percent(pct) => pct.int(),
    _ => panic!("expected percent bonus on Storm Hammer Scepter cast range"),
};
/// Base travel speed of Storm Hammer, in world units per second.
pub const STORM_BOLT_SPEED: i32 = SVEN_STORM_BOLT.value("bolt_speed").first().int();
/// Percent speed added to Storm Hammer by Aghanim's Scepter.
pub const STORM_BOLT_SCEPTER_SPEED_PCT: i32 = match SVEN_STORM_BOLT
    .value("bolt_speed")
    .bonus("special_bonus_scepter")
{
    Bonus::Percent(pct) => pct.int(),
    _ => panic!("expected percent bonus on Storm Hammer Scepter speed"),
};
/// Flying vision radius granted by Storm Hammer while in flight, in world units.
pub const STORM_BOLT_VISION_RADIUS: i32 = SVEN_STORM_BOLT.value("vision_radius").first().int();
/// Impact AoE radius of Storm Hammer, by level, in world units.
pub const STORM_BOLT_AOE: [i32; 4] = SVEN_STORM_BOLT.value("bolt_aoe").ints();
/// Base magical damage of Storm Hammer, by level.
pub const STORM_BOLT_DAMAGE: [i32; 4] = SVEN_STORM_BOLT.value("AbilityDamage").ints();
/// Bonus magical damage dealt when Sven travels with Aghanim's Scepter Storm Hammer
/// (default Scepter cast; disabled when alt-cast is toggled on).
pub const STORM_BOLT_SCEPTER_BONUS_DAMAGE: i32 =
    SVEN_STORM_BOLT.value("scepter_bonus_damage").first().int();
/// Base stun duration of Storm Hammer, by level, in ticks.
pub const STORM_BOLT_STUN_TICKS: [u32; 4] = SVEN_STORM_BOLT.value("bolt_stun_duration").ticks();
/// Imported Storm Hammer values affected by talents or upgrades.
pub const STORM_BOLT_STUN_VALUE: &AbilityValue = SVEN_STORM_BOLT.value("bolt_stun_duration");

/// Great Cleave trapezoid starting radius, in world units.
pub const GREAT_CLEAVE_START_WIDTH: i32 = SVEN_GREAT_CLEAVE
    .value("cleave_starting_width")
    .first()
    .int();
/// Great Cleave trapezoid ending radius, by level, in world units.
pub const GREAT_CLEAVE_END_WIDTH: [i32; 4] = SVEN_GREAT_CLEAVE.value("cleave_ending_width").ints();
/// Great Cleave trapezoid distance, by level, in world units.
pub const GREAT_CLEAVE_DISTANCE: [i32; 4] = SVEN_GREAT_CLEAVE.value("cleave_distance").ints();
/// Base Great Cleave damage percent, by level.
pub const GREAT_CLEAVE_DAMAGE_PCT: [i32; 4] = SVEN_GREAT_CLEAVE.value("great_cleave_damage").ints();
/// Imported Great Cleave damage value affected by the level-15 talent.
pub const GREAT_CLEAVE_DAMAGE_VALUE: &AbilityValue = SVEN_GREAT_CLEAVE.value("great_cleave_damage");

/// Mana Warcry costs, by level.
pub const WARCRY_MANA: [i32; 4] = ints_of(SVEN_WARCRY.mana);
/// Ticks between Warcries, by level.
pub const WARCRY_COOLDOWN: [u32; 4] = ticks_of(SVEN_WARCRY.cooldown);
/// Base radius of Warcry, in world units.
pub const WARCRY_RADIUS: i32 = SVEN_WARCRY.value("radius").first().int();
/// Extra Warcry radius granted by Aghanim's Shard.
pub const WARCRY_SHARD_RADIUS_BONUS: i32 = SVEN_WARCRY
    .value("radius")
    .bonus("special_bonus_shard")
    .added()
    .int();
/// Base duration of Warcry, in ticks.
pub const WARCRY_DURATION_TICKS: u32 = SVEN_WARCRY.value("duration").ticks::<1>()[0];
/// Base bonus armor of Warcry, by level.
pub const WARCRY_ARMOR: [i32; 4] = SVEN_WARCRY.value("bonus_armor").ints();
/// Base bonus movement speed percent of Warcry, by level.
pub const WARCRY_MOVESPEED_PCT: [i32; 4] = SVEN_WARCRY.value("movespeed").ints();
/// Physical damage barrier granted by Aghanim's Shard Warcry.
pub const WARCRY_SHARD_BARRIER: i32 = SVEN_WARCRY
    .value("base_barrier_amount")
    .bonus("special_bonus_shard")
    .added()
    .int();
/// Imported Warcry values affected by talents or Shard.
pub const WARCRY_RADIUS_VALUE: &AbilityValue = SVEN_WARCRY.value("radius");
pub const WARCRY_DURATION_VALUE: &AbilityValue = SVEN_WARCRY.value("duration");
pub const WARCRY_ARMOR_VALUE: &AbilityValue = SVEN_WARCRY.value("bonus_armor");
pub const WARCRY_MOVESPEED_VALUE: &AbilityValue = SVEN_WARCRY.value("movespeed");

/// Mana God's Strength costs, by level.
pub const GODS_STRENGTH_MANA: [i32; 3] = ints_of(SVEN_GODS_STRENGTH.mana);
/// Ticks between God's Strengths, by level.
pub const GODS_STRENGTH_COOLDOWN: [u32; 3] = ticks_of(SVEN_GODS_STRENGTH.cooldown);
/// Milliseconds of God's Strength's cast point.
pub const GODS_STRENGTH_CAST_POINT_MS: u32 = SVEN_GODS_STRENGTH.cast_point[0].0;
/// Duration of God's Strength, in ticks.
pub const GODS_STRENGTH_DURATION_TICKS: u32 =
    SVEN_GODS_STRENGTH.value("AbilityDuration").ticks::<1>()[0];
/// Base bonus white attack damage percent of God's Strength, by level.
pub const GODS_STRENGTH_DAMAGE_PCT: [i32; 3] =
    SVEN_GODS_STRENGTH.value("gods_strength_damage").ints();
/// Base bonus slow resistance percent of God's Strength.
pub const GODS_STRENGTH_SLOW_RESIST_PCT: i32 = SVEN_GODS_STRENGTH
    .value("bonus_slow_resistance")
    .first()
    .int();
/// Imported God's Strength values affected by talents.
pub const GODS_STRENGTH_DAMAGE_VALUE: &AbilityValue =
    SVEN_GODS_STRENGTH.value("gods_strength_damage");
pub const GODS_STRENGTH_SLOW_RESIST_VALUE: &AbilityValue =
    SVEN_GODS_STRENGTH.value("bonus_slow_resistance");

/// Base bonus attack damage per point of Strength from Wrath of God at level 1, in thousandths.
pub const WRATH_OF_GOD_BASE_MILLI: i32 = SVEN_WRATH_OF_GOD.value("bonus_damage_per_str").first().0;
/// Additional bonus attack damage per point of Strength gained per hero level interval, in thousandths.
pub const WRATH_OF_GOD_STEP_MILLI: i32 = match SVEN_WRATH_OF_GOD
    .value("bonus_damage_per_str")
    .bonus(HERO_LEVELUP)
{
    Bonus::HeroLevels { add, .. } => add.0,
    _ => panic!("expected hero_levelup bonus on Wrath of God"),
};
/// Hero level interval for Wrath of God scaling.
pub const WRATH_OF_GOD_INTERVAL: u8 = match SVEN_WRATH_OF_GOD
    .value("bonus_damage_per_str")
    .bonus(HERO_LEVELUP)
{
    Bonus::HeroLevels { every, .. } => every,
    _ => panic!("expected hero_levelup bonus on Wrath of God"),
};
