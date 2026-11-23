//! Witch Doctor's numbers, as of Dota 7.42: read from
//! `scripts/npc/heroes/npc_dota_hero_witch_doctor.txt` through the generated `heroes_data.rs`,
//! by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_WITCH_DOCTOR, WITCH_DOCTOR_DEATH_WARD, WITCH_DOCTOR_GRIS_GRIS,
    WITCH_DOCTOR_MALEDICT, WITCH_DOCTOR_PARALYZING_CASK, WITCH_DOCTOR_VOODOO_RESTORATION,
    WITCH_DOCTOR_VOODOO_SWITCHEROO,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Witch Doctor turns, in brads per tick: his `MovementTurnRate`.
pub const WITCH_DOCTOR_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_WITCH_DOCTOR.turn_rate);

/// Mana Paralyzing Cask costs, by level.
pub const PARALYZING_CASK_MANA: [i32; 4] = ints_of(WITCH_DOCTOR_PARALYZING_CASK.mana);
/// Ticks between Paralyzing Casks, by level.
pub const PARALYZING_CASK_COOLDOWN: [u32; 4] = ticks_of(WITCH_DOCTOR_PARALYZING_CASK.cooldown);
/// Imported Paralyzing Cask cooldown affected by the L15 left talent (`-3s`).
pub const PARALYZING_CASK_COOLDOWN_VALUE: &AbilityValue =
    WITCH_DOCTOR_PARALYZING_CASK.value("AbilityCooldown");
/// Milliseconds of Paralyzing Cask's cast point.
pub const PARALYZING_CASK_CAST_POINT_MS: u32 = WITCH_DOCTOR_PARALYZING_CASK.cast_point[0].0;
/// Cast range of Paralyzing Cask, in world units.
pub const PARALYZING_CASK_RANGE: i32 = WITCH_DOCTOR_PARALYZING_CASK.cast_range[0];
/// Base Magical damage of Paralyzing Cask, by level.
pub const PARALYZING_CASK_BASE_DAMAGE: [i32; 4] =
    WITCH_DOCTOR_PARALYZING_CASK.value("base_damage").ints();
/// Bonus Magical damage per Paralyzing Cask bounce (`+20`).
pub const PARALYZING_CASK_BOUNCE_BONUS_DAMAGE: i32 = WITCH_DOCTOR_PARALYZING_CASK
    .value("bounce_bonus_damage")
    .first()
    .int();
/// Imported Paralyzing Cask bounce count affected by the L25 left talent (`+6`).
pub const PARALYZING_CASK_BOUNCES_VALUE: &AbilityValue =
    WITCH_DOCTOR_PARALYZING_CASK.value("bounces");
/// Base bounce search radius of Paralyzing Cask (`575`), widened by AoE bonuses.
pub const PARALYZING_CASK_BOUNCE_RANGE: i32 = WITCH_DOCTOR_PARALYZING_CASK
    .value("bounce_range")
    .first()
    .int();
/// Ticks between Paralyzing Cask bounces (`0.1s` = 3 ticks).
pub const PARALYZING_CASK_BOUNCE_DELAY_TICKS: u8 = WITCH_DOCTOR_PARALYZING_CASK
    .value("bounce_delay")
    .ticks::<1>()[0] as u8;
/// Projectile speed of Paralyzing Cask (`1200`).
pub const PARALYZING_CASK_SPEED: i32 = WITCH_DOCTOR_PARALYZING_CASK.value("speed").first().int();
/// Hero stun duration of Paralyzing Cask (`0.8s` = 24 ticks).
pub const PARALYZING_CASK_HERO_STUN_TICKS: u16 = WITCH_DOCTOR_PARALYZING_CASK
    .value("hero_duration")
    .ticks::<1>()[0] as u16;
/// Creep stun duration of Paralyzing Cask (`0.8s` = 24 ticks).
pub const PARALYZING_CASK_CREEP_STUN_TICKS: u16 = WITCH_DOCTOR_PARALYZING_CASK
    .value("creep_duration")
    .ticks::<1>()[0] as u16;

/// Activation mana cost of Voodoo Restoration (`25`).
pub const VOODOO_RESTORATION_MANA: [i32; 1] = ints_of(WITCH_DOCTOR_VOODOO_RESTORATION.mana);
/// Imported Voodoo Restoration mana upkeep per second (`9/12/15/18`, `x0.75` L10 left talent).
pub const VOODOO_RESTORATION_MANA_PER_SEC_VALUE: &AbilityValue =
    WITCH_DOCTOR_VOODOO_RESTORATION.value("mana_per_second");
