//! Crystal Maiden's numbers, as of Dota 7.42: read from
//! `scripts/npc/heroes/npc_dota_hero_crystal_maiden.txt` through the generated `data.rs`,
//! by Dota's keys.

use super::data::{
    CRYSTAL_MAIDEN_BRILLIANCE_AURA, CRYSTAL_MAIDEN_CRYSTAL_CLONE, CRYSTAL_MAIDEN_CRYSTAL_NOVA,
    CRYSTAL_MAIDEN_FREEZING_FIELD, CRYSTAL_MAIDEN_FREEZING_FIELD_STOP, CRYSTAL_MAIDEN_FROSTBITE,
    CRYSTAL_MAIDEN_GLACIAL_GUARD, NPC_DOTA_HERO_CRYSTAL_MAIDEN,
};
use crate::{AbilityValue, Bonus, ints_of, ticks_of, turn_rate_brads};

/// How fast Crystal Maiden turns, in brads per tick: her `MovementTurnRate`.
pub const CRYSTAL_MAIDEN_TURN_RATE_BRADS: u16 =
    turn_rate_brads(NPC_DOTA_HERO_CRYSTAL_MAIDEN.turn_rate);

/// Mana Crystal Nova costs, by level (`115/135/155/175`).
pub const CRYSTAL_NOVA_MANA: [i32; 4] = ints_of(CRYSTAL_MAIDEN_CRYSTAL_NOVA.mana);
/// Ticks between Crystal Novas, by level (`11/10/9/8s`).
pub const CRYSTAL_NOVA_COOLDOWN: [u32; 4] = ticks_of(CRYSTAL_MAIDEN_CRYSTAL_NOVA.cooldown);
/// Imported Crystal Nova cooldown affected by the L15 left talent (`-4.5s`).
pub const CRYSTAL_NOVA_COOLDOWN_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("AbilityCooldown");
/// Milliseconds of Crystal Nova's cast point (`300ms`).
pub const CRYSTAL_NOVA_CAST_POINT_MS: u32 = CRYSTAL_MAIDEN_CRYSTAL_NOVA
    .value("AbilityCastPoint")
    .first()
    .0 as u32;
/// Cast range of Crystal Nova, in world units (`700`).
pub const CRYSTAL_NOVA_RANGE: i32 = CRYSTAL_MAIDEN_CRYSTAL_NOVA.cast_range[0];
/// Base radius of Crystal Nova (`425`), widened by AoE bonuses.
pub const CRYSTAL_NOVA_RADIUS: i32 = CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("radius").first().int();
/// Imported Crystal Nova Magical damage (`110/160/210/260`, `+300` L25 left talent).
pub const CRYSTAL_NOVA_DAMAGE_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("nova_damage");
/// Movement speed slow percent of Crystal Nova, by level (`-20/-30/-40/-50`).
pub const CRYSTAL_NOVA_MOVE_SLOW_PCT: [i32; 4] =
    CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("movespeed_slow").ints();
/// Attack speed slow of Crystal Nova, by level (`-30/-45/-60/-75`).
pub const CRYSTAL_NOVA_ATTACK_SLOW: [i32; 4] =
    CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("attackspeed_slow").ints();
/// Duration of Crystal Nova's slow, in ticks (`4.0s` = 120 ticks).
pub const CRYSTAL_NOVA_DURATION_TICKS: u32 =
    CRYSTAL_MAIDEN_CRYSTAL_NOVA.value("duration").ticks::<1>()[0];
/// Duration of Crystal Nova's flying vision, in ticks (`6.0s` = 180 ticks).
pub const CRYSTAL_NOVA_VISION_TICKS: u32 = CRYSTAL_MAIDEN_CRYSTAL_NOVA
    .value("vision_duration")
    .ticks::<1>()[0];

/// Mana Frostbite costs, by level (`125/135/145/155`).
pub const FROSTBITE_MANA: [i32; 4] = ints_of(CRYSTAL_MAIDEN_FROSTBITE.mana);
/// Ticks between Frostbites, by level (`9/8/7/6s`).
pub const FROSTBITE_COOLDOWN: [u32; 4] = ticks_of(CRYSTAL_MAIDEN_FROSTBITE.cooldown);
/// Milliseconds of Frostbite's cast point (`300ms`).
pub const FROSTBITE_CAST_POINT_MS: u32 =
    CRYSTAL_MAIDEN_FROSTBITE.value("AbilityCastPoint").first().0 as u32;
