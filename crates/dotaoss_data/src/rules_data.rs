//! Authoritative Dota 7.42a game-fact constants for waves, lane creeps, structures, economy,
//! combat, items, courier, and match timing.
//!
//! Every constant here either derives directly from an imported VPK table (`creep_data`,
//! `neutral_data`, `unit_data`, `engine_constants`) or carries a `measured!` provenance link
//! to a live scenario or parity test verified by `tools/check_measured.py`.

use dotaoss_proto::{Attributes, Fixed, GameSpan, Vec2};

use crate::{PerSecond, ScriptData, measured};

const fn seconds(value: u16) -> GameSpan {
    GameSpan::from_millis(value as u32 * 1000)
}

// ============================================================================
// Lane creeps, super creeps, neutral upgrades, courier & wards (VPK-derived)
// ============================================================================

const MELEE_DATA: ScriptData = crate::creep_data::GOODGUYS_MELEE;
const RANGED_DATA: ScriptData = crate::creep_data::GOODGUYS_RANGED;
const SIEGE_DATA: ScriptData = crate::creep_data::GOODGUYS_SIEGE;
const SUPER_MELEE_DATA: ScriptData = crate::creep_data::GOODGUYS_MELEE_UPGRADED;
const SUPER_RANGED_DATA: ScriptData = crate::creep_data::GOODGUYS_RANGED_UPGRADED;
const SUPER_SIEGE_DATA: ScriptData = crate::creep_data::GOODGUYS_SIEGE_UPGRADED;

/// Melee creep health (`npc_dota_creep_goodguys_melee.StatusHealth`).
pub const MELEE_CREEP_HP: i32 = MELEE_DATA.first("StatusHealth").int();
/// Least attack damage of a melee creep's swing (`AttackDamageMin`).
pub const MELEE_CREEP_ATTACK_DAMAGE: i32 = MELEE_DATA.first("AttackDamageMin").int();
/// How much more a melee creep's swing may deal (`AttackDamageMax - AttackDamageMin`).
pub const MELEE_CREEP_DAMAGE_SPREAD: i32 =
    MELEE_DATA.first("AttackDamageMax").int() - MELEE_CREEP_ATTACK_DAMAGE;
/// Melee creep attack range (`AttackRange`).
pub const MELEE_CREEP_ATTACK_RANGE: i32 = MELEE_DATA.first("AttackRange").int();
/// How far a melee creep looks for something to attack (`AttackAcquisitionRange`).
pub const MELEE_CREEP_ACQUISITION: i32 = MELEE_DATA.first("AttackAcquisitionRange").int();
/// Melee creep physical armor (`ArmorPhysical`).
pub const MELEE_CREEP_ARMOR: i32 = MELEE_DATA.first("ArmorPhysical").int();
/// Melee creep collision size, the Dota regular hull.
pub const MELEE_CREEP_COLLISION: i32 = crate::engine_constants::HULL_REGULAR.0;
/// Melee creep bound radius, the Dota regular hull.
pub const MELEE_CREEP_BOUND: i32 = crate::engine_constants::HULL_REGULAR.1;
/// Milliseconds from a melee creep's attack start to the hit (`AttackAnimationPoint`).
pub const MELEE_CREEP_ATTACK_POINT: u32 = MELEE_DATA.first("AttackAnimationPoint").0 as u32;
/// Melee creep gold bounty `(min, max)` (`BountyGoldMin`, `BountyGoldMax`).
pub const MELEE_CREEP_BOUNTY_RANGE: (i32, i32) = (
    MELEE_DATA.first("BountyGoldMin").int(),
    MELEE_DATA.first("BountyGoldMax").int(),
);
/// Melee creep experience (`BountyXP`).
pub const MELEE_CREEP_XP: i32 = MELEE_DATA.first("BountyXP").int();
/// Health per second a melee creep mends (`StatusHealthRegen`).
pub const MELEE_CREEP_HP_REGEN: PerSecond = MELEE_DATA.first("StatusHealthRegen").per_second();

/// Ranged creep health (`npc_dota_creep_goodguys_ranged.StatusHealth`).
pub const RANGED_CREEP_HP: i32 = RANGED_DATA.first("StatusHealth").int();
/// Ranged creep armor (`ArmorPhysical`).
pub const RANGED_CREEP_ARMOR: i32 = RANGED_DATA.first("ArmorPhysical").int();
/// Least attack damage of a ranged creep's swing (`AttackDamageMin`).
pub const RANGED_CREEP_ATTACK_DAMAGE: i32 = RANGED_DATA.first("AttackDamageMin").int();
/// How much more a ranged creep's swing may deal (`AttackDamageMax - AttackDamageMin`).
pub const RANGED_CREEP_DAMAGE_SPREAD: i32 =
    RANGED_DATA.first("AttackDamageMax").int() - RANGED_CREEP_ATTACK_DAMAGE;
/// Ranged creep attack range (`AttackRange`).
pub const RANGED_CREEP_ATTACK_RANGE: i32 = RANGED_DATA.first("AttackRange").int();
/// How far a ranged creep looks for something to attack (`AttackAcquisitionRange`).
pub const RANGED_CREEP_ACQUISITION: i32 = RANGED_DATA.first("AttackAcquisitionRange").int();
/// Ranged creep collision size, the Dota small hull.
pub const RANGED_CREEP_COLLISION: i32 = crate::engine_constants::HULL_SMALL.0;
/// Ranged creep bound radius, the Dota small hull.
pub const RANGED_CREEP_BOUND: i32 = crate::engine_constants::HULL_SMALL.1;
/// Milliseconds from a ranged creep's attack start to the projectile leaving.
pub const RANGED_CREEP_ATTACK_POINT: u32 = RANGED_DATA.first("AttackAnimationPoint").0 as u32;
/// Ranged creep attack projectile speed, world units per second.
pub const RANGED_CREEP_PROJECTILE_SPEED: i32 = RANGED_DATA.first("ProjectileSpeed").int();
/// Ranged creep gold bounty `(min, max)`.
pub const RANGED_CREEP_BOUNTY_RANGE: (i32, i32) = (
    RANGED_DATA.first("BountyGoldMin").int(),
    RANGED_DATA.first("BountyGoldMax").int(),
);
/// Ranged creep experience (`BountyXP`).
pub const RANGED_CREEP_XP: i32 = RANGED_DATA.first("BountyXP").int();
/// Health per second a ranged creep mends (`StatusHealthRegen`).
pub const RANGED_CREEP_HP_REGEN: PerSecond = RANGED_DATA.first("StatusHealthRegen").per_second();

/// Siege creep health (`npc_dota_goodguys_siege.StatusHealth`).
pub const SIEGE_CREEP_HP: i32 = SIEGE_DATA.first("StatusHealth").int();
/// Least attack damage of a siege creep's swing (`AttackDamageMin`).
pub const SIEGE_CREEP_ATTACK_DAMAGE: i32 = SIEGE_DATA.first("AttackDamageMin").int();
/// How much more a siege creep's swing may deal.
pub const SIEGE_CREEP_DAMAGE_SPREAD: i32 =
    SIEGE_DATA.first("AttackDamageMax").int() - SIEGE_CREEP_ATTACK_DAMAGE;
/// Siege creep attack range (`AttackRange`).
pub const SIEGE_CREEP_ATTACK_RANGE: i32 = SIEGE_DATA.first("AttackRange").int();
/// How far a siege creep looks for something to attack.
pub const SIEGE_CREEP_ACQUISITION: i32 = SIEGE_DATA.first("AttackAcquisitionRange").int();
/// Siege creep armor (`ArmorPhysical`).
pub const SIEGE_CREEP_ARMOR: i32 = SIEGE_DATA.first("ArmorPhysical").int();
/// Siege creep magic resistance, percent (`MagicalResistance`).
pub const SIEGE_CREEP_MAGIC_RESIST_PCT: i32 = SIEGE_DATA.first("MagicalResistance").int();
/// Siege creep collision size, the Dota siege hull.
pub const SIEGE_CREEP_COLLISION: i32 = crate::engine_constants::HULL_SIEGE.0;
/// Siege creep bound radius, the Dota siege hull.
pub const SIEGE_CREEP_BOUND: i32 = crate::engine_constants::HULL_SIEGE.1;
/// Milliseconds between siege creep attack starts (`AttackRate`).
pub const SIEGE_CREEP_ATTACK_TIME: u32 = SIEGE_DATA.first("AttackRate").0 as u32;
/// Milliseconds from a siege creep's attack start to the projectile leaving.
pub const SIEGE_CREEP_ATTACK_POINT: u32 = SIEGE_DATA.first("AttackAnimationPoint").0 as u32;
/// Siege creep attack projectile speed, world units per second.
pub const SIEGE_CREEP_PROJECTILE_SPEED: i32 = SIEGE_DATA.first("ProjectileSpeed").int();
/// Siege creep gold bounty `(min, max)`.
pub const SIEGE_CREEP_BOUNTY_RANGE: (i32, i32) = (
    SIEGE_DATA.first("BountyGoldMin").int(),
    SIEGE_DATA.first("BountyGoldMax").int(),
);
/// Siege creep experience (`BountyXP`).
pub const SIEGE_CREEP_XP: i32 = SIEGE_DATA.first("BountyXP").int();

