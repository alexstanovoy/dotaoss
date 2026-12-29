//! Balance constants and match schedule rules for Dota 7.42a.
//!
//! Pure game-fact numbers live in [`dotaoss_data::rules_data`] (either VPK-derived from
//! `creep_data` / `neutral_data` / `unit_data` / `engine_constants` or `measured!` with a
//! verified live scenario) and are re-exported here so every `rules::NAME` path stays stable.
//!
//! Time is in ticks unless a doc says milliseconds or seconds, distances in whole world units.
//! A [`MatchSchedule`] resolves exact spans at the announced game rate.

use dotaoss_proto::{Fixed, GameSpan, Tick, TickRate, Ticks, Vec2};

use crate::GoldRange;

// Hero numbers live with their heroes and are re-exported here, so a
// constant is `rules::NAME` wherever it is kept.
pub use crate::heroes::axe::numbers::*;
pub use crate::heroes::crystal_maiden::numbers::*;
pub use crate::heroes::death_prophet::numbers::*;
pub use crate::heroes::earthshaker::numbers::*;
pub use crate::heroes::gyrocopter::numbers::*;
pub use crate::heroes::lion::numbers::*;
pub use crate::heroes::necrophos::numbers::*;
pub use crate::heroes::pudge::numbers::*;
pub use crate::heroes::queen_of_pain::numbers::*;
pub use crate::heroes::razor::numbers::*;
pub use crate::heroes::riki::numbers::*;
pub use crate::heroes::shadow_fiend::numbers::*;
pub use crate::heroes::slark::numbers::*;
pub use crate::heroes::sniper::numbers::*;
pub use crate::heroes::sven::numbers::*;
pub use crate::heroes::tidehunter::numbers::*;
pub use crate::heroes::viper::numbers::*;
pub use crate::heroes::witch_doctor::numbers::*;

pub use dotaoss_data::measured::MIN_AIMED_CAST_RANGE;

// Protocol bounds re-exported under `rules::NAME`.
pub use dotaoss_proto::game_limits::{
    BACKPACK_SLOTS, INVENTORY_SLOTS, MAX_EFFECTS_PER_UNIT, MAX_MODIFIERS_PER_UNIT, MAX_ORDER_DELAY,
    MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK, MAX_PROJECTED_EFFECTS_PER_UNIT, MAX_QUEUED_ORDERS,
    PAUSE_RESUME, PAUSE_UNPAUSE_LOCK, STASH_SLOTS, TOWN_PORTAL_SLOT,
};
pub use dotaoss_proto::limits::{
    MAX_ANNOUNCED_NAME_BYTES, MAX_CHAT_BYTES, MAX_CHAT_GRAPHEMES, MAX_SHOWN_NAME_BYTES,
};

// Map landmarks and lanes from `dotaoss_data`.
pub use crate::map_data::{
    DEMO_DIRE_COURIER_SPOTS, DEMO_DIRE_CREEP_SPAWN, DEMO_DIRE_FOUNTAIN_POS, DEMO_DIRE_TOWERS,
    DEMO_LANE_CORNERS, DEMO_RADIANT_COURIER_SPOTS, DEMO_RADIANT_CREEP_SPAWN,
    DEMO_RADIANT_FOUNTAIN_POS, DEMO_RADIANT_TOWERS, DIRE_ANCIENT_POS, DIRE_BARRACKS,
    DIRE_COURIER_SPOTS, DIRE_CREEP_SPAWNS, DIRE_FILLERS, DIRE_FOUNTAIN_POS, DIRE_TOWERS,
    DOTA_BOT_CORNERS, DOTA_MID_CORNERS, DOTA_TOP_CORNERS, RADIANT_ANCIENT_POS, RADIANT_BARRACKS,
    RADIANT_COURIER_SPOTS, RADIANT_CREEP_SPAWNS, RADIANT_FILLERS, RADIANT_FOUNTAIN_POS,
    RADIANT_TOWERS,
};
pub use dotaoss_data::rules_data::*;
pub use dotaoss_data::{LANE_BOT, LANE_MID, LANE_TOP};

/// Compatibility for callers that still use the precomputed Dota tables.
pub const TICKS_PER_SECOND: u32 = TickRate::DOTA.per_second() as u32;