/// Base cast range of Frostbite (`600`).
pub const FROSTBITE_RANGE: i32 = CRYSTAL_MAIDEN_FROSTBITE.cast_range[0];
/// Imported Frostbite cast range affected by the L15 right talent (`+100`).
pub const FROSTBITE_RANGE_VALUE: &AbilityValue = CRYSTAL_MAIDEN_FROSTBITE.value("AbilityCastRange");
/// Imported Frostbite duration (`1.5/2.0/2.5/3.0s`, `+1.0s` L25 right talent).
pub const FROSTBITE_DURATION_VALUE: &AbilityValue = CRYSTAL_MAIDEN_FROSTBITE.value("duration");
/// Magical DPS of Frostbite (`100`).
pub const FROSTBITE_DPS: i32 = CRYSTAL_MAIDEN_FROSTBITE
    .value("damage_per_second")
    .first()
    .int();
/// Frostbite damage multiplier against non-ancient creeps (`4`).
pub const FROSTBITE_CREEP_MULTIPLIER: i32 = CRYSTAL_MAIDEN_FROSTBITE
    .value("creep_multiplier")
    .first()
    .int();
/// Frostbite tick interval in milliseconds (`250ms` = 4 ticks/sec).
pub const FROSTBITE_TICK_INTERVAL_MS: i32 =
    CRYSTAL_MAIDEN_FROSTBITE.value("tick_interval").first().0;

/// Global allied mana regen of Arcane Aura in hundredths/sec (`40/60/80/100` = `0.4/0.6/0.8/1.0`).
pub const BRILLIANCE_AURA_BASE_REGEN_HUNDREDTHS: [i32; 4] = [
    CRYSTAL_MAIDEN_BRILLIANCE_AURA
        .value("base_mana_regen")
        .levels[0]
        .0
        / 10,
    CRYSTAL_MAIDEN_BRILLIANCE_AURA
        .value("base_mana_regen")
        .levels[1]
        .0
        / 10,
    CRYSTAL_MAIDEN_BRILLIANCE_AURA
        .value("base_mana_regen")
        .levels[2]
        .0
        / 10,
    CRYSTAL_MAIDEN_BRILLIANCE_AURA
        .value("base_mana_regen")
        .levels[3]
        .0
        / 10,
];
/// Proximity bonus factor of Arcane Aura (`3x`).
pub const BRILLIANCE_AURA_PROX_FACTOR: i32 = CRYSTAL_MAIDEN_BRILLIANCE_AURA
    .value("proximity_bonus_factor")
    .first()
    .int();
/// Proximity bonus radius of Arcane Aura (`1200`), widened by AoE bonuses.
pub const BRILLIANCE_AURA_PROX_RADIUS: i32 = CRYSTAL_MAIDEN_BRILLIANCE_AURA
    .value("proximity_bonus_radius")
    .first()
    .int();
/// Passive self mana regen amplification percent of Arcane Aura (`20/40/60/80%`).
pub const BRILLIANCE_AURA_MANA_REGEN_AMP_PCT: [i32; 4] = CRYSTAL_MAIDEN_BRILLIANCE_AURA
    .value("mana_regen_amp")
    .ints();

/// Mana Crystal Clone costs (`150`).
pub const CRYSTAL_CLONE_MANA: [i32; 1] = ints_of(CRYSTAL_MAIDEN_CRYSTAL_CLONE.mana);
/// Cooldown of Crystal Clone, in ticks (`12s`).
pub const CRYSTAL_CLONE_COOLDOWN: [u32; 1] = ticks_of(CRYSTAL_MAIDEN_CRYSTAL_CLONE.cooldown);
/// Slide distance of Crystal Clone (`275` world units).
pub const CRYSTAL_CLONE_HOP_DISTANCE: i32 = CRYSTAL_MAIDEN_CRYSTAL_CLONE
    .value("hop_distance")
    .first()
    .int();
/// Slide duration of Crystal Clone, in ticks (`0.3s` = 9 ticks).
pub const CRYSTAL_CLONE_HOP_TICKS: u16 = CRYSTAL_MAIDEN_CRYSTAL_CLONE
    .value("hop_duration")
    .ticks::<1>()[0] as u16;
/// Lifetime of the Crystal Clone statue, in ticks (`5.0s` = 150 ticks).
pub const CRYSTAL_CLONE_DURATION_TICKS: u32 = CRYSTAL_MAIDEN_CRYSTAL_CLONE
    .value("clone_duration")
    .ticks::<1>()[0];
/// Base Frostbite shatter radius of Crystal Clone (`425`), widened by AoE bonuses.
pub const CRYSTAL_CLONE_FROSTBITE_RADIUS: i32 = CRYSTAL_MAIDEN_CRYSTAL_CLONE
    .value("frostbite_radius")
    .first()
    .int();
/// Health of the Crystal Clone statue (`150`).
pub const CRYSTAL_CLONE_HEALTH: i32 = CRYSTAL_MAIDEN_CRYSTAL_CLONE
    .value("clone_health")
    .first()
    .int();

