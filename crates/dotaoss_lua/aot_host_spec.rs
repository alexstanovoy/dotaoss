//! Shared host global, constant, callback, and pack-fingerprint specification for `dotaoss_lua`
//! and its optional `build.rs` AOT compiler.

#![forbid(unsafe_code)]

use crate::engine::{Limits, MathMode};

/// The outer locals one script function may capture in the host: the reference game's script runtime accepts up to 120
/// upvalues per function, and scripts written for it rely on that.
pub const SCRIPT_UPVALUES: u8 = 120;

/// The Workshop host budget admits the 30 million iterations observed in one Think.
/// A team tick can also cover that budget for each of the five seats and the team hook.
/// Transcendental math is bit-identical across platforms for seeded runs and re-fed replays.
pub const SCRIPT_LIMITS: Limits = Limits::DEFAULT
    .with_fuel_per_call(125_000_000)
    .with_fuel_per_tick(750_000_000)
    .with_function_upvalues(SCRIPT_UPVALUES)
    .with_module_size(4 << 20)
    .with_math_mode(MathMode::Deterministic);

const _: () = assert!(matches!(SCRIPT_LIMITS.math_mode, MathMode::Deterministic));

pub const CONSTANTS: &[(&str, f64)] = &[
    ("ABILITY_BEHAVIOR_AOE", 32.0),
    ("ABILITY_BEHAVIOR_ATTACK", 131072.0),
    ("ABILITY_BEHAVIOR_AURA", 65536.0),
    ("ABILITY_BEHAVIOR_AUTOCAST", 4096.0),
    ("ABILITY_BEHAVIOR_CHANNELLED", 128.0),
    ("ABILITY_BEHAVIOR_DIRECTIONAL", 1024.0),
    ("ABILITY_BEHAVIOR_DONT_ALERT_TARGET", 16777216.0),
    ("ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL", 536870912.0),
    ("ABILITY_BEHAVIOR_DONT_CANCEL_MOVEMENT", 8388608.0),
    ("ABILITY_BEHAVIOR_DONT_RESUME_ATTACK", 33554432.0),
    ("ABILITY_BEHAVIOR_DONT_RESUME_MOVEMENT", 262144.0),
    ("ABILITY_BEHAVIOR_HIDDEN", 1.0),
    ("ABILITY_BEHAVIOR_IGNORE_BACKSWING", 134217728.0),
    ("ABILITY_BEHAVIOR_IGNORE_CHANNEL", 4194304.0),
    ("ABILITY_BEHAVIOR_IGNORE_PSEUDO_QUEUE", 2097152.0),
    ("ABILITY_BEHAVIOR_IMMEDIATE", 2048.0),
    ("ABILITY_BEHAVIOR_ITEM", 256.0),
    ("ABILITY_BEHAVIOR_LAST_RESORT_POINT", -2147483648.0),
    ("ABILITY_BEHAVIOR_NONE", 0.0),
    ("ABILITY_BEHAVIOR_NORMAL_WHEN_STOLEN", 67108864.0),
    ("ABILITY_BEHAVIOR_NOT_LEARNABLE", 64.0),
    ("ABILITY_BEHAVIOR_NO_TARGET", 4.0),
    ("ABILITY_BEHAVIOR_OPTIONAL_NO_TARGET", 32768.0),
    ("ABILITY_BEHAVIOR_OPTIONAL_POINT", 16384.0),
    ("ABILITY_BEHAVIOR_OPTIONAL_UNIT_TARGET", 8192.0),
    ("ABILITY_BEHAVIOR_PASSIVE", 2.0),
    ("ABILITY_BEHAVIOR_POINT", 16.0),
    ("ABILITY_BEHAVIOR_ROOT_DISABLES", 524288.0),
    ("ABILITY_BEHAVIOR_RUNE_TARGET", 268435456.0),
    ("ABILITY_BEHAVIOR_TOGGLE", 512.0),
    ("ABILITY_BEHAVIOR_UNIT_TARGET", 8.0),
    ("ABILITY_BEHAVIOR_UNRESTRICTED", 1048576.0),
    ("ABILITY_BEHAVIOR_VECTOR_TARGETING", 1073741824.0),
    ("ABILITY_TARGET_FLAG_CHECK_DISABLE_HELP", 65536.0),
    ("ABILITY_TARGET_FLAG_DEAD", 8.0),
    ("ABILITY_TARGET_FLAG_FOW_VISIBLE", 128.0),
    ("ABILITY_TARGET_FLAG_INVULNERABLE", 64.0),
    ("ABILITY_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES", 16.0),
    ("ABILITY_TARGET_FLAG_MANA_ONLY", 32768.0),
    ("ABILITY_TARGET_FLAG_MELEE_ONLY", 4.0),
    ("ABILITY_TARGET_FLAG_NONE", 0.0),
    ("ABILITY_TARGET_FLAG_NOT_ANCIENTS", 512.0),
    ("ABILITY_TARGET_FLAG_NOT_ATTACK_IMMUNE", 16384.0),
    ("ABILITY_TARGET_FLAG_NOT_CREEP_HERO", 131072.0),
    ("ABILITY_TARGET_FLAG_NOT_DOMINATED", 2048.0),
    ("ABILITY_TARGET_FLAG_NOT_ILLUSIONS", 8192.0),
    ("ABILITY_TARGET_FLAG_NOT_MAGIC_IMMUNE_ALLIES", 32.0),
    ("ABILITY_TARGET_FLAG_NOT_NIGHTMARED", 524288.0),
    ("ABILITY_TARGET_FLAG_NOT_SUMMONED", 4096.0),
    ("ABILITY_TARGET_FLAG_NO_INVIS", 256.0),
    ("ABILITY_TARGET_FLAG_OUT_OF_WORLD", 262144.0),
    ("ABILITY_TARGET_FLAG_PLAYER_CONTROLLED", 1024.0),
    ("ABILITY_TARGET_FLAG_PREFER_ENEMIES", 1048576.0),
    ("ABILITY_TARGET_FLAG_RANGED_ONLY", 2.0),
    ("ABILITY_TARGET_TEAM_BOTH", 3.0),
    ("ABILITY_TARGET_TEAM_ENEMY", 2.0),
    ("ABILITY_TARGET_TEAM_FRIENDLY", 1.0),
    ("ABILITY_TARGET_TEAM_NONE", 0.0),
    ("ABILITY_TARGET_TYPE_ALL", 55.0),
    ("ABILITY_TARGET_TYPE_BASIC", 18.0),
    ("ABILITY_TARGET_TYPE_BUILDING", 4.0),
    ("ABILITY_TARGET_TYPE_COURIER", 16.0),
    ("ABILITY_TARGET_TYPE_CREEP", 2.0),
    ("ABILITY_TARGET_TYPE_HERO", 1.0),
    ("ABILITY_TARGET_TYPE_NONE", 0.0),
    ("ABILITY_TARGET_TYPE_OTHER", 32.0),
    ("ABILITY_TARGET_TYPE_TREE", 64.0),
    ("ACTIVITY_ATTACK", 1503.0),
    ("ACTIVITY_ATTACK2", 1504.0),
    ("ACTIVITY_ATTACK_EVENT", 1505.0),
    ("ACTIVITY_CAPTURE", 1533.0),
    ("ACTIVITY_CAST_ABILITY_1", 1510.0),
    ("ACTIVITY_CAST_ABILITY_2", 1511.0),
    ("ACTIVITY_CAST_ABILITY_3", 1512.0),
    ("ACTIVITY_CAST_ABILITY_4", 1513.0),
    ("ACTIVITY_CAST_ABILITY_5", 1514.0),
    ("ACTIVITY_CAST_ABILITY_6", 1515.0),
    ("ACTIVITY_CHANNEL_ABILITY_1", 1520.0),
    ("ACTIVITY_CHANNEL_ABILITY_2", 1521.0),
    ("ACTIVITY_CHANNEL_ABILITY_3", 1522.0),
    ("ACTIVITY_CHANNEL_ABILITY_4", 1523.0),
    ("ACTIVITY_CHANNEL_ABILITY_5", 1524.0),
    ("ACTIVITY_CHANNEL_ABILITY_6", 1525.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_1", 1526.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_2", 1527.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_3", 1528.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_4", 1529.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_5", 1530.0),
    ("ACTIVITY_CHANNEL_END_ABILITY_6", 1531.0),
    ("ACTIVITY_CONSTANT_LAYER", 1532.0),
    ("ACTIVITY_DIE", 1506.0),
    ("ACTIVITY_DISABLED", 1509.0),
    ("ACTIVITY_FLAIL", 1508.0),
    ("ACTIVITY_FLINCH", 1507.0),
    ("ACTIVITY_IDLE", 1500.0),
    ("ACTIVITY_IDLE_RARE", 1501.0),
    ("ACTIVITY_KILLTAUNT", 1535.0),
    ("ACTIVITY_OVERRIDE_ABILITY_1", 1516.0),
    ("ACTIVITY_OVERRIDE_ABILITY_2", 1517.0),
    ("ACTIVITY_OVERRIDE_ABILITY_3", 1518.0),
    ("ACTIVITY_OVERRIDE_ABILITY_4", 1519.0),
    ("ACTIVITY_RUN", 1502.0),
    ("ACTIVITY_SPAWN", 1534.0),
    ("ACTIVITY_TAUNT", 1536.0),
    ("ATTRIBUTE_AGILITY", 1.0),
    ("ATTRIBUTE_INTELLECT", 2.0),
    ("ATTRIBUTE_INVALID", -1.0),
    ("ATTRIBUTE_STRENGTH", 0.0),
    ("BARRACKS_BOT_MELEE", 4.0),
    ("BARRACKS_BOT_RANGED", 5.0),
    ("BARRACKS_MID_MELEE", 2.0),
    ("BARRACKS_MID_RANGED", 3.0),
    ("BARRACKS_TOP_MELEE", 0.0),
    ("BARRACKS_TOP_RANGED", 1.0),
    ("BOT_ACTION_DESIRE_ABSOLUTE", 1.0),
    ("BOT_ACTION_DESIRE_HIGH", 0.75),
    ("BOT_ACTION_DESIRE_LOW", 0.25),
    ("BOT_ACTION_DESIRE_MODERATE", 0.5),
    ("BOT_ACTION_DESIRE_NONE", 0.0),
    ("BOT_ACTION_DESIRE_VERYHIGH", 0.8999999761581421),
    ("BOT_ACTION_DESIRE_VERYLOW", 0.10000000149011612),
    ("BOT_ACTION_TYPE_ATTACK", 4.0),
    ("BOT_ACTION_TYPE_ATTACKMOVE", 5.0),
    ("BOT_ACTION_TYPE_DELAY", 11.0),
    ("BOT_ACTION_TYPE_DROP_ITEM", 9.0),
    ("BOT_ACTION_TYPE_IDLE", 1.0),
    ("BOT_ACTION_TYPE_MOVE_TO", 2.0),
    ("BOT_ACTION_TYPE_MOVE_TO_DIRECTLY", 3.0),
    ("BOT_ACTION_TYPE_NONE", 0.0),
    ("BOT_ACTION_TYPE_PICK_UP_ITEM", 8.0),
    ("BOT_ACTION_TYPE_PICK_UP_RUNE", 7.0),
    ("BOT_ACTION_TYPE_SHRINE", 10.0),
    ("BOT_ACTION_TYPE_USE_ABILITY", 6.0),
    ("BOT_MODE_ASSEMBLE", 14.0),
    ("BOT_MODE_ASSEMBLE_WITH_HUMANS", 15.0),
    ("BOT_MODE_ATTACK", 2.0),
    ("BOT_MODE_BOT_CHALLENGE_ENDGAME", 27.0),
    ("BOT_MODE_COMPANION", 23.0),
    ("BOT_MODE_DEFEND_ALLY", 18.0),
    ("BOT_MODE_DEFEND_TOWER_BOT", 13.0),
    ("BOT_MODE_DEFEND_TOWER_MID", 12.0),
    ("BOT_MODE_DEFEND_TOWER_TOP", 11.0),
    ("BOT_MODE_DESIRE_ABSOLUTE", 1.0),
    ("BOT_MODE_DESIRE_HIGH", 0.75),
    ("BOT_MODE_DESIRE_LOW", 0.25),
    ("BOT_MODE_DESIRE_MODERATE", 0.5),
    ("BOT_MODE_DESIRE_NONE", 0.0),
    ("BOT_MODE_DESIRE_VERYHIGH", 0.8999999761581421),
    ("BOT_MODE_DESIRE_VERYLOW", 0.10000000149011612),
    ("BOT_MODE_DEWARD", 31.0),
    ("BOT_MODE_EVASIVE_MANEUVERS", 19.0),
    ("BOT_MODE_FARM", 17.0),
    ("BOT_MODE_ITEM", 21.0),
    ("BOT_MODE_LANING", 1.0),
    ("BOT_MODE_LOTUS_POOL", 30.0),
    ("BOT_MODE_MINION", 25.0),
    ("BOT_MODE_NONE", 0.0),
    ("BOT_MODE_OUTPOST", 26.0),
    ("BOT_MODE_PUSH_TOWER_BOT", 10.0),
    ("BOT_MODE_PUSH_TOWER_MID", 9.0),
    ("BOT_MODE_PUSH_TOWER_TOP", 8.0),
    ("BOT_MODE_RETREAT", 4.0),
    ("BOT_MODE_ROAM", 3.0),
    ("BOT_MODE_ROSHAN", 20.0),
    ("BOT_MODE_RUNE", 7.0),
    ("BOT_MODE_SECRET_SHOP", 5.0),
    ("BOT_MODE_SIDE_SHOP", 6.0),
    ("BOT_MODE_TEAM_ROAM", 16.0),
    ("BOT_MODE_TUTORIAL_BOSS", 24.0),
    ("BOT_MODE_WARD", 22.0),
    ("BOT_MODE_WATCHER", 28.0),
    ("BOT_MODE_WISDOM_SHRINE", 29.0),
    ("COURIER_ACTION_BURST", 5.0),
    ("COURIER_ACTION_ENEMY_SECRET_SHOP", 7.0),
    ("COURIER_ACTION_RETURN", 0.0),
    ("COURIER_ACTION_RETURN_STASH_ITEMS", 2.0),
    ("COURIER_ACTION_SECRET_SHOP", 1.0),
    ("COURIER_ACTION_SIDE_SHOP", 8.0),
    ("COURIER_ACTION_SIDE_SHOP2", 9.0),
    ("COURIER_ACTION_TAKE_AND_TRANSFER_ITEMS", 6.0),
    ("COURIER_ACTION_TAKE_STASH_ITEMS", 3.0),
    ("COURIER_ACTION_TRANSFER_ITEMS", 4.0),
    ("COURIER_STATE_AT_BASE", 1.0),
    ("COURIER_STATE_AT_SECRET_SHOP", 7.0),
    ("COURIER_STATE_DEAD", 5.0),
    ("COURIER_STATE_DELIVERING_ITEMS", 3.0),
    ("COURIER_STATE_GOING_TO_SECRET_SHOP", 6.0),
    ("COURIER_STATE_IDLE", 0.0),
    ("COURIER_STATE_MOVING", 2.0),
    ("COURIER_STATE_RETURNING_TO_BASE", 4.0),
    ("DAMAGE_TYPE_ALL", 7.0),
    ("DAMAGE_TYPE_HP_REMOVAL", 8.0),
    ("DAMAGE_TYPE_MAGICAL", 2.0),
    ("DAMAGE_TYPE_NONE", 0.0),
    ("DAMAGE_TYPE_PHYSICAL", 1.0),
    ("DAMAGE_TYPE_PURE", 4.0),
    ("DIFFICULTY_EASY", 1.0),
    ("DIFFICULTY_HARD", 3.0),
    ("DIFFICULTY_INVALID", 5.0),
    ("DIFFICULTY_MEDIUM", 2.0),
    ("DIFFICULTY_NPX", 9.0),
    ("DIFFICULTY_PASSIVE", 0.0),
    ("DIFFICULTY_UNFAIR", 4.0),
    ("DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL", 4194304.0),
    ("DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE", 64.0),
    ("GAMEMODE_1V1MID", 21.0),
    ("GAMEMODE_ABILITY_DRAFT", 18.0),
    ("GAMEMODE_ALL_DRAFT", 22.0),
    ("GAMEMODE_AP", 1.0),
    ("GAMEMODE_AR", 5.0),
    ("GAMEMODE_ARDM", 20.0),
    ("GAMEMODE_CD", 16.0),
    ("GAMEMODE_CM", 2.0),
    ("GAMEMODE_MO", 11.0),
    ("GAMEMODE_MUTATION", 24.0),
    ("GAMEMODE_NONE", 0.0),
    ("GAMEMODE_POOL1", 13.0),
    ("GAMEMODE_RD", 3.0),
    ("GAMEMODE_REVERSE_CM", 8.0),
    ("GAMEMODE_SD", 4.0),
    ("GAMEMODE_TURBO", 23.0),
    ("GAME_STATE_CUSTOM_GAME_SETUP", 9.0),
    ("GAME_STATE_DISCONNECT", 7.0),
    ("GAME_STATE_GAME_IN_PROGRESS", 5.0),
    ("GAME_STATE_HERO_SELECTION", 2.0),
    ("GAME_STATE_INIT", 0.0),
    ("GAME_STATE_LAST", 13.0),
    ("GAME_STATE_PLAYER_DRAFT", 12.0),
    ("GAME_STATE_POST_GAME", 6.0),
    ("GAME_STATE_PRE_GAME", 4.0),
    ("GAME_STATE_STRATEGY_TIME", 3.0),
    ("GAME_STATE_TEAM_SHOWCASE", 8.0),
    ("GAME_STATE_WAIT_FOR_MAP_TO_LOAD", 10.0),
    ("GAME_STATE_WAIT_FOR_PLAYERS_TO_LOAD", 1.0),
    ("GLYPH_COOLDOWN", 360.0),
    ("HEROPICK_STATE_ALL_DRAFT_SELECT", 57.0),
    ("HEROPICK_STATE_AP_SELECT", 1.0),
    ("HEROPICK_STATE_AR_SELECT", 32.0),
    ("HEROPICK_STATE_BD_SELECT", 54.0),
    ("HEROPICK_STATE_CD_BAN1", 37.0),
    ("HEROPICK_STATE_CD_BAN2", 38.0),
    ("HEROPICK_STATE_CD_BAN3", 39.0),
    ("HEROPICK_STATE_CD_BAN4", 40.0),
    ("HEROPICK_STATE_CD_BAN5", 41.0),
    ("HEROPICK_STATE_CD_BAN6", 42.0),
    ("HEROPICK_STATE_CD_CAPTAINPICK", 36.0),
    ("HEROPICK_STATE_CD_INTRO", 35.0),
    ("HEROPICK_STATE_CD_PICK", 53.0),
    ("HEROPICK_STATE_CD_SELECT1", 43.0),
    ("HEROPICK_STATE_CD_SELECT10", 52.0),
    ("HEROPICK_STATE_CD_SELECT2", 44.0),
    ("HEROPICK_STATE_CD_SELECT3", 45.0),
    ("HEROPICK_STATE_CD_SELECT4", 46.0),
    ("HEROPICK_STATE_CD_SELECT5", 47.0),
    ("HEROPICK_STATE_CD_SELECT6", 48.0),
    ("HEROPICK_STATE_CD_SELECT7", 49.0),
    ("HEROPICK_STATE_CD_SELECT8", 50.0),
    ("HEROPICK_STATE_CD_SELECT9", 51.0),
    ("HEROPICK_STATE_CM_BAN1", 7.0),
    ("HEROPICK_STATE_CM_BAN10", 16.0),
    ("HEROPICK_STATE_CM_BAN11", 17.0),
    ("HEROPICK_STATE_CM_BAN12", 18.0),
    ("HEROPICK_STATE_CM_BAN13", 19.0),
    ("HEROPICK_STATE_CM_BAN14", 20.0),
    ("HEROPICK_STATE_CM_BAN2", 8.0),
    ("HEROPICK_STATE_CM_BAN3", 9.0),
    ("HEROPICK_STATE_CM_BAN4", 10.0),
    ("HEROPICK_STATE_CM_BAN5", 11.0),
    ("HEROPICK_STATE_CM_BAN6", 12.0),
    ("HEROPICK_STATE_CM_BAN7", 13.0),
    ("HEROPICK_STATE_CM_BAN8", 14.0),
    ("HEROPICK_STATE_CM_BAN9", 15.0),
    ("HEROPICK_STATE_CM_CAPTAINPICK", 6.0),
    ("HEROPICK_STATE_CM_INTRO", 5.0),
    ("HEROPICK_STATE_CM_PICK", 31.0),
    ("HEROPICK_STATE_CM_SELECT1", 21.0),
    ("HEROPICK_STATE_CM_SELECT10", 30.0),
    ("HEROPICK_STATE_CM_SELECT2", 22.0),
    ("HEROPICK_STATE_CM_SELECT3", 23.0),
    ("HEROPICK_STATE_CM_SELECT4", 24.0),
    ("HEROPICK_STATE_CM_SELECT5", 25.0),
    ("HEROPICK_STATE_CM_SELECT6", 26.0),
    ("HEROPICK_STATE_CM_SELECT7", 27.0),
    ("HEROPICK_STATE_CM_SELECT8", 28.0),
    ("HEROPICK_STATE_CM_SELECT9", 29.0),
    ("HEROPICK_STATE_CUSTOM_PICK_RULES", 60.0),
    ("HEROPICK_STATE_FH_SELECT", 34.0),
    ("HEROPICK_STATE_MO_SELECT", 33.0),
    ("HEROPICK_STATE_NONE", 0.0),
    ("HEROPICK_STATE_SCENARIO_PICK", 61.0),
    ("HEROPICK_STATE_SD_SELECT", 2.0),
    ("HEROPICK_STATE_SELECT_PENALTY", 59.0),
    ("HERO_PICK_STATE_ABILITY_DRAFT_SELECT", 55.0),
    ("HERO_PICK_STATE_ARDM_SELECT", 56.0),
    ("ITEM_SLOT_TYPE_BACKPACK", 1.0),
    ("ITEM_SLOT_TYPE_INVALID", -1.0),
    ("ITEM_SLOT_TYPE_MAIN", 0.0),
    ("ITEM_SLOT_TYPE_STASH", 2.0),
    ("LANE_BOT", 3.0),
    ("LANE_MID", 2.0),
    ("LANE_NONE", 0.0),
    ("LANE_TOP", 1.0),
    ("PURCHASE_ITEM_DISALLOWED_ITEM", 78.0),
    ("PURCHASE_ITEM_INSUFFICIENT_GOLD", 63.0),
    ("PURCHASE_ITEM_INVALID_ITEM_NAME", 33.0),
    ("PURCHASE_ITEM_NOT_AT_HOME_SHOP", 67.0),
    ("PURCHASE_ITEM_NOT_AT_SECRET_SHOP", 62.0),
    ("PURCHASE_ITEM_NOT_AT_SIDE_SHOP", 66.0),
    ("PURCHASE_ITEM_OUT_OF_STOCK", 82.0),
    ("PURCHASE_ITEM_SUCCESS", -1.0),
    ("RUNE_ARCANE", 6.0),
    ("RUNE_BOUNTY", 5.0),
    ("RUNE_BOUNTY_1", 2.0),
    ("RUNE_BOUNTY_2", 3.0),
    ("RUNE_BOUNTY_3", 4.0),
    ("RUNE_BOUNTY_4", 5.0),
    ("RUNE_DOUBLEDAMAGE", 0.0),
    ("RUNE_HASTE", 1.0),
    ("RUNE_ILLUSION", 2.0),
    ("RUNE_INVALID", -1.0),
    ("RUNE_INVISIBILITY", 3.0),
    ("RUNE_POWERUP_1", 0.0),
    ("RUNE_POWERUP_2", 1.0),
    ("RUNE_REGENERATION", 4.0),
    ("RUNE_SHIELD", 9.0),
    ("RUNE_STATUS_AVAILABLE", 1.0),
    ("RUNE_STATUS_MISSING", 2.0),
    ("RUNE_STATUS_UNKNOWN", 0.0),
    ("RUNE_WATER", 7.0),
    ("RUNE_XP", 8.0),
    ("SHOP_HOME", 0.0),
    ("SHOP_SECRET", 2.0),
    ("SHOP_SECRET2", 5.0),
    ("SHOP_SIDE", 1.0),
    ("SHOP_SIDE2", 4.0),
    ("SHRINE_BASE_1", 0.0),
    ("SHRINE_BASE_2", 1.0),
    ("SHRINE_BASE_3", 2.0),
    ("SHRINE_JUNGLE_1", 3.0),
    ("SHRINE_JUNGLE_2", 4.0),
    ("TEAM_DIRE", 3.0),
    ("TEAM_NEUTRAL", 4.0),
    ("TEAM_NONE", 5.0),
    ("TEAM_RADIANT", 2.0),
    ("TOWER_BASE_1", 9.0),
    ("TOWER_BASE_2", 10.0),
    ("TOWER_BOT_1", 6.0),
    ("TOWER_BOT_2", 7.0),
    ("TOWER_BOT_3", 8.0),
    ("TOWER_MID_1", 3.0),
    ("TOWER_MID_2", 4.0),
    ("TOWER_MID_3", 5.0),
    ("TOWER_TOP_1", 0.0),
    ("TOWER_TOP_2", 1.0),
    ("TOWER_TOP_3", 2.0),
    ("UNIT_LIST_ALL", 0.0),
    ("UNIT_LIST_ALLIED_BUILDINGS", 5.0),
    ("UNIT_LIST_ALLIED_CREEPS", 3.0),
    ("UNIT_LIST_ALLIED_HEROES", 2.0),
    ("UNIT_LIST_ALLIED_OTHER", 6.0),
    ("UNIT_LIST_ALLIED_WARDS", 4.0),
    ("UNIT_LIST_ALLIES", 1.0),
    ("UNIT_LIST_ENEMIES", 7.0),
    ("UNIT_LIST_ENEMY_BUILDINGS", 11.0),
    ("UNIT_LIST_ENEMY_CREEPS", 9.0),
    ("UNIT_LIST_ENEMY_HEROES", 8.0),
    ("UNIT_LIST_ENEMY_OTHER", 12.0),
    ("UNIT_LIST_ENEMY_WARDS", 10.0),
    ("UNIT_LIST_NEUTRAL_CREEPS", 13.0),
    ("UNIT_LIST_THINKERS", 14.0),
];

pub const WORKSHOP_CONSTANTS: &[(&str, f64)] = &[("ATTRIBUTE_ALL", 3.0), ("ATTRIBUTE_MAX", 4.0)];

#[allow(
    dead_code,
    reason = "consumed by build.rs under feature `aot` and verified by unit tests"
)]
pub const HOST_FUNCTIONS: &[&str] = &[
    "AddAvoidanceZone",
    "AddConditionalAvoidanceZone",
    "CMBanHero",
    "CMPickHero",
    "Clamp",
    "DebugDrawCircle",
    "DebugDrawLine",
    "DebugDrawText",
    "DebugPause",
    "DebuggerBreak",
    "DotaTime",
    "GameTime",
    "GeneratePath",
    "GetAllTrees",
    "GetAmountAlongLane",
    "GetAncient",
    "GetAvoidanceZones",
    "GetBarracks",
    "GetBot",
    "GetBotAbilityByHandle",
    "GetBotByHandle",
    "GetCMCaptain",
    "GetCMPhaseTimeRemaining",
    "GetCourier",
    "GetCourierForPlayer",
    "GetCourierState",
    "GetDefendLaneDesire",
    "GetDroppedItemList",
    "GetFarmLaneDesire",
    "GetGameMode",
    "GetGameState",
    "GetGameStateTimeRemaining",
    "GetGlyphCooldown",
    "GetHeightLevel",
    "GetHeroAssists",
    "GetHeroDeaths",
    "GetHeroKills",
    "GetHeroLastSeenInfo",
    "GetHeroLevel",
    "GetHeroPickState",
    "GetIncomingTeleports",
    "GetItemComponents",
    "GetItemCost",
    "GetItemStockCount",
    "GetLaneFrontAmount",
    "GetLaneFrontLocation",
    "GetLinearProjectileByHandle",
    "GetLinearProjectiles",
    "GetLocationAlongLane",
    "GetNeutralSpawners",
    "GetNumCouriers",
    "GetOpposingTeam",
    "GetOutpost",
    "GetPushLaneDesire",
    "GetRoamDesire",
    "GetRoamTarget",
    "GetRoshanDesire",
    "GetRoshanKillTime",
    "GetRuneSpawnLocation",
    "GetRuneStatus",
    "GetRuneTimeSinceSeen",
    "GetRuneType",
    "GetSelectedHeroName",
    "GetShopLocation",
    "GetShrine",
    "GetShrineCooldown",
    "GetTeam",
    "GetTeamForPlayer",
    "GetTeamMember",
    "GetTeamPlayers",
    "GetTimeOfDay",
    "GetTower",
    "GetTowerAttackTarget",
    "GetTreeLocation",
    "GetUnitList",
    "GetUnitPotentialValue",
    "GetUnitToLocationDistance",
    "GetUnitToLocationDistanceSqr",
    "GetUnitToUnitDistance",
    "GetUnitToUnitDistanceSqr",
    "GetWorldBounds",
    "InstallCastCallback",
    "InstallChatCallback",
    "InstallCourierDeathCallback",
    "InstallDamageCallback",
    "InstallRoshanDeathCallback",
    "IsCMBannedHero",
    "IsCMPickedHero",
    "IsCourierAvailable",
    "IsFlyingCourier",
    "IsHeroAlive",
    "IsInCMBanPhase",
    "IsInCMPickPhase",
    "IsItemPurchasedFromSecretShop",
    "IsItemPurchasedFromSideShop",
    "IsLocationPassable",
    "IsLocationVisible",
    "IsPlayerBot",
    "IsPlayerInHeroSelectionControl",
    "IsRadiusVisible",
    "IsShrineHealing",
    "IsTeamPlayer",
    "Max",
    "Min",
    "Msg",
    "PointToLineDistance",
    "QAngle",
    "RandomFloatWrapper",
    "RandomInt",
    "RandomVector",
    "RealTime",
    "RemapValClamped",
    "RemoveAvoidanceZone",
    "RollPercentage",
    "Script_RandomFloat",
    "Script_RemapVal",
    "SelectHero",
    "SetCMCaptain",
    "Vector",
    "Warning",
    "printstack",
];