pub const MINUTE: GameSpan = seconds(60);

/// Whole seconds in static data. All u16 seconds fit in a GameSpan.
pub(crate) const fn seconds(value: u16) -> GameSpan {
    GameSpan::from_millis(value as u32 * 1000)
}

/// Existing const tables use the Dota grid until the world builds them at match setup.
pub(crate) const fn dota_ticks(span: GameSpan) -> u32 {
    TickRate::DOTA.ticks(span).count()
}

// ============================================================================
// Pure engine math, grid layout, pathfinder tuning & validation bounds
// ============================================================================

/// What a rate or an amplification is worth at nominal, in basis points.
pub const NOMINAL_BP: i32 = 10_000;

/// Safety floor for negative magic resistance in basis points (prevents arithmetic overflow
/// while allowing stacked reductions well below `-100%`, matching Dota 7.42).
pub const MIN_MAGIC_RESIST_BP: i32 = -1_000_000;

/// The map spans `0..MAP_SIZE` on both axes.
pub const MAP_SIZE: i32 = 18432;

/// Cells per axis of the passability grid; matches the terrain layout.
pub const GRID_CELLS: usize = 288;

/// World units covered by one passability cell.
pub const GRID_CELL_SIZE: i32 = MAP_SIZE / GRID_CELLS as i32;

/// World units between neighbouring nodes of the walking lattice (half gridnav cell).
pub const WALK_CELL_SIZE: i32 = GRID_CELL_SIZE / 2;
/// Nodes per axis of the walking lattice, the map's far edge included.
pub const WALK_CELLS: usize = (MAP_SIZE / WALK_CELL_SIZE) as usize + 1;
/// The most room a node records, in world units.
pub const CLEARANCE_CAP: i32 = 96;
/// World units covered by one bucket of the obstacle and body indexes.
pub const BUCKET_SIZE: i32 = 256;
/// Buckets per axis of the obstacle and body indexes.
pub const BUCKETS: usize = (MAP_SIZE / BUCKET_SIZE) as usize;
/// How far a route corner is drawn in towards the obstacle it rounds, at most.
pub const TIGHTEN_MAX: i32 = 48;
/// Nodes a route search expands before it settles for the node nearest its goal.
pub const PATH_EXPANSIONS: u32 = 20_000;
/// How far ahead along its route a walker plans its next stretch, in world units.
pub const LOCAL_REACH: i32 = 440;
/// Ticks one straight stretch of a local plan lasts.
pub const LOCAL_PRIM_TICKS: u32 = 4;
/// Ticks a local plan reaches into the future, at most.
pub const LOCAL_HORIZON_TICKS: u32 = 40;
/// States a local search expands before it settles for the best it got to.
pub const LOCAL_EXPANSIONS: u32 = 120;
/// World units of the lattice two local states are told apart by.
pub const LOCAL_KEY_CELL: i32 = 32;
/// Ticks after a local plan is laid before it is laid again for coming out empty or running short.
pub const REPLAN_MIN_TICKS: u32 = 4;
/// [`REPLAN_MIN_TICKS`] for a body that has stood stalled for [`STALL_BACKOFF_AFTER`] ticks or more.
pub const REPLAN_STALLED_TICKS: u32 = 16;
/// Ticks stalled from which a body waits [`REPLAN_STALLED_TICKS`] rather than [`REPLAN_MIN_TICKS`].
pub const STALL_BACKOFF_AFTER: u32 = 30;
/// A local plan laid to a spot short of the route's end is laid again once fewer ticks remain.
pub const REPLAN_LEFT_TICKS: u32 = 12;
/// A local plan is laid again once the route goal it was laid for has moved this far.
pub const PLAN_DRIFT: i32 = 64;
/// How far beyond one tick's step a body may stand from its plan's next step.
pub const PLAN_STRAY: i32 = 8;
/// Nodes a route search laid round standing bodies expands at most.
pub const STALL_PATH_EXPANSIONS: u32 = 600;
/// How far the body index is searched past the reach asked, for bodies that moved.
pub const BODY_INDEX_SLACK: i32 = 32;
/// Room a route keeps past the walker's own collision size, in world units.
pub const STEER_MARGIN: i32 = 5;
/// A route corner counts as reached within this distance.
pub const WAYPOINT_RADIUS: i32 = 40;
/// A stored route is laid again once its goal drifted this far.
pub const REPATH_DRIFT: i32 = 128;
/// How far a body may be eased out of another one in a tick, in world units.
pub const SEPARATION_STEP: i32 = 4;

