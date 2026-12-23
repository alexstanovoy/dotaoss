//! Razor's numbers, as of Dota 7.42: read from `scripts/npc/heroes/npc_dota_hero_razor.txt`
//! through the generated `data.rs`, by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_RAZOR, RAZOR_EYE_OF_THE_STORM, RAZOR_PLASMA_FIELD, RAZOR_STATIC_LINK,
    RAZOR_STORM_SURGE, RAZOR_UNSTABLE_CURRENT,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Razor turns, in brads per tick: his `MovementTurnRate`.
pub const RAZOR_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_RAZOR.turn_rate);

/// Mana Plasma Field costs (`125` at all levels).
pub const PLASMA_FIELD_MANA: [i32; 1] = ints_of(RAZOR_PLASMA_FIELD.mana);
/// Ticks between Plasma Fields, by level.
pub const PLASMA_FIELD_COOLDOWN: [u32; 4] = ticks_of(RAZOR_PLASMA_FIELD.cooldown);
/// Milliseconds of Plasma Field's cast point (`0`).
pub const PLASMA_FIELD_CAST_POINT_MS: u32 = RAZOR_PLASMA_FIELD.cast_point[0].0;
/// Base maximum radius of Plasma Field, in world units (`700`, widened by AoE).
pub const PLASMA_FIELD_RADIUS: i32 = RAZOR_PLASMA_FIELD.value("radius").first().int();
/// How wide the ring is, in world units: it strikes half of this ahead of its line, and runs on
/// half of it past its full radius before it turns (`900` outer reach + hull).
pub const PLASMA_FIELD_RING_WIDTH: i32 = 200;
/// Ticks the ring takes to its full radius: half of `total_ability_time`.
pub const PLASMA_FIELD_GROWTH_TICKS: i32 =
    RAZOR_PLASMA_FIELD.value("total_ability_time").ticks::<1>()[0] as i32 / 2;
/// Total round-trip duration of Plasma Field, in ticks (`~2.53s` = 76 ticks: 38 out + 38 back):
/// the way past its full radius takes the ring longer than KV `total_ability_time` (2.2s) says.
pub const PLASMA_FIELD_TOTAL_TICKS: u16 = 76;
/// Minimum Magical damage per pass at distance 0, by level.
pub const PLASMA_FIELD_DAMAGE_MIN: [i32; 4] = RAZOR_PLASMA_FIELD.value("damage_min").ints();
/// Maximum Magical damage per pass at max radius, by level.
pub const PLASMA_FIELD_DAMAGE_MAX: [i32; 4] = RAZOR_PLASMA_FIELD.value("damage_max").ints();
/// Minimum movement slow percent at distance 0 (`5%`).
pub const PLASMA_FIELD_SLOW_MIN: i32 = RAZOR_PLASMA_FIELD.value("slow_min").first().int();
/// Maximum movement slow percent at max radius, by level (`25/30/35/40%`).
pub const PLASMA_FIELD_SLOW_MAX: [i32; 4] = RAZOR_PLASMA_FIELD.value("slow_max").ints();
/// Imported Plasma Field values affected by talents.
pub const PLASMA_FIELD_SLOW_DURATION_VALUE: &AbilityValue =
    RAZOR_PLASMA_FIELD.value("slow_duration");
pub const PLASMA_FIELD_SECOND_RING_DELAY_VALUE: &AbilityValue =
    RAZOR_PLASMA_FIELD.value("second_ring_delay");
pub const PLASMA_FIELD_SECOND_RING_REDUCTION_VALUE: &AbilityValue =
    RAZOR_PLASMA_FIELD.value("second_ring_reduction");

/// Mana Static Link costs, by level.
pub const STATIC_LINK_MANA: [i32; 4] = ints_of(RAZOR_STATIC_LINK.mana);
/// Ticks between Static Links, by level.
pub const STATIC_LINK_COOLDOWN: [u32; 4] = ticks_of(RAZOR_STATIC_LINK.cooldown);
/// Milliseconds of Static Link's cast point (`300`).
pub const STATIC_LINK_CAST_POINT_MS: u32 = RAZOR_STATIC_LINK.cast_point[0].0;
/// Base cast range of Static Link, in world units (`550`).
pub const STATIC_LINK_RANGE: i32 = RAZOR_STATIC_LINK.cast_range[0];
/// Extra buffer beyond cast range before Static Link breaks (`250`, total `800`).
pub const STATIC_LINK_BREAK_BUFFER: i32 =
    RAZOR_STATIC_LINK.value("drain_range_buffer").first().int();
/// Maximum active link duration, in ticks (`10.0s` = 300 ticks).
pub const STATIC_LINK_DRAIN_LENGTH_TICKS: u32 =
    RAZOR_STATIC_LINK.value("drain_length").ticks::<1>()[0];