#[allow(
    dead_code,
    reason = "consumed by build.rs under feature `aot` for Host::takes"
)]
pub const HOST_TAKES: &[&str] = &[
    "Think",
    "MinionThink",
    "ItemPurchaseThink",
    "AbilityUsageThink",
    "ItemUsageThink",
    "CourierUsageThink",
    "BuybackUsageThink",
    "AbilityLevelUpThink",
    "GetDesire",
    "OnStart",
    "OnEnd",
    "TeamThink",
    "UpdateLaneAssignments",
    "UpdatePushLaneDesires",
    "UpdateDefendLaneDesires",
    "UpdateFarmLaneDesires",
    "UpdateRoamDesire",
    "UpdateRoshanDesire",
    "UpdateHeroSelection",
    "UpdateMinionInfo",
];

#[allow(
    dead_code,
    reason = "shared between build.rs and runtime pack fingerprint lookup under feature `aot`"
)]
pub const PACK_FINGERPRINT_DOMAIN: &[u8] = b"dotaoss-lua-aot-pack/v1\n";

#[allow(
    dead_code,
    reason = "shared between build.rs and tests for per-script own_globals classification"
)]
pub fn is_script_entry(key: &str) -> bool {
    let Some(stem) = key.strip_prefix("bots/") else {
        return false;
    };
    if stem.contains('/') {
        return false;
    }
    stem == "hero_selection"
        || stem == "team_desires"
        || stem.starts_with("bot_")
        || stem.starts_with("ability_item_usage_")
        || stem.starts_with("item_purchase_")
        || stem.starts_with("mode_")
        || stem.starts_with("minion_")
}