/// Upper bound on match death limits (`MatchRules::death_limit` and overrides).
pub const MAX_DEATH_LIMIT: u16 = 1_000;
/// Upper bound on fixed respawn durations (`MatchRules::fixed_respawn_ticks` and overrides).
pub const MAX_FIXED_RESPAWN_TICKS: u32 = 1 << 22;
/// Upper bound on pregame length (`MatchRules::pregame_ticks`).
pub const MAX_PREGAME_TICKS: u32 = 1 << 22;

// ============================================================================
// Derived tick, range, and core-type wrappers over `dotaoss_data::rules_data`
// ============================================================================

/// Blocked-walker wait durations in ticks, rounded up, derived from [`UNIT_BLOCKED_WAIT_MS`].
pub const UNIT_BLOCKED_WAIT_TICKS: [u32; 3] = [
    TickRate::DOTA
        .ticks_ceil(GameSpan::from_millis(UNIT_BLOCKED_WAIT_MS[0]))
        .count(),
    TickRate::DOTA
        .ticks_ceil(GameSpan::from_millis(UNIT_BLOCKED_WAIT_MS[1]))
        .count(),
    TickRate::DOTA
        .ticks_ceil(GameSpan::from_millis(UNIT_BLOCKED_WAIT_MS[2]))
        .count(),
];

/// Where heroes start on the demo map, Radiant then Dire.
pub const DEMO_HERO_STARTS: [Vec2; 2] = [
    crate::map_data::DEMO_RADIANT_HERO_STARTS[0].at,
    crate::map_data::DEMO_DIRE_HERO_STARTS[0].at,
];
pub const DEMO_RESPAWN_SECONDS: u32 = DEMO_RESPAWN.millis() / 1000;
pub const DEMO_RISE_WAIT_TICKS: u32 = dota_ticks(DEMO_RISE_WAIT);

/// Squared world units around a map tree within which a cell's centre is shut to sight.
pub const TREE_SIGHT_RADIUS_SQUARED: i64 = 2 * GRID_CELL_SIZE as i64 * GRID_CELL_SIZE as i64;

pub const NEUTRAL_AGGRO_WINDOW: u32 = dota_ticks(NEUTRAL_AGGRO_WINDOW_SPAN);
pub const NEUTRAL_SHORT_WINDOW: u32 = dota_ticks(NEUTRAL_SHORT_WINDOW_SPAN);
pub const NEUTRAL_REAGGRO_BLOCK: u32 = dota_ticks(NEUTRAL_REAGGRO_BLOCK_SPAN);
pub const NEUTRAL_UPGRADE_PERIOD_TICKS: u32 = dota_ticks(NEUTRAL_UPGRADE_PERIOD);
pub const NEUTRAL_ABILITY_LEVEL_PERIOD_TICKS: u32 = dota_ticks(NEUTRAL_ABILITY_LEVEL_PERIOD);
pub const FLOODED_EVOLUTION_PERIOD_TICKS: u32 = dota_ticks(FLOODED_EVOLUTION_PERIOD);
pub const STRIKE_COUNTER_TICKS: u32 = dota_ticks(STRIKE_COUNTER);
pub const FIRST_NEUTRAL_AFTER_HORN: u32 = dota_ticks(FIRST_NEUTRAL);
pub const NEUTRAL_SPAWN_PERIOD_TICKS: u32 = dota_ticks(NEUTRAL_SPAWN_PERIOD);
pub const SOLO_MID_PREGAME_TICKS: u32 = dota_ticks(SOLO_MID_PREGAME);
pub const HALF_DAY_TICKS: u32 = dota_ticks(HALF_DAY);
pub const WAVE_PERIOD_SECONDS: u32 = WAVE_PERIOD.millis() / 1000;
pub const WAVE_PERIOD_TICKS: u32 = dota_ticks(WAVE_PERIOD);
pub const FIRST_SIEGE_WAVE: u32 =
    1 + crate::engine_constants::SIEGE_SCHEDULE[0].1 / WAVE_PERIOD_SECONDS;
