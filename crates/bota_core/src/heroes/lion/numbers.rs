//! Lion's numbers, as of Dota 7.42: read from the install's
//! `scripts/npc/heroes/npc_dota_hero_lion.txt` through the generated
//! `heroes_data.rs`, by Dota's keys.

use crate::heroes_data::{
    LION_FINGER_OF_DEATH, LION_IMPALE, LION_MANA_DRAIN, LION_TO_HELL_AND_BACK, LION_VOODOO,
    NPC_DOTA_HERO_LION,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Lion turns, in brads per tick: his `MovementTurnRate`.
pub const LION_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_LION.turn_rate);

/// Mana Earth Spike costs, by level.
pub const EARTH_SPIKE_MANA: [i32; 4] = ints_of(LION_IMPALE.mana);
/// Ticks between Earth Spikes, by level.
pub const EARTH_SPIKE_COOLDOWN: [u32; 4] = ticks_of(LION_IMPALE.cooldown);
/// Milliseconds of Earth Spike's cast point.
pub const EARTH_SPIKE_CAST_POINT_MS: u32 = LION_IMPALE.cast_point[0].0;
/// Base cast range of Earth Spike, in world units.
pub const EARTH_SPIKE_RANGE: i32 = LION_IMPALE.cast_range[0];
/// Imported Earth Spike cast range value affected by the L25 talent.
pub const EARTH_SPIKE_RANGE_VALUE: &AbilityValue = LION_IMPALE.value("AbilityCastRange");
/// Earth Spike magical damage, by level.
pub const EARTH_SPIKE_DAMAGE: [i32; 4] = LION_IMPALE.value("damage").ints();
/// Earth Spike stun duration in ticks, by level.
pub const EARTH_SPIKE_STUN_TICKS: [u32; 4] = LION_IMPALE.value("duration").ticks();
/// Earth Spike knock-up air time in ticks before landing damage fires (`0.5s` = 15 ticks).
pub const EARTH_SPIKE_AIR_TIME_TICKS: u32 = 15;
/// Base line half-width / width of Earth Spike, in world units.
pub const EARTH_SPIKE_WIDTH: i32 = LION_IMPALE.value("width").first().int();
/// Extra travel distance beyond cast range, in world units.
pub const EARTH_SPIKE_LENGTH_BUFFER: i32 = LION_IMPALE.value("length_buffer").first().int();
/// Travel speed of Earth Spike along the ground, in world units per second.
pub const EARTH_SPIKE_SPEED: i32 = LION_IMPALE.value("speed").first().int();
/// Imported cone flag affected by the L20 talent.
pub const EARTH_SPIKE_CONE_VALUE: &AbilityValue = LION_IMPALE.value("cone_shaped");

/// Mana Hex costs, by level.
pub const HEX_MANA: [i32; 4] = ints_of(LION_VOODOO.mana);
/// Ticks between Hexes, by level.
pub const HEX_COOLDOWN: [u32; 4] = ticks_of(LION_VOODOO.cooldown);
/// Milliseconds of Hex's cast point (instant).
pub const HEX_CAST_POINT_MS: u32 = LION_VOODOO.cast_point[0].0;
/// Cast range of Hex, by level, in world units.
pub const HEX_RANGE: [i32; 4] = ints_of(LION_VOODOO.cast_range);
/// Hex duration in ticks, by level.
pub const HEX_DURATION_TICKS: [u32; 4] = LION_VOODOO.value("duration").ticks();
/// Base movement speed set by Hex, in world units per second.
pub const HEX_MOVESPEED: i32 = LION_VOODOO.value("movespeed").first().int();
/// Imported Hex AoE radius affected by the L25 talent.
pub const HEX_RADIUS_VALUE: &AbilityValue = LION_VOODOO.value("radius");

/// Mana Mana Drain costs, by level (zero).
pub const MANA_DRAIN_MANA: [i32; 4] = ints_of(LION_MANA_DRAIN.mana);
/// Ticks between Mana Drains, by level.
pub const MANA_DRAIN_COOLDOWN: [u32; 4] = ticks_of(LION_MANA_DRAIN.cooldown);
/// Milliseconds of Mana Drain's cast point.
pub const MANA_DRAIN_CAST_POINT_MS: u32 = LION_MANA_DRAIN.cast_point[0].0;
/// Base cast range of Mana Drain, in world units.
pub const MANA_DRAIN_RANGE: i32 = LION_MANA_DRAIN.cast_range[0];
/// Channel duration of Mana Drain, in ticks.
pub const MANA_DRAIN_CHANNEL_TICKS: u32 = LION_MANA_DRAIN.channel[0].ticks();
/// Effective drain duration of Mana Drain, in ticks.
pub const MANA_DRAIN_DURATION_TICKS: u32 = LION_MANA_DRAIN.value("duration").ticks::<1>()[0];
/// Ticks between Mana Drain pulses (`0.1s` = 3 ticks).
pub const MANA_DRAIN_TICK_TICKS: u32 = LION_MANA_DRAIN.value("tick_interval").ticks::<1>()[0];
/// Imported Mana Drain mana-per-second value affected by the L15 talent.
pub const MANA_DRAIN_RATE_VALUE: &AbilityValue = LION_MANA_DRAIN.value("mana_per_second");
/// Imported Mana Drain break distance affected by Aghanim's Shard.
pub const MANA_DRAIN_BREAK_VALUE: &AbilityValue = LION_MANA_DRAIN.value("break_distance");
/// Imported Mana Drain slow / ally MS value affected by the L10 talent.
pub const MANA_DRAIN_MOVESPEED_VALUE: &AbilityValue = LION_MANA_DRAIN.value("movespeed");
/// Extra slow percent applied when the drained enemy has zero mana.
pub const MANA_DRAIN_EMPTY_SLOW_PCT: i32 = LION_MANA_DRAIN
    .value("movespeed_bonus_when_empty_pct")
    .first()
    .int();
