//! Centralized Dota 7.42a (build 7029) binary-only engine constants that do not live in any VPK
//! KeyValues or vdata file.
//!
//! Every constant here carries an honest provenance tag:
//! - `ORACLE-VERIFIED`: exact value directly measured against live headless Dota 2 build 7029
//!   (`vscript_oracle`).
//! - `PATCH-NOTE-PINNED`: pinned verbatim against exact build 7029 `patchnotes_english.txt` rows
//!   in `tools/import_items` (`engine_constants_patch_notes_match_7029` install tripwire test).
//! - `MODELLED`: C++ game-rule or AI constant bounded by live build 7029 probes or documented
//!   7.42a rules where the exact binary value is not directly exposed in VPK KV.
//!
//! Constants that exist in VPK scripts MUST be imported through `tools/import_items` or
//! `tools/import_map`, never placed here.

/// Roshan kill gold awarded to every hero on the killing team (Dota 7.42a build 7029;
/// `npc_dota_roshan` in `npc_units.txt` carries only the killer's gold range).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Global_Mechanics_21`
pub const ROSHAN_TEAM_GOLD: i32 = 125;

/// Roshan effective base attack speed (Dota 7.42a build 7029; `npc_dota_roshan` omits
/// `BaseAttackSpeed` while live Roshan attacks with `GetAttackSpeed(true) == 2.0`,
/// `GetSecondsPerAttack(true) == 1.0` at `AttackRate == 2.0`).
// ORACLE-VERIFIED: build 7029 vscript_oracle (MAP_ROSHAN as=2.0, spa=1.0, ap=0.6)
pub const ROSHAN_BASE_ATTACK_SPEED: i32 = 200;

/// Roshan respawn window reduction per fall, in seconds (Dota 7.42a build 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_12`
pub const ROSHAN_RESPAWN_DECAY_SECONDS: u32 = 60;

/// Minimum lower bound of Roshan's respawn window after decay, in seconds (Dota 7.42a build 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_12`
pub const ROSHAN_BASE_FLOOR_SECONDS: u32 = 300;

/// Clock time in seconds (`30:00`) where the legacy 30-minute melee wave growth step is omitted
/// (Dota 7.42a build 7029; melee creeps grow at 15:00 and 45:00).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_2`
pub const OMITTED_MELEE_GROWTH_SECONDS: u32 = 1800;

/// Clock time in seconds (`35:00`) when lane waves gain a second ranged creep (Dota 7.42a build
/// 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_4`
pub const RANGED_GROWTH_SECONDS: u32 = 2100;

/// Clock time in seconds (`30:00`) from which every wave carries a flagbearer creep (Dota 7.42a
/// build 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_3`
pub const FLAG_EVERY_WAVE_SECONDS: u32 = 1800;

/// Siege creep spawn schedule `(from_seconds, interval_seconds, count)` (Dota 7.42a build 7029):
/// 0:00–30:00 every 5 min (1 siege), 30:00–60:00 every 2.5 min (1 siege), 60:00+ every 2.5 min
/// (2 siege creeps).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_{11,12,13}`
pub const SIEGE_SCHEDULE: [(u32, u32, u32); 3] = [(0, 300, 1), (1800, 150, 1), (3600, 150, 2)];

/// Ordinary illusion Item Potency in basis points (`20%` = `2000` bp, Dota 7.42a build 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Global_Mechanics_54`
pub const ILLUSION_POTENCY_BP: u16 = 2000;

/// Illusion Rune Item Potency in basis points (`40%` = `4000` bp, Dota 7.42a build 7029).
// PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_20`
pub const ILLUSION_RUNE_POTENCY_BP: u16 = 4000;

/// Unified `DOTA_HULL_SIZE_*` `(padded_collision, bound)` radii (`scripts/nav_hulls.vdata_c` ships
/// an empty `CNavHullVData` stub in build 7029; radii live in engine C++).
/// Every pair below is measured via live build 7029 `GetPaddedCollisionRadius()` / `GetHullRadius()`.
// ORACLE-VERIFIED: build 7029 vscript_oracle (wk skeleton / bex cosmic horror / undying zombie)
pub const HULL_SMALLEST: (i32, i32) = (4, 2);
// ORACLE-VERIFIED: build 7029 vscript_oracle (ranged creep / wards / brewlings / imp / spiderling / nimbus)
pub const HULL_SMALL: (i32, i32) = (18, 8);
// ORACLE-VERIFIED: build 7029 vscript_oracle (melee creep / treant / banner / ice spire / tombstone / anchor)
pub const HULL_REGULAR: (i32, i32) = (36, 16);
// ORACLE-VERIFIED: build 7029 vscript_oracle (siege creep / witch doctor death ward)
pub const HULL_SIEGE: (i32, i32) = (40, 16);
// ORACLE-VERIFIED: build 7029 vscript_oracle (heroes / spirit bear / golem / turret / mad barrel / psionic trap / homing missile)
pub const HULL_HERO: (i32, i32) = (27, 24);
// ORACLE-VERIFIED: build 7029 vscript_oracle (power cog / furion tree fey / ringmaster wheel)
pub const HULL_HUGE: (i32, i32) = (80, 80);
// ORACLE-VERIFIED: build 7029 vscript_oracle (base filler building)
pub const HULL_FILLER: (i32, i32) = (112, 96);
// ORACLE-VERIFIED: build 7029 vscript_oracle (lane towers)
pub const HULL_TOWER: (i32, i32) = (144, 144);
// ORACLE-VERIFIED: build 7029 vscript_oracle (melee / ranged barracks)
pub const HULL_BARRACKS: (i32, i32) = (160, 144);