pub const WAVE_SPAWN_SPACING: i32 = 2 * MELEE_CREEP_COLLISION + STEER_MARGIN;
pub const EARLY_CREEP_SPEED_TICKS: u32 = dota_ticks(EARLY_CREEP_SPEED);
pub const LANE_CREEP_OUT_OF_LANE_STEP_TICKS: u16 = dota_ticks(LANE_CREEP_OUT_OF_LANE_STEP) as u16;
pub const LANE_CREEP_OUT_OF_LANE_FULL_TICKS: u16 = LANE_CREEP_OUT_OF_LANE_MAX_STACKS
    / LANE_CREEP_OUT_OF_LANE_STEP_STACKS
    * LANE_CREEP_OUT_OF_LANE_STEP_TICKS;

/// Attributes a hero gains per level past the first.
pub const HERO_ATTRIBUTES_PER_LEVEL: crate::AttributeGain = crate::AttributeGain {
    strength: dotaoss_data::measured::DEFAULT_HERO_ATTR_GAIN.0,
    agility: dotaoss_data::measured::DEFAULT_HERO_ATTR_GAIN.1,
    intelligence: dotaoss_data::measured::DEFAULT_HERO_ATTR_GAIN.2,
};

pub const NEUTRAL_KILL_RESPAWN_SECONDS: u32 = NEUTRAL_KILL_RESPAWN.millis() / 1000;
pub const BUYBACK_COOLDOWN_TICKS: u32 = dota_ticks(BUYBACK_COOLDOWN);
pub const BUYBACK_RESPAWN_PENALTY_TICKS: u32 = dota_ticks(BUYBACK_RESPAWN_PENALTY);

pub const MELEE_CREEP_BOUNTY: GoldRange =
    GoldRange::new(MELEE_CREEP_BOUNTY_RANGE.0, MELEE_CREEP_BOUNTY_RANGE.1);
pub const RANGED_CREEP_BOUNTY: GoldRange =
    GoldRange::new(RANGED_CREEP_BOUNTY_RANGE.0, RANGED_CREEP_BOUNTY_RANGE.1);
pub const SIEGE_CREEP_BOUNTY: GoldRange =
    GoldRange::new(SIEGE_CREEP_BOUNTY_RANGE.0, SIEGE_CREEP_BOUNTY_RANGE.1);
pub const SUPER_MELEE_BOUNTY: GoldRange =
    GoldRange::new(SUPER_MELEE_BOUNTY_RANGE.0, SUPER_MELEE_BOUNTY_RANGE.1);
pub const SUPER_RANGED_BOUNTY: GoldRange =
    GoldRange::new(SUPER_RANGED_BOUNTY_RANGE.0, SUPER_RANGED_BOUNTY_RANGE.1);

pub const MEGA_MELEE_HP: i32 = SUPER_MELEE_HP + WAVE_UPGRADE_CAP as i32 * SUPER_MELEE_UPGRADE_HP;
pub const MEGA_MELEE_ATTACK_DAMAGE: i32 =
    SUPER_MELEE_ATTACK_DAMAGE + WAVE_UPGRADE_CAP as i32 * SUPER_MELEE_UPGRADE_DAMAGE;
pub const MEGA_RANGED_HP: i32 = SUPER_RANGED_HP + WAVE_UPGRADE_CAP as i32 * SUPER_RANGED_UPGRADE_HP;
pub const MEGA_RANGED_ATTACK_DAMAGE: i32 =
    SUPER_RANGED_ATTACK_DAMAGE + WAVE_UPGRADE_CAP as i32 * SUPER_RANGED_UPGRADE_DAMAGE;

pub const TOWER_TIER_BOUNTY: [GoldRange; 4] = [
    GoldRange::exactly(TOWER_TIER_BOUNTY_GOLD[0]),
    GoldRange::exactly(TOWER_TIER_BOUNTY_GOLD[1]),
    GoldRange::exactly(TOWER_TIER_BOUNTY_GOLD[2]),
    GoldRange::exactly(TOWER_TIER_BOUNTY_GOLD[3]),
];
pub const SENTRY_PLACEMENT_VISION_TICKS: u32 = dota_ticks(SENTRY_PLACEMENT_VISION);
pub const HERO_DEATH_VISION_TICKS: u32 = dota_ticks(HERO_DEATH_VISION);
pub const AURA_LINGER_TICKS: u32 = dota_ticks(AURA_LINGER);