#[cfg(feature = "aot")]
pub fn fingerprint_sources<'a>(entries: impl Iterator<Item = (&'a str, &'a [u8])>) -> [u8; 32] {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(PACK_FINGERPRINT_DOMAIN);
    let mut count = 0u64;
    for (key, bytes) in entries {
        hasher.update((key.len() as u64).to_le_bytes());
        hasher.update(key.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
        count += 1;
    }
    hasher.update(count.to_le_bytes());
    hasher.finalize().into()
}

/// Built-in compiled test pack fixture shared between `build.rs` and `#[cfg(test)]` parity tests.
#[allow(
    dead_code,
    reason = "shared between build.rs and AOT parity unit tests under feature `aot`"
)]
pub const BUILTIN_FIXTURE_SOURCES: &[(&str, &[u8])] = &[
    (
        "bots/bot_generic",
        br#"
local helper = require(GetScriptDirectory() .. "/lib/helper")
local step = 0
function Think()
    step = step + 1
    local bot = GetBot()
    local pos = helper.next_point(bot, step)
    bot:Action_MoveToLocation(pos)
end
"#,
    ),
    (
        "bots/lib/helper",
        br#"
local M = {}
function M.next_point(bot, step)
    local sum = 0
    for i = 1, 20 do
        sum = sum + i * step
    end
    local sign = (GetTeam() == TEAM_RADIANT) and 1 or -1
    local mode = (ATTRIBUTE_ALL == 3 and debug == nil and utf8 == nil) and 0 or 57
    local base = bot:GetLocation()
    local dx = sign * ((sum + BOT_MODE_LANING + mode) % 400)
    local dy = sign * ((sum * 3) % 300)
    return Vector(base.x + dx, base.y + dy, 0)
end
return M
"#,
    ),
];