/// Imported bonus Shard target count.
pub const MANA_DRAIN_SHARD_TARGETS_VALUE: &AbilityValue =
    LION_MANA_DRAIN.value("shard_bonus_targets");
/// Imported Shard magic resistance while channeling.
pub const MANA_DRAIN_MAGIC_RESIST_VALUE: &AbilityValue = LION_MANA_DRAIN.value("magic_resist");
/// Percent of drain rate / MS bonus transferred when targeting an ally.
pub const MANA_DRAIN_ALLY_PCT: i32 = LION_MANA_DRAIN.value("ally_pct").first().int();
/// Search radius around the primary target for Aghanim's Shard extra tethers.
pub const MANA_DRAIN_SHARD_SEARCH_RADIUS: i32 = 400;

/// Mana Finger of Death costs, by level.
pub const FINGER_MANA: [i32; 3] = ints_of(LION_FINGER_OF_DEATH.mana);
/// Ticks between Fingers of Death, by level.
pub const FINGER_COOLDOWN: [u32; 3] = ticks_of(LION_FINGER_OF_DEATH.cooldown);
/// Milliseconds of Finger of Death's cast point.
pub const FINGER_CAST_POINT_MS: u32 = LION_FINGER_OF_DEATH.cast_point[0].0;
/// Cast range of Finger of Death, in world units.
pub const FINGER_RANGE: i32 = LION_FINGER_OF_DEATH.cast_range[0];
/// Imported Finger of Death base damage affected by Aghanim's Scepter.
pub const FINGER_DAMAGE_VALUE: &AbilityValue = LION_FINGER_OF_DEATH.value("damage");
/// Base damage per kill stack (before L20 talent).
pub const FINGER_DAMAGE_PER_KILL: i32 = LION_FINGER_OF_DEATH.value("damage_per_kill").first().int();
/// Imported Finger of Death damage-per-kill value affected by the L20 talent.
pub const FINGER_DAMAGE_PER_KILL_VALUE: &AbilityValue =
    LION_FINGER_OF_DEATH.value("damage_per_kill");
/// Grace period in ticks after Finger of Death during which a hero death grants a stack.
pub const FINGER_GRACE_TICKS: u32 = LION_FINGER_OF_DEATH.value("grace_period").ticks::<1>()[0];
/// Delay in ticks before Finger of Death damage lands (`0.25s`).
pub const FINGER_DELAY_TICKS: u32 = LION_FINGER_OF_DEATH.value("damage_delay").ticks::<1>()[0];
/// Imported Finger Punch duration affected by Aghanim's Scepter.
pub const FINGER_PUNCH_DURATION_VALUE: &AbilityValue = LION_FINGER_OF_DEATH.value("punch_duration");
/// Flat bonus movement speed while Finger Punch is active.
pub const FINGER_PUNCH_BONUS_MS: i32 = LION_FINGER_OF_DEATH
    .value("punch_bonus_movespeed")
    .first()
    .int();
/// Melee attack range override while Finger Punch is active.
pub const FINGER_PUNCH_ATTACK_RANGE: i32 = LION_FINGER_OF_DEATH
    .value("punch_attack_range")
    .first()
    .int();
/// Base flat physical bonus damage while Finger Punch is active, by Finger level.
pub const FINGER_PUNCH_BONUS_DAMAGE: [i32; 3] =
    LION_FINGER_OF_DEATH.value("punch_bonus_damage_base").ints();
/// Imported Finger Punch cleave percent affected by Aghanim's Scepter.
pub const FINGER_CLEAVE_PCT_VALUE: &AbilityValue = LION_FINGER_OF_DEATH.value("cleave_damage");
/// Finger Punch cleave trapezoid starting radius, in world units.
pub const FINGER_CLEAVE_START_WIDTH: i32 = LION_FINGER_OF_DEATH
    .value("cleave_starting_width")
    .first()
    .int();
/// Finger Punch cleave trapezoid ending radius, in world units.
pub const FINGER_CLEAVE_END_WIDTH: i32 = LION_FINGER_OF_DEATH
    .value("cleave_ending_width")
    .first()
    .int();
/// Finger Punch cleave trapezoid distance, in world units.
pub const FINGER_CLEAVE_DISTANCE: i32 = LION_FINGER_OF_DEATH.value("cleave_distance").first().int();
/// Imported Finger of Death Scepter splash radius.
pub const FINGER_SPLASH_RADIUS_VALUE: &AbilityValue = LION_FINGER_OF_DEATH.value("splash_radius");

/// Back From Hell respawn spell amplification duration, in ticks (`90s`).
pub const TO_HELL_RESPAWN_TICKS: u32 = LION_TO_HELL_AND_BACK.value("duration").ticks::<1>()[0];
/// Back From Hell spell amplification percent (`15%`).
pub const TO_HELL_SPELL_AMP_PCT: i32 = LION_TO_HELL_AND_BACK.value("spell_amp").first().int();
/// To Hell outgoing debuff duration amplification percent (`20%`).
pub const TO_HELL_DEBUFF_AMP_PCT: i32 = LION_TO_HELL_AND_BACK.value("debuff_amp").first().int();