/// Innate melee hero damage block (`50%` chance to block `16` damage).
pub const MELEE_HERO_DAMAGE_BLOCK: crate::DamageBlock = crate::DamageBlock {
    chance: crate::Odds::percent(MELEE_HERO_DAMAGE_BLOCK_CHANCE_PCT),
    amount: MELEE_HERO_DAMAGE_BLOCK_AMOUNT,
};

pub const BACKDOOR_REACTIVATION: GameSpan =
    GameSpan::from_millis(BACKDOOR_REACTIVATION_BASE.millis() + AURA_LINGER.millis());
pub const BACKDOOR_REACTIVATION_TICKS: u32 = dota_ticks(BACKDOOR_REACTIVATION);

pub const GLYPH_FIRST_USE: GameSpan =
    GameSpan::from_millis(GLYPH_PREGAME_OFFSET.millis() - DOTA_PREGAME.millis());
pub const GLYPH_FIRST_USE_AFTER_HORN: u32 = dota_ticks(GLYPH_FIRST_USE);
pub const GLYPH_RECHARGE_TICKS: u32 = dota_ticks(GLYPH_RECHARGE);
pub const GLYPH_USE_COOLDOWN_TICKS: u32 = dota_ticks(GLYPH_USE_COOLDOWN);
pub const GLYPH_CHARGES: crate::ChargeRule = crate::ChargeRule {
    max: GLYPH_MAX_CHARGES,
    recharge: GLYPH_RECHARGE_TICKS,
};
pub const GLYPH_STRUCTURE_TICKS: u32 = dota_ticks(GLYPH_STRUCTURE);
pub const GLYPH_CREEP_TICKS: u32 = dota_ticks(GLYPH_CREEP);
pub const GLYPH_REFRESH_TICKS: u32 = dota_ticks(GLYPH_REFRESH);

pub const SCAN_RECHARGE_TICKS: u32 = dota_ticks(SCAN_RECHARGE);
pub const SCAN_FIRST_CHARGE: GameSpan =
    GameSpan::from_millis(SCAN_RECHARGE.millis() - DOTA_PREGAME.millis());
pub const SCAN_FIRST_CHARGE_AFTER_HORN: u32 = dota_ticks(SCAN_FIRST_CHARGE);
pub const SCAN_DURATION_TICKS: u32 = dota_ticks(SCAN_DURATION);
pub const SCAN_LOOK_TICKS: u32 = dota_ticks(SCAN_LOOK);

pub const RAX_BOUNTY: GoldRange = GoldRange::exactly(RAX_BOUNTY_GOLD);
pub const FOUNTAIN_STACK_TICKS: u32 = dota_ticks(FOUNTAIN_STACK);
pub const FOUNTAIN_HEAL_LINGER_TICKS: u32 = dota_ticks(FOUNTAIN_HEAL_LINGER);
pub const ORDER_AGGRO_COOLDOWN_TICKS: u32 = dota_ticks(ORDER_AGGRO_COOLDOWN);
pub const TOWER_RELEASE_COOLDOWN_TICKS: u32 = dota_ticks(TOWER_RELEASE_COOLDOWN);
pub const ORDER_AGGRO_HOLD_TICKS: u32 = dota_ticks(ORDER_AGGRO_HOLD);
pub const FREE_AGGRO_AFTER_FIRST_WAVE: u32 = dota_ticks(FREE_AGGRO_DELAY);
pub const STRIKE_REVEAL_TICKS: u32 = dota_ticks(STRIKE_REVEAL);
pub const WIDEST_MARCHER: i32 = SIEGE_CREEP_COLLISION;
pub const TOWER_ATTACK_BACKSWING: u32 = TOWER_ATTACK_TIME - TOWER_ATTACK_POINT;
pub const PIKE_ENEMY_PUSH_TICKS: u32 = dota_ticks(PIKE_ENEMY_PUSH);
pub const TELEPORT_OUTPOST_TICKS: u32 = dota_ticks(TELEPORT_OUTPOST);
pub const TELEPORT_MULTI_WINDOW_TICKS: u32 = dota_ticks(TELEPORT_MULTI_WINDOW);
pub const TELEPORT_MULTI_FIRST_PENALTY_TICKS: u32 = dota_ticks(TELEPORT_MULTI_FIRST_PENALTY);
pub const TELEPORT_MULTI_EXTRA_PENALTY_TICKS: u32 = dota_ticks(TELEPORT_MULTI_EXTRA_PENALTY);
pub const TREE_REGROW_TICKS: u32 = dota_ticks(TREE_REGROW);
pub const SCROLL_SIGHT_LINGER_TICKS: u32 = dota_ticks(SCROLL_SIGHT_LINGER);
pub const DOTA_PREGAME_TICKS: u32 = dota_ticks(DOTA_PREGAME);
pub const SCROLL_FIRST_READY: GameSpan =
    GameSpan::from_millis(SCROLL_INITIAL_COOLDOWN.millis() - DOTA_PREGAME.millis());