/// Base radius of Voodoo Restoration (`650`), widened by AoE bonuses.
pub const VOODOO_RESTORATION_RADIUS: i32 = WITCH_DOCTOR_VOODOO_RESTORATION
    .value("radius")
    .first()
    .int();
/// Base allied heal per second of Voodoo Restoration (`20/30/40/50`).
pub const VOODOO_RESTORATION_HEAL_PER_SEC: [i32; 4] =
    WITCH_DOCTOR_VOODOO_RESTORATION.value("heal").ints();
/// Ticks between Voodoo Restoration heal/upkeep pulses (`0.33s` = 10 ticks).
pub const VOODOO_RESTORATION_INTERVAL_TICKS: u32 = WITCH_DOCTOR_VOODOO_RESTORATION
    .value("heal_interval")
    .ticks::<4>()[0];
/// Aura linger duration of Voodoo Restoration's allied heal buff (`0.5s` = 15 ticks).
pub const VOODOO_RESTORATION_LINGER_TICKS: u32 = crate::rules::TICKS_PER_SECOND / 2;
/// Imported Voodoo Restoration max-HP heal percent (`+1%` L20 right talent).
pub const VOODOO_RESTORATION_BONUS_HEAL_PCT_VALUE: &AbilityValue =
    WITCH_DOCTOR_VOODOO_RESTORATION.value("bonus_heal_percent");

/// Mana Maledict costs, by level.
pub const MALEDICT_MANA: [i32; 4] = ints_of(WITCH_DOCTOR_MALEDICT.mana);
/// Ticks between Maledicts, by level.
pub const MALEDICT_COOLDOWN: [u32; 4] = ticks_of(WITCH_DOCTOR_MALEDICT.cooldown);
/// Milliseconds of Maledict's cast point.
pub const MALEDICT_CAST_POINT_MS: u32 = WITCH_DOCTOR_MALEDICT.cast_point[0].0;
/// Cast range of Maledict, in world units.
pub const MALEDICT_RANGE: i32 = WITCH_DOCTOR_MALEDICT.cast_range[0];
/// Base radius of Maledict (`200`), widened by AoE bonuses.
pub const MALEDICT_RADIUS: i32 = WITCH_DOCTOR_MALEDICT.value("radius").first().int();
/// Base Magical DPS of Maledict (`18/22/26/30`).
pub const MALEDICT_DPS: [i32; 4] = WITCH_DOCTOR_MALEDICT.value("AbilityDamage").ints();
/// Lost-HP burst damage percent of Maledict (`16/24/32/40%`).
pub const MALEDICT_BURST_PCT: [i32; 4] = WITCH_DOCTOR_MALEDICT.value("bonus_damage").ints();
/// Imported Maledict burst count (`3`, `+1` L15 right talent).
pub const MALEDICT_BURSTS_VALUE: &AbilityValue = WITCH_DOCTOR_MALEDICT.value("ticks");
/// Imported Maledict duration (`12.0s`, `+4s` L15 right talent).
pub const MALEDICT_DURATION_VALUE: &AbilityValue = WITCH_DOCTOR_MALEDICT.value("AbilityDuration");
/// Maledict DoT tick interval (`0.5s` = 15 ticks).
pub const MALEDICT_DOT_INTERVAL_TICKS: u32 = crate::rules::TICKS_PER_SECOND / 2;
/// Imported L20 left talent Maledict death-spread strength/duration percent (`75%`).
pub const MALEDICT_SPREAD_PCT_VALUE: &AbilityValue = WITCH_DOCTOR_MALEDICT.value("spread_pct");
/// Imported L20 left talent Maledict death-spread search radius (`800`).
pub const MALEDICT_SPREAD_RADIUS_VALUE: &AbilityValue =
    WITCH_DOCTOR_MALEDICT.value("spread_radius");
/// Projectile speed of L20 left talent Maledict death-spread (`1200`).
pub const MALEDICT_SPREAD_SPEED: i32 = WITCH_DOCTOR_MALEDICT.value("spread_speed").first().int();

