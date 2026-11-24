//! Queen of Pain's numbers, as of Dota 7.42: read from the install's
//! `scripts/npc/heroes/npc_dota_hero_queenofpain.txt` through the generated
//! `heroes_data.rs`, by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_QUEENOFPAIN, QUEENOFPAIN_BLINK, QUEENOFPAIN_SCREAM_OF_PAIN,
    QUEENOFPAIN_SHADOW_STRIKE, QUEENOFPAIN_SONIC_WAVE, QUEENOFPAIN_SUCCUBUS,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Queen of Pain turns, in brads per tick: her `MovementTurnRate`.
pub const QOP_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_QUEENOFPAIN.turn_rate);

/// Mana Shadow Strike costs, by level.
pub const SHADOW_STRIKE_MANA: [i32; 4] = ints_of(QUEENOFPAIN_SHADOW_STRIKE.mana);
/// Ticks between Shadow Strikes, by level.
pub const SHADOW_STRIKE_COOLDOWN: [u32; 4] = ticks_of(QUEENOFPAIN_SHADOW_STRIKE.cooldown);
/// Milliseconds of Shadow Strike's cast point.
pub const SHADOW_STRIKE_CAST_POINT_MS: u32 = QUEENOFPAIN_SHADOW_STRIKE.cast_point[0].0;
/// Cast range of Shadow Strike, by level, in world units.
pub const SHADOW_STRIKE_RANGE: [i32; 4] = ints_of(QUEENOFPAIN_SHADOW_STRIKE.cast_range);
/// Initial magical damage of Shadow Strike, by level.
pub const SHADOW_STRIKE_INITIAL_DAMAGE: [i32; 4] =
    QUEENOFPAIN_SHADOW_STRIKE.value("strike_damage").ints();
/// Periodic magical damage per tick of Shadow Strike, by level.
pub const SHADOW_STRIKE_DOT_DAMAGE: [i32; 4] =
    QUEENOFPAIN_SHADOW_STRIKE.value("duration_damage").ints();
/// Initial movement speed slow percent (negative in VPK, e.g. -25..-55), by level.
pub const SHADOW_STRIKE_SLOW_PCT: [i32; 4] =
    QUEENOFPAIN_SHADOW_STRIKE.value("movement_slow").ints();
/// Shadow Strike projectile speed, in world units per second.
pub const SHADOW_STRIKE_PROJECTILE_SPEED: i32 = QUEENOFPAIN_SHADOW_STRIKE
    .value("projectile_speed")
    .first()
    .int();
/// Shadow Strike duration in ticks (`13.0s`).
pub const SHADOW_STRIKE_DURATION_TICKS: u32 =
    QUEENOFPAIN_SHADOW_STRIKE.value("duration").ticks::<1>()[0];
/// Imported Shadow Strike damage interval affected by the L15 talent (`3.0s` / `2.0s`).
pub const SHADOW_STRIKE_INTERVAL_VALUE: &AbilityValue =
    QUEENOFPAIN_SHADOW_STRIKE.value("damage_interval");
/// Imported Shadow Strike bonus attack speed affected by the L10 talent (`+35`).
pub const SHADOW_STRIKE_ATTACK_SPEED_VALUE: &AbilityValue =
    QUEENOFPAIN_SHADOW_STRIKE.value("attack_speed");
/// Imported Shadow Strike Scepter AoE radius (`0` / `300`).
pub const SHADOW_STRIKE_AOE_VALUE: &AbilityValue = QUEENOFPAIN_SHADOW_STRIKE.value("aoe_radius");
/// Imported Shadow Strike Scepter Scream-on-end flag (`0` / `1`).
pub const SHADOW_STRIKE_GENERATE_SCREAM_VALUE: &AbilityValue =
    QUEENOFPAIN_SHADOW_STRIKE.value("generate_scream");
/// Health share (percent) below which a Shadow Striked ally may be denied (Dota 2: `< 25%`).
pub const SHADOW_STRIKE_DENY_HP_PCT: i32 = 25;

/// Mana Blink costs.
pub const QOP_BLINK_MANA: [i32; 1] = ints_of(QUEENOFPAIN_BLINK.mana);
/// Ticks between Blinks, by level (before L25 talent).
pub const QOP_BLINK_COOLDOWN: [u32; 4] = ticks_of(QUEENOFPAIN_BLINK.cooldown);
/// Milliseconds of Blink's cast point (`0.33s`).
pub const QOP_BLINK_CAST_POINT_MS: u32 = QUEENOFPAIN_BLINK.cast_point[0].0;
/// Maximum Blink range, by level, in world units.
pub const QOP_BLINK_RANGE: [i32; 4] = ints_of(QUEENOFPAIN_BLINK.cast_range);
/// Minimum Blink range, in world units.
pub const QOP_BLINK_MIN_RANGE: i32 = QUEENOFPAIN_BLINK.value("min_blink_range").first().int();
/// Imported Blink Shard magical burst damage (`0` / `125`).
pub const QOP_BLINK_SHARD_DAMAGE_VALUE: &AbilityValue = QUEENOFPAIN_BLINK.value("shard_damage");
/// Imported Blink Shard silence duration (`0` / `1.75s`).
pub const QOP_BLINK_SHARD_DURATION_VALUE: &AbilityValue = QUEENOFPAIN_BLINK.value("shard_duration");
/// Imported Blink Shard AoE radius (`0` / `300`).
pub const QOP_BLINK_SHARD_AOE_VALUE: &AbilityValue = QUEENOFPAIN_BLINK.value("shard_aoe");