/// Built-in compiled test fixture exercising non-tail recursion with 60 table-valued locals kept
/// live across each recursive call in a `require`d module invoked under `pcall`.
#[allow(
    dead_code,
    reason = "shared between build.rs and AOT stack-guard regression tests under feature `aot`"
)]
pub const STACK_OVERFLOW_FIXTURE_SOURCES: &[(&str, &[u8])] = &[
    (
        "bots/bot_generic",
        br#"
local deep = require(GetScriptDirectory() .. "/lib/deep_recurse")
local ticks = 0
function Think()
    ticks = ticks + 1
    local ok, err = pcall(deep.recurse)
    assert(not ok, "expected catchable stack overflow")
    assert(tostring(err):find("stack overflow", 1, true) ~= nil, "unexpected error: " .. tostring(err))
    GetBot():Action_MoveToLocation(Vector(ticks * 100, 0, 0))
end
"#,
    ),
    (
        "bots/lib/deep_recurse",
        br#"
local M = {}
local function depth(n, s)
    if n == 0 then return 0 end
    local a0 = s[1] or {}
    local a1 = s[2] or {}
    local a2 = s[3] or {}
    local a3 = s[4] or {}
    local a4 = s[5] or {}
    local a5 = s[6] or {}
    local a6 = s[7] or {}
    local a7 = s[1] or {}
    local a8 = s[2] or {}
    local a9 = s[3] or {}
    local a10 = s[4] or {}
    local a11 = s[5] or {}
    local a12 = s[6] or {}
    local a13 = s[7] or {}
    local a14 = s[1] or {}
    local a15 = s[2] or {}
    local a16 = s[3] or {}
    local a17 = s[4] or {}
    local a18 = s[5] or {}
    local a19 = s[6] or {}
    local a20 = s[7] or {}
    local a21 = s[1] or {}
    local a22 = s[2] or {}
    local a23 = s[3] or {}
    local a24 = s[4] or {}
    local a25 = s[5] or {}
    local a26 = s[6] or {}
    local a27 = s[7] or {}
    local a28 = s[1] or {}
    local a29 = s[2] or {}
    local a30 = s[3] or {}
    local a31 = s[4] or {}
    local a32 = s[5] or {}
    local a33 = s[6] or {}
    local a34 = s[7] or {}
    local a35 = s[1] or {}
    local a36 = s[2] or {}
    local a37 = s[3] or {}
    local a38 = s[4] or {}
    local a39 = s[5] or {}
    local a40 = s[6] or {}
    local a41 = s[7] or {}
    local a42 = s[1] or {}
    local a43 = s[2] or {}
    local a44 = s[3] or {}
    local a45 = s[4] or {}
    local a46 = s[5] or {}
    local a47 = s[6] or {}
    local a48 = s[7] or {}
    local a49 = s[1] or {}
    local a50 = s[2] or {}
    local a51 = s[3] or {}
    local a52 = s[4] or {}
    local a53 = s[5] or {}
    local a54 = s[6] or {}
    local a55 = s[7] or {}
    local a56 = s[1] or {}
    local a57 = s[2] or {}
    local a58 = s[3] or {}
    local a59 = s[4] or {}
    local r = depth(n - 1, s)
    local x = {a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19, a20, a21, a22, a23, a24, a25, a26, a27, a28, a29, a30, a31, a32, a33, a34, a35, a36, a37, a38, a39, a40, a41, a42, a43, a44, a45, a46, a47, a48, a49, a50, a51, a52, a53, a54, a55, a56, a57, a58, a59}
    return r + #x
end
function M.recurse()
    return depth(1000000, { {}, 2, "three", 4.5, true, {}, 7 })
end
return M
"#,
    ),
];