pub const SCROLL_FIRST_READY_AFTER_HORN: u32 = dota_ticks(SCROLL_FIRST_READY);

pub const COURIER_HITS: crate::HitCount = crate::HitCount::pips(true);
pub const COURIER_BURST_TICKS: u32 = dota_ticks(COURIER_BURST);
pub const COURIER_BURST_COOLDOWN: u32 = dota_ticks(COURIER_BURST_COOLDOWN_SPAN);
pub const COURIER_SHIELD_TICKS: u32 = dota_ticks(COURIER_SHIELD);
pub const COURIER_SHIELD_COOLDOWN: u32 = dota_ticks(COURIER_SHIELD_COOLDOWN_SPAN);
pub const MARK_TICKS: u32 = dota_ticks(MARK);
pub const BURN_PERIOD_TICKS: u32 = dota_ticks(BURN_PERIOD);
pub const UPHILL_MISS: crate::Odds = crate::Odds::percent(UPHILL_MISS_PCT);
pub const BACKPACK_MUTE_TICKS: u32 = dota_ticks(BACKPACK_MUTE);
pub const BACKPACK_GRACE_TICKS: u32 = dota_ticks(BACKPACK_GRACE);
pub const SHARED_COOLDOWN_STEP_TICKS: u32 = dota_ticks(SHARED_COOLDOWN_STEP);
pub const SELL_REFUND_TICKS: u32 = dota_ticks(SELL_REFUND);
pub const PREGAME_SELL_REFUND_TICKS: u32 = dota_ticks(PREGAME_SELL_REFUND);
pub const DISASSEMBLY_WINDOW_TICKS: u32 = dota_ticks(DISASSEMBLY_WINDOW);
pub const PASSIVE_XP_FIRST: u32 = dota_ticks(PASSIVE_XP_FIRST_SPAN);
pub const PASSIVE_XP_INTERVAL: u32 = dota_ticks(PASSIVE_XP_INTERVAL_SPAN);
pub const HERO_KILL_XP_COUNTED_MAX: i32 = XP_THRESHOLDS[24];
pub const WARD_HITS: crate::HitCount = crate::HitCount::pips(false);

// ============================================================================
// Pure rule helpers, schedules & bounds validation
// ============================================================================

/// Why a numeric [`dotaoss_proto::MatchRules`] field is outside its valid bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleBoundError {
    pub field: &'static str,
    pub value: i64,
    pub min: i64,
    pub max: i64,
}

impl core::fmt::Display for RuleBoundError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "match rules {} = {} must be in {}..={}",
            self.field, self.value, self.min, self.max
        )
    }
}

