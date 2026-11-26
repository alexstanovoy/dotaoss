//! Necrophos's numbers, as of Dota 7.42a: read from
//! `scripts/npc/heroes/npc_dota_hero_necrolyte.txt` through the generated `data.rs`,
//! by Dota's keys.

use super::data::{
    NECROLYTE_DEATH_PULSE, NECROLYTE_DEATH_SEEKER, NECROLYTE_GHOST_SHROUD,
    NECROLYTE_HEARTSTOPPER_AURA, NECROLYTE_REAPERS_SCYTHE, NECROLYTE_SADIST,
    NPC_DOTA_HERO_NECROLYTE,
};
use crate::{AbilityValue, Bonus, ints_of, ticks_of, turn_rate_brads};

/// How fast Necrophos turns, in brads per tick: his `MovementTurnRate`.
pub const NECROPHOS_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_NECROLYTE.turn_rate);

/// Mana Death Pulse costs, by level.
pub const DEATH_PULSE_MANA: [i32; 4] = ints_of(NECROLYTE_DEATH_PULSE.mana);
/// Ticks between Death Pulses, by level.
pub const DEATH_PULSE_COOLDOWN: [u32; 4] = ticks_of(NECROLYTE_DEATH_PULSE.cooldown);
/// Milliseconds of Death Pulse's cast point.
pub const DEATH_PULSE_CAST_POINT_MS: u32 = NECROLYTE_DEATH_PULSE.cast_point[0].0;
/// Base area of effect of Death Pulse (`500`), widened by AoE bonuses.
pub const DEATH_PULSE_RADIUS: i32 = NECROLYTE_DEATH_PULSE.value("area_of_effect").first().int();
/// Projectile speed of Death Pulse (`400`).
pub const DEATH_PULSE_SPEED: i32 = NECROLYTE_DEATH_PULSE
    .value("projectile_speed")
    .first()
    .int();
/// Magical damage Death Pulse deals to enemies, by level (`100/160/220/280`).
pub const DEATH_PULSE_DAMAGE: [i32; 4] = NECROLYTE_DEATH_PULSE.value("AbilityDamage").ints();
/// Imported Death Pulse ally/self heal (`70/90/110/130`, `+60` L15 left talent).
pub const DEATH_PULSE_HEAL_VALUE: &AbilityValue = NECROLYTE_DEATH_PULSE.value("heal");

/// Mana Ghost Shroud costs (`75`).
pub const GHOST_SHROUD_MANA: [i32; 1] = ints_of(NECROLYTE_GHOST_SHROUD.mana);
/// Ticks between Ghost Shrouds, by level (`28/24/20/16s`, `-2.5s` L10 right talent).
pub const GHOST_SHROUD_COOLDOWN: [u32; 4] = ticks_of(NECROLYTE_GHOST_SHROUD.cooldown);
/// Duration of Ghost Shroud, in ticks, by level (`3.0/3.5/4.0/4.5s`).
pub const GHOST_SHROUD_DURATION: [u32; 4] = NECROLYTE_GHOST_SHROUD.value("duration").ticks();
/// Self health/mana restoration amplification percent of Ghost Shroud (`45/55/65/75%`).
pub const GHOST_SHROUD_HEAL_BONUS: [i32; 4] = NECROLYTE_GHOST_SHROUD.value("heal_bonus").ints();
/// Imported Ghost Shroud enemy slow percent (`16/19/22/25%`, `+15%` L15 right talent).
pub const GHOST_SHROUD_SLOW_VALUE: &AbilityValue = NECROLYTE_GHOST_SHROUD.value("movement_speed");
/// Base slow aura radius of Ghost Shroud (`700`), widened by AoE bonuses.
pub const GHOST_SHROUD_SLOW_RADIUS: i32 = NECROLYTE_GHOST_SHROUD.value("slow_aoe").first().int();
/// Magic resistance reduction percent of Ghost Shroud (`20%`, script stores `-20`).
pub const GHOST_SHROUD_MAGIC_RESIST_CUT: i32 =
    -NECROLYTE_GHOST_SHROUD.value("bonus_damage").first().int();

/// Base radius of Heartstopper Aura (`700`), widened by AoE bonuses.
pub const HEARTSTOPPER_RADIUS: i32 = NECROLYTE_HEARTSTOPPER_AURA
    .value("aura_radius")
    .first()
    .int();
/// Max-HP decay percent per second of Heartstopper Aura in thousandths (`800/1300/1800/2300` = `0.8/1.3/1.8/2.3%`).
pub const HEARTSTOPPER_DECAY_MILLI_PCT: [u16; 4] = [
    NECROLYTE_HEARTSTOPPER_AURA.value("aura_damage").levels[0].0 as u16,
    NECROLYTE_HEARTSTOPPER_AURA.value("aura_damage").levels[1].0 as u16,
    NECROLYTE_HEARTSTOPPER_AURA.value("aura_damage").levels[2].0 as u16,
    NECROLYTE_HEARTSTOPPER_AURA.value("aura_damage").levels[3].0 as u16,
];
/// Imported Heartstopper Aura enemy heal/regen reduction percent (`0`, `+20%` L20 left talent).
pub const HEARTSTOPPER_HEAL_REDUCTION_VALUE: &AbilityValue =
    NECROLYTE_HEARTSTOPPER_AURA.value("heal_reduction_pct");
/// Imported Heartstopper Aura Scepter regen-to-DPS percent (`0`, `+45%` with Scepter).
pub const HEARTSTOPPER_REGEN_TO_DAMAGE_VALUE: &AbilityValue =
    NECROLYTE_HEARTSTOPPER_AURA.value("heal_regen_to_damage");
