//! Riki's numbers, as of Dota 7.42: read from `scripts/npc/heroes/npc_dota_hero_riki.txt`
//! through the generated `heroes/riki/data.rs`, by Dota's keys.

use super::data::{
    NPC_DOTA_HERO_RIKI, RIKI_BACKSTAB, RIKI_BLINK_STRIKE, RIKI_INNATE_BACKSTAB, RIKI_SMOKE_SCREEN,
    RIKI_TRICKS_OF_THE_TRADE,
};
use crate::{AbilityValue, ints_of, ticks_of, turn_rate_brads};

/// How fast Riki turns, in brads per tick: his `MovementTurnRate`.
pub const RIKI_TURN_RATE_BRADS: u16 = turn_rate_brads(NPC_DOTA_HERO_RIKI.turn_rate);

/// Mana Smoke Screen costs, by level.
pub const SMOKE_SCREEN_MANA: [i32; 4] = ints_of(RIKI_SMOKE_SCREEN.mana);
/// Ticks between Smoke Screens, by level.
pub const SMOKE_SCREEN_COOLDOWN: [u32; 4] = ticks_of(RIKI_SMOKE_SCREEN.cooldown);
/// Milliseconds of Smoke Screen's cast point.
pub const SMOKE_SCREEN_CAST_POINT_MS: u32 = RIKI_SMOKE_SCREEN.cast_point[0].0;
/// Cast range of Smoke Screen, in world units.
pub const SMOKE_SCREEN_RANGE: i32 = RIKI_SMOKE_SCREEN.cast_range[0];
/// Base radius of Smoke Screen, in world units.
pub const SMOKE_SCREEN_RADIUS: i32 = RIKI_SMOKE_SCREEN.value("radius").first().int();
/// Smoke Screen cloud duration, by level, in ticks (`4.5/5.0/5.5/6.0s`).
pub const SMOKE_SCREEN_DURATION_TICKS: [u32; 4] =
    RIKI_SMOKE_SCREEN.value("AbilityDuration").ticks();
/// Smoke Screen miss chance percent, by level (`55/60/65/70%`).
pub const SMOKE_SCREEN_MISS_PCT: [i32; 4] = RIKI_SMOKE_SCREEN.value("miss_rate").ints();
/// Smoke Screen aura linger duration (`0.5s` = 15 ticks, standard Dota ground aura linger).
pub const SMOKE_SCREEN_LINGER_TICKS: u32 = crate::rules::TICKS_PER_SECOND / 2;
/// Imported Smoke Screen values affected by talents or Shard.
pub const SMOKE_SCREEN_RADIUS_VALUE: &AbilityValue = RIKI_SMOKE_SCREEN.value("radius");
pub const SMOKE_SCREEN_ARMOR_REDUCTION_VALUE: &AbilityValue =
    RIKI_SMOKE_SCREEN.value("armor_reduction");
pub const SMOKE_SCREEN_BLOCK_TARGETING_VALUE: &AbilityValue =
    RIKI_SMOKE_SCREEN.value("block_targeting");

/// Mana Blink Strike costs, by level.
pub const BLINK_STRIKE_MANA: [i32; 4] = ints_of(RIKI_BLINK_STRIKE.mana);
/// Ticks between Blink Strikes, by level.
pub const BLINK_STRIKE_COOLDOWN: [u32; 4] = ticks_of(RIKI_BLINK_STRIKE.cooldown);
/// Milliseconds of Blink Strike's cast point.
pub const BLINK_STRIKE_CAST_POINT_MS: u32 = RIKI_BLINK_STRIKE.cast_point[0].0;
/// Base cast range of Blink Strike, by level.
pub const BLINK_STRIKE_RANGE: [i32; 4] = [
    RIKI_BLINK_STRIKE.cast_range[0],
    RIKI_BLINK_STRIKE.cast_range[1],
    RIKI_BLINK_STRIKE.cast_range[2],
    RIKI_BLINK_STRIKE.cast_range[3],
];
/// Imported Blink Strike cast range affected by the level-25 talent (`+500`).
pub const BLINK_STRIKE_RANGE_VALUE: &AbilityValue = RIKI_BLINK_STRIKE.value("AbilityCastRange");
/// Physical bonus damage of Blink Strike on enemies, by level (`25/35/45/55`).
pub const BLINK_STRIKE_BONUS_DAMAGE: [i32; 4] = RIKI_BLINK_STRIKE.value("bonus_damage").ints();
/// Blink Strike slow duration (`0.75s` -> 23 ticks).
pub const BLINK_STRIKE_SLOW_TICKS: u32 = RIKI_BLINK_STRIKE.value("slow").ticks::<1>()[0];
/// Blink Strike slow percent (`100%`).
pub const BLINK_STRIKE_SLOW_PCT: i32 = RIKI_BLINK_STRIKE.value("slow_pct_tooltip").first().int();
/// Distance placed behind the target on Blink Strike, in world units.
pub const BLINK_STRIKE_BEHIND_OFFSET: i32 = 55;

