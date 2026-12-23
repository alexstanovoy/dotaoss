//! Gyrocopter's numbers, as of Dota 7.42a: read from
//! `scripts/npc/heroes/npc_dota_hero_gyrocopter.txt` through the generated `data.rs`,
//! by Dota's keys.

use super::data::{
    GYROCOPTER_AFTERBURNER, GYROCOPTER_CALL_DOWN, GYROCOPTER_FLAK_CANNON,
    GYROCOPTER_HOMING_MISSILE, GYROCOPTER_ROCKET_BARRAGE, GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY,
    NPC_DOTA_HERO_GYROCOPTER,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Gyrocopter turns, in brads per tick: his `MovementTurnRate`.
pub const GYROCOPTER_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_GYROCOPTER.turn_rate);

/// Mana Rocket Barrage costs (`75`).
pub const ROCKET_BARRAGE_MANA: [i32; 1] = ints_of(GYROCOPTER_ROCKET_BARRAGE.mana);
/// Ticks between Rocket Barrages, by level (`7/6.5/6/5.5s`).
pub const ROCKET_BARRAGE_COOLDOWN: [u32; 4] = ticks_of(GYROCOPTER_ROCKET_BARRAGE.cooldown);
/// Radius of Rocket Barrage (`400`, which no AoE bonus widens).
pub const ROCKET_BARRAGE_RADIUS: i32 = GYROCOPTER_ROCKET_BARRAGE.value("radius").first().int();
/// Ticks between consecutive Rocket Barrage rockets (`0.1s` = 3 ticks).
pub const ROCKET_BARRAGE_INTERVAL_TICKS: u32 = GYROCOPTER_ROCKET_BARRAGE
    .value("rocket_interval")
    .ticks::<1>()[0];
/// Duration of Rocket Barrage, in ticks (`3.0s` = 90 ticks).
pub const ROCKET_BARRAGE_DURATION_TICKS: u32 = GYROCOPTER_ROCKET_BARRAGE
    .value("barrage_duration")
    .ticks::<1>()[0];
/// Imported Rocket Barrage per-rocket Magical damage (`8/14/20/26`, `+14` L20L talent).
pub const ROCKET_BARRAGE_DAMAGE_VALUE: &AbilityValue =
    GYROCOPTER_ROCKET_BARRAGE.value("rocket_damage");

/// Mana Homing Missile costs (`120`).
pub const HOMING_MISSILE_MANA: [i32; 1] = ints_of(GYROCOPTER_HOMING_MISSILE.mana);
/// Ticks between Homing Missiles, by level (`26/21/16/11s`).
pub const HOMING_MISSILE_COOLDOWN: [u32; 4] = ticks_of(GYROCOPTER_HOMING_MISSILE.cooldown);
/// Cast range of Homing Missile (`1050`).
pub const HOMING_MISSILE_RANGE: i32 = GYROCOPTER_HOMING_MISSILE.cast_range[0];
/// Hero attacks needed to destroy Homing Missile (`3`).
pub const HOMING_MISSILE_HITS_TO_KILL: i32 = GYROCOPTER_HOMING_MISSILE
    .value("hits_to_kill")
    .first()
    .int();
/// Imported Homing Missile stun duration (`1.3/1.7/2.1/2.5s`, `+0.3s` L15R talent).
pub const HOMING_MISSILE_STUN_VALUE: &AbilityValue =
    GYROCOPTER_HOMING_MISSILE.value("stun_duration");
/// Imported Homing Missile impact Magical damage (`90/180/270/360`, `+25%` L10R talent).
pub const HOMING_MISSILE_DAMAGE_VALUE: &AbilityValue =
    GYROCOPTER_HOMING_MISSILE.value("hit_damage");
/// How far from Gyrocopter, towards its target, a Homing Missile appears (measured on build 7029).
pub const HOMING_MISSILE_START: i32 = 150;
/// Homing Missile pre-flight arming delay, in ticks (`2.5s` = 75 ticks).
pub const HOMING_MISSILE_PRE_FLIGHT_TICKS: u16 = GYROCOPTER_HOMING_MISSILE
    .value("pre_flight_time")
    .ticks::<1>()[0] as u16;
/// Homing Missile initial flight speed (`500` units/s).
pub const HOMING_MISSILE_SPEED: i32 = GYROCOPTER_HOMING_MISSILE.value("speed").first().int();
/// Homing Missile acceleration (`15` units/s²).
pub const HOMING_MISSILE_ACCELERATION: i32 = GYROCOPTER_HOMING_MISSILE
    .value("acceleration")
    .first()
    .int();
/// Homing Missile max distance cap (`1500`).
pub const HOMING_MISSILE_MAX_DISTANCE: i32 = GYROCOPTER_HOMING_MISSILE
    .value("max_distance")
    .first()
    .int();
/// Post-impact enemy vision duration, in ticks (`4.0s` = 120 ticks).
pub const HOMING_MISSILE_VISION_TICKS: u16 = GYROCOPTER_HOMING_MISSILE
    .value("enemy_vision_time")
    .ticks::<1>()[0] as u16;
/// Aghanim's Shard delay before Homing Missile fires Rocket Barrage, in ticks (`1.0s` = 30 ticks).
pub const HOMING_MISSILE_SHARD_DELAY_TICKS: u16 = GYROCOPTER_HOMING_MISSILE
    .value("shard_delay")
    .bonus("special_bonus_shard")
    .added()
    .secs()
    .ticks() as u16;
/// Aghanim's Shard Rocket Barrage search radius (`700`, widened by AoE).
pub const HOMING_MISSILE_SHARD_RADIUS: i32 = GYROCOPTER_HOMING_MISSILE
    .value("shard_radius")
    .bonus("special_bonus_shard")
    .added()
    .int();

