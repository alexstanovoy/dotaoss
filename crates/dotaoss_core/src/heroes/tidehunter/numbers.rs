//! Tidehunter's numbers, as of Dota 7.42: read from
//! `scripts/npc/heroes/npc_dota_hero_tidehunter.txt` through the generated `data.rs`.

use super::data::{
    NPC_DOTA_HERO_TIDEHUNTER, TIDEHUNTER_ANCHOR_SMASH, TIDEHUNTER_DEAD_IN_THE_WATER,
    TIDEHUNTER_GUSH, TIDEHUNTER_KRAKEN_SHELL, TIDEHUNTER_LEVIATHANS_CATCH, TIDEHUNTER_RAVAGE,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Tidehunter turns, in brads per tick: his `MovementTurnRate`.
pub const TIDEHUNTER_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_TIDEHUNTER.turn_rate);

/// Mana Gush costs, by level (`100`).
pub const GUSH_MANA: [i32; 4] = [ints_of::<1>(TIDEHUNTER_GUSH.mana)[0]; 4];
/// Ticks between Gushes without Scepter (`12s`).
pub const GUSH_COOLDOWN: [u32; 4] = [ticks_of::<1>(TIDEHUNTER_GUSH.cooldown)[0]; 4];
/// Milliseconds of Gush's cast point (`300ms`).
pub const GUSH_CAST_POINT_MS: u32 = TIDEHUNTER_GUSH.cast_point[0].0;
/// Cast range of Gush without Scepter (`700`).
pub const GUSH_RANGE: i32 = TIDEHUNTER_GUSH.cast_range[0];
/// Gush tracking projectile speed (`2500` u/s).
pub const GUSH_PROJECTILE_SPEED: i32 = TIDEHUNTER_GUSH.value("projectile_speed").first().int();
/// Gush debuff duration, in ticks (`4.0s` = 120 ticks).
pub const GUSH_DURATION_TICKS: u32 = TIDEHUNTER_GUSH.value("AbilityDuration").ticks::<1>()[0];
/// Base Magical damage of Gush, by level (`100/160/220/280`).
pub const GUSH_DAMAGE: [i32; 4] = TIDEHUNTER_GUSH.value("gush_damage").ints();
/// Imported Gush values affected by talents or Scepter.
pub const GUSH_DAMAGE_VALUE: &AbilityValue = TIDEHUNTER_GUSH.value("gush_damage");
pub const GUSH_SLOW_VALUE: &AbilityValue = TIDEHUNTER_GUSH.value("movement_speed");
pub const GUSH_ARMOR_VALUE: &AbilityValue = TIDEHUNTER_GUSH.value("negative_armor");
/// Aghanim's Scepter Gush line wave speed (`1500` u/s).
pub const GUSH_SCEPTER_SPEED: i32 = TIDEHUNTER_GUSH
    .value("speed_scepter")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter Gush line wave radius (`260`, widened by AoE).
pub const GUSH_SCEPTER_AOE: i32 = TIDEHUNTER_GUSH
    .value("aoe_scepter")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter Gush cooldown, in ticks (`7s`).
pub const GUSH_SCEPTER_COOLDOWN_TICKS: u32 = TIDEHUNTER_GUSH
    .value("cooldown_scepter")
    .bonus("special_bonus_scepter")
    .added()
    .secs()
    .ticks();
/// Aghanim's Scepter Gush cast range and travel distance (`2200`).
pub const GUSH_SCEPTER_RANGE: i32 = TIDEHUNTER_GUSH
    .value("cast_range_scepter")
    .bonus("special_bonus_scepter")
    .added()
    .int();

/// Mana Kraken Shell active costs (`45`).
pub const KRAKEN_SHELL_MANA: [i32; 4] = [ints_of::<1>(TIDEHUNTER_KRAKEN_SHELL.mana)[0]; 4];
/// Ticks between Kraken Shell actives (`30s`).
pub const KRAKEN_SHELL_COOLDOWN: [u32; 4] = [ticks_of::<1>(TIDEHUNTER_KRAKEN_SHELL.cooldown)[0]; 4];
/// Milliseconds of Kraken Shell's cast point (`0ms`).
pub const KRAKEN_SHELL_CAST_POINT_MS: u32 = TIDEHUNTER_KRAKEN_SHELL.cast_point[0].0;
/// Passive physical attack damage block, by level (`15/35/55/75`).
pub const KRAKEN_SHELL_BLOCK: [i32; 4] = TIDEHUNTER_KRAKEN_SHELL.value("damage_reduction").ints();
/// Damage block penalty percent against creeps (`50%`).
pub const KRAKEN_SHELL_CREEP_PENALTY_PCT: i32 = TIDEHUNTER_KRAKEN_SHELL
    .value("creep_reduction_penalty_pct")
    .first()
    .int();
