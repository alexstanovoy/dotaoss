//! Viper's numbers, as of Dota 7.42: read from `scripts/npc/heroes/npc_dota_hero_viper.txt`
//! through the generated `heroes/viper/data.rs`, by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_VIPER, VIPER_CORROSIVE_SKIN, VIPER_NETHERTOXIN, VIPER_NOSE_DIVE,
    VIPER_POISON_ATTACK, VIPER_PREDATOR, VIPER_VIPER_STRIKE,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Viper turns, in brads per tick: his `MovementTurnRate`.
pub const VIPER_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_VIPER.turn_rate);

// Q — Poison Attack
/// Mana Poison Attack costs (`20`).
pub const POISON_ATTACK_MANA: [i32; 1] = ints_of(VIPER_POISON_ATTACK.mana);
/// Cast range of Poison Attack on manual cast (`600`).
pub const POISON_ATTACK_RANGE: i32 = VIPER_POISON_ATTACK.cast_range[0];
/// Bonus attack range on manual cast of Poison Attack (`+25`).
pub const POISON_ATTACK_BONUS_RANGE: i32 = VIPER_POISON_ATTACK.value("bonus_range").first().int();
/// Duration of Poison Attack debuff, in ticks (`4.0s` = 120 ticks).
pub const POISON_ATTACK_DURATION_TICKS: u32 = VIPER_POISON_ATTACK.value("duration").ticks::<1>()[0];
/// Imported Poison Attack DPS per stack (`4/8/12/16`, `+15%` L15 talent).
pub const POISON_ATTACK_DAMAGE_VALUE: &AbilityValue = VIPER_POISON_ATTACK.value("damage");
/// Imported Poison Attack MS slow per stack (`3/6/9/12%`, `+15%` L15 talent).
pub const POISON_ATTACK_SLOW_VALUE: &AbilityValue = VIPER_POISON_ATTACK.value("movement_speed");
/// Magic resistance reduction percent per Poison Attack stack (`4/6/8/10%`).
pub const POISON_ATTACK_MAGIC_RESIST: [i32; 4] =
    VIPER_POISON_ATTACK.value("magic_resistance").ints();
/// Imported Poison Attack max stacks (`6`, `+2` with Shard -> `8`).
pub const POISON_ATTACK_MAX_STACKS_VALUE: &AbilityValue = VIPER_POISON_ATTACK.value("max_stacks");
/// Imported Shard armor reduction per Poison Attack stack (`0`, `+1` with Shard).
pub const POISON_ATTACK_SHARD_ARMOR_VALUE: &AbilityValue =
    VIPER_POISON_ATTACK.value("shard_armor_reduction");
/// Imported Shard building damage percent (`0`, `+40%` with Shard).
pub const POISON_ATTACK_SHARD_BUILDING_PCT_VALUE: &AbilityValue =
    VIPER_POISON_ATTACK.value("shard_building_dmg_pct");

// W — Nethertoxin
/// Mana Nethertoxin costs (`70`).
pub const NETHERTOXIN_MANA: [i32; 1] = ints_of(VIPER_NETHERTOXIN.mana);
/// Ticks between Nethertoxins (`14.0s`).
pub const NETHERTOXIN_COOLDOWN: [u32; 1] = ticks_of(VIPER_NETHERTOXIN.cooldown);
/// Milliseconds of Nethertoxin's cast point (`200ms`).
pub const NETHERTOXIN_CAST_POINT_MS: u32 = VIPER_NETHERTOXIN.cast_point[0].0;
/// Cast range of Nethertoxin (`900`).
pub const NETHERTOXIN_RANGE: i32 = VIPER_NETHERTOXIN.cast_range[0];
/// Base radius of Nethertoxin (`400`), widened by AoE bonuses.
pub const NETHERTOXIN_RADIUS: i32 = VIPER_NETHERTOXIN.value("radius").first().int();
/// Pool duration of Nethertoxin, in ticks (`6.5/7.0/7.5/8.0s`).
pub const NETHERTOXIN_DURATION_TICKS: [u32; 4] = VIPER_NETHERTOXIN.value("duration").ticks();
/// Ramp duration to max DPS in Nethertoxin, in ticks (`4.0s` = 120 ticks).
pub const NETHERTOXIN_MAX_DURATION_TICKS: u16 =
    VIPER_NETHERTOXIN.value("max_duration").ticks::<1>()[0] as u16;