/// Validates every numeric bound on [`dotaoss_proto::MatchRules`]: shared by
/// server match setup, gym validation, and client `MatchStatic` validation.
pub fn check_rule_bounds(rules: &dotaoss_proto::MatchRules) -> Result<(), RuleBoundError> {
    let max_shop_range = dotaoss_proto::Fixed::MAX.to_int();
    if !(0..=max_shop_range).contains(&rules.shop_range) {
        return Err(RuleBoundError {
            field: "shop_range",
            value: i64::from(rules.shop_range),
            min: 0,
            max: i64::from(max_shop_range),
        });
    }
    if rules.death_limit > MAX_DEATH_LIMIT {
        return Err(RuleBoundError {
            field: "death_limit",
            value: i64::from(rules.death_limit),
            min: 0,
            max: i64::from(MAX_DEATH_LIMIT),
        });
    }
    if let Some(ticks) = rules.fixed_respawn_ticks
        && !(1..=MAX_FIXED_RESPAWN_TICKS).contains(&ticks.count())
    {
        return Err(RuleBoundError {
            field: "fixed_respawn_ticks",
            value: i64::from(ticks.count()),
            min: 1,
            max: i64::from(MAX_FIXED_RESPAWN_TICKS),
        });
    }
    if rules.pregame_ticks.count() > MAX_PREGAME_TICKS {
        return Err(RuleBoundError {
            field: "pregame_ticks",
            value: i64::from(rules.pregame_ticks.count()),
            min: 0,
            max: i64::from(MAX_PREGAME_TICKS),
        });
    }
    Ok(())
}

/// A horn on the Dota grid. Use [`MatchSchedule::new`] for an announced match rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Schedule {
    /// The tick of the horn: the pregame's ticks.
    pub horn: u32,
}

impl Schedule {
    /// The schedule of a match whose pregame lasts `pregame_ticks`.
    pub const fn of(pregame_ticks: u32) -> Self {
        Self {
            horn: pregame_ticks,
        }
    }

    /// The tick a game minute begins at, counted from the horn.
    pub fn at_minute(self, minutes: u32) -> u32 {
        MatchSchedule::from(self)
            .minute(minutes)
            .map_or(u32::MAX, Tick::index)
    }

    pub const fn first_wave(self) -> u32 {
        self.horn
    }

    pub const fn first_neutral(self) -> u32 {
        self.horn.saturating_add(FIRST_NEUTRAL_AFTER_HORN)
    }

    pub const fn free_aggro(self) -> u32 {
        self.horn.saturating_add(FREE_AGGRO_AFTER_FIRST_WAVE)
    }

    pub const fn glyph_first_use(self) -> u32 {
        self.horn.saturating_add(GLYPH_FIRST_USE_AFTER_HORN)
    }

    pub fn glyph_wait(self, clock: u32, charges: u8) -> u32 {
        MatchSchedule::from(self)
            .glyph_wait(Tick::new(clock), charges)
            .count()
    }

    pub const fn scan_first_charge(self) -> u32 {
        self.horn.saturating_add(SCAN_FIRST_CHARGE_AFTER_HORN)
    }

    pub const fn scroll_first_ready(self) -> u32 {
        self.horn.saturating_add(SCROLL_FIRST_READY_AFTER_HORN)
    }
}

/// Match settings have already quantized the pregame. All subsequent offsets use the same rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MatchSchedule {
    pregame: Ticks,
    rate: TickRate,
}

impl From<Schedule> for MatchSchedule {
    fn from(schedule: Schedule) -> Self {
        Self {
            pregame: Ticks::new(schedule.horn),
            rate: TickRate::DOTA,
        }
    }
}

impl MatchSchedule {
    pub fn new(rules: &dotaoss_proto::MatchRules, rate: TickRate) -> Result<Self, RuleBoundError> {
        check_rule_bounds(rules)?;
        Ok(Self {
            pregame: rules.pregame_ticks,
            rate,
        })
    }

    pub const fn pregame(self) -> Ticks {
        self.pregame
    }

    pub const fn tick_rate(self) -> TickRate {
        self.rate
    }

    pub const fn horn(self) -> Tick {
        Tick::new(self.pregame.count())
    }

    pub const fn minute(self, minutes: u32) -> Option<Tick> {
        self.rate.deadline(self.horn(), MINUTE, minutes)
    }

    pub const fn after_horn(self, delay: GameSpan) -> Option<Tick> {
        self.horn().after(self.rate.ticks(delay))
    }

    pub(crate) const fn ticks(self, span: GameSpan) -> u32 {
        self.rate.ticks(span).count()
    }

    /// The total wait for the active Glyph timer, including pregame for the initial charge.
    pub fn glyph_wait(self, clock: Tick, charges: u8) -> Ticks {
        if charges > 0 {
            return self.rate.ticks(GLYPH_USE_COOLDOWN);
        }
        let first = self
            .after_horn(GLYPH_FIRST_USE)
            .map_or(u32::MAX, Tick::index);
        if clock.index() < first {
            Ticks::new(first)
        } else {
            self.rate.ticks(GLYPH_RECHARGE)
        }
    }
}

