//! Axe's numbers, as of Dota 7.42: read from `scripts/npc/heroes/npc_dota_hero_axe.txt`
//! through the generated `heroes_data.rs`, by Dota's keys.

use crate::heroes_data::{
    AXE_BATTLE_HUNGER, AXE_BERSERKERS_CALL, AXE_COUNTER_HELIX, AXE_CULLING_BLADE, AXE_ONE_MAN_ARMY,
    NPC_DOTA_HERO_AXE,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Axe turns, in brads per tick: his `MovementTurnRate`.
pub const AXE_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_AXE.turn_rate);

/// Mana Berserker's Call costs, by level.
pub const BERSERKERS_CALL_MANA: [i32; 4] = ints_of(AXE_BERSERKERS_CALL.mana);
/// Ticks between Berserker's Calls, by level.
pub const BERSERKERS_CALL_COOLDOWN: [u32; 4] = ticks_of(AXE_BERSERKERS_CALL.cooldown);
/// Milliseconds of Berserker's Call's cast point.
pub const BERSERKERS_CALL_CAST_POINT_MS: u32 = AXE_BERSERKERS_CALL.cast_point[0].0;
/// Base radius of Berserker's Call, in world units.
pub const BERSERKERS_CALL_RADIUS: i32 = AXE_BERSERKERS_CALL.value("radius").first().int();
/// Base taunt and armor duration of Berserker's Call, by level, in ticks.
pub const BERSERKERS_CALL_DURATION_TICKS: [u32; 4] = AXE_BERSERKERS_CALL.value("duration").ticks();
/// Base bonus armor of Berserker's Call, by level.
pub const BERSERKERS_CALL_ARMOR: [i32; 4] = AXE_BERSERKERS_CALL.value("bonus_armor").ints();
/// Imported Berserker's Call values affected by talents or Shard.
pub const BERSERKERS_CALL_RADIUS_VALUE: &AbilityValue = AXE_BERSERKERS_CALL.value("radius");
pub const BERSERKERS_CALL_ARMOR_VALUE: &AbilityValue = AXE_BERSERKERS_CALL.value("bonus_armor");

/// Mana Battle Hunger costs, by level.
pub const BATTLE_HUNGER_MANA: [i32; 4] = ints_of(AXE_BATTLE_HUNGER.mana);
/// Ticks between Battle Hungers, by level.
pub const BATTLE_HUNGER_COOLDOWN: [u32; 4] = ticks_of(AXE_BATTLE_HUNGER.cooldown);
/// Milliseconds of Battle Hunger's cast point.
pub const BATTLE_HUNGER_CAST_POINT_MS: u32 = AXE_BATTLE_HUNGER.cast_point[0].0;
/// Cast range of Battle Hunger, by level, in world units.
pub const BATTLE_HUNGER_RANGE: [i32; 4] = [
    AXE_BATTLE_HUNGER.cast_range[0],
    AXE_BATTLE_HUNGER.cast_range[1],
    AXE_BATTLE_HUNGER.cast_range[2],
    AXE_BATTLE_HUNGER.cast_range[3],
];
/// Duration of Battle Hunger, in ticks (`12.0s` = 360 ticks).
pub const BATTLE_HUNGER_DURATION_TICKS: u32 = AXE_BATTLE_HUNGER.value("duration").ticks::<1>()[0];
/// Battle Hunger Pure damage tick interval (`0.5s` = 15 ticks, verified in replay 9102198960).
pub const BATTLE_HUNGER_INTERVAL_TICKS: u32 = crate::rules::TICKS_PER_SECOND / 2;
/// Movement slow percent when facing away from Axe, by level.
pub const BATTLE_HUNGER_SLOW_PCT: [i32; 4] = AXE_BATTLE_HUNGER.value("slow").ints();
/// Base Pure DPS of Battle Hunger, by level.
pub const BATTLE_HUNGER_DPS: [i32; 4] = AXE_BATTLE_HUNGER.value("damage_per_second").ints();
/// Imported Battle Hunger values affected by talents.
pub const BATTLE_HUNGER_DPS_VALUE: &AbilityValue = AXE_BATTLE_HUNGER.value("damage_per_second");
pub const BATTLE_HUNGER_SPEED_BONUS_VALUE: &AbilityValue = AXE_BATTLE_HUNGER.value("speed_bonus");

