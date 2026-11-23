//! Slark's numbers, as of Dota 7.42: read from
//! `scripts/npc/heroes/npc_dota_hero_slark.txt` through the generated `data.rs`,
//! by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_SLARK, SLARK_DARK_PACT, SLARK_DEPTH_SHROUD, SLARK_ESSENCE_SHIFT, SLARK_POUNCE,
    SLARK_SALTWATER_SHIV, SLARK_SHADOW_DANCE,
};
use crate::{AbilityValue, Bonus, HERO_LEVELUP, ints_of, ticks_of, turn_rate_brads};

/// How fast Slark turns, in brads per tick: his `MovementTurnRate`.
pub const SLARK_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_SLARK.turn_rate);

/// Mana Dark Pact costs (`65`).
pub const DARK_PACT_MANA: [i32; 1] = ints_of(SLARK_DARK_PACT.mana);
/// Ticks between Dark Pacts, by level (`9/8/7/6s`).
pub const DARK_PACT_COOLDOWN: [u32; 4] = ticks_of(SLARK_DARK_PACT.cooldown);
/// Dark Pact delay before pulses begin, in ticks (`1.5s` = 45 ticks).
pub const DARK_PACT_DELAY_TICKS: u8 = SLARK_DARK_PACT.value("delay").ticks::<1>()[0] as u8;
/// Total Dark Pact pulses (`10`).
pub const DARK_PACT_PULSES: u8 = SLARK_DARK_PACT.value("total_pulses").first().int() as u8;
/// Ticks between Dark Pact pulses (`0.1s` = 3 ticks).
pub const DARK_PACT_PULSE_INTERVAL_TICKS: u8 =
    SLARK_DARK_PACT.value("pulse_interval").ticks::<1>()[0] as u8;
/// Base radius of Dark Pact (`325`), widened by AoE bonuses.
pub const DARK_PACT_RADIUS: i32 = SLARK_DARK_PACT.value("radius").first().int();
/// Imported Dark Pact total Magical damage (`75/150/225/300`, `+70` L15).
pub const DARK_PACT_TOTAL_DAMAGE_VALUE: &AbilityValue = SLARK_DARK_PACT.value("total_damage");
/// Percentage of Dark Pact damage dealt to Slark as non-lethal Magical self-damage (`30%`).
pub const DARK_PACT_SELF_DAMAGE_PCT: i32 = SLARK_DARK_PACT.value("self_damage_pct").first().int();

/// Mana Pounce costs (`75`).
pub const POUNCE_MANA: [i32; 1] = ints_of(SLARK_POUNCE.mana);
/// Ticks between Pounces, by level (`24/20/16/12s`).
pub const POUNCE_COOLDOWN: [u32; 4] = ticks_of(SLARK_POUNCE.cooldown);
/// Base Pounce leap distance (`700`).
pub const POUNCE_DISTANCE: i32 = SLARK_POUNCE.value("pounce_distance").first().int();
/// Imported Pounce Scepter leap distance (`900`).
pub const POUNCE_SCEPTER_DISTANCE_VALUE: &AbilityValue =
    SLARK_POUNCE.value("pounce_distance_scepter");
/// Pounce leap speed in thousandths of world units per second (`933.33` u/s).
pub const POUNCE_SPEED_MILLI: i32 = SLARK_POUNCE.value("pounce_speed").first().0;
/// Pounce hero latch collision radius (`120`).
pub const POUNCE_RADIUS: i32 = SLARK_POUNCE.value("pounce_radius").first().int();
/// Pounce leash tether radius (`400`).
pub const POUNCE_LEASH_RADIUS: i32 = SLARK_POUNCE.value("leash_radius").first().int();
/// Imported Pounce leash duration (`2.5/2.75/3.0/3.25s`, `+0.5s` L10).
pub const POUNCE_LEASH_DURATION_VALUE: &AbilityValue = SLARK_POUNCE.value("leash_duration");
/// Essence Shift stacks applied on Pounce hero latch (`1/2/3/4`).
pub const POUNCE_ESSENCE_STACKS: [i32; 4] = SLARK_POUNCE.value("essence_stacks").ints();
/// Imported Pounce Scepter maximum charges (`2`).
pub const POUNCE_SCEPTER_MAX_CHARGES_VALUE: &AbilityValue = SLARK_POUNCE.value("max_charges");
/// Imported Pounce Scepter charge restore time (`12s`).
pub const POUNCE_SCEPTER_RESTORE_VALUE: &AbilityValue = SLARK_POUNCE.value("charge_restore_time");
/// Radius around Pounce landing spot where trees are destroyed (`200`).
pub const POUNCE_TREE_RADIUS: i32 = 200;

/// Mana Saltwater Shiv costs, by level (`25/30/35/40`).
pub const SALTWATER_SHIV_MANA: [i32; 4] = ints_of(SLARK_SALTWATER_SHIV.mana);
/// Ticks between Saltwater Shivs, by level (`12/10.5/9/7.5s`).
pub const SALTWATER_SHIV_COOLDOWN: [u32; 4] = ticks_of(SLARK_SALTWATER_SHIV.cooldown);
/// Cast range of Saltwater Shiv (`150`).
pub const SALTWATER_SHIV_RANGE: i32 = SLARK_SALTWATER_SHIV.cast_range[0];
/// Extra melee cast-range buffer of Saltwater Shiv (`50`).
pub const SALTWATER_SHIV_MELEE_BUFFER: i32 = SLARK_SALTWATER_SHIV
    .value("melee_range_buffer")
    .first()
    .int();
/// Duration of Saltwater Shiv steal buff/debuff (`12s` = 360 ticks).
pub const SALTWATER_SHIV_DURATION_TICKS: u32 =
    SLARK_SALTWATER_SHIV.value("duration").ticks::<1>()[0];