/// The movement slow, in basis points, of a lane creep `off_lane_ticks` off its lane.
pub const fn lane_creep_out_of_lane_slow_bp(off_lane_ticks: u16) -> i32 {
    let steps = off_lane_ticks / LANE_CREEP_OUT_OF_LANE_STEP_TICKS;
    let stacks = steps * LANE_CREEP_OUT_OF_LANE_STEP_STACKS;
    let stacks = if stacks > LANE_CREEP_OUT_OF_LANE_MAX_STACKS {
        LANE_CREEP_OUT_OF_LANE_MAX_STACKS
    } else {
        stacks
    };
    (stacks / 4) as i32 * 100
}

/// Fountain Rejuvenation Aura radius for `team`.
#[inline]
pub const fn fountain_heal_radius(team: dotaoss_proto::Team) -> i32 {
    match team {
        dotaoss_proto::Team::Dire => DIRE_FOUNTAIN_HEAL_RADIUS,
        _ => FOUNTAIN_HEAL_RADIUS,
    }
}

/// Initial spawn and fountain-respawn facing for a hero on `team`.
#[inline]
pub const fn hero_spawn_facing(team: dotaoss_proto::Team) -> dotaoss_proto::Angle {
    match team {
        dotaoss_proto::Team::Dire => dotaoss_proto::Angle {
            brads: DIRE_SPAWN_FACING_BRADS,
        },
        _ => dotaoss_proto::Angle {
            brads: RADIANT_SPAWN_FACING_BRADS,
        },
    }
}

/// Automatic `special_bonus_attributes` ranks granted by reaching `hero_level`.
pub const fn auto_attribute_bonus_ranks(hero_level: u8) -> u8 {
    let mut ranks = 0u8;
    let mut i = 0usize;
    while i < AUTO_ATTRIBUTE_BONUS_LEVELS.len() {
        if hero_level >= AUTO_ATTRIBUTE_BONUS_LEVELS[i] {
            ranks += 1;
        }
        i += 1;
    }
    ranks
}

/// Ticks a courier waits before it comes back, its owner at `level`.
pub const fn courier_respawn_ticks(level: u8) -> u32 {
    dota_ticks(GameSpan::from_millis(
        (COURIER_RESPAWN_SECONDS + COURIER_RESPAWN_SECONDS_PER_LEVEL * level as u32) * 1000,
    ))
}

/// A whole number of world units as a [`Fixed`] distance.
#[inline]
pub const fn units(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Default sight radius of an illusion.
pub const fn standard_illusion_vision(night: bool) -> i32 {
    if night {
        STANDARD_ILLUSION_NIGHT_VISION
    } else {
        STANDARD_ILLUSION_DAY_VISION
    }
}

const _: () = {
    assert!(SCAN_RECHARGE_TICKS > DOTA_PREGAME_TICKS);
    assert!(SCAN_DURATION_TICKS.is_multiple_of(SCAN_LOOK_TICKS));
    assert!(SCAN_MAX_CHARGES == 2);
    assert!(TALENT_LEVELS.len() * 2 == dotaoss_proto::TalentSlot::COUNT as usize);
    assert!(TALENT_SECOND_LEVELS[3] <= HERO_MAX_LEVEL);
    assert!(TALENT_LEVELS[3] < TALENT_SECOND_LEVELS[0]);
    assert!(SCROLL_INITIAL_COOLDOWN.millis() > DOTA_PREGAME.millis());
    assert!(GLYPH_PREGAME_OFFSET.millis() > DOTA_PREGAME.millis());
    assert!(STREAK_GOLD.len() as i32 == STREAK_XP_CAP - STREAK_GOLD_FROM + 1);
    assert!(MAX_EFFECTS_PER_UNIT >= MAX_MODIFIERS_PER_UNIT + MAX_PROJECTED_EFFECTS_PER_UNIT);
    assert!(TOWN_PORTAL_SLOT < u16::BITS as usize);
    assert!(BACKPACK_GRACE_TICKS <= u8::MAX as u32);
};