/// Ticks between Heartstopper Aura decay pulses (`0.2s` = 6 ticks at 30 Hz).
pub const HEARTSTOPPER_TICK_TICKS: u32 = crate::rules::TICKS_PER_SECOND / 5;

/// Mana Reaper's Scythe costs, by level (`250/375/500`).
pub const REAPERS_SCYTHE_MANA: [i32; 3] = ints_of(NECROLYTE_REAPERS_SCYTHE.mana);
/// Ticks between Reaper's Scythes (`95s`).
pub const REAPERS_SCYTHE_COOLDOWN: [u32; 1] = ticks_of(NECROLYTE_REAPERS_SCYTHE.cooldown);
/// Milliseconds of Reaper's Scythe's cast point (`450ms`).
pub const REAPERS_SCYTHE_CAST_POINT_MS: u32 = NECROLYTE_REAPERS_SCYTHE.cast_point[0].0;
/// Cast range of Reaper's Scythe (`600`).
pub const REAPERS_SCYTHE_RANGE: i32 = NECROLYTE_REAPERS_SCYTHE.cast_range[0];
/// Stun duration of Reaper's Scythe before execute damage lands, in ticks (`1.5s` = 45 ticks).
pub const REAPERS_SCYTHE_STUN_TICKS: u32 =
    NECROLYTE_REAPERS_SCYTHE.value("stun_duration").ticks::<3>()[0];
/// Post-damage kill-credit window of Reaper's Scythe debuff (`2` ticks; live 7.42 `mdur = 1.55s` -> `47` ticks total).
pub const REAPERS_SCYTHE_POST_DAMAGE_TICKS: u32 = 2;
/// Total Reaper's Scythe debuff duration (`45 + 2 = 47` ticks).
pub const REAPERS_SCYTHE_DEBUFF_TICKS: u32 =
    REAPERS_SCYTHE_STUN_TICKS + REAPERS_SCYTHE_POST_DAMAGE_TICKS;
/// Imported Reaper's Scythe Magical damage per missing HP (`0.7/0.8/0.9`, `+0.3` L25 right talent).
pub const REAPERS_SCYTHE_DAMAGE_PER_HP_VALUE: &AbilityValue =
    NECROLYTE_REAPERS_SCYTHE.value("damage_per_health");
/// Permanent HP regen per Reaper's Scythe kill, by level (`1/2/3`).
pub const REAPERS_SCYTHE_HP_PER_KILL: [u32; 3] = [
    NECROLYTE_REAPERS_SCYTHE.value("hp_per_kill").levels[0].int() as u32,
    NECROLYTE_REAPERS_SCYTHE.value("hp_per_kill").levels[1].int() as u32,
    NECROLYTE_REAPERS_SCYTHE.value("hp_per_kill").levels[2].int() as u32,
];

/// Mana Death Seeker costs (`160`).
pub const DEATH_SEEKER_MANA: [i32; 1] = ints_of(NECROLYTE_DEATH_SEEKER.mana);
/// Cooldown of Death Seeker, in ticks (`20s`).
pub const DEATH_SEEKER_COOLDOWN: [u32; 1] = ticks_of(NECROLYTE_DEATH_SEEKER.cooldown);
/// Milliseconds of Death Seeker's cast point (`200ms`).
pub const DEATH_SEEKER_CAST_POINT_MS: u32 = NECROLYTE_DEATH_SEEKER.cast_point[0].0;
/// Cast range of Death Seeker (`600`).
pub const DEATH_SEEKER_RANGE: i32 = NECROLYTE_DEATH_SEEKER.cast_range[0];
/// Speed of Death Seeker (`+175%` bonus over Death Pulse -> `400 * 275 / 100 = 1100` u/s).
pub const DEATH_SEEKER_SPEED: i32 = DEATH_PULSE_SPEED
    * (100
        + NECROLYTE_DEATH_SEEKER
            .value("projectile_multiplier")
            .first()
            .int())
    / 100;
/// Ethereal duration applied to Death Seeker's target, in ticks (`2.5s` = 75 ticks).
pub const DEATH_SEEKER_ETHEREAL_TICKS: u32 = NECROLYTE_DEATH_SEEKER
    .value("ethereal_duration")
    .ticks::<1>()[0];
/// Magic resistance reduction percent on Death Seeker's ethereal target (`25%`).
pub const DEATH_SEEKER_MAGIC_RESIST_CUT: i32 = NECROLYTE_DEATH_SEEKER
    .value("magic_resistance_reduction")
    .first()
    .int();

/// Base Sadist HP/Mana regen per stack in thousandths (`3300` = `3.3/s`).
pub const SADIST_REGEN_BASE_MILLI: i32 = NECROLYTE_SADIST.value("regen").first().0;
/// Per-hero-level Sadist regen growth in thousandths (`200` = `+0.2/s` per hero level).
pub const SADIST_REGEN_PER_LEVEL_MILLI: i32 = match NECROLYTE_SADIST.value("regen").bonuses[0].1 {
    Bonus::HeroLevels { add, .. } => add.0,
    _ => panic!("Sadist regen hero_levelup bonus"),
};
/// Hero kill stack multiplier for Sadist (`4`).
pub const SADIST_HERO_MULTIPLIER: u8 =
    NECROLYTE_SADIST.value("hero_multiplier").first().int() as u8;
/// Imported Sadist stack duration (`8s`, `+2s` L10 left talent).
pub const SADIST_DURATION_VALUE: &AbilityValue = NECROLYTE_SADIST.value("regen_duration");