/// Flat movement speed stolen per Saltwater Shiv stack (`4/8/12/16`).
pub const SALTWATER_SHIV_MS_STEAL: [i32; 4] = SLARK_SALTWATER_SHIV.value("ms_steal").ints();
/// Flat HP regeneration stolen per Saltwater Shiv stack (`4/8/12/16`).
pub const SALTWATER_SHIV_REGEN_STEAL: [i32; 4] = SLARK_SALTWATER_SHIV.value("regen_steal").ints();
/// Health restoration percent stolen per Saltwater Shiv stack (`4/8/12/16%`).
pub const SALTWATER_SHIV_RESTORATION_STEAL: [i32; 4] =
    SLARK_SALTWATER_SHIV.value("health_rest_steal").ints();

/// Mana Depth Shroud costs (`75`).
pub const DEPTH_SHROUD_MANA: [i32; 1] = ints_of(SLARK_DEPTH_SHROUD.mana);
/// Cooldown of Depth Shroud, in ticks (`75s`).
pub const DEPTH_SHROUD_COOLDOWN: [u32; 1] = ticks_of(SLARK_DEPTH_SHROUD.cooldown);
/// Cast point of Depth Shroud, in milliseconds (`100ms`).
pub const DEPTH_SHROUD_CAST_POINT_MS: u32 = SLARK_DEPTH_SHROUD.cast_point[0].0;
/// Cast range of Depth Shroud (`400`).
pub const DEPTH_SHROUD_RANGE: i32 = SLARK_DEPTH_SHROUD.cast_range[0];
/// Base radius of Depth Shroud (`225`), widened by AoE bonuses.
pub const DEPTH_SHROUD_RADIUS: i32 = SLARK_DEPTH_SHROUD.value("radius").first().int();
/// Duration of Depth Shroud cloud, in ticks (`2s` = 60 ticks).
pub const DEPTH_SHROUD_DURATION_TICKS: u16 =
    SLARK_DEPTH_SHROUD.value("duration").ticks::<1>()[0] as u16;

/// Imported Essence Shift Agility gain per stack (`3`, `+1` L25).
pub const ESSENCE_SHIFT_AGI_GAIN_VALUE: &AbilityValue = SLARK_ESSENCE_SHIFT.value("agi_gain");
/// Attribute loss per Essence Shift stack (`1` of each attribute).
pub const ESSENCE_SHIFT_STAT_LOSS: i32 = SLARK_ESSENCE_SHIFT.value("stat_loss").first().int();
/// Imported Essence Shift base duration (`10s`, `+20s` L20).
pub const ESSENCE_SHIFT_DURATION_VALUE: &AbilityValue = SLARK_ESSENCE_SHIFT.value("duration");
/// Additional Essence Shift duration per hero level, in milliseconds (`2500ms`).
pub const ESSENCE_SHIFT_DURATION_STEP_MS: i32 =
    match SLARK_ESSENCE_SHIFT.value("duration").bonus(HERO_LEVELUP) {
        Bonus::HeroLevels { add, .. } => add.0,
        _ => panic!("expected hero_levelup bonus on Essence Shift duration"),
    };
/// Hero level interval for Essence Shift duration scaling (`1`).
pub const ESSENCE_SHIFT_DURATION_INTERVAL: u8 =
    match SLARK_ESSENCE_SHIFT.value("duration").bonus(HERO_LEVELUP) {
        Bonus::HeroLevels { every, .. } => every,
        _ => panic!("expected hero_levelup bonus on Essence Shift duration"),
    };
/// Permanent Agility steal death radius (`300`), widened by AoE bonuses.
pub const ESSENCE_SHIFT_STEAL_RADIUS: i32 = SLARK_ESSENCE_SHIFT.value("steal_radius").first().int();

/// Mana Shadow Dance costs (`100`).
pub const SHADOW_DANCE_MANA: [i32; 1] = ints_of(SLARK_SHADOW_DANCE.mana);
/// Ticks between Shadow Dances, by level (`50/40/30s`).
pub const SHADOW_DANCE_COOLDOWN: [u32; 3] = ticks_of(SLARK_SHADOW_DANCE.cooldown);
/// Imported Shadow Dance active duration (`4/4.25/4.5s`, `+1.25s` L25).
pub const SHADOW_DANCE_DURATION_VALUE: &AbilityValue = SLARK_SHADOW_DANCE.value("duration");
/// Shadow Dance passive Barracuda movement speed bonus percent (`20/30/40%`).
pub const SHADOW_DANCE_MOVE_PCT: [i32; 3] = SLARK_SHADOW_DANCE.value("bonus_movement_speed").ints();
/// Imported Shadow Dance passive Barracuda HP regen (`60/90/120`, `+30` L15).
pub const SHADOW_DANCE_REGEN_VALUE: &AbilityValue = SLARK_SHADOW_DANCE.value("bonus_regen");
/// Unseen delay before Barracuda activates, in ticks (`0.5s` = 15 ticks).
pub const SHADOW_DANCE_ACTIVATION_DELAY_TICKS: u8 =
    SLARK_SHADOW_DANCE.value("activation_delay").ticks::<1>()[0] as u8;
/// Duration neutral damage disables Barracuda, in ticks (`2s` = 60 ticks).
pub const SHADOW_DANCE_NEUTRAL_DISABLE_TICKS: u8 =
    SLARK_SHADOW_DANCE.value("neutral_disable").ticks::<1>()[0] as u8;
/// Imported Shadow Dance active bonus attack speed (`0`, `+100` L20).
pub const SHADOW_DANCE_ATTACK_SPEED_VALUE: &AbilityValue = SLARK_SHADOW_DANCE.value("attack_speed");