/// Internal cooldown of Counter Helix without Scepter, in ticks (`0.3s` = 9 ticks).
pub const COUNTER_HELIX_COOLDOWN_TICKS: u32 = ticks_of::<1>(AXE_COUNTER_HELIX.cooldown)[0];
/// Base radius of Counter Helix, in world units.
pub const COUNTER_HELIX_RADIUS: i32 = AXE_COUNTER_HELIX.value("radius").first().int();
/// Deterministic attack count required to trigger Counter Helix, by level.
pub const COUNTER_HELIX_TRIGGER_ATTACKS: [u8; 4] = {
    let raw: [i32; 4] = AXE_COUNTER_HELIX.value("trigger_attacks").ints();
    [raw[0] as u8, raw[1] as u8, raw[2] as u8, raw[3] as u8]
};
/// Base Pure damage of Counter Helix, by level.
pub const COUNTER_HELIX_DAMAGE: [i32; 4] = AXE_COUNTER_HELIX.value("damage").ints();
/// Imported Counter Helix damage value affected by the level-20 talent.
pub const COUNTER_HELIX_DAMAGE_VALUE: &AbilityValue = AXE_COUNTER_HELIX.value("damage");
/// Aghanim's Scepter Counter Helix debuff duration, in ticks (`7.0s`).
pub const COUNTER_HELIX_SCEPTER_DEBUFF_TICKS: u32 = AXE_COUNTER_HELIX
    .value("debuff_duration")
    .bonus("special_bonus_scepter")
    .added()
    .secs()
    .ticks();
/// Aghanim's Scepter outgoing attack damage reduction per stack (`12%`).
pub const COUNTER_HELIX_SCEPTER_DAMAGE_REDUCTION_PCT: i32 = AXE_COUNTER_HELIX
    .value("damage_reduction")
    .bonus("special_bonus_scepter")
    .added()
    .int();
/// Aghanim's Scepter maximum Counter Helix debuff stacks (`5`).
pub const COUNTER_HELIX_SCEPTER_MAX_STACKS: u8 = AXE_COUNTER_HELIX
    .value("max_stacks")
    .bonus("special_bonus_scepter")
    .added()
    .int() as u8;

/// Mana Culling Blade costs, by level.
pub const CULLING_BLADE_MANA: [i32; 3] = ints_of(AXE_CULLING_BLADE.mana);
/// Ticks between Culling Blades, by level.
pub const CULLING_BLADE_COOLDOWN: [u32; 3] = ticks_of(AXE_CULLING_BLADE.cooldown);
/// Milliseconds of Culling Blade's cast point.
pub const CULLING_BLADE_CAST_POINT_MS: u32 = AXE_CULLING_BLADE.cast_point[0].0;
/// Cast range of Culling Blade, in world units.
pub const CULLING_BLADE_RANGE: i32 = AXE_CULLING_BLADE.cast_range[0];
/// Base kill threshold / Pure damage of Culling Blade, by level.
pub const CULLING_BLADE_DAMAGE: [i32; 3] = AXE_CULLING_BLADE.value("damage").ints();
/// Imported Culling Blade damage/threshold value affected by the level-25 talent.
pub const CULLING_BLADE_DAMAGE_VALUE: &AbilityValue = AXE_CULLING_BLADE.value("damage");
/// Movement speed percent granted to allies on hero kill (`25%`).
pub const CULLING_BLADE_SPEED_BONUS_PCT: i32 = AXE_CULLING_BLADE.value("speed_bonus").first().int();
/// Bonus armor granted to allies on hero kill, by level (`10/15/20`).
pub const CULLING_BLADE_ARMOR_BONUS: [i32; 3] = AXE_CULLING_BLADE.value("armor_bonus").ints();
/// Base allied boost AoE radius (`900`), widened by AoE bonuses.
pub const CULLING_BLADE_SPEED_AOE: i32 = AXE_CULLING_BLADE.value("speed_aoe").first().int();
/// Imported Culling Blade boost duration affected by the level-10 talent.
pub const CULLING_BLADE_SPEED_DURATION_VALUE: &AbilityValue =
    AXE_CULLING_BLADE.value("speed_duration");
/// Permanent armor per Culling Blade hero kill stack, in thousandths (`1000/1500/2000`).
pub const CULLING_BLADE_ARMOR_PER_STACK_MILLI: [i32; 3] = [
    AXE_CULLING_BLADE.value("armor_per_stack").levels[0].0,
    AXE_CULLING_BLADE.value("armor_per_stack").levels[1].0,
    AXE_CULLING_BLADE.value("armor_per_stack").levels[2].0,
];

/// Percent of Axe's total armor granted as bonus Strength by One Man Army (`50%`).
pub const ONE_MAN_ARMY_ARMOR_PCT: i32 = AXE_ONE_MAN_ARMY
    .value("armor_pct_as_strength")
    .first()
    .int();
/// Radius within which an allied real hero disables One Man Army (`700`).
pub const ONE_MAN_ARMY_RADIUS: i32 = AXE_ONE_MAN_ARMY.value("radius").first().int();
/// Ticks One Man Army lingers when an allied real hero enters range (`3.0s` = 90 ticks).
pub const ONE_MAN_ARMY_LINGER_TICKS: u16 =
    AXE_ONE_MAN_ARMY.value("bonus_linger_duration").ticks::<1>()[0] as u16;
