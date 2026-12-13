//! Death Prophet's numbers, read from her imported Dota 7.42 hero script.
//! Re-exported from [`crate::rules`].

use crate::AbilityValue;
use crate::hero_data::{ints_of, ticks_of, turn_rate_brads};

use super::data::{
    DEATH_PROPHET_CARRION_SWARM, DEATH_PROPHET_EXORCISM, DEATH_PROPHET_SILENCE,
    DEATH_PROPHET_SPIRIT_SIPHON, DEATH_PROPHET_WITCHCRAFT, NPC_DOTA_HERO_DEATH_PROPHET,
};

/// Death Prophet's turn rate in brads a tick (`MovementTurnRate` 0.8).
pub const DEATH_PROPHET_TURN_RATE_BRADS: u16 =
    turn_rate_brads(NPC_DOTA_HERO_DEATH_PROPHET.turn_rate);

// Q — Crypt Swarm (`death_prophet_carrion_swarm`).
pub const CRYPT_SWARM_MANA: [i32; 4] = ints_of(DEATH_PROPHET_CARRION_SWARM.mana);
pub const CRYPT_SWARM_COOLDOWN: [u32; 4] = ticks_of(DEATH_PROPHET_CARRION_SWARM.cooldown);
pub const CRYPT_SWARM_CAST_POINT_MS: u32 = DEATH_PROPHET_CARRION_SWARM.cast_point[0].0;
pub const CRYPT_SWARM_RANGE: i32 = DEATH_PROPHET_CARRION_SWARM.cast_range[0];
pub const CRYPT_SWARM_DAMAGE_VALUE: &AbilityValue = DEATH_PROPHET_CARRION_SWARM.value("damage");
pub const CRYPT_SWARM_START_RADIUS: i32 = DEATH_PROPHET_CARRION_SWARM
    .value("start_radius")
    .first()
    .int();
pub const CRYPT_SWARM_END_RADIUS: i32 = DEATH_PROPHET_CARRION_SWARM
    .value("end_radius")
    .first()
    .int();
pub const CRYPT_SWARM_TRAVEL_RANGE: i32 = DEATH_PROPHET_CARRION_SWARM.value("range").first().int();
pub const CRYPT_SWARM_SPEED: i32 = DEATH_PROPHET_CARRION_SWARM.value("speed").first().int();
pub const CRYPT_SWARM_SHARD_DEBUFF_VALUE: &AbilityValue =
    DEATH_PROPHET_CARRION_SWARM.value("apply_debuff");
pub const CRYPT_SWARM_SHARD_SLOW_PCT_VALUE: &AbilityValue =
    DEATH_PROPHET_CARRION_SWARM.value("slow_movement_pct");
pub const CRYPT_SWARM_SHARD_SLOW_DURATION_VALUE: &AbilityValue =
    DEATH_PROPHET_CARRION_SWARM.value("slow_duration");
pub const CRYPT_SWARM_CHARGES_VALUE: &AbilityValue =
    DEATH_PROPHET_CARRION_SWARM.value("AbilityCharges");
pub const CRYPT_SWARM_RESTORE_VALUE: &AbilityValue =
    DEATH_PROPHET_CARRION_SWARM.value("AbilityChargeRestoreTime");

// W — Silence (`death_prophet_silence`).
pub const DP_SILENCE_MANA: [i32; 4] = ints_of(DEATH_PROPHET_SILENCE.mana);
pub const DP_SILENCE_COOLDOWN: [u32; 4] = ticks_of(DEATH_PROPHET_SILENCE.cooldown);
pub const DP_SILENCE_CAST_POINT_MS: u32 = DEATH_PROPHET_SILENCE.cast_point[0].0;
pub const DP_SILENCE_RANGE: i32 = DEATH_PROPHET_SILENCE.cast_range[0];
pub const DP_SILENCE_RADIUS_VALUE: &AbilityValue = DEATH_PROPHET_SILENCE.value("radius");
pub const DP_SILENCE_PROJECTILE_SPEED: i32 = DEATH_PROPHET_SILENCE
    .value("projectile_speed")
    .first()
    .int();
pub const DP_SILENCE_DURATION_TICKS: [u32; 4] =
    DEATH_PROPHET_SILENCE.value("AbilityDuration").ticks();

// E — Spirit Siphon (`death_prophet_spirit_siphon`).
pub const SPIRIT_SIPHON_MANA: [i32; 1] = ints_of(DEATH_PROPHET_SPIRIT_SIPHON.mana);
pub const SPIRIT_SIPHON_COOLDOWN: [u32; 1] = [0];
pub const SPIRIT_SIPHON_CAST_POINT_MS: u32 = DEATH_PROPHET_SPIRIT_SIPHON.cast_point[0].0;
pub const SPIRIT_SIPHON_RANGE: i32 = DEATH_PROPHET_SPIRIT_SIPHON.cast_range[0];
pub const SPIRIT_SIPHON_BUFFER: i32 = DEATH_PROPHET_SPIRIT_SIPHON
    .value("siphon_buffer")
    .first()
    .int();
pub const SPIRIT_SIPHON_DPS: [i32; 4] = DEATH_PROPHET_SPIRIT_SIPHON.value("damage").ints();
pub const SPIRIT_SIPHON_DURATION_TICKS: u32 = DEATH_PROPHET_SPIRIT_SIPHON
    .value("haunt_duration")
    .first()
    .secs()
    .ticks();
