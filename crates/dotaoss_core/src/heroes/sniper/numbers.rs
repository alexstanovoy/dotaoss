//! Sniper's numbers, read from Valve's Dota 7.42
//! `scripts/npc/heroes/npc_dota_hero_sniper.txt` through the generated `data.rs`.

use super::data::{
    NPC_DOTA_HERO_SNIPER, SNIPER_ASSASSINATE, SNIPER_CONCUSSIVE_GRENADE, SNIPER_HEADSHOT,
    SNIPER_KEEN_SCOPE, SNIPER_SHRAPNEL, SNIPER_TAKE_AIM,
};
use crate::AbilityValue;
use crate::hero_data::{ints_of, ticks_of, turn_rate_brads};

/// Sniper's turn rate in brads per tick (`MovementTurnRate = 0.7`).
pub const SNIPER_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_SNIPER.turn_rate);

// --- Q: Shrapnel ---
pub const SHRAPNEL_MANA: [i32; 1] = ints_of(SNIPER_SHRAPNEL.mana);
pub const SHRAPNEL_CAST_POINT_MS: u32 = SNIPER_SHRAPNEL.cast_point[0].0;
pub const SHRAPNEL_RANGE: i32 = SNIPER_SHRAPNEL.cast_range[0];
pub const SHRAPNEL_CHARGES: u8 = SNIPER_SHRAPNEL.value("AbilityCharges").first().int() as u8;
pub const SHRAPNEL_RESTORE_VALUE: &AbilityValue = SNIPER_SHRAPNEL.value("AbilityChargeRestoreTime");
pub const SHRAPNEL_RADIUS: [i32; 4] = SNIPER_SHRAPNEL.value("radius").ints();
pub const SHRAPNEL_DAMAGE_VALUE: &AbilityValue = SNIPER_SHRAPNEL.value("shrapnel_damage");
pub const SHRAPNEL_SLOW_PCT: [i32; 4] = SNIPER_SHRAPNEL.value("slow_movement_speed").ints();
pub const SHRAPNEL_DELAY_TICKS: u32 = SNIPER_SHRAPNEL.value("damage_delay").first().secs().ticks();
pub const SHRAPNEL_DURATION_TICKS: u32 = SNIPER_SHRAPNEL.value("duration").first().secs().ticks();
/// How long Shrapnel slows whoever has left it: the zone lays the slow anew every tick, and the
/// `slow_duration` of the script goes unread (measured on build 7029).
pub const SHRAPNEL_SLOW_LINGER_TICKS: u32 = dotaoss_data::measured::SHRAPNEL_SLOW_LINGER.ticks();

// --- W: Headshot ---
pub const HEADSHOT_DAMAGE_VALUE: &AbilityValue = SNIPER_HEADSHOT.value("damage");
pub const HEADSHOT_PROC_CHANCE_PCT: i32 = SNIPER_HEADSHOT.value("proc_chance").first().int();
pub const HEADSHOT_KNOCKBACK_VALUE: &AbilityValue = SNIPER_HEADSHOT.value("knockback_distance");
/// The share of its knockback, in percent, that Headshot loses from point-blank out to Sniper's
/// attack range (measured on build 7029).
pub const HEADSHOT_KNOCKBACK_FALLOFF_PCT: i32 = 90;
pub const HEADSHOT_SLOW_PCT: i32 = -SNIPER_HEADSHOT.value("slow").first().int();
pub const HEADSHOT_SLOW_TICKS: [u32; 4] = [
    SNIPER_HEADSHOT.value("slow_duration").levels[0]
        .secs()
        .ticks(),
    SNIPER_HEADSHOT.value("slow_duration").levels[1]
        .secs()
        .ticks(),
    SNIPER_HEADSHOT.value("slow_duration").levels[2]
        .secs()
        .ticks(),
    SNIPER_HEADSHOT.value("slow_duration").levels[3]
        .secs()
        .ticks(),
];

// --- E: Take Aim ---
pub const TAKE_AIM_MANA: [i32; 1] = ints_of(SNIPER_TAKE_AIM.mana);
pub const TAKE_AIM_COOLDOWN: [u32; 4] = ticks_of(SNIPER_TAKE_AIM.cooldown);
pub const TAKE_AIM_DURATION_VALUE: &AbilityValue = SNIPER_TAKE_AIM.value("duration");
pub const TAKE_AIM_SLOW_PCT: i32 = SNIPER_TAKE_AIM.value("slow").first().int();
pub const TAKE_AIM_ACTIVE_RANGE: [i32; 4] =
    SNIPER_TAKE_AIM.value("active_attack_range_bonus").ints();
pub const TAKE_AIM_PASSIVE_RANGE_VALUE: &AbilityValue =
    SNIPER_TAKE_AIM.value("passive_attack_range_bonus");
pub const TAKE_AIM_BONUS_VISION: [i32; 4] = SNIPER_TAKE_AIM.value("bonus_vision").ints();
pub const TAKE_AIM_ATTACK_SPEED_VALUE: &AbilityValue = SNIPER_TAKE_AIM.value("attack_speed");