/// Mana Tricks of the Trade costs, by level.
pub const TRICKS_OF_THE_TRADE_MANA: [i32; 4] = ints_of(RIKI_TRICKS_OF_THE_TRADE.mana);
/// Ticks between Tricks of the Trade casts, by level.
pub const TRICKS_OF_THE_TRADE_COOLDOWN: [u32; 4] = ticks_of(RIKI_TRICKS_OF_THE_TRADE.cooldown);
/// Milliseconds of Tricks of the Trade's cast point.
pub const TRICKS_OF_THE_TRADE_CAST_POINT_MS: u32 = RIKI_TRICKS_OF_THE_TRADE.cast_point[0].0;
/// Base cast range of Tricks of the Trade (`400`, `+500` with Scepter).
pub const TRICKS_OF_THE_TRADE_RANGE: i32 = RIKI_TRICKS_OF_THE_TRADE.cast_range[0];
/// Imported Tricks of the Trade cast range affected by Scepter.
pub const TRICKS_OF_THE_TRADE_RANGE_VALUE: &AbilityValue =
    RIKI_TRICKS_OF_THE_TRADE.value("AbilityCastRange");
/// Base channel duration of Tricks of the Trade (`2.0s` = 60 ticks).
pub const TRICKS_OF_THE_TRADE_CHANNEL_TICKS: u32 =
    ticks_of::<1>(RIKI_TRICKS_OF_THE_TRADE.channel)[0];
/// Radius of Tricks of the Trade (`425`), widened by AoE bonuses.
pub const TRICKS_OF_THE_TRADE_RADIUS: i32 = RIKI_TRICKS_OF_THE_TRADE.value("radius").first().int();
/// Base number of attack waves during Tricks of the Trade (`4`).
pub const TRICKS_OF_THE_TRADE_ATTACK_COUNT: u8 =
    RIKI_TRICKS_OF_THE_TRADE.value("attack_count").first().int() as u8;
/// Random enemies struck per attack wave (`2`).
pub const TRICKS_OF_THE_TRADE_INTERVAL_TARGETS: usize = RIKI_TRICKS_OF_THE_TRADE
    .value("interval_targets")
    .first()
    .int() as usize;
/// Fixed attack damage per Tricks of the Trade strike, by level (`25/50/75/100`).
pub const TRICKS_OF_THE_TRADE_DAMAGE: [i32; 4] =
    RIKI_TRICKS_OF_THE_TRADE.value("attack_damage").ints();
/// Imported Tricks of the Trade base attack damage percent (L15 `+15%`).
pub const TRICKS_OF_THE_TRADE_BASE_DMG_PCT_VALUE: &AbilityValue =
    RIKI_TRICKS_OF_THE_TRADE.value("base_attack_damage_pct");
/// Scepter bonus Tricks of the Trade channel duration (`+1.0s` = 30 ticks).
pub const TRICKS_OF_THE_TRADE_SCEPTER_DURATION_TICKS: u32 = RIKI_TRICKS_OF_THE_TRADE
    .value("scepter_bonus_duration")
    .bonus("special_bonus_scepter")
    .added()
    .secs()
    .ticks();