/// Mana Scream of Pain costs.
pub const SCREAM_OF_PAIN_MANA: [i32; 1] = ints_of(QUEENOFPAIN_SCREAM_OF_PAIN.mana);
/// Ticks between Screams of Pain, by level.
pub const SCREAM_OF_PAIN_COOLDOWN: [u32; 4] = ticks_of(QUEENOFPAIN_SCREAM_OF_PAIN.cooldown);
/// Milliseconds of Scream of Pain's cast point (`0ms`, instant).
pub const SCREAM_OF_PAIN_CAST_POINT_MS: u32 = QUEENOFPAIN_SCREAM_OF_PAIN.cast_point[0].0;
/// Base radius of Scream of Pain, in world units (`600`).
pub const SCREAM_OF_PAIN_RADIUS: i32 = QUEENOFPAIN_SCREAM_OF_PAIN
    .value("area_of_effect")
    .first()
    .int();
/// Scream of Pain homing projectile speed, in world units per second (`900`).
pub const SCREAM_OF_PAIN_PROJECTILE_SPEED: i32 = QUEENOFPAIN_SCREAM_OF_PAIN
    .value("projectile_speed")
    .first()
    .int();
/// Imported Scream of Pain damage affected by the L20 talent.
pub const SCREAM_OF_PAIN_DAMAGE_VALUE: &AbilityValue = QUEENOFPAIN_SCREAM_OF_PAIN.value("damage");
/// Percent of pre-reduction Scream of Pain damage dealt to enemy heroes reflected back to QoP (`25%`).
pub const SCREAM_OF_PAIN_SELF_REFLECT_PCT: i32 = QUEENOFPAIN_SCREAM_OF_PAIN
    .value("damage_reflected_to_self")
    .first()
    .int();

/// Mana Sonic Wave costs, by level.
pub const SONIC_WAVE_MANA: [i32; 3] = ints_of(QUEENOFPAIN_SONIC_WAVE.mana);
/// Ticks between Sonic Waves, by level (before L20 talent).
pub const SONIC_WAVE_COOLDOWN: [u32; 3] = ticks_of(QUEENOFPAIN_SONIC_WAVE.cooldown);
/// Milliseconds of Sonic Wave's cast point (`0.452s`).
pub const SONIC_WAVE_CAST_POINT_MS: u32 = QUEENOFPAIN_SONIC_WAVE.cast_point[0].0;
/// Cast range of Sonic Wave, in world units (`700`).
pub const SONIC_WAVE_RANGE: i32 = QUEENOFPAIN_SONIC_WAVE.cast_range[0];
/// Starting cone radius of Sonic Wave, in world units (`100`).
pub const SONIC_WAVE_STARTING_AOE: i32 = QUEENOFPAIN_SONIC_WAVE.value("starting_aoe").first().int();
/// Travel distance of Sonic Wave, in world units (`900`).
pub const SONIC_WAVE_DISTANCE: i32 = QUEENOFPAIN_SONIC_WAVE.value("distance").first().int();
/// Final cone radius of Sonic Wave, in world units (`450`, widened by AoE bonus).
pub const SONIC_WAVE_FINAL_AOE: i32 = QUEENOFPAIN_SONIC_WAVE.value("final_aoe").first().int();
/// Travel speed of Sonic Wave, in world units per second (live Dota 7.42: `1012.5` = `900 * 9 / 8`).
pub const SONIC_WAVE_SPEED: i32 = QUEENOFPAIN_SONIC_WAVE.value("speed").first().int() * 9 / 8;
/// Imported Sonic Wave total Pure damage affected by the L25 talent.
pub const SONIC_WAVE_DAMAGE_VALUE: &AbilityValue = QUEENOFPAIN_SONIC_WAVE.value("damage");
/// Ticks between Sonic Wave damage ticks (`0.1s` = 3 ticks).
pub const SONIC_WAVE_TICK_RATE_TICKS: u32 =
    QUEENOFPAIN_SONIC_WAVE.value("tick_rate").ticks::<1>()[0];
/// Knockback distance of Sonic Wave, in world units (`350`, widened by AoE bonus).
pub const SONIC_WAVE_KNOCKBACK_DISTANCE: i32 = QUEENOFPAIN_SONIC_WAVE
    .value("knockback_distance")
    .first()
    .int();
/// Knockback & damage-over-time duration of Sonic Wave, in ticks (`1.4s` = 42 ticks).
pub const SONIC_WAVE_KNOCKBACK_TICKS: u32 = QUEENOFPAIN_SONIC_WAVE
    .value("knockback_duration")
    .ticks::<1>()[0];

/// Succubus far spell lifesteal percent (`3%`).
pub const SUCCUBUS_FAR_LIFESTEAL_PCT: i32 =
    QUEENOFPAIN_SUCCUBUS.value("spell_lifesteal").first().int();
/// Succubus close spell lifesteal percent (`17%`).
pub const SUCCUBUS_CLOSE_LIFESTEAL_PCT: i32 = QUEENOFPAIN_SUCCUBUS
    .value("spell_lifesteal_close")
    .first()
    .int();
/// Succubus close radius, in world units (`150`, widened by AoE bonus).
pub const SUCCUBUS_CLOSE_RADIUS: i32 = QUEENOFPAIN_SUCCUBUS.value("close_radius").first().int();
/// Succubus max radius, in world units (`800`, widened by AoE bonus).
pub const SUCCUBUS_MAX_RADIUS: i32 = QUEENOFPAIN_SUCCUBUS.value("max_radius").first().int();