/// Projectile speed of Nethertoxin (`2400`).
pub const NETHERTOXIN_PROJECTILE_SPEED: i32 =
    VIPER_NETHERTOXIN.value("projectile_speed").first().int();
/// Attack speed slow inside Nethertoxin (`30/40/50/60`).
pub const NETHERTOXIN_ATTACK_SLOW: [i32; 4] = VIPER_NETHERTOXIN.value("attack_slow").ints();
/// Imported Nethertoxin minimum DPS (`15/25/35/45`, `+20` L15 talent).
pub const NETHERTOXIN_MIN_DAMAGE_VALUE: &AbilityValue = VIPER_NETHERTOXIN.value("min_damage");
/// Imported Nethertoxin maximum DPS (`35/65/95/125`, `+50` L15 talent).
pub const NETHERTOXIN_MAX_DAMAGE_VALUE: &AbilityValue = VIPER_NETHERTOXIN.value("max_damage");
/// Imported L25 talent Nethertoxin radius expansion step (`+25`).
pub const NETHERTOXIN_RADIUS_INCREASE_VALUE: &AbilityValue =
    VIPER_NETHERTOXIN.value("radius_increase");
/// Imported L25 talent Nethertoxin expansion interval (`0.5s`).
pub const NETHERTOXIN_EXPAND_INTERVAL_VALUE: &AbilityValue =
    VIPER_NETHERTOXIN.value("expand_interval");
/// Nethertoxin DoT tick interval (`0.5s` = 15 ticks).
pub const NETHERTOXIN_TICK_INTERVAL_TICKS: u8 = (crate::rules::TICKS_PER_SECOND / 2) as u8;

// E — Corrosive Skin
/// Duration of Corrosive Skin retaliation debuff, in ticks (`4.0s` = 120 ticks).
pub const CORROSIVE_SKIN_DURATION_TICKS: u32 =
    VIPER_CORROSIVE_SKIN.value("duration").ticks::<1>()[0];
/// Passive Magic Resistance bonus of Corrosive Skin (`10/15/20/25%`).
pub const CORROSIVE_SKIN_MAGIC_RESIST: [i32; 4] =
    VIPER_CORROSIVE_SKIN.value("bonus_magic_resistance").ints();
/// Attack speed slow of Corrosive Skin retaliation (`9/18/27/36`).
pub const CORROSIVE_SKIN_ATTACK_SLOW: [i32; 4] =
    VIPER_CORROSIVE_SKIN.value("bonus_attack_speed").ints();
/// Imported Corrosive Skin retaliation DPS (`10/15/20/25`, `+15` L10 talent).
pub const CORROSIVE_SKIN_DAMAGE_VALUE: &AbilityValue = VIPER_CORROSIVE_SKIN.value("damage");
/// Maximum retaliation range of Corrosive Skin (`1200`), widened by AoE bonuses.
pub const CORROSIVE_SKIN_MAX_RANGE: i32 = VIPER_CORROSIVE_SKIN.value("max_range").first().int();
/// Imported Scepter close-range multiplier radius (`500`), widened by AoE bonuses.
pub const CORROSIVE_SKIN_SCEPTER_RADIUS_VALUE: &AbilityValue =
    VIPER_CORROSIVE_SKIN.value("effect_multiplier_distance");
/// Imported Scepter close-range attack speed slow multiplier (`4`).
pub const CORROSIVE_SKIN_SCEPTER_MULT_VALUE: &AbilityValue =
    VIPER_CORROSIVE_SKIN.value("effect_multiplier");
/// Imported Scepter Nethertoxin bonus percent (`50%`).
pub const CORROSIVE_SKIN_NETHERTOXIN_BONUS_VALUE: &AbilityValue =
    VIPER_CORROSIVE_SKIN.value("nethertoxin_bonus_pct");
/// Imported Scepter Nethertoxin bonus ramp duration (`4.0s`).
pub const CORROSIVE_SKIN_NETHERTOXIN_RAMP_VALUE: &AbilityValue =
    VIPER_CORROSIVE_SKIN.value("nethertoxin_bonus_pct_max_duration_tooltip");