/// Scepter bonus attack waves (`+2`).
pub const TRICKS_OF_THE_TRADE_SCEPTER_BONUS_ATTACKS: u8 = RIKI_TRICKS_OF_THE_TRADE
    .value("scepter_bonus_attacks")
    .bonus("special_bonus_scepter")
    .added()
    .int() as u8;
/// Scepter allied movement speed bonus while Riki hides inside them (`+15%`).
pub const TRICKS_OF_THE_TRADE_SCEPTER_MS_PCT: i32 = RIKI_TRICKS_OF_THE_TRADE
    .value("scepter_movespeed")
    .bonus("special_bonus_scepter")
    .added()
    .int();

/// Cloak and Dagger fade delay, by level, in ticks (`4/3/2s`).
pub const CLOAK_AND_DAGGER_FADE_TICKS: [u32; 3] = RIKI_BACKSTAB.value("fade_delay").ticks();
/// Cloak and Dagger bonus XP on hero kills, by level (`130/260/390`).
pub const CLOAK_AND_DAGGER_XP_KILL: [i32; 3] = RIKI_BACKSTAB.value("bonus_xp_kill").ints();
/// Cloak and Dagger bonus XP on hero assists (`100`).
pub const CLOAK_AND_DAGGER_XP_ASSIST: i32 = RIKI_BACKSTAB.value("bonus_xp_assist").first().int();
/// Imported Cloak and Dagger invisible movement speed percent (L10 `+10%`).
pub const CLOAK_AND_DAGGER_INVIS_MS_VALUE: &AbilityValue =
    RIKI_BACKSTAB.value("invis_movespeed_bonus_percent");

/// Innate Backstab base Agility damage multiplier in thousandths (`0.55` -> `550`).
pub const BACKSTAB_BASE_MILLI: i32 = RIKI_INNATE_BACKSTAB.value("damage_multiplier").first().0;
/// Innate Backstab per-hero-level Agility multiplier increase in thousandths (`+0.05` -> `50`).
pub const BACKSTAB_PER_LEVEL_MILLI: i32 = match RIKI_INNATE_BACKSTAB
    .value("damage_multiplier")
    .bonus("hero_levelup")
{
    crate::Bonus::HeroLevels { add, .. } => add.0,
    _ => panic!("expected HeroLevels bonus for Backstab damage_multiplier"),
};
/// L20 talent Backstab Agility multiplier bonus in thousandths (`+0.3` -> `300`).
pub const BACKSTAB_TALENT_MILLI: i32 = RIKI_INNATE_BACKSTAB
    .value("damage_multiplier")
    .bonus("special_bonus_unique_riki_1")
    .added()
    .0;
/// Backstab effectiveness on allied denies, in percent (`30%`).
pub const BACKSTAB_ALLY_PCT: i32 = RIKI_INNATE_BACKSTAB.value("ally_multiplier").first().int();
/// Backstab cone half-angle in degrees (`105°`), converted to brads (`105 * 65536 / 360 = 19114`).
pub const BACKSTAB_ANGLE_BRADS: u16 =
    ((RIKI_INNATE_BACKSTAB.value("backstab_angle").first().int() as u32 * 65_536) / 360) as u16;
/// Innate Backstab base bonus Item Potency in percent (`10%`).
pub const BACKSTAB_BASE_POTENCY_PCT: i32 =
    RIKI_INNATE_BACKSTAB.value("bonus_potency").first().int();
/// Innate Backstab bonus Item Potency per step (`+10%`).
pub const BACKSTAB_POTENCY_PER_STEP_PCT: i32 = match RIKI_INNATE_BACKSTAB
    .value("bonus_potency")
    .bonus("hero_levelup")
{
    crate::Bonus::HeroLevels { add, .. } => add.int(),
    _ => panic!("expected HeroLevels bonus for Backstab bonus_potency"),
};
/// Hero level interval for Backstab bonus Item Potency (`15`).
pub const BACKSTAB_POTENCY_STEP_LEVELS: u8 = match RIKI_INNATE_BACKSTAB
    .value("bonus_potency")
    .bonus("hero_levelup")
{
    crate::Bonus::HeroLevels { every, .. } => every,
    _ => panic!("expected HeroLevels interval for Backstab bonus_potency"),
};