/// Lane creep movement speed, world units per second (`MovementSpeed`).
pub const CREEP_MOVE_SPEED: i32 = MELEE_DATA.first("MovementSpeed").int();
/// Milliseconds between lane creep attack starts (`AttackRate`).
pub const CREEP_ATTACK_TIME: u32 = MELEE_DATA.first("AttackRate").0 as u32;
/// Lane creep fog light radius, by day and by night alike (`VisionDaytimeRange`).
pub const CREEP_VISION: i32 = MELEE_DATA.first("VisionDaytimeRange").int();

/// Super melee creep stats from `npc_dota_creep_goodguys_melee_upgraded`.
pub const SUPER_MELEE_HP: i32 = SUPER_MELEE_DATA.first("StatusHealth").int();
pub const SUPER_MELEE_ATTACK_DAMAGE: i32 = SUPER_MELEE_DATA.first("AttackDamageMin").int();
pub const SUPER_MELEE_DAMAGE_SPREAD: i32 =
    SUPER_MELEE_DATA.first("AttackDamageMax").int() - SUPER_MELEE_ATTACK_DAMAGE;
pub const SUPER_MELEE_ARMOR: i32 = SUPER_MELEE_DATA.first("ArmorPhysical").int();
pub const SUPER_MELEE_BOUNTY_RANGE: (i32, i32) = (
    SUPER_MELEE_DATA.first("BountyGoldMin").int(),
    SUPER_MELEE_DATA.first("BountyGoldMax").int(),
);
pub const SUPER_MELEE_XP: i32 = SUPER_MELEE_DATA.first("BountyXP").int();

/// Super ranged creep stats from `npc_dota_creep_goodguys_ranged_upgraded`.
pub const SUPER_RANGED_HP: i32 = SUPER_RANGED_DATA.first("StatusHealth").int();
pub const SUPER_RANGED_ATTACK_DAMAGE: i32 = SUPER_RANGED_DATA.first("AttackDamageMin").int();
pub const SUPER_RANGED_DAMAGE_SPREAD: i32 =
    SUPER_RANGED_DATA.first("AttackDamageMax").int() - SUPER_RANGED_ATTACK_DAMAGE;
pub const SUPER_RANGED_ARMOR: i32 = SUPER_RANGED_DATA.first("ArmorPhysical").int();
pub const SUPER_RANGED_BOUNTY_RANGE: (i32, i32) = (
    SUPER_RANGED_DATA.first("BountyGoldMin").int(),
    SUPER_RANGED_DATA.first("BountyGoldMax").int(),
);
pub const SUPER_RANGED_XP: i32 = SUPER_RANGED_DATA.first("BountyXP").int();

/// Super siege creep damage from `npc_dota_goodguys_siege_upgraded`.
pub const SUPER_SIEGE_ATTACK_DAMAGE: i32 = SUPER_SIEGE_DATA.first("AttackDamageMin").int();
pub const SUPER_SIEGE_DAMAGE_SPREAD: i32 =
    SUPER_SIEGE_DATA.first("AttackDamageMax").int() - SUPER_SIEGE_ATTACK_DAMAGE;

/// Neutral upgrade constants from `neutral_upgrade` (`neutral_data.rs`).
pub const NEUTRAL_UPGRADE_PERIOD: GameSpan = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_time")
    .secs()
    .span();
pub const NEUTRAL_UPGRADE_CAP: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("max_level")
    .int();
pub const NEUTRAL_UPGRADE_HP: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_health")
    .int();
pub const NEUTRAL_UPGRADE_ARMOR_HALVES: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_armor")
    .halves();
pub const NEUTRAL_UPGRADE_DAMAGE: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_damage")
    .int();
pub const NEUTRAL_UPGRADE_ATTACK_SPEED: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_aspd")
    .int();
pub const NEUTRAL_UPGRADE_GOLD: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_gold")
    .int();
pub const NEUTRAL_UPGRADE_XP: i32 = crate::neutral_data::NEUTRAL_UPGRADE
    .first("increase_xp")
    .int();

/// Hull constants shared across entities.
pub const NEUTRAL_COLLISION: i32 = crate::engine_constants::HULL_HERO.0;
pub const NEUTRAL_BOUND: i32 = crate::engine_constants::HULL_HERO.1;
pub const HERO_COLLISION: i32 = crate::engine_constants::HULL_HERO.0;
pub const HERO_BOUND: i32 = crate::engine_constants::HULL_HERO.1;
pub const TOWER_COLLISION: i32 = crate::engine_constants::HULL_TOWER.0;
pub const TOWER_BOUND: i32 = crate::engine_constants::HULL_TOWER.1;
pub const RAX_COLLISION: i32 = crate::engine_constants::HULL_BARRACKS.0;
pub const RAX_BOUND: i32 = crate::engine_constants::HULL_BARRACKS.1;
pub const FILLER_COLLISION: i32 = crate::engine_constants::HULL_FILLER.0;
pub const FILLER_BOUND: i32 = crate::engine_constants::HULL_FILLER.1;
pub const COURIER_COLLISION: i32 = RANGED_CREEP_COLLISION;
pub const COURIER_BOUND: i32 = RANGED_CREEP_BOUND;

/// Courier & ward base stats from `unit_data.rs`.
pub const COURIER_HP: i32 = crate::unit_data::COURIER_RAW.max_hp;
pub const COURIER_MOVE_SPEED: i32 = crate::unit_data::COURIER_RAW.move_speed;
pub const COURIER_VISION: i32 = crate::unit_data::COURIER_RAW.day_vision;
pub const WARD_HP: i32 = crate::unit_data::OBSERVER_WARD_RAW.max_hp;
const _: () = assert!(crate::unit_data::SENTRY_WARD_RAW.max_hp == WARD_HP);

/// Base regen constants derived from `measured` / `creep_data`.
pub const HERO_HP_REGEN: PerSecond = crate::measured::HERO_BASE_HP_REGEN;
pub const HERO_MANA_REGEN: PerSecond = crate::measured::HERO_BASE_MANA_REGEN;
pub const RAX_MELEE_HP_REGEN: PerSecond = crate::measured::RAX_MELEE_BASE_HP_REGEN;
pub const ANCIENT_HP_REGEN: PerSecond = crate::measured::ANCIENT_BASE_HP_REGEN;
pub const TOWER_TURN_RATE_BRADS: u16 = crate::measured::TURN_RATE_10_BRADS;
pub const TURN_RATE_BRADS: u16 = crate::measured::TURN_RATE_05_BRADS;
pub const FAST_TURN_RATE_BRADS: u16 = crate::measured::TURN_RATE_09_BRADS;

// ============================================================================
// Live-measured / binary-only game facts (not in VPK KeyValues)
// ============================================================================

// --- Movement blocking & demo / map schedule ---