/// Mana Flak Cannon costs, by level (`50/60/70/80`).
pub const FLAK_CANNON_MANA: [i32; 4] = ints_of(GYROCOPTER_FLAK_CANNON.mana);
/// Base ticks between Flak Cannons (`24s`, reduced by `6s` with the L25R talent).
pub const FLAK_CANNON_COOLDOWN: [u32; 1] = ticks_of(GYROCOPTER_FLAK_CANNON.cooldown);
/// Base radius of Flak Cannon (`1050`, widened by AoE).
pub const FLAK_CANNON_RADIUS: i32 = GYROCOPTER_FLAK_CANNON.value("radius").first().int();
/// Imported Flak Cannon attack count (`4/5/6/7`, `+3` L20R talent).
pub const FLAK_CANNON_MAX_ATTACKS_VALUE: &AbilityValue =
    GYROCOPTER_FLAK_CANNON.value("max_attacks");
/// Flak Cannon split projectile speed (`800`).
pub const FLAK_CANNON_PROJECTILE_SPEED: i32 = GYROCOPTER_FLAK_CANNON
    .value("projectile_speed")
    .first()
    .int();
/// Flak Cannon attack modifier effectiveness percent (`50%`).
pub const FLAK_CANNON_EFFECTIVENESS_PCT: i32 = GYROCOPTER_FLAK_CANNON
    .value("attack_effectiveness")
    .first()
    .int();
/// Flak Cannon buff duration, in ticks (`12.0s` = 360 ticks).
pub const FLAK_CANNON_DURATION_TICKS: u32 =
    GYROCOPTER_FLAK_CANNON.value("AbilityDuration").ticks::<1>()[0];

/// Base Afterburner duration in milliseconds (`4900ms`, `+100ms` per hero level).
pub const AFTERBURNER_BASE_DURATION_MS: u32 = GYROCOPTER_AFTERBURNER
    .value("bonus_movespeed_duration")
    .first()
    .0 as u32;
/// Imported Afterburner MS per hero hit (`1`, `x2` L25L talent).
pub const AFTERBURNER_HERO_MS_VALUE: &AbilityValue =
    GYROCOPTER_AFTERBURNER.value("bonus_movement_speed_per_hit");
/// Imported Afterburner MS per creep hit (`0.5`, `x2` L25L talent).
pub const AFTERBURNER_CREEP_MS_VALUE: &AbilityValue =
    GYROCOPTER_AFTERBURNER.value("bonus_movement_speed_per_hit_creep");

/// Side Gunner search range (`700`).
pub const SIDE_GUNNER_RANGE: i32 = GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY.cast_range[0];
/// Side Gunner fire interval, in ticks (`1.3s` = 39 ticks).
pub const SIDE_GUNNER_INTERVAL_TICKS: u16 = GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY
    .value("sidegunner_fire_rate")
    .ticks::<1>()[0] as u16;
/// Side Gunner item potency percent (`75%`).
pub const SIDE_GUNNER_EFFECTIVENESS_PCT: i32 = GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY
    .value("attack_effectiveness")
    .first()
    .int();

/// Mana Call Down costs, by level (`150/200/250`).
pub const CALL_DOWN_MANA: [i32; 3] = ints_of(GYROCOPTER_CALL_DOWN.mana);
/// Base ticks between Call Downs, by level (`75/65/55s`; `-10s` L15L talent).
pub const CALL_DOWN_COOLDOWN: [u32; 3] = ticks_of(GYROCOPTER_CALL_DOWN.cooldown);
/// Milliseconds of Call Down's cast point (`300ms`).
pub const CALL_DOWN_CAST_POINT_MS: u32 = GYROCOPTER_CALL_DOWN.cast_point[0].0;
/// Cast range of Call Down (`1000`).
pub const CALL_DOWN_RANGE: i32 = GYROCOPTER_CALL_DOWN.cast_range[0];
/// Call Down Magical damage per strike, by level (`200/350/500`).
pub const CALL_DOWN_DAMAGE: [i32; 3] = GYROCOPTER_CALL_DOWN.value("damage").ints();
/// Call Down slow percent (`60%`).
pub const CALL_DOWN_SLOW_PCT: i32 = GYROCOPTER_CALL_DOWN.value("slow").first().int();
/// Call Down slow duration, in ticks (`4.0s` = 120 ticks).
pub const CALL_DOWN_SLOW_TICKS: u32 = GYROCOPTER_CALL_DOWN.value("slow_duration").ticks::<1>()[0];
/// Base radius of each Call Down strike (`425`, widened by AoE).
pub const CALL_DOWN_RADIUS: i32 = GYROCOPTER_CALL_DOWN.value("radius").first().int();
/// Initial delay before first Call Down strike, in ticks (`2.0s` = 60 ticks).
pub const CALL_DOWN_FIRST_DELAY_TICKS: u16 = GYROCOPTER_CALL_DOWN
    .value("missile_delay_tooltip")
    .ticks::<1>()[0] as u16;
/// Delay between consecutive Call Down strikes, in ticks (`1.0s` = 30 ticks).
pub const CALL_DOWN_STRIKE_DELAY_TICKS: u16 =
    GYROCOPTER_CALL_DOWN.value("strike_delay").ticks::<1>()[0] as u16;
/// Number of Call Down strikes (`3`).
pub const CALL_DOWN_TOTAL_STRIKES: u8 =
    GYROCOPTER_CALL_DOWN.value("total_strikes").first().int() as u8;
/// Distance between consecutive Call Down strike centers (`500` units).
pub const CALL_DOWN_STRIKE_SEPARATION: i32 = GYROCOPTER_CALL_DOWN
    .value("strike_separation")
    .first()
    .int();