// D (Scepter) — Nose Dive
/// Mana Nose Dive costs (`75`).
pub const NOSE_DIVE_MANA: [i32; 1] = ints_of(VIPER_NOSE_DIVE.mana);
/// Cooldown of Nose Dive, in ticks (`25.0s`).
pub const NOSE_DIVE_COOLDOWN: [u32; 1] = ticks_of(VIPER_NOSE_DIVE.cooldown);
/// Milliseconds of Nose Dive's cast point (`100ms`).
pub const NOSE_DIVE_CAST_POINT_MS: u32 = VIPER_NOSE_DIVE.cast_point[0].0;
/// Cast range of Nose Dive (`700`).
pub const NOSE_DIVE_RANGE: i32 = VIPER_NOSE_DIVE.cast_range[0];
/// Corrosive Skin splash radius of Nose Dive (`500`), widened by AoE bonuses.
pub const NOSE_DIVE_CORROSIVE_RADIUS: i32 = VIPER_NOSE_DIVE.value("corrosive_radius").first().int();
/// Duration of Corrosive Skin applied by Nose Dive, in ticks (`4.0s` = 120 ticks).
pub const NOSE_DIVE_EFFECT_DURATION_TICKS: u32 =
    VIPER_NOSE_DIVE.value("effect_duration").ticks::<1>()[0];
/// Dive speed of Nose Dive (`700`).
pub const NOSE_DIVE_SPEED: i32 = VIPER_NOSE_DIVE.value("dive_speed").first().int();

// Innate — Predator
/// Base Predator damage per missing HP%, in thousandths (`0.24` -> `240`).
pub const PREDATOR_BASE_DAMAGE_MILLI: i32 = VIPER_PREDATOR.value("damage").first().0;
/// Predator damage per missing HP% gained per hero level, in thousandths (`0.06` -> `60`).
pub const PREDATOR_PER_LEVEL_MILLI: i32 = match VIPER_PREDATOR.value("damage").bonuses[0].1 {
    crate::Bonus::HeroLevels { add, .. } => add.0,
    _ => panic!("expected HeroLevels bonus on viper_predator.damage"),
};
/// Imported Predator L20 talent bonus per missing HP% (`+0.35`).
pub const PREDATOR_DAMAGE_VALUE: &AbilityValue = VIPER_PREDATOR.value("damage");

// R — Viper Strike
/// Mana Viper Strike costs, by level (`100/150/200`, `-50%` L25 talent).
pub const VIPER_STRIKE_MANA: [i32; 3] = ints_of(VIPER_VIPER_STRIKE.mana);
/// Ticks between Viper Strikes, by level (`50/40/30s`, `-50%` L25 talent).
pub const VIPER_STRIKE_COOLDOWN: [u32; 3] = ticks_of(VIPER_VIPER_STRIKE.cooldown);
/// Milliseconds of Viper Strike's cast point (`200ms`).
pub const VIPER_STRIKE_CAST_POINT_MS: u32 = VIPER_VIPER_STRIKE.cast_point[0].0;
/// Cast range of Viper Strike (`750`).
pub const VIPER_STRIKE_RANGE: i32 = VIPER_VIPER_STRIKE.cast_range[0];
/// Projectile speed of Viper Strike (`1500`).
pub const VIPER_STRIKE_PROJECTILE_SPEED: i32 =
    VIPER_VIPER_STRIKE.value("projectile_speed").first().int();
/// Imported Viper Strike duration (`6.0s`, `+1s` L10 talent).
pub const VIPER_STRIKE_DURATION_VALUE: &AbilityValue = VIPER_VIPER_STRIKE.value("duration");
/// Imported Viper Strike Magical DPS (`70/110/150`, `+70` L20 talent).
pub const VIPER_STRIKE_DAMAGE_VALUE: &AbilityValue = VIPER_VIPER_STRIKE.value("damage");
/// Initial movement speed slow percent of Viper Strike (`60/70/80%`).
pub const VIPER_STRIKE_MOVE_SLOW_PCT: [i32; 3] =
    VIPER_VIPER_STRIKE.value("bonus_movement_speed").ints();
/// Initial attack speed slow of Viper Strike (`100/140/180`).
pub const VIPER_STRIKE_ATTACK_SLOW: [i32; 3] =
    VIPER_VIPER_STRIKE.value("bonus_attack_speed").ints();