pub const SPIRIT_SIPHON_CHARGES: [i32; 4] =
    DEATH_PROPHET_SPIRIT_SIPHON.value("AbilityCharges").ints();
pub const SPIRIT_SIPHON_RESTORE_VALUE: &AbilityValue =
    DEATH_PROPHET_SPIRIT_SIPHON.value("AbilityChargeRestoreTime");
pub const SPIRIT_SIPHON_MAX_HP_PCT_VALUE: &AbilityValue =
    DEATH_PROPHET_SPIRIT_SIPHON.value("max_health_damage_pct");
pub const SPIRIT_SIPHON_ATTACK_SLOW_VALUE: &AbilityValue =
    DEATH_PROPHET_SPIRIT_SIPHON.value("attack_slow");
/// Spirit Siphon ticks 4 times per second (`0.25s`, alternating `0.267s`/`0.233s` at 30 Hz).
pub const SPIRIT_SIPHON_BEATS_PER_SECOND: u32 = 4;

// Innate — Witchcraft (`death_prophet_witchcraft`).
pub const WITCHCRAFT_SPIRITS_VALUE: &AbilityValue = DEATH_PROPHET_WITCHCRAFT.value("spirits");
pub const WITCHCRAFT_RADIUS: i32 = DEATH_PROPHET_WITCHCRAFT.value("radius").first().int();
pub const WITCHCRAFT_SPIRIT_SPEED: i32 =
    DEATH_PROPHET_WITCHCRAFT.value("spirit_speed").first().int();
/// Outbound attack-spirit projectile speed of Witchcraft (`2 * 650 = 1300` u/s in live Dota 7.42).
pub const WITCHCRAFT_ATTACK_SPIRIT_SPEED: i32 = WITCHCRAFT_SPIRIT_SPEED * 2;
pub const WITCHCRAFT_MAX_DISTANCE: i32 =
    DEATH_PROPHET_WITCHCRAFT.value("max_distance").first().int();
pub const WITCHCRAFT_GIVE_UP_DISTANCE: i32 = DEATH_PROPHET_WITCHCRAFT
    .value("give_up_distance")
    .first()
    .int();
pub const WITCHCRAFT_BASE_ATTACK_PCT: i32 = DEATH_PROPHET_WITCHCRAFT
    .value("attack_damage_pct")
    .first()
    .int();
pub const WITCHCRAFT_BUILDING_PCT: i32 = DEATH_PROPHET_WITCHCRAFT
    .value("building_damage_pct")
    .first()
    .int();
pub const WITCHCRAFT_SPIRIT_DURATION_TICKS: u32 = DEATH_PROPHET_WITCHCRAFT
    .value("spirit_duration")
    .first()
    .secs()
    .ticks();
pub const WITCHCRAFT_HEAL_PCT: i32 = DEATH_PROPHET_WITCHCRAFT.value("heal_percent").first().int();
/// Witchcraft grants `+0.5%` (`50` basis points) movement speed per hero level.
pub const WITCHCRAFT_MS_BP_PER_LEVEL: i32 = 50;

// R — Exorcism (`death_prophet_exorcism`).
pub const EXORCISM_MANA: [i32; 3] = ints_of(DEATH_PROPHET_EXORCISM.mana);
pub const EXORCISM_COOLDOWN: [u32; 3] = ticks_of(DEATH_PROPHET_EXORCISM.cooldown);
pub const EXORCISM_CAST_POINT_MS: u32 = DEATH_PROPHET_EXORCISM.cast_point[0].0;
pub const EXORCISM_DURATION_TICKS: u32 = DEATH_PROPHET_EXORCISM
    .value("AbilityDuration")
    .first()
    .secs()
    .ticks();
pub const EXORCISM_RADIUS: i32 = DEATH_PROPHET_EXORCISM.value("radius").first().int();
pub const EXORCISM_SPIRITS_VALUE: &AbilityValue = DEATH_PROPHET_EXORCISM.value("spirits");
pub const EXORCISM_SPIRIT_SPEED: i32 = DEATH_PROPHET_EXORCISM.value("spirit_speed").first().int();
pub const EXORCISM_MAX_DISTANCE: i32 = DEATH_PROPHET_EXORCISM.value("max_distance").first().int();
pub const EXORCISM_GIVE_UP_DISTANCE: i32 = DEATH_PROPHET_EXORCISM
    .value("give_up_distance")
    .first()
    .int();
pub const EXORCISM_MIN_DAMAGE: [i32; 3] = DEATH_PROPHET_EXORCISM.value("min_damage").ints();
pub const EXORCISM_MAX_DAMAGE: [i32; 3] = DEATH_PROPHET_EXORCISM.value("max_damage").ints();
pub const EXORCISM_HEAL_PCT: i32 = DEATH_PROPHET_EXORCISM.value("heal_percent").first().int();
pub const EXORCISM_UNSLOWABLE_VALUE: &AbilityValue = DEATH_PROPHET_EXORCISM.value("unslowable");
/// Exorcism spawns spirits at `0.25s` intervals (4 per second).
pub const EXORCISM_SPAWNS_PER_SECOND: u32 = 4;
/// Exorcism spirits deal `50%` damage to buildings.
pub const EXORCISM_BUILDING_PCT: i32 = 50;