/// Active Kraken Shell damage block effectiveness percent (`200%`).
pub const KRAKEN_SHELL_ACTIVE_EFFECTIVENESS_PCT: i32 = TIDEHUNTER_KRAKEN_SHELL
    .value("active_pct_effectiveness")
    .first()
    .int();
/// Active Kraken Shell self movement speed penalty percent (`40%`).
pub const KRAKEN_SHELL_ACTIVE_SLOW_PCT: i32 = TIDEHUNTER_KRAKEN_SHELL
    .value("active_move_speed_penalty_pct")
    .first()
    .int();
/// Active Kraken Shell duration, in ticks (`4.0s` = 120 ticks).
pub const KRAKEN_SHELL_ACTIVE_DURATION_TICKS: u32 = TIDEHUNTER_KRAKEN_SHELL
    .value("active_duration")
    .ticks::<1>()[0];
/// Player damage threshold triggering Strong Dispel, by level (`600/550/500/450`).
pub const KRAKEN_SHELL_CLEANSE_THRESHOLD: [i32; 4] =
    TIDEHUNTER_KRAKEN_SHELL.value("damage_cleanse").ints();
/// Interval without player damage before accumulated damage resets, in ticks (`7.0s` = 210 ticks).
pub const KRAKEN_SHELL_RESET_TICKS: u32 = TIDEHUNTER_KRAKEN_SHELL
    .value("damage_reset_interval")
    .ticks::<1>()[0];
/// Imported Kraken Shell value for L20 Anchor Smash on cleanse (`50%` damage).
pub const KRAKEN_SHELL_SMASH_ON_PURGE_VALUE: &AbilityValue =
    TIDEHUNTER_KRAKEN_SHELL.value("smash_on_purge");

/// Mana Anchor Smash costs, by level (`40/45/50/55`).
pub const ANCHOR_SMASH_MANA: [i32; 4] = ints_of(TIDEHUNTER_ANCHOR_SMASH.mana);
/// Ticks between Anchor Smashes, by level (`7/6/5/4s`).
pub const ANCHOR_SMASH_COOLDOWN: [u32; 4] = ticks_of(TIDEHUNTER_ANCHOR_SMASH.cooldown);
/// Milliseconds of Anchor Smash's cast point (`400ms`).
pub const ANCHOR_SMASH_CAST_POINT_MS: u32 = TIDEHUNTER_ANCHOR_SMASH.cast_point[0].0;
/// Bonus physical attack damage of Anchor Smash, by level (`50/100/150/200`).
pub const ANCHOR_SMASH_BONUS_DAMAGE: [i32; 4] =
    TIDEHUNTER_ANCHOR_SMASH.value("attack_damage").ints();
/// Additional radius added on top of Tidehunter's current attack range (`225`, widened by AoE).
pub const ANCHOR_SMASH_ADDITIONAL_RANGE: i32 = TIDEHUNTER_ANCHOR_SMASH
    .value("additional_range")
    .first()
    .int();
/// Base Anchor Smash debuff duration, in ticks (`6.0s` = 180 ticks).
pub const ANCHOR_SMASH_DURATION_TICKS: u32 = TIDEHUNTER_ANCHOR_SMASH
    .value("reduction_duration")
    .ticks::<4>()[0];
/// Imported Anchor Smash values affected by talents.
pub const ANCHOR_SMASH_REDUCTION_VALUE: &AbilityValue =
    TIDEHUNTER_ANCHOR_SMASH.value("damage_reduction");
pub const ANCHOR_SMASH_BUILDING_PCT_VALUE: &AbilityValue =
    TIDEHUNTER_ANCHOR_SMASH.value("building_pct_damage");

/// Mana Dead in the Water costs (`110`).
pub const DEAD_IN_THE_WATER_MANA: [i32; 1] = ints_of(TIDEHUNTER_DEAD_IN_THE_WATER.mana);
/// Ticks between Dead in the Water casts (`35s`).
pub const DEAD_IN_THE_WATER_COOLDOWN: [u32; 1] = ticks_of(TIDEHUNTER_DEAD_IN_THE_WATER.cooldown);
/// Milliseconds of Dead in the Water's cast point (`300ms`).
pub const DEAD_IN_THE_WATER_CAST_POINT_MS: u32 = TIDEHUNTER_DEAD_IN_THE_WATER.cast_point[0].0;
/// Cast range of Dead in the Water (`350`).
pub const DEAD_IN_THE_WATER_RANGE: i32 = TIDEHUNTER_DEAD_IN_THE_WATER.cast_range[0];
/// Hero attacks required to destroy the Dead in the Water anchor (`4`).
pub const DEAD_IN_THE_WATER_ATTACKS: u8 = TIDEHUNTER_DEAD_IN_THE_WATER
    .value("attacks_to_destroy")
    .first()
    .int() as u8;