measured! {
    /// Dota's `dota_unit_blocked_angle_threshold` (0.1), as cosine in thousandths.
    pub UNIT_BLOCKED_COS_PERMILLE: i64 = 100,
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}
measured! {
    /// Dota's `dota_unit_blocked_look_ahead_angle_threshold` (0.7), as cosine in thousandths.
    pub UNIT_BLOCKED_LOOK_AHEAD_COS_PERMILLE: i64 = 700,
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}
measured! {
    /// Dota's `dota_unit_blocked_wait_time`, `_mid`, and `_long` in milliseconds (0.15, 0.3, 0.4 s).
    pub UNIT_BLOCKED_WAIT_MS: [u32; 3] = [150, 300, 400],
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}
measured! {
    /// Default hero spawn offset from fountain on maps without explicit `info_player_start_*`.
    pub HERO_SPAWN_OFFSET: i32 = 280,
    live = "crates/dotaoss_scenarios/tests/modes/hero_demo.rs",
}
measured! {
    /// A lane waypoint counts as passed within this distance.
    pub LANE_WAYPOINT_RADIUS: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Roshan's spot on the demo map (`npc_dota_roshan_spawner`).
    pub DEMO_ROSHAN_PIT: Vec2 = Vec2::from_ints(5888, 9472),
    live = "crates/dotaoss_scenarios/tests/modes/hero_demo.rs",
}
measured! {
    /// Fixed respawn duration in Hero Demo (`SetFixedRespawnTime(4)`).
    pub DEMO_RESPAWN: GameSpan = seconds(4),
    live = "crates/dotaoss_scenarios/tests/modes/hero_demo.rs",
}
measured! {
    /// Grace wait in Hero Demo before falling back to fountain respawn on blocked death spot.
    pub DEMO_RISE_WAIT: GameSpan = seconds(1),
    live = "crates/dotaoss_scenarios/tests/modes/hero_demo.rs",
}
measured! {
    /// Solo Mid pregame duration (30 s).
    pub SOLO_MID_PREGAME: GameSpan = seconds(30),
    live = "crates/dotaoss_scenarios/tests/modes/solo_mid.rs",
}
measured! {
    /// Standard Dota pregame duration from hero load-in to horn (90 s).
    pub DOTA_PREGAME: GameSpan = seconds(90),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

// --- Trees, fog & jungle neutrals ---

measured! {
    /// Tree trunk collision half-extent (half of Dota's 128x128 gridnav tree square).
    pub TREE_RADIUS: i32 = 64,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Elevation tiers above its own ground a tree blocks ground vision from.
    pub TREE_SIGHT_TIERS_ABOVE: u8 = 1,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Squared grid cell distance within which a viewer always sees (5x5 minus corners).
    pub NEAR_SIGHT_CELLS_SQUARED: i64 = 5,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Tree clearance radius around lane centerlines.
    pub TREE_LANE_CLEAR: i32 = 450,
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}
measured! {
    /// Tree-free radius around each fountain.
    pub TREE_BASE_CLEAR: i32 = 500,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Felled tree respawn interval (3 minutes, since 7.29).
    pub TREE_REGROW: GameSpan = seconds(3 * 60),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Clearance radius around a felled tree keeping it from regrowing on a standing unit.
    pub TREE_REGROW_CLEAR: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Fog blocker node span cutoff separating walls within one named group.
    pub FOW_BLOCKER_SPAN: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Neutral proximity aggro range.
    pub NEUTRAL_AGGRO_RANGE: i32 = 240,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Neutral damage-aggro reach.
    pub NEUTRAL_DAMAGE_AGGRO_RANGE: i32 = 1800,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Neutral camp aggro spread radius when one member is damaged.
    pub NEUTRAL_AGGRO_SPREAD: i32 = 500,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Neutral guard distance from spawn before leash timer begins.
    pub NEUTRAL_GUARD_DISTANCE: i32 = 400,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Neutral aggro leash window duration (5 s).
    pub NEUTRAL_AGGRO_WINDOW_SPAN: GameSpan = seconds(5),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Short neutral aggro window when struck during leash return (3 s).
    pub NEUTRAL_SHORT_WINDOW_SPAN: GameSpan = seconds(3),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Post-leash re-aggro lockout duration (3 s).
    pub NEUTRAL_REAGGRO_BLOCK_SPAN: GameSpan = seconds(3),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Return-home arrival threshold for leashed neutral creeps.
    pub NEUTRAL_RETURN: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Vertical Z-ceiling of a neutral camp spawn box (384 u).
    pub CAMP_SPAWN_BOX_Z_CEILING: i32 = 384,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Interval between neutral ability rank upgrades (900 s = 15 min).
    pub NEUTRAL_ABILITY_LEVEL_PERIOD: GameSpan = seconds(900),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Interval between flooded camp evolutions (5 min).
    pub FLOODED_EVOLUTION_PERIOD: GameSpan = seconds(5 * 60),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Neutral camp aura radius when not player-controlled (800 u).
    pub NEUTRAL_AURA_RADIUS: i32 = 800,
    live = "crates/dotaoss_scenarios/tests/neutrals/creep_passives.rs",
}
measured! {
    /// Expiration duration of Steal Weapon hit counter between attacks (5 s).
    pub STRIKE_COUNTER: GameSpan = seconds(5),
    live = "crates/dotaoss_scenarios/tests/neutrals/creep_casts.rs",
}
measured! {
    /// Lookahead distance for initial creep wave facing at spawn.
    pub WAVE_FACING_LOOKAHEAD: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Spacing between spawned neutral camp creeps (64 u).
    pub CAMP_SPAWN_SPACING: i32 = 64,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Delay from horn to first neutral spawn (60 s).
    pub FIRST_NEUTRAL: GameSpan = seconds(60),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Period between neutral camp spawn checks (60 s).
    pub NEUTRAL_SPAWN_PERIOD: GameSpan = seconds(60),
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}
measured! {
    /// Default neutral creep vision radius (800 u).
    pub NEUTRAL_VISION: i32 = 800,
    live = "crates/dotaoss_scenarios/tests/neutrals/camps_and_stacking.rs",
}

// --- Day/night, creep waves, upgrades, flagbearer & out-of-lane slow ---

measured! {
    /// Duration of one daytime or nighttime phase (5 min).
    pub HALF_DAY: GameSpan = seconds(5 * 60),
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Period between lane creep waves (30 s).
    pub WAVE_PERIOD: GameSpan = seconds(30),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Base melee creeps per lane wave.
    pub MELEE_PER_WAVE: u32 = 3,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Base ranged creeps per lane wave.
    pub RANGED_PER_WAVE: u32 = 1,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Candidate melee wave growth milestones.
    pub MELEE_GROWTH: [u32; 3] = [31, 61, 91],
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// First wave carrying a flagbearer creep.
    pub FIRST_FLAGBEARER_WAVE: u32 = 5,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Waves between flagbearer creeps after the first.
    pub FLAGBEARER_WAVE_PERIOD: u32 = 2,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Waves between lane creep upgrades (15 waves = 7:30).
    pub WAVE_UPGRADE_PERIOD: u32 = 15,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Maximum lane creep upgrade count (30).
    pub WAVE_UPGRADE_CAP: u32 = 30,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Health added to melee lane creeps per upgrade interval.
    pub MELEE_UPGRADE_HP: i32 = 12,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Attack damage added to melee lane creeps per upgrade interval.
    pub MELEE_UPGRADE_DAMAGE: i32 = 1,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Gold bounty added to melee lane creeps per upgrade interval.
    pub MELEE_UPGRADE_GOLD: i32 = 1,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Health added to ranged lane creeps per upgrade interval.
    pub RANGED_UPGRADE_HP: i32 = 12,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Attack damage added to ranged lane creeps per upgrade interval.
    pub RANGED_UPGRADE_DAMAGE: i32 = 2,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Gold bounty added to ranged lane creeps per upgrade interval.
    pub RANGED_UPGRADE_GOLD: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Experience added to ranged lane creeps per upgrade interval.
    pub RANGED_UPGRADE_XP: i32 = 8,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Super melee creep health growth per 7:30 upgrade.
    pub SUPER_MELEE_UPGRADE_HP: i32 = 19,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Super melee creep attack damage growth per 7:30 upgrade.
    pub SUPER_MELEE_UPGRADE_DAMAGE: i32 = 2,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Super melee creep gold growth in half-gold per 7:30 upgrade (0 since 7.33).
    pub SUPER_MELEE_UPGRADE_GOLD_HALVES: i32 = 0,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Super ranged creep health growth per 7:30 upgrade.
    pub SUPER_RANGED_UPGRADE_HP: i32 = 18,
    live = "crates/dotaoss_scenarios/tests/lanes/ranged_super.rs",
}
measured! {
    /// Super ranged creep attack damage growth per 7:30 upgrade.
    pub SUPER_RANGED_UPGRADE_DAMAGE: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/lanes/ranged_super.rs",
}
measured! {
    /// Super ranged creep gold growth per 7:30 upgrade (3 since 7.33).
    pub SUPER_RANGED_UPGRADE_GOLD: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/lanes/ranged_super.rs",
}
measured! {
    /// Melee creep attack backswing in milliseconds (0.533 s).
    pub MELEE_CREEP_ATTACK_BACKSWING: u32 = 533,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Ranged creep attack backswing in milliseconds (0.300 s).
    pub RANGED_CREEP_ATTACK_BACKSWING: u32 = 300,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Siege creep attack backswing in milliseconds (1.300 s).
    pub SIEGE_CREEP_ATTACK_BACKSWING: u32 = 1300,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Distance ranged creep spawn trails behind melee rank (310 u).
    pub WAVE_SPAWN_RANK: i32 = 310,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Last 1-based wave with early side-lane speed phase (waves 1..=15).
    pub EARLY_CREEP_SPEED_LAST_WAVE: u32 = 15,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Duration of early side-lane creep haste/slow on spawn (3 s).
    pub EARLY_CREEP_SPEED: GameSpan = seconds(3),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Move-speed bonus on early safe-lane creeps (+30%).
    pub EARLY_CREEP_SAFE_HASTE_PCT: i32 = 30,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Move-speed penalty on early offlane creeps (-35%).
    pub EARLY_CREEP_OFFLANE_SLOW_PCT: i32 = 35,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Distance from lane centerline beyond which a lane creep counts as pulled out of lane.
    pub LANE_CREEP_CORRIDOR_RADIUS: i32 = 1000,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Step interval for out-of-lane slow stack buildup (0.5 s).
    pub LANE_CREEP_OUT_OF_LANE_STEP: GameSpan = GameSpan::from_millis(500),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Stacks added per step of out-of-lane slow (5).
    pub LANE_CREEP_OUT_OF_LANE_STEP_STACKS: u16 = 5,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Maximum out-of-lane slow stacks (100 = 25% slow).
    pub LANE_CREEP_OUT_OF_LANE_MAX_STACKS: u16 = 100,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Safe-lane Tier 1 pull exemption radius for out-of-lane creep slow (2000 u).
    pub SAFELANE_TIER_ONE_PULL_RADIUS: i32 = 2000,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flagbearer creep magic resistance, percent (40%).
    pub FLAGBEARER_MAGIC_RESIST_PCT: i32 = 40,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flagbearer creep experience bounty (60 XP).
    pub FLAGBEARER_XP: i32 = 60,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Super and Mega Flagbearer experience bounty (28 XP).
    pub SUPER_FLAGBEARER_XP: i32 = 28,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flat bonus gold paid on a flagbearer's fall (10).
    pub FLAGBEARER_BONUS_GOLD: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Percent of a flagbearer's own bounty shared as bonus gold (100%).
    pub FLAGBEARER_BONUS_BOUNTY_PCT: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Radius around a fallen flagbearer within which enemy heroes receive bonus gold (1500 u).
    pub FLAGBEARER_BONUS_RADIUS: i32 = 1500,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flagbearer Inspiration Aura radius (700 u).
    pub FLAGBEARER_AURA_RADIUS: i32 = 700,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flagbearer Inspiration Aura HP regen in hundredths/s (3.00 HP/s).
    pub FLAGBEARER_AURA_REGEN: i32 = 300,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Flagbearer Inspiration Aura magic resist per wave upgrade interval (4%).
    pub FLAGBEARER_AURA_MAGIC_RESIST_PCT: i32 = 4,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}
measured! {
    /// Maximum wave upgrade intervals counted for Flagbearer Inspiration magic resist (15).
    pub FLAGBEARER_AURA_MAGIC_RESIST_CAP: u32 = 15,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

// --- Attributes, attack speed, hero defaults, XP, respawn & buyback ---

measured! {
    /// Health added per point of Strength (20 in Dota 7.42).
    pub HP_PER_STRENGTH: i32 = 20,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Points of Strength per 1.0 HP/s regeneration (10 -> 0.1/s per STR).
    pub STRENGTH_PER_HP_REGEN: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Points of Agility per 1.0 armor (6 -> 1/6 armor per AGI).
    pub AGILITY_PER_ARMOR: i32 = 6,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Attack speed added per point of Agility (1).
    pub ATTACK_SPEED_PER_AGILITY: i32 = 1,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Mana added per point of Intelligence (12).
    pub MANA_PER_INTELLIGENCE: i32 = 12,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Points of Intelligence per 1.0 mana/s regeneration (20 -> 0.05/s per INT).
    pub INTELLIGENCE_PER_MANA_REGEN: i32 = 20,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Attack damage per whole point of primary attribute (1).
    pub DAMAGE_PER_PRIMARY: i32 = 1,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Universal hero attack damage numerator per attribute point (9/20 = 0.45 in Dota 7.42).
    pub UNIVERSAL_DAMAGE_NUM: i32 = 9,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Universal hero attack damage denominator per attribute point (20).
    pub UNIVERSAL_DAMAGE_DEN: i32 = 20,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Points of Intelligence per 100% magic resistance (800 -> 0.125% per INT in Dota 7.42).
    pub INTELLIGENCE_PER_MAGIC_RESIST: i32 = 800,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Base attack speed with zero IAS (100).
    pub BASE_ATTACK_SPEED: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Minimum IAS floor before adding to BaseAttackSpeed (-80).
    pub MIN_IAS: i32 = -80,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Minimum total attack speed floor (10).
    pub MIN_ATTACK_SPEED: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Maximum total attack speed cap (700).
    pub MAX_ATTACK_SPEED: i32 = 700,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default base hero health before strength (200).
    pub HERO_HP: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default base hero mana before intelligence (75).
    pub HERO_MANA: i32 = 75,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default base hero move speed (300).
    pub HERO_MOVE_SPEED: i32 = 300,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Minimum movement speed floor for mobile units (100).
    pub MIN_MOVE_SPEED: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Maximum unspeed-unlocked movement speed cap (550).
    pub MAX_MOVE_SPEED: i32 = 550,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default template hero base attack damage (31).
    pub HERO_ATTACK_DAMAGE: i32 = 31,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default template hero attack range (600).
    pub HERO_ATTACK_RANGE: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default base attack time in milliseconds (`npc_dota_hero_base`: 1.7 s).
    pub HERO_ATTACK_TIME: u32 = 1700,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default template hero attack point in milliseconds (0.3 s).
    pub HERO_ATTACK_POINT: u32 = 300,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default template hero attack backswing in milliseconds (0.4 s).
    pub HERO_ATTACK_BACKSWING: u32 = 400,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Default template hero attack projectile speed (900).
    pub HERO_PROJECTILE_SPEED: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/combat/attack_flight.rs",
}
measured! {
    /// Default template hero base armor (-1).
    pub HERO_ARMOR: i32 = -1,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Base hero magic resistance percent (`npc_dota_hero_base`: 25%).
    pub HERO_MAGIC_RESIST_PCT: i32 = 25,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Base hero daytime vision radius (`npc_dota_hero_base`: 1800).
    pub HERO_DAY_VISION: i32 = 1800,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Base hero nighttime vision radius (`npc_dota_hero_base`: 800).
    pub HERO_NIGHT_VISION: i32 = 800,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Default template hero base attributes (20 STR / 24 AGI / 18 INT).
    pub HERO_ATTRIBUTES: Attributes = Attributes {
        strength: Fixed::from_int(20),
        agility: Fixed::from_int(24),
        intelligence: Fixed::from_int(18),
    },
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default template hero extra HP per level before strength (46).
    pub HERO_HP_PER_LEVEL: i32 = 46,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default template hero extra mana per level before intelligence (8).
    pub HERO_MANA_PER_LEVEL: i32 = 8,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Default template hero extra attack damage per level before primary attribute (3).
    pub HERO_ATTACK_DAMAGE_PER_LEVEL: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Highest hero level (30).
    pub HERO_MAX_LEVEL: u8 = 30,
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Total experience required at each hero level in Dota 7.42 (indexed by `level - 1`).
    pub XP_THRESHOLDS: [i32; 30] = [
        0, 250, 650, 1200, 2000, 2850, 3775, 4825, 5975, 7200, 8500, 9875, 11325, 12850, 14450,
        16125, 17875, 19700, 21600, 23600, 25800, 28200, 30800, 33600, 36600, 40600, 45600, 51600,
        58600, 66600,
    ],
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Hero respawn wait seconds by level (`level - 1`, capped at level 25 = 100 s).
    pub RESPAWN_SECONDS: [u32; 25] = [
        12, 15, 18, 21, 24, 26, 28, 30, 32, 34, 36, 44, 46, 48, 50, 52, 54, 65, 70, 75, 80, 85,
        90, 95, 100,
    ],
    live = "crates/dotaoss_scenarios/tests/economy/death_cost_and_recap.rs",
}
measured! {
    /// Minimum hero respawn time when killed by neutral creeps (26 s).
    pub NEUTRAL_KILL_RESPAWN: GameSpan = seconds(26),
    live = "crates/dotaoss_scenarios/tests/economy/death_cost_and_recap.rs",
}
measured! {
    /// Base flat buyback cost before net-worth share (200).
    pub BUYBACK_BASE_COST: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/economy/buyback_and_net_worth.rs",
}
measured! {
    /// Net-worth divisor added to buyback cost (`net_worth / 13`).
    pub BUYBACK_NET_WORTH_SHARE: i32 = 13,
    live = "crates/dotaoss_scenarios/tests/economy/buyback_and_net_worth.rs",
}
measured! {
    /// Buyback cooldown duration (480 s = 8 min).
    pub BUYBACK_COOLDOWN: GameSpan = seconds(480),
    live = "crates/dotaoss_scenarios/tests/economy/buyback_and_net_worth.rs",
}
measured! {
    /// Extra respawn time added to next death after buying back (25 s).
    pub BUYBACK_RESPAWN_PENALTY: GameSpan = seconds(25),
    live = "crates/dotaoss_scenarios/tests/economy/buyback_and_net_worth.rs",
}
measured! {
    /// Armor damage-multiplier denominator scale (6% EHP per armor point).
    pub ARMOR_SCALE: i32 = 6,
    live = "crates/dotaoss_scenarios/tests/interactions/damage_pipeline.rs",
}

// --- Structures: towers, barracks, fillers, ancient, fountain, backdoor, glyph & scan ---

measured! {
    /// Tower HP by tier (T1..T4).
    pub TOWER_TIER_HP: [i32; 4] = [1800, 2500, 2500, 2600],
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Minimum tower attack damage by tier (T1..T4).
    pub TOWER_TIER_DAMAGE: [i32; 4] = [88, 170, 170, 170],
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower attack damage spread (+4).
    pub TOWER_DAMAGE_SPREAD: i32 = 4,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower armor by tier (T1..T4).
    pub TOWER_TIER_ARMOR: [i32; 4] = [12, 16, 16, 21],
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower base attack speed (110).
    pub TOWER_ATTACK_SPEED: i32 = 110,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fixed tower last-hit gold bounty by tier (Dota 7.42).
    pub TOWER_TIER_BOUNTY_GOLD: [i32; 4] = [100, 125, 150, 175],
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Team gold bounty per player for destroying a tower by tier (Dota 7.42).
    pub TOWER_TIER_TEAM_BOUNTY: [i32; 4] = [75, 100, 125, 150],
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Tower attack range (700 u).
    pub TOWER_ATTACK_RANGE: i32 = 700,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower true sight radius (860 u).
    pub TOWER_TRUE_SIGHT: i32 = 860,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Temporary ground vision radius when placing a Sentry Ward (150 u).
    pub SENTRY_PLACEMENT_VISION_RADIUS: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Duration of Sentry Ward placement ground vision (12 s).
    pub SENTRY_PLACEMENT_VISION: GameSpan = seconds(12),
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Lingering vision duration at a dead hero's position (2 s).
    pub HERO_DEATH_VISION: GameSpan = seconds(2),
    live = "crates/dotaoss_scenarios/tests/vision/lingering_sight.rs",
}
measured! {
    /// Milliseconds between tower attacks at base attack speed (900 ms).
    pub TOWER_ATTACK_TIME: u32 = 900,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Milliseconds from tower attack start to projectile launch (600 ms).
    pub TOWER_ATTACK_POINT: u32 = 600,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower attack projectile speed (750 u/s).
    pub TOWER_PROJECTILE_SPEED: i32 = 750,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower Protection Aura radius (900 u).
    pub TOWER_AURA_RADIUS: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower Protection Aura bonus armor by tier.
    pub TOWER_AURA_ARMOR: [i32; 4] = [3, 5, 5, 5],
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tower Protection Aura HP regen in hundredths/s by tier.
    pub TOWER_AURA_REGEN: [i32; 4] = [100, 300, 300, 300],
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Standard Dota aura linger duration (0.5 s).
    pub AURA_LINGER: GameSpan = GameSpan::from_millis(500),
    live = "crates/dotaoss_scenarios/tests/items/auras_and_support.rs",
}
measured! {
    /// Tower daytime vision radius (1900 u).
    pub TOWER_DAY_VISION: i32 = 1900,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Tower nighttime vision radius by tier (800 / 1100 / 1100 / 1100).
    pub TOWER_NIGHT_VISION: [i32; 4] = [800, 1100, 1100, 1100],
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Innate melee hero damage block chance percent (50%).
    pub MELEE_HERO_DAMAGE_BLOCK_CHANCE_PCT: u8 = 50,
    live = "crates/dotaoss_scenarios/tests/interactions/damage_pipeline.rs",
}
measured! {
    /// Innate melee hero damage block flat reduction (16).
    pub MELEE_HERO_DAMAGE_BLOCK_AMOUNT: i32 = 16,
    live = "crates/dotaoss_scenarios/tests/interactions/damage_pipeline.rs",
}
measured! {
    /// Percent of incoming damage structures take under backdoor protection (50%).
    pub BACKDOOR_DAMAGE_PCT: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Percent of illusion attack damage structures take under backdoor protection (25%).
    pub BACKDOOR_ILLUSION_ATTACK_DAMAGE_PCT: i32 = 25,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Health per second restored by backdoor protection (90 HP/s).
    pub BACKDOOR_HEAL_PER_SECOND: i32 = 90,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Base delay without enemy lane creeps before backdoor protection reactivates (15 s).
    pub BACKDOOR_REACTIVATION_BASE: GameSpan = seconds(15),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Tier 2 tower backdoor creep-check radius (900 u).
    pub BACKDOOR_TOWER_RADIUS: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Base Ancient backdoor creep-check radius (4000 u).
    pub BACKDOOR_BASE_RADIUS: i32 = 4000,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Total time from pregame start to first Glyph availability (270 s = 3:00 past horn).
    pub GLYPH_PREGAME_OFFSET: GameSpan = seconds(270),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Maximum Glyph charges (2 in Dota 7.42).
    pub GLYPH_MAX_CHARGES: u8 = 2,
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Glyph charge replenish time (360 s = 6 min).
    pub GLYPH_RECHARGE: GameSpan = seconds(360),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Cooldown between consecutive Glyph charge uses (7 s).
    pub GLYPH_USE_COOLDOWN: GameSpan = seconds(7),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Glyph invulnerability duration for structures (7 s).
    pub GLYPH_STRUCTURE: GameSpan = seconds(7),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Glyph invulnerability duration for lane creeps (3 s).
    pub GLYPH_CREEP: GameSpan = seconds(3),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Extra tower multishot targets during Glyph (5).
    pub GLYPH_MULTISHOT_TARGETS: usize = 5,
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Whether falling buildings refresh Glyph (false in Dota 7.42).
    pub GLYPH_REFRESHED_BY_FALLEN_BUILDINGS: bool = false,
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Legacy Glyph refresh wait after building destruction (1 s).
    pub GLYPH_REFRESH: GameSpan = seconds(1),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Maximum Scan charges (2).
    pub SCAN_MAX_CHARGES: u8 = 2,
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Scan charge replenish time (210 s).
    pub SCAN_RECHARGE: GameSpan = seconds(210),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Scan search radius (900 u).
    pub SCAN_RADIUS: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Scan active duration (8 s).
    pub SCAN_DURATION: GameSpan = seconds(8),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Interval between Scan pulse checks (1 s).
    pub SCAN_LOOK: GameSpan = seconds(1),
    live = "crates/dotaoss_scenarios/tests/lanes/glyph_and_scan.rs",
}
measured! {
    /// Melee barracks HP (2200).
    pub RAX_MELEE_HP: i32 = 2200,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Melee barracks armor (15).
    pub RAX_MELEE_ARMOR: i32 = 15,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Ranged barracks HP (1300).
    pub RAX_RANGED_HP: i32 = 1300,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Ranged barracks armor (9).
    pub RAX_RANGED_ARMOR: i32 = 9,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Barracks last-hit gold bounty (100 in Dota 7.42).
    pub RAX_BOUNTY_GOLD: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Team gold bounty per player for destroying a melee barracks (125 in Dota 7.42).
    pub RAX_MELEE_TEAM_BOUNTY: i32 = 125,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Team gold bounty per player for destroying a ranged barracks (100 in Dota 7.42).
    pub RAX_RANGED_TEAM_BOUNTY: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Barracks daytime vision (900 u).
    pub RAX_DAY_VISION: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Barracks nighttime vision (600 u).
    pub RAX_NIGHT_VISION: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Base filler building HP (1000).
    pub FILLER_HP: i32 = 1000,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Base filler building armor (10).
    pub FILLER_ARMOR: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Base filler building gold bounty (68).
    pub FILLER_BOUNTY: i32 = 68,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Base filler daytime vision (900 u).
    pub FILLER_DAY_VISION: i32 = 900,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Base filler nighttime vision (600 u).
    pub FILLER_NIGHT_VISION: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Ancient HP (4500).
    pub ANCIENT_HP: i32 = 4500,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Ancient armor (23).
    pub ANCIENT_ARMOR: i32 = 23,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Radiant Ancient collision radius (315 u).
    pub RADIANT_ANCIENT_COLLISION: i32 = 315,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Radiant Ancient bound radius (299 u).
    pub RADIANT_ANCIENT_BOUND: i32 = 299,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Dire Ancient collision radius (390 u).
    pub DIRE_ANCIENT_COLLISION: i32 = 390,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Dire Ancient bound radius (374 u).
    pub DIRE_ANCIENT_BOUND: i32 = 374,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Ancient vision radius (2600 u).
    pub ANCIENT_VISION: i32 = 2600,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Fountain True Sight radius (1800 u in Dota 7.42).
    pub FOUNTAIN_TRUE_SIGHT: i32 = 1800,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Bonus attack damage per Fountain Damage stack (3).
    pub FOUNTAIN_STACK_DAMAGE: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain Damage stack debuff duration (12 s).
    pub FOUNTAIN_STACK: GameSpan = seconds(12),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain attack splash radius (250 u).
    pub FOUNTAIN_SPLASH_RADIUS: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain attack splash damage percent (25%).
    pub FOUNTAIN_SPLASH_PCT: i32 = 25,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain attack true-strike accuracy percent (25%).
    pub FOUNTAIN_ACCURACY_PCT: u8 = 25,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain Rejuvenation Aura HP restore percent per second (5%).
    pub FOUNTAIN_HEAL_HP_PCT: i32 = 5,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain Rejuvenation Aura mana restore percent per second (6%).
    pub FOUNTAIN_HEAL_MANA_PCT: i32 = 6,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain Rejuvenation Aura linger duration (3 s).
    pub FOUNTAIN_HEAL_LINGER: GameSpan = seconds(3),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Radiant Fountain Rejuvenation Aura radius (1200 u).
    pub FOUNTAIN_HEAL_RADIUS: i32 = 1200,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Dire Fountain Rejuvenation Aura radius (1400 u in Dota 7.41d+).
    pub DIRE_FOUNTAIN_HEAL_RADIUS: i32 = 1400,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Fountain attack backswing in milliseconds (0).
    pub FOUNTAIN_ATTACK_BACKSWING: u32 = 0,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

// --- Combat, aggro, turning, cast reveal & teleport ---

measured! {
    /// Attack motion buffer past attack range (`dota_attack_motion_buffer`: 250 u).
    pub ATTACK_RANGE_LEEWAY: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Unit-target cast motion buffer past cast range + hulls (250 u).
    pub CAST_RANGE_MOTION_BUFFER: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/combat/casting.rs",
}
measured! {
    /// Default idle hero auto-acquisition range (600 u).
    pub ACQUISITION_RANGE: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Distance tie-break band for aggro candidate ranking (100 u).
    pub AGGRO_TIE_RANGE: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Extra distance past attack range that triggers hero aggressive stance (250 u).
    pub AGGRESSIVE_STANCE_MARGIN: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Cooldown between manual attack-order aggro draws (3.0 s).
    pub ORDER_AGGRO_COOLDOWN: GameSpan = GameSpan::from_millis(3000),
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Cooldown before an ally attack order releases tower aggro again (2.5 s).
    pub TOWER_RELEASE_COOLDOWN: GameSpan = GameSpan::from_millis(2500),
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Duration a creep holds an order-drawn aggro target (2.3 s).
    pub ORDER_AGGRO_HOLD: GameSpan = GameSpan::from_millis(2300),
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Radius around a hero where attacking an enemy hero draws lane creep aggro (500 u).
    pub HERO_AGGRO_RANGE: i32 = 500,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Time from first wave until lane creep aggro is unrestricted near Tier 1 towers (5 min).
    pub FREE_AGGRO_DELAY: GameSpan = seconds(5 * 60),
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Early-game Tier 1 tower zone restricting lane creep aggro before 5:00 (1550 u).
    pub EARLY_AGGRO_TOWER_RANGE: i32 = 1550,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Single-tick target jump threshold that drops lane creep chase (1600 u).
    pub CREEP_CHASE_LEAP: i32 = 1600,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}
measured! {
    /// Radius of fog reveal around an attacker or spellcaster striking an enemy
    /// (bounded to `[185, 230)` u by the live scenario; nominal 200 u).
    pub STRIKE_REVEAL_RADIUS: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/interactions/vision_and_aggro.rs::attacking_from_fog_reveals_allies_within_200_units",
}
measured! {
    /// Duration of attack/cast fog reveal (2 s).
    pub STRIKE_REVEAL: GameSpan = seconds(2),
    live = "crates/dotaoss_scenarios/tests/vision/enemy_sight_of_spells.rs",
}
measured! {
    /// Maximum distance at which a targeted cast reveals its caster (1800 u).
    pub CAST_REVEAL_RANGE: i32 = 1800,
    live = "crates/dotaoss_scenarios/tests/vision/enemy_sight_of_spells.rs",
}
measured! {
    /// Facing tolerance for starting attacks and non-instant casts (11.5 deg = 2094 brads).
    pub ATTACK_ANGLE_BRADS: u16 = 2094,
    live = "crates/dotaoss_scenarios/tests/movement/turning_and_forced_motion.rs",
}
measured! {
    /// Facing tolerance for walking movement (2.0 rad = 20860 brads).
    pub MOVE_ANGLE_BRADS: u16 = 20_860,
    live = "crates/dotaoss_scenarios/tests/movement/turning_and_forced_motion.rs",
}
measured! {
    /// Legacy 45-degree turn tolerance (8192 brads).
    pub TURN_TOLERANCE_BRADS: u16 = 8192,
    live = "crates/dotaoss_scenarios/tests/movement/turning_and_forced_motion.rs",
}
measured! {
    /// Initial spawn and fountain-respawn facing for Radiant heroes (45 deg NE).
    pub RADIANT_SPAWN_FACING_BRADS: u16 = 8192,
    live = "crates/dotaoss_scenarios/tests/movement/turning_and_forced_motion.rs",
}
measured! {
    /// Initial spawn and fountain-respawn facing for Dire heroes (225 deg SW).
    pub DIRE_SPAWN_FACING_BRADS: u16 = 40960,
    live = "crates/dotaoss_scenarios/tests/movement/turning_and_forced_motion.rs",
}
measured! {
    /// Pudge Meat Hook landing offset in front of cast point (50 u).
    pub HOOK_LANDING_OFFSET: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/heroes/pudge/meat_hook.rs",
}
measured! {
    /// Hurricane Pike bilateral enemy push duration (0.20 s).
    pub PIKE_ENEMY_PUSH: GameSpan = GameSpan::from_millis(200),
    live = "crates/dotaoss_scenarios/tests/items/blink_and_mobility.rs",
}
measured! {
    /// Extra landing margin for Scepter Storm Hammer release in front of target (94 u).
    pub STORM_BOLT_SCEPTER_LANDING_MARGIN: i32 = 94,
    live = "crates/dotaoss_scenarios/tests/heroes/sven/storm_bolt.rs",
}
measured! {
    /// Base Town Portal Scroll channel duration when targeting an Outpost (4 s).
    pub TELEPORT_OUTPOST: GameSpan = seconds(4),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Multi-TP penalty detection radius around towers/structures (1600 u).
    pub TELEPORT_MULTI_RADIUS: i32 = 1600,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Multi-TP penalty detection radius around Outposts (500 u).
    pub TELEPORT_MULTI_OUTPOST_RADIUS: i32 = 500,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Fountain radius exempt from multi-TP channel penalty (2200 u).
    pub TELEPORT_FOUNTAIN_EXEMPT_RADIUS: i32 = 2200,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Recent allied TP lookback window for multi-TP penalty (25 s).
    pub TELEPORT_MULTI_WINDOW: GameSpan = seconds(25),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Multi-TP channel penalty for the first recent allied TP (+2.0 s).
    pub TELEPORT_MULTI_FIRST_PENALTY: GameSpan = seconds(2),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Additional multi-TP channel penalty for each subsequent allied TP (+0.5 s).
    pub TELEPORT_MULTI_EXTRA_PENALTY: GameSpan = GameSpan::from_millis(500),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Town Portal destination sight linger after channel finishes or cancels (1 s).
    pub SCROLL_SIGHT_LINGER: GameSpan = seconds(1),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Minimum distance from fountain for double-tap self-cast TP to fountain (1500 u).
    pub SCROLL_FOUNTAIN_MIN_DISTANCE: i32 = 1500,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Initial Town Portal Scroll cooldown from pregame start (100 s = 0:10 past horn).
    pub SCROLL_INITIAL_COOLDOWN: GameSpan = seconds(100),
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Number of concentric landing search rings for TP arrival (8).
    pub SCROLL_LANDING_RINGS: i32 = 8,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}
measured! {
    /// Step size in world units between TP landing search rings (64 u).
    pub SCROLL_LANDING_STEP: i32 = 64,
    live = "crates/dotaoss_scenarios/tests/items/consumables_tp_and_bottle.rs",
}

// --- Abilities & talents ---

measured! {
    /// Standard basic ability maximum level (4).
    pub ABILITY_MAX_LEVEL: u8 = 4,
    live = "crates/dotaoss_scenarios/tests/combat/casting.rs",
}
measured! {
    /// Standard ultimate ability maximum level (3).
    pub ULT_MAX_LEVEL: u8 = 3,
    live = "crates/dotaoss_scenarios/tests/combat/casting.rs",
}
measured! {
    /// Hero levels unlocking each rank of a standard ultimate ([6, 12, 18]).
    pub ULT_LEVEL_FLOORS: [u8; 3] = [6, 12, 18],
    live = "crates/dotaoss_scenarios/tests/combat/casting.rs",
}
measured! {
    /// Hero levels unlocking each talent tier's first choice ([10, 15, 20, 25]).
    pub TALENT_LEVELS: [u8; 4] = [10, 15, 20, 25],
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Hero levels unlocking each talent tier's second choice ([27, 28, 29, 30]).
    pub TALENT_SECOND_LEVELS: [u8; 4] = [27, 28, 29, 30],
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Maximum ranks of `special_bonus_attributes` (7).
    pub ATTRIBUTE_BONUS_MAX_LEVEL: u8 = 7,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Hero level spacing between Attribute Bonus ranks (2).
    pub ATTRIBUTE_BONUS_LEVELS_APART: u8 = 2,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// All-attribute points granted per rank of Attribute Bonus (+2).
    pub ATTRIBUTE_BONUS_POINTS: i32 = 2,
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}
measured! {
    /// Hero levels that auto-grant Attribute Bonus ranks on standard 4-ability heroes.
    pub AUTO_ATTRIBUTE_BONUS_LEVELS: [u8; 7] = [15, 16, 17, 19, 20, 21, 22],
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}

// --- Courier ---

measured! {
    /// Courier move speed gained per owner hero level past 1 (+10 u/s).
    pub COURIER_MOVE_SPEED_PER_LEVEL: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier move speed while under fountain Rejuvenation Aura (550 u/s).
    pub COURIER_FOUNTAIN_SPEED: i32 = 550,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Owner hero level unlocking flying courier (4).
    pub COURIER_FLYING_LEVEL: u8 = 4,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Owner hero level unlocking Courier Speed Burst (10).
    pub COURIER_BURST_LEVEL: u8 = 10,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Owner hero level unlocking Courier Shield (20).
    pub COURIER_SHIELD_LEVEL: u8 = 20,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier base respawn seconds before owner-level scaling (45 s).
    pub COURIER_RESPAWN_SECONDS: u32 = 45,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Additional courier respawn seconds per owner hero level (+5 s).
    pub COURIER_RESPAWN_SECONDS_PER_LEVEL: u32 = 5,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Base courier kill team bounty at owner level 1 (25).
    pub COURIER_TEAM_BOUNTY: i32 = 25,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Additional courier kill team bounty per owner level past 1 (+5).
    pub COURIER_TEAM_BOUNTY_PER_LEVEL: i32 = 5,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Legacy courier stash access range (700 u).
    pub COURIER_STASH_RANGE: i32 = 700,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier Speed Burst move speed bonus percent (+50%).
    pub COURIER_BURST_PCT: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier Speed Burst duration (6 s).
    pub COURIER_BURST: GameSpan = seconds(6),
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier Speed Burst cooldown (120 s).
    pub COURIER_BURST_COOLDOWN_SPAN: GameSpan = seconds(120),
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier Shield invulnerability duration (2 s).
    pub COURIER_SHIELD: GameSpan = seconds(2),
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier Shield cooldown (200 s).
    pub COURIER_SHIELD_COOLDOWN_SPAN: GameSpan = seconds(200),
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}
measured! {
    /// Courier item delivery handoff range (400 u).
    pub COURIER_HANDOFF_RANGE: i32 = 400,
    live = "crates/dotaoss_scenarios/tests/items/courier.rs",
}

// --- Items, shop, backpack, lifesteal & economy ---

measured! {
    /// Fear movement lookahead step distance (600 u).
    pub FLEE_LOOKAHEAD: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/interactions/forced_motion.rs",
}
measured! {
    /// Ground visual mark persistence duration (0.5 s).
    pub MARK: GameSpan = GameSpan::from_millis(500),
    live = "crates/dotaoss_scenarios/tests/contracts/what_events_tell.rs",
}
measured! {
    /// Standard burn DoT tick period (0.1 s).
    pub BURN_PERIOD: GameSpan = GameSpan::from_millis(100),
    live = "crates/dotaoss_scenarios/tests/interactions/damage_pipeline.rs",
}
measured! {
    /// Ranged uphill attack miss chance percent (25%).
    pub UPHILL_MISS_PCT: u8 = 25,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Item backpack-to-inventory mute cooldown (6.0 s).
    pub BACKPACK_MUTE: GameSpan = GameSpan::from_millis(6000),
    live = "crates/dotaoss_scenarios/tests/items/combining_and_backpack.rs",
}
measured! {
    /// First-entry backpack grace period (5 s, since 7.38b).
    pub BACKPACK_GRACE: GameSpan = seconds(5),
    live = "crates/dotaoss_scenarios/tests/items/combining_and_backpack.rs",
}
measured! {
    /// Shared item cooldown propagation delay (0.1 s).
    pub SHARED_COOLDOWN_STEP: GameSpan = GameSpan::from_millis(100),
    live = "crates/dotaoss_scenarios/tests/items/charges_and_restoration.rs",
}
measured! {
    /// Home fountain shop & stash reach (1000 u).
    pub SHOP_RANGE: i32 = 1000,
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Attack lifesteal effectiveness against non-hero creeps (60%).
    pub LIFESTEAL_CREEP_PCT: i32 = 60,
    live = "crates/dotaoss_scenarios/tests/items/stat_lineages_and_defenses.rs",
}
measured! {
    /// Spell lifesteal effectiveness against non-hero creeps (20%).
    pub SPELL_LIFESTEAL_CREEP_PCT: i32 = 20,
    live = "crates/dotaoss_scenarios/tests/items/stat_lineages_and_defenses.rs",
}
measured! {
    /// Standard item sale gold return percent (50%).
    pub SELL_PCT: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Unused item full-refund sell window (10 s).
    pub SELL_REFUND: GameSpan = GameSpan::from_millis(10000),
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Pregame full-refund grace window (30 s).
    pub PREGAME_SELL_REFUND: GameSpan = seconds(30),
    live = "crates/dotaoss_scenarios/tests/economy/pregame_refund.rs",
}
measured! {
    /// Default post-combine disassembly window (10 s).
    pub DISASSEMBLY_WINDOW: GameSpan = GameSpan::from_millis(10000),
    live = "crates/dotaoss_scenarios/tests/items/combining_and_backpack.rs",
}
measured! {
    /// Ground item drop range (100 u).
    pub PUT_ITEM_RANGE: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Manual item handoff range between bags (300 u).
    pub GIVE_ITEM_RANGE: i32 = 300,
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Ground item pickup range (150 u).
    pub TAKE_ITEM_RANGE: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/items/shop.rs",
}
measured! {
    /// Blink step-back increment searching for passable ground (64 u).
    pub BLINK_STEP_BACK: i32 = 64,
    live = "crates/dotaoss_scenarios/tests/items/blink_and_mobility.rs",
}
measured! {
    /// Maximum blink step-back iterations (20).
    pub BLINK_STEP_TRIES: u32 = 20,
    live = "crates/dotaoss_scenarios/tests/items/blink_and_mobility.rs",
}
measured! {
    /// Nominal passive gold per minute (90 GPM).
    pub PASSIVE_GOLD_PER_MINUTE: u64 = 90,
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Starting match gold per player (600).
    pub STARTING_GOLD: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// All Pick hero selection phase duration in seconds (75 s).
    pub PICK_SECS: u64 = 75,
    live = "crates/dotaoss_scenarios/tests/modes/draft_and_picks.rs",
}
measured! {
    /// Overdue pick penalty duration before auto-random in seconds (30 s).
    pub PICK_PENALTY_SECS: u64 = 30,
    live = "crates/dotaoss_scenarios/tests/modes/draft_and_picks.rs",
}
measured! {
    /// Strategy / tactical phase duration after hero picks in seconds (30 s).
    pub TACTICAL_SECS: u64 = 30,
    live = "crates/dotaoss_scenarios/tests/modes/draft_and_picks.rs",
}
measured! {
    /// Strategy / tactical phase duration after a Captains Mode draft in seconds (60 s;
    /// observed across 16 Captains Mode replays of Dota 7.42a, vs 30 s in All Pick).
    pub CAPTAINS_MODE_TACTICAL_SECS: u64 = 60,
    live = "crates/dotaoss_scenarios/tests/modes/captains_mode.rs::captains_mode_strategy_phase_defaults_to_sixty_seconds",
}
measured! {
    /// Ability Draft per-turn pick timer in seconds (7 s).
    pub ABILITY_DRAFT_TURN_SECS: u64 = 7,
    live = "crates/dotaoss_scenarios/tests/modes/ability_draft_clock.rs",
}
measured! {
    /// Starting gold penalty per second overdue during hero pick (2 g/s).
    pub PICK_PENALTY_GOLD_PER_SEC: i32 = 2,
    live = "crates/dotaoss_scenarios/tests/modes/draft_and_picks.rs",
}
measured! {
    /// Maximum total held gold cap (99,999).
    pub MAX_HELD_GOLD: i32 = 99_999,
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Delay after horn for first passive XP tick in Dota 7.42 (1 s).
    pub PASSIVE_XP_FIRST_SPAN: GameSpan = seconds(1),
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Interval between passive XP awards (1.2 s).
    pub PASSIVE_XP_INTERVAL_SPAN: GameSpan = GameSpan::from_millis(1200),
    live = "crates/dotaoss_scenarios/tests/economy/passive_gold_and_xp.rs",
}
measured! {
    /// Unreliable gold loss divisor on hero death (`net_worth / 40`).
    pub DEATH_GOLD_LOSS_SHARE: i32 = 40,
    live = "crates/dotaoss_scenarios/tests/economy/death_cost_and_recap.rs",
}
measured! {
    /// Base hero kill gold before victim level, streak, and First Blood (100 in 7.42).
    pub HERO_KILL_GOLD_BASE: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Extra hero kill gold per victim level (+10).
    pub HERO_KILL_GOLD_PER_LEVEL: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Streak-ending bonus gold for streaks of 3 through 10+.
    pub STREAK_GOLD: [i32; 8] = [60, 100, 150, 210, 280, 360, 450, 550],
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Minimum kill streak paying streak-end bonus gold (3).
    pub STREAK_GOLD_FROM: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// First Blood bonus gold (135).
    pub FIRST_BLOOD_GOLD: i32 = 135,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Flat assist gold added per earner (15).
    pub ASSIST_GOLD_FLAT: i64 = 15,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Shared assist gold base pool in thousandths (50.000).
    pub ASSIST_GOLD_SHARED_MILLI: i64 = 50_000,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Shared assist gold net-worth factor in thousandths (0.037).
    pub ASSIST_GOLD_NET_WORTH_MILLI: i64 = 37,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Base hero kill experience before victim XP share (100).
    pub HERO_KILL_XP_BASE: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Percent of victim's own XP granted on hero kill (13%).
    pub HERO_KILL_XP_SHARE_PCT: i32 = 13,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Minimum kill streak paying streak-end bonus XP (3).
    pub STREAK_XP_FROM: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Maximum kill streak capped for streak-end bonus XP (10).
    pub STREAK_XP_CAP: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Experience sharing radius around a unit death (1500 u).
    pub XP_RADIUS: i32 = 1500,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Assist gold qualification radius around a hero death (1500 u).
    pub ASSIST_GOLD_RADIUS: i32 = 1500,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Allied lane creep deny HP threshold percent (<50%).
    pub DENY_HP_PCT: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}
measured! {
    /// Allied ward deny HP threshold percent (always deniable at full HP in 7.42).
    pub WARD_DENY_HP_PCT: i32 = 101,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Extra melee attack range when attacking wards (+150 u).
    pub WARD_MELEE_RANGE_BONUS: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}
measured! {
    /// Allied structure deny HP threshold percent (<10%).
    pub DENY_BUILDING_HP_PCT: i32 = 10,
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}
measured! {
    /// Percent of a denied lane creep's XP still granted to enemies (50%).
    pub DENIED_XP_PCT: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/economy/bounties_and_kill_credit.rs",
}
measured! {
    /// Standard illusion daytime vision radius (800 u).
    pub STANDARD_ILLUSION_DAY_VISION: i32 = 800,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}
measured! {
    /// Standard illusion nighttime vision radius (400 u).
    pub STANDARD_ILLUSION_NIGHT_VISION: i32 = 400,
    live = "crates/dotaoss_scenarios/tests/vision/fog_and_sight.rs",
}

// Compile-time invariants verifying VPK creep/unit values match Dota 7.42a build 7029 bit-for-bit.
const _: () = {
    assert!(MELEE_CREEP_HP == 550);
    assert!(MELEE_CREEP_ATTACK_DAMAGE == 19);
    assert!(MELEE_CREEP_DAMAGE_SPREAD == 4);
    assert!(MELEE_CREEP_ATTACK_RANGE == 100);
    assert!(MELEE_CREEP_ACQUISITION == 500);
    assert!(MELEE_CREEP_ARMOR == 2);
    assert!(MELEE_CREEP_ATTACK_POINT == 467);
    assert!(MELEE_CREEP_BOUNTY_RANGE.0 == 34 && MELEE_CREEP_BOUNTY_RANGE.1 == 39);
    assert!(MELEE_CREEP_XP == 57);
    assert!(RANGED_CREEP_HP == 300);
    assert!(RANGED_CREEP_ARMOR == 0);
    assert!(RANGED_CREEP_ATTACK_DAMAGE == 21);
    assert!(RANGED_CREEP_DAMAGE_SPREAD == 5);
    assert!(RANGED_CREEP_ATTACK_RANGE == 500);
    assert!(RANGED_CREEP_ACQUISITION == 600);
    assert!(RANGED_CREEP_ATTACK_POINT == 500);
    assert!(RANGED_CREEP_PROJECTILE_SPEED == 900);
    assert!(RANGED_CREEP_BOUNTY_RANGE.0 == 43 && RANGED_CREEP_BOUNTY_RANGE.1 == 52);
    assert!(RANGED_CREEP_XP == 69);
    assert!(SIEGE_CREEP_HP == 935);
    assert!(SIEGE_CREEP_ATTACK_DAMAGE == 35);
    assert!(SIEGE_CREEP_DAMAGE_SPREAD == 11);
    assert!(SIEGE_CREEP_ATTACK_RANGE == 690);
    assert!(SIEGE_CREEP_ACQUISITION == 800);
    assert!(SIEGE_CREEP_ARMOR == 0);
    assert!(SIEGE_CREEP_MAGIC_RESIST_PCT == 80);
    assert!(SIEGE_CREEP_ATTACK_TIME == 3000);
    assert!(SIEGE_CREEP_ATTACK_POINT == 700);
    assert!(SIEGE_CREEP_PROJECTILE_SPEED == 1100);
    assert!(SIEGE_CREEP_BOUNTY_RANGE.0 == 59 && SIEGE_CREEP_BOUNTY_RANGE.1 == 72);
    assert!(SIEGE_CREEP_XP == 88);
    assert!(CREEP_MOVE_SPEED == 325);
    assert!(CREEP_ATTACK_TIME == 1000);
    assert!(CREEP_VISION == 750);
    assert!(COURIER_MOVE_SPEED == 290);
    assert!(COURIER_VISION == 200);
};