// --- D (Shard): Concussive Grenade ---
pub const CONCUSSIVE_GRENADE_MANA: [i32; 1] = ints_of(SNIPER_CONCUSSIVE_GRENADE.mana);
pub const CONCUSSIVE_GRENADE_COOLDOWN: [u32; 1] = ticks_of(SNIPER_CONCUSSIVE_GRENADE.cooldown);
pub const CONCUSSIVE_GRENADE_CAST_POINT_MS: u32 = SNIPER_CONCUSSIVE_GRENADE.cast_point[0].0;
pub const CONCUSSIVE_GRENADE_RANGE: i32 = SNIPER_CONCUSSIVE_GRENADE.cast_range[0];
pub const CONCUSSIVE_GRENADE_DAMAGE: i32 = SNIPER_CONCUSSIVE_GRENADE.value("damage").first().int();
pub const CONCUSSIVE_GRENADE_RADIUS: i32 = SNIPER_CONCUSSIVE_GRENADE.value("radius").first().int();
pub const CONCUSSIVE_GRENADE_SLOW_PCT: i32 = SNIPER_CONCUSSIVE_GRENADE.value("slow").first().int();
pub const CONCUSSIVE_GRENADE_DEBUFF_TICKS: u32 = SNIPER_CONCUSSIVE_GRENADE
    .value("debuff_duration")
    .first()
    .secs()
    .ticks();
pub const CONCUSSIVE_GRENADE_KNOCKBACK_DISTANCE: i32 = SNIPER_CONCUSSIVE_GRENADE
    .value("knockback_distance")
    .first()
    .int();
pub const CONCUSSIVE_GRENADE_KNOCKBACK_HEIGHT: i32 = SNIPER_CONCUSSIVE_GRENADE
    .value("knockback_height")
    .first()
    .int();
pub const CONCUSSIVE_GRENADE_KNOCKBACK_TICKS: u32 = SNIPER_CONCUSSIVE_GRENADE
    .value("knockback_duration")
    .first()
    .secs()
    .ticks();
/// Concussive Grenade projectile speed (`2500` u/s in live Dota 7.42).
pub const CONCUSSIVE_GRENADE_SPEED: i32 = 2500;
/// Concussive Grenade projectile FoW vision radius (`375` u in live Dota 7.42).
pub const CONCUSSIVE_GRENADE_FOW_RADIUS: i32 = 375;

// --- Innate: Keen Scope ---
pub const KEEN_SCOPE_BASE_MILLI: i32 = SNIPER_KEEN_SCOPE.value("bonus_damage_for_range").first().0;
pub const KEEN_SCOPE_STEP_MILLI: i32 =
    match SNIPER_KEEN_SCOPE.value("bonus_damage_for_range").bonuses[0].1 {
        crate::Bonus::HeroLevels { add, .. } => add.0,
        _ => panic!("Keen Scope bonus_damage_for_range must use HeroLevels"),
    };
pub const KEEN_SCOPE_DISTANCE: i32 = SNIPER_KEEN_SCOPE
    .value("bonus_damage_distance")
    .first()
    .int();

// --- R: Assassinate ---
pub const ASSASSINATE_MANA: [i32; 1] = ints_of(SNIPER_ASSASSINATE.mana);
pub const ASSASSINATE_COOLDOWN: [u32; 3] = ticks_of(SNIPER_ASSASSINATE.cooldown);
pub const ASSASSINATE_CAST_POINT_MS: u32 = SNIPER_ASSASSINATE.cast_point[0].0;
pub const ASSASSINATE_SCEPTER_CAST_POINT_MS: u32 =
    match SNIPER_ASSASSINATE.value("scepter_cast_point").bonuses[0].1 {
        crate::Bonus::Add(levels) => levels[0].secs().0,
        _ => panic!("Assassinate scepter_cast_point must be Add"),
    };
pub const ASSASSINATE_RANGE: i32 = SNIPER_ASSASSINATE.cast_range[0];
pub const ASSASSINATE_DAMAGE_VALUE: &AbilityValue = SNIPER_ASSASSINATE.value("damage");
pub const ASSASSINATE_SPEED: i32 = SNIPER_ASSASSINATE.value("projectile_speed").first().int();
pub const ASSASSINATE_SCEPTER_STUN_VALUE: &AbilityValue =
    SNIPER_ASSASSINATE.value("scepter_stun_duration");
pub const ASSASSINATE_BONUS_POTENCY_PCT: [i32; 3] =
    SNIPER_ASSASSINATE.value("bonus_potency").ints();
pub const ASSASSINATE_CD_REDUCTION_ON_KILL: [u32; 3] = [
    SNIPER_ASSASSINATE
        .value("cooldown_reduction_on_kill")
        .levels[0]
        .secs()
        .ticks(),
    SNIPER_ASSASSINATE
        .value("cooldown_reduction_on_kill")
        .levels[1]
        .secs()
        .ticks(),
    SNIPER_ASSASSINATE
        .value("cooldown_reduction_on_kill")
        .levels[2]
        .secs()
        .ticks(),
];
pub const ASSASSINATE_MINISTUN_TICKS: u32 = 1;
pub const ASSASSINATE_VISION_RADIUS: i32 = 200;