/// Maximum movement speed while dragging the anchor (`100`).
pub const DEAD_IN_THE_WATER_MAX_SPEED: i32 = TIDEHUNTER_DEAD_IN_THE_WATER
    .value("max_movement_speed")
    .first()
    .int();
/// Chain length before the victim must drag the anchor (`350`).
pub const DEAD_IN_THE_WATER_CHAIN_LENGTH: i32 = TIDEHUNTER_DEAD_IN_THE_WATER
    .value("chain_length")
    .first()
    .int();
/// Duration of Dead in the Water, in ticks (`10s` = 300 ticks).
pub const DEAD_IN_THE_WATER_DURATION_TICKS: u32 =
    TIDEHUNTER_DEAD_IN_THE_WATER.value("duration").ticks::<1>()[0];
/// Projectile speed of Dead in the Water (`1000` u/s).
pub const DEAD_IN_THE_WATER_PROJECTILE_SPEED: i32 = TIDEHUNTER_DEAD_IN_THE_WATER
    .value("projectile_speed")
    .first()
    .int();
/// Forward offset from Tidehunter toward the victim where Dead in the Water drops its anchor (`50` u).
pub const DEAD_IN_THE_WATER_ANCHOR_OFFSET: i32 =
    dotaoss_data::measured::DEAD_IN_THE_WATER_ANCHOR_OFFSET;

/// Mana Ravage costs, by level (`125/225/325`).
pub const RAVAGE_MANA: [i32; 3] = ints_of(TIDEHUNTER_RAVAGE.mana);
/// Ticks between Ravages, by level (`150/145/140s`).
pub const RAVAGE_COOLDOWN: [u32; 3] = ticks_of(TIDEHUNTER_RAVAGE.cooldown);
/// Milliseconds of Ravage's cast point (`300ms`).
pub const RAVAGE_CAST_POINT_MS: u32 = TIDEHUNTER_RAVAGE.cast_point[0].0;
/// Base maximum radius of Ravage's expanding ring (`1250`, widened by AoE).
pub const RAVAGE_RADIUS: i32 = TIDEHUNTER_RAVAGE.value("radius").first().int();
/// Expanding ring speed of Ravage (`725` u/s).
pub const RAVAGE_SPEED: i32 = TIDEHUNTER_RAVAGE.value("speed").first().int();
/// Base Magical damage of Ravage, by level (`275/365/455`).
pub const RAVAGE_DAMAGE: [i32; 3] = TIDEHUNTER_RAVAGE.value("AbilityDamage").ints();
/// Imported Ravage stun duration value affected by the level-25 talent.
pub const RAVAGE_DURATION_VALUE: &AbilityValue = TIDEHUNTER_RAVAGE.value("duration");
/// Starting ring radius of Ravage's tentacle wave (`250` u).
pub const RAVAGE_START_RADIUS: i32 = dotaoss_data::measured::RAVAGE_START_RADIUS;
/// Ravage tentacle air-time delay before damage lands (`0.533s` = 16 ticks, verified in 7.42 replay).
pub const RAVAGE_AIR_TIME_TICKS: u32 = 16;

/// Leviathan's Catch fish lifetime on the ground, in ticks (`30s` = 900 ticks).
pub const LEVIATHANS_CATCH_FISH_DURATION_TICKS: u32 = TIDEHUNTER_LEVIATHANS_CATCH
    .value("fish_duration")
    .ticks::<1>()[0];
/// Permanent bonus attack range per Leviathan's Catch stack (`+2`).
pub const LEVIATHANS_CATCH_ATTACK_RANGE: i32 = TIDEHUNTER_LEVIATHANS_CATCH
    .value("fish_attack_range")
    .first()
    .int();
/// Permanent bonus damage block per Leviathan's Catch stack (`+1`).
pub const LEVIATHANS_CATCH_DAMAGE_BLOCK: i32 = TIDEHUNTER_LEVIATHANS_CATCH
    .value("fish_damage_block")
    .first()
    .int();
/// Permanent bonus max health per Leviathan's Catch stack (`+5`).
pub const LEVIATHANS_CATCH_HEALTH_BONUS: i32 = TIDEHUNTER_LEVIATHANS_CATCH
    .value("fish_health_bonus")
    .first()
    .int();
/// Maximum distance from a dying hero a fish spawns (`200`).
pub const LEVIATHANS_CATCH_MAX_SPAWN_DISTANCE: i32 = TIDEHUNTER_LEVIATHANS_CATCH
    .value("max_fish_spawn_distance")
    .first()
    .int();
/// Pickup radius for Tidehunter to eat a spawned fish.
pub const LEVIATHANS_CATCH_PICKUP_RADIUS: i32 = crate::unit_data::TIDEHUNTER_FISH_ITEM
    .first("PickupRadius")
    .int();