/// Mana Death Ward costs, by level.
pub const DEATH_WARD_MANA: [i32; 3] = ints_of(WITCH_DOCTOR_DEATH_WARD.mana);
/// Ticks between Death Wards, by level.
pub const DEATH_WARD_COOLDOWN: [u32; 3] = ticks_of(WITCH_DOCTOR_DEATH_WARD.cooldown);
/// Milliseconds of Death Ward's cast point.
pub const DEATH_WARD_CAST_POINT_MS: u32 = WITCH_DOCTOR_DEATH_WARD.cast_point[0].0;
/// Cast range of Death Ward, in world units.
pub const DEATH_WARD_RANGE: i32 = WITCH_DOCTOR_DEATH_WARD.cast_range[0];
/// Maximum channel duration of Death Ward, in ticks (`8.0s` = 240 ticks).
pub const DEATH_WARD_CHANNEL_TICKS: u32 = ticks_of::<1>(WITCH_DOCTOR_DEATH_WARD.channel)[0];
/// Imported Death Ward Pure attack damage (`60/90/120`, `+35` L25 right talent).
pub const DEATH_WARD_DAMAGE_VALUE: &AbilityValue = WITCH_DOCTOR_DEATH_WARD.value("damage");
/// Attack range of Death Ward, by level (`600/625/650`).
pub const DEATH_WARD_ATTACK_RANGE: [i32; 3] =
    WITCH_DOCTOR_DEATH_WARD.value("attack_range_tooltip").ints();
/// Imported Scepter bounce radius of Death Ward (`575`), widened by AoE bonuses.
pub const DEATH_WARD_BOUNCE_RADIUS_VALUE: &AbilityValue =
    WITCH_DOCTOR_DEATH_WARD.value("bounce_radius");
/// Imported Scepter lifesteal percent of Death Ward (`10%`).
pub const DEATH_WARD_SCEPTER_LIFESTEAL_VALUE: &AbilityValue =
    WITCH_DOCTOR_DEATH_WARD.value("scepter_lifesteal");
/// Death Ward True Strike accuracy percent against evasion (`50%`).
pub const DEATH_WARD_BONUS_ACCURACY_PCT: i32 = WITCH_DOCTOR_DEATH_WARD
    .value("bonus_accuracy")
    .first()
    .int();
/// Projectile speed of Death Ward's attacks (`1000`, from `npc_dota_witch_doctor_death_ward`).
pub const DEATH_WARD_PROJECTILE_SPEED: i32 = 1000;

/// Mana Voodoo Switcheroo costs (`200`).
pub const VOODOO_SWITCHEROO_MANA: [i32; 1] = ints_of(WITCH_DOCTOR_VOODOO_SWITCHEROO.mana);
/// Cooldown of Voodoo Switcheroo, in ticks (`50s`).
pub const VOODOO_SWITCHEROO_COOLDOWN: [u32; 1] = ticks_of(WITCH_DOCTOR_VOODOO_SWITCHEROO.cooldown);
/// Milliseconds of Voodoo Switcheroo's cast point (`100ms`).
pub const VOODOO_SWITCHEROO_CAST_POINT_MS: u32 = WITCH_DOCTOR_VOODOO_SWITCHEROO.cast_point[0].0;
/// Duration of Voodoo Switcheroo, in ticks (`2.5s` = 75 ticks).
pub const VOODOO_SWITCHEROO_DURATION_TICKS: u32 = WITCH_DOCTOR_VOODOO_SWITCHEROO
    .value("duration")
    .ticks::<1>()[0];
/// Attack speed reduction on the Voodoo Switcheroo Death Ward (`45`).
pub const VOODOO_SWITCHEROO_AS_REDUCTION: i32 = WITCH_DOCTOR_VOODOO_SWITCHEROO
    .value("attack_speed_reduction")
    .first()
    .int();

/// Ticks per `+1` gold accumulated by Gris-Gris (`3s` = 90 ticks).
pub const GRISGRIS_GOLD_INTERVAL_TICKS: u32 = WITCH_DOCTOR_GRIS_GRIS
    .value("gold_tick_interval_tooltip")
    .ticks::<1>()[0];
/// Percent of unreliable death gold loss captured by Gris-Gris (`100%`).
pub const GRISGRIS_DEATH_GOLD_PCT: i32 = WITCH_DOCTOR_GRIS_GRIS
    .value("death_gold_lost_reduction_pct_tooltip")
    .first()
    .int();