/// Lingering buff/debuff duration after Static Link ends, by level, in ticks (`12/14/16/18s`).
pub const STATIC_LINK_DRAIN_DURATION_TICKS: [u32; 4] =
    RAZOR_STATIC_LINK.value("drain_duration").ticks();
/// Imported Static Link values affected by talents.
pub const STATIC_LINK_DRAIN_RATE_VALUE: &AbilityValue = RAZOR_STATIC_LINK.value("drain_rate");
pub const STATIC_LINK_ATTACK_SPEED_FACTOR_VALUE: &AbilityValue =
    RAZOR_STATIC_LINK.value("attack_speed_factor");

/// Storm Surge proc chance percent when attacked (`20%`).
pub const STORM_SURGE_CHANCE_PCT: i32 = RAZOR_STORM_SURGE.value("strike_pct_chance").first().int();
/// Maximum targets struck by a Storm Surge proc (`3`).
pub const STORM_SURGE_TARGET_COUNT: usize =
    RAZOR_STORM_SURGE.value("strike_target_count").first().int() as usize;
/// Storm Surge search radius, in world units (`700`, widened by AoE).
pub const STORM_SURGE_RADIUS: i32 = RAZOR_STORM_SURGE
    .value("strike_search_radius")
    .first()
    .int();
/// Storm Surge slow duration, in ticks (`1.0s` = 30 ticks).
pub const STORM_SURGE_SLOW_TICKS: u32 =
    RAZOR_STORM_SURGE.value("strike_slow_duration").ticks::<1>()[0];
/// Storm Surge base internal cooldown, in ticks (`2.5s` = 75 ticks).
pub const STORM_SURGE_INTERNAL_CD_TICKS: u32 =
    RAZOR_STORM_SURGE.value("strike_internal_cd").ticks::<1>()[0];
/// Imported Storm Surge values affected by talents or Aghanim's Shard.
pub const STORM_SURGE_DAMAGE_VALUE: &AbilityValue = RAZOR_STORM_SURGE.value("strike_damage");
pub const STORM_SURGE_SLOW_PCT_VALUE: &AbilityValue =
    RAZOR_STORM_SURGE.value("strike_move_slow_pct");
pub const STORM_SURGE_SHARD_CD_REDUCTION_VALUE: &AbilityValue =
    RAZOR_STORM_SURGE.value("strike_cd_reduction_during_storm");
pub const STORM_SURGE_SHARD_CHANCE_MULT_VALUE: &AbilityValue =
    RAZOR_STORM_SURGE.value("eye_of_the_storm_chance_multiplier");
pub const STORM_SURGE_SHARD_HIT_STORM_VALUE: &AbilityValue =
    RAZOR_STORM_SURGE.value("hit_targets_inside_eye_of_the_storm");

/// Unstable Current innate movement speed percent bonus per hero level (`+1%`).
pub const UNSTABLE_CURRENT_MOVE_PCT_PER_LEVEL: i32 = match RAZOR_UNSTABLE_CURRENT
    .value("movespeed_pct")
    .bonus("hero_levelup")
{
    crate::Bonus::HeroLevels { add, every: 1 } => add.int(),
    _ => panic!("expected hero_levelup +1 per level"),
};

/// Mana Eye of the Storm costs, by level.
pub const EYE_OF_THE_STORM_MANA: [i32; 3] = ints_of(RAZOR_EYE_OF_THE_STORM.mana);
/// Ticks between Eye of the Storm casts, by level.
pub const EYE_OF_THE_STORM_COOLDOWN: [u32; 3] = ticks_of(RAZOR_EYE_OF_THE_STORM.cooldown);
/// Base radius of Eye of the Storm, in world units (`500`, widened by AoE).
pub const EYE_OF_THE_STORM_RADIUS: i32 = RAZOR_EYE_OF_THE_STORM.value("radius").first().int();
/// Duration of Eye of the Storm, in ticks (`30.0s` = 900 ticks).
pub const EYE_OF_THE_STORM_DURATION_TICKS: u32 =
    RAZOR_EYE_OF_THE_STORM.value("duration").ticks::<1>()[0];
/// Physical damage per Eye of the Storm strike, by level (`60/75/90`).
pub const EYE_OF_THE_STORM_DAMAGE: [i32; 3] = RAZOR_EYE_OF_THE_STORM.value("damage").ints();
/// Armor reduction per Eye of the Storm strike (`1`).
pub const EYE_OF_THE_STORM_ARMOR_REDUCTION: i32 = RAZOR_EYE_OF_THE_STORM
    .value("armor_reduction")
    .first()
    .int();
/// Imported Eye of the Storm strike interval affected by the L20 talent.
pub const EYE_OF_THE_STORM_INTERVAL_VALUE: &AbilityValue =
    RAZOR_EYE_OF_THE_STORM.value("strike_interval");