/// Book of the Dead (`item_demonicon`) `modifier_demonicon_bonus` flat damage approximation added
/// on top of `npc_dota_necronomicon_warrior_3` base `70..85` (avg `77.5`) to match live 7029
/// `GetAverageTrueAttackDamage(nil) == 134.0` (`+56.5`, matching 0-armor hero hits `94..107` under
/// `0.75x` irresolute scaling within `1` dmg).
// MODELLED: build 7029 vscript_oracle `DEMON_MOD`/`DEMON_HIT` (avg 134.0 over 70..85 base)
pub const DEMONICON_WARRIOR_BONUS_DAMAGE: i32 = 57;

/// Book of the Dead (`item_demonicon`) `modifier_demonicon_bonus` flat damage approximation added
/// on top of `npc_dota_necronomicon_archer_3` base `70..80` (avg `75.0`) to match live 7029
/// `GetAverageTrueAttackDamage(nil) == 131.0` (`+56.0`, matching 0-armor hero hits `63..70` under
/// `0.50x` piercing scaling).
// MODELLED: build 7029 vscript_oracle `DEMON_MOD`/`DEMON_HIT` (avg 131.0 over 70..80 base)
pub const DEMONICON_ARCHER_BONUS_DAMAGE: i32 = 56;

/// Observer Ward kill base XP at 0:00 (binary-enforced; `npc_dota_observer_wards.BountyXP`
/// retains a stale `100` in `npc_units.txt` while live `GetDeathXP()` is `70`).
// ORACLE-VERIFIED: build 7029 vscript_oracle (npc_dota_observer_wards gold=100 xp=70)
pub const OBSERVER_WARD_BASE_XP: i32 = 70;

/// Observer Ward kill gold growth per elapsed match minute (`100 + floor(4 * min)`).
// MODELLED: Liquipedia *Observer Ward* / Dota 7.42a C++ ward bounty scaling (absent from VPK KV)
pub const OBSERVER_WARD_GOLD_PER_MIN: i32 = 4;

/// Observer Ward kill XP growth per elapsed match minute (`70 + floor(8 * min)`).
// MODELLED: Liquipedia *Observer Ward* / Dota 7.42a C++ ward bounty scaling (absent from VPK KV)
pub const OBSERVER_WARD_XP_PER_MIN: i32 = 8;

/// Warlock Minor Imp active hero-chase search radius (`npc_dota_warlock_minor_imp` sets
/// `AttackAcquisitionRange = 500`, while live build 7029 probes observed imps actively chasing
/// visible heroes at `800u`, `950u`, `1150u`, `1180u`, and `1280u`, and stopping by `1400u`).
// MODELLED: bounded by build 7029 vscript_oracle `IMP_LIVE`/`IMP_END`/`IMP_B` (chases <=1280u, idle at 1400u)
pub const WARLOCK_IMP_CHASE_RADIUS: i32 = 1200;

/// Wraith King Bone Guard skeleton (`modifier_skeleton_king_bone_guard_summon`) active
/// visible-enemy seek radius (`npc_dota_wraith_king_skeleton_warrior` sets
/// `AttackAcquisitionRange = 300`, while live build 7029 probes observed Bone Guard skeletons
/// chasing visible enemies at `550u`, `700u`, `1200u`, and `2500u` — the farthest distance tested,
/// with no finite cap observed; idle lane-pushing without a visible target is unmodelled).
// MODELLED: build 7029 vscript_oracle `WKAI`/`WKRNG`/`WKCAP` (2500u = farthest visible distance tested)
pub const BONE_GUARD_SKELETON_SEEK_RADIUS: i32 = 2500;

/// World units of both hulls an attacker walking in on its target walks through before it strikes:
/// heroes and creeps stop their attack range apart centre to centre, and a tower is struck from
/// this far inside the reach to its edge.
// ORACLE-VERIFIED: heroes, lane creeps and towers walked in on, build 7029
pub const ATTACK_APPROACH_INSET: i32 = 60;