/// Built-in compiled test fixture capturing 90 outer locals (> 60, <= 120) to verify runtime
/// `function_upvalues` parity between compiled AOT and the interpreter.
#[allow(
    dead_code,
    reason = "shared between build.rs and AOT limit-parity tests under feature `aot`"
)]
pub const UPVALUE_LIMIT_FIXTURE_SOURCES: &[(&str, &[u8])] = &[(
    "bots/bot_generic",
    br#"
local u01=1  local u02=2  local u03=3  local u04=4  local u05=5  local u06=6  local u07=7  local u08=8  local u09=9  local u10=10
local u11=11 local u12=12 local u13=13 local u14=14 local u15=15 local u16=16 local u17=17 local u18=18 local u19=19 local u20=20
local u21=21 local u22=22 local u23=23 local u24=24 local u25=25 local u26=26 local u27=27 local u28=28 local u29=29 local u30=30
local u31=31 local u32=32 local u33=33 local u34=34 local u35=35 local u36=36 local u37=37 local u38=38 local u39=39 local u40=40
local u41=41 local u42=42 local u43=43 local u44=44 local u45=45 local u46=46 local u47=47 local u48=48 local u49=49 local u50=50
local u51=51 local u52=52 local u53=53 local u54=54 local u55=55 local u56=56 local u57=57 local u58=58 local u59=59 local u60=60
local u61=61 local u62=62 local u63=63 local u64=64 local u65=65 local u66=66 local u67=67 local u68=68 local u69=69 local u70=70
local u71=71 local u72=72 local u73=73 local u74=74 local u75=75 local u76=76 local u77=77 local u78=78 local u79=79 local u80=80
local u81=81 local u82=82 local u83=83 local u84=84 local u85=85 local u86=86 local u87=87 local u88=88 local u89=89 local u90=90
function Think()
    local a = u01+u02+u03+u04+u05+u06+u07+u08+u09+u10+u11+u12+u13+u14+u15
    local b = u16+u17+u18+u19+u20+u21+u22+u23+u24+u25+u26+u27+u28+u29+u30
    local c = u31+u32+u33+u34+u35+u36+u37+u38+u39+u40+u41+u42+u43+u44+u45
    local d = u46+u47+u48+u49+u50+u51+u52+u53+u54+u55+u56+u57+u58+u59+u60
    local e = u61+u62+u63+u64+u65+u66+u67+u68+u69+u70+u71+u72+u73+u74+u75
    local f = u76+u77+u78+u79+u80+u81+u82+u83+u84+u85+u86+u87+u88+u89+u90
    GetBot():Action_MoveToLocation(Vector(a + b + c + d + e + f, 0, 0))
end
"#,
)];