/// Imported Glacial Guard mana-to-barrier percent (`30%` base, `+20%` L20 right talent).
pub const GLACIAL_GUARD_MANA_MULTIPLIER_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_GLACIAL_GUARD.value("mana_multiplier");
/// Glacial Guard mana-to-barrier percent added per hero level (`+2%`).
pub const GLACIAL_GUARD_PER_LEVEL_PCT: i32 = match GLACIAL_GUARD_MANA_MULTIPLIER_VALUE.bonuses[0].1
{
    Bonus::HeroLevels { add, .. } => add.int(),
    _ => panic!("glacial guard mana_multiplier hero_levelup bonus"),
};
/// Duration of Glacial Guard physical barrier, in ticks (`8.0s` = 240 ticks).
pub const GLACIAL_GUARD_BARRIER_TICKS: u32 = CRYSTAL_MAIDEN_GLACIAL_GUARD
    .value("barrier_duration")
    .ticks::<1>()[0];

/// Mana Freezing Field costs, by level (`250/425/600`).
pub const FREEZING_FIELD_MANA: [i32; 3] = ints_of(CRYSTAL_MAIDEN_FREEZING_FIELD.mana);
/// Ticks between Freezing Fields, by level (`110/100/90s`).
pub const FREEZING_FIELD_COOLDOWN: [u32; 3] = ticks_of(CRYSTAL_MAIDEN_FREEZING_FIELD.cooldown);
/// Milliseconds of Freezing Field's cast point (`0ms`).
pub const FREEZING_FIELD_CAST_POINT_MS: u32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("AbilityCastPoint")
    .first()
    .0 as u32;
/// Channel duration of Freezing Field, in ticks (`10.0s` = 300 ticks).
pub const FREEZING_FIELD_CHANNEL_TICKS: u32 =
    ticks_of::<1>(CRYSTAL_MAIDEN_FREEZING_FIELD.channel)[0];
/// Base outer radius of Freezing Field (`810`), widened by AoE bonuses.
pub const FREEZING_FIELD_RADIUS: i32 = CRYSTAL_MAIDEN_FREEZING_FIELD.value("radius").first().int();
/// Base explosion radius of Freezing Field (`320`), widened by AoE bonuses.
pub const FREEZING_FIELD_EXPLOSION_RADIUS: i32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("explosion_radius")
    .first()
    .int();
/// Base explosion count of Freezing Field (`100`).
pub const FREEZING_FIELD_EXPLOSIONS: u8 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("num_explosions")
    .first()
    .int() as u8;
/// Scepter bonus explosion percent (`+20%` -> 120 explosions).
pub const FREEZING_FIELD_SCEPTER_BONUS_EXPLOSIONS_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_FREEZING_FIELD.value("shard_bonus_explosion");
/// Minimum explosion distance from Crystal Maiden (`195`).
pub const FREEZING_FIELD_MIN_DIST: i32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("explosion_min_dist")
    .first()
    .int();
/// Maximum explosion distance from Crystal Maiden (`785`), widened by AoE bonuses.
pub const FREEZING_FIELD_MAX_DIST: i32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("explosion_max_dist")
    .first()
    .int();
/// Imported Freezing Field explosion Magical damage (`130/190/250`, `+45` L20 left talent).
pub const FREEZING_FIELD_DAMAGE_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_FREEZING_FIELD.value("damage");
/// Movement speed slow percent of Freezing Field (`-40`).
pub const FREEZING_FIELD_MOVE_SLOW_PCT: i32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("movespeed_slow")
    .first()
    .int();
/// Attack speed slow of Freezing Field, by level (`-80/-120/-160`).
pub const FREEZING_FIELD_ATTACK_SLOW: [i32; 3] =
    CRYSTAL_MAIDEN_FREEZING_FIELD.value("attack_slow").ints();
/// Slow linger duration of Freezing Field, in ticks (`1.0s` = 30 ticks).
pub const FREEZING_FIELD_SLOW_TICKS: u32 = CRYSTAL_MAIDEN_FREEZING_FIELD
    .value("slow_duration")
    .ticks::<1>()[0];
/// Imported Scepter Frostbite dwell delay (`-1` base, `+3` with Scepter -> `2.0s` = `60` ticks).
pub const FREEZING_FIELD_FROSTBITE_DELAY_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_FREEZING_FIELD.value("frostbite_delay");
/// Imported Scepter self movement speed slow percent (`-75%`).
pub const FREEZING_FIELD_SELF_SLOW_VALUE: &AbilityValue =
    CRYSTAL_MAIDEN_FREEZING_FIELD.value("shard_self_movement_speed_slow_pct");
/// Cooldown of Stop Freezing Field, in ticks (`1.0s`).
pub const FREEZING_FIELD_STOP_COOLDOWN: [u32; 1] =
    ticks_of(CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.cooldown);
