//! Centralized Dota 7.42a (build 7029) binary-only engine constants that do not live in any VPK
//! KeyValues or vdata file.
//!
//! Every constant here is declared through [`crate::measured!`] with a verified live scenario
//! or parity test path (`live = "..."`), plus its build 7029 provenance tag:
//! - `ORACLE-VERIFIED`: exact value directly measured against live headless Dota 2 build 7029.
//! - `PATCH-NOTE-PINNED`: pinned verbatim against exact build 7029 `patchnotes_english.txt` rows
//!   in `tools/import_items`.
//! - `MODELLED`: C++ game-rule or AI constant bounded by live build 7029 probes or documented
//!   7.42a rules where the exact binary value is not directly exposed in VPK KV.
//!
//! Constants that exist in VPK scripts MUST be imported through `tools/import_items` or
//! `tools/import_map`, never placed here.

use crate::measured;

measured! {
    /// Roshan kill gold awarded to every hero on the killing team (Dota 7.42a build 7029;
    /// `npc_dota_roshan` in `npc_units.txt` carries only the killer's gold range).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Global_Mechanics_21`
    pub ROSHAN_TEAM_GOLD: i32 = 125,
    live = "crates/dotaoss_scenarios/tests/objectives/roshan.rs",
}

measured! {
    /// Roshan effective base attack speed (Dota 7.42a build 7029; `npc_dota_roshan` omits
    /// `BaseAttackSpeed` while live Roshan attacks with `GetAttackSpeed(true) == 2.0`,
    /// `GetSecondsPerAttack(true) == 1.0` at `AttackRate == 2.0`).
    // ORACLE-VERIFIED: build 7029 vscript_oracle (MAP_ROSHAN as=2.0, spa=1.0, ap=0.6)
    pub ROSHAN_BASE_ATTACK_SPEED: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/objectives/roshan.rs",
}

measured! {
    /// Roshan respawn window reduction per fall, in seconds (Dota 7.42a build 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_12`
    pub ROSHAN_RESPAWN_DECAY_SECONDS: u32 = 60,
    live = "crates/dotaoss_scenarios/tests/objectives/roshan.rs",
}

measured! {
    /// Minimum lower bound of Roshan's respawn window after decay, in seconds (Dota 7.42a build 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_12`
    pub ROSHAN_BASE_FLOOR_SECONDS: u32 = 300,
    live = "crates/dotaoss_scenarios/tests/objectives/roshan.rs",
}

measured! {
    /// Clock time in seconds (`30:00`) where the legacy 30-minute melee wave growth step is omitted
    /// (Dota 7.42a build 7029; melee creeps grow at 15:00 and 45:00).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_2`
    pub OMITTED_MELEE_GROWTH_SECONDS: u32 = 1800,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Clock time in seconds (`35:00`) when lane waves gain a second ranged creep (Dota 7.42a build
    /// 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_4`
    pub RANGED_GROWTH_SECONDS: u32 = 2100,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Clock time in seconds (`30:00`) from which every wave carries a flagbearer creep (Dota 7.42a
    /// build 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_3`
    pub FLAG_EVERY_WAVE_SECONDS: u32 = 1800,
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Siege creep spawn schedule `(from_seconds, interval_seconds, count)` (Dota 7.42a build 7029):
    /// 0:00-30:00 every 5 min (1 siege), 30:00-60:00 every 2.5 min (1 siege), 60:00+ every 2.5 min
    /// (2 siege creeps).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_{11,12,13}`
    pub SIEGE_SCHEDULE: [(u32, u32, u32); 3] = [(0, 300, 1), (1800, 150, 1), (3600, 150, 2)],
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Ordinary illusion Item Potency in basis points (`20%` = `2000` bp, Dota 7.42a build 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Global_Mechanics_54`
    pub ILLUSION_POTENCY_BP: u16 = 2000,
    live = "crates/dotaoss_scenarios/tests/combat/illusions_and_aggro.rs",
}

measured! {
    /// Illusion Rune Item Potency in basis points (`40%` = `4000` bp, Dota 7.42a build 7029).
    // PATCH-NOTE-PINNED: build 7029 `DOTA_Patch_7_42_General_Map_Objectives_20`
    pub ILLUSION_RUNE_POTENCY_BP: u16 = 4000,
    live = "crates/dotaoss_scenarios/tests/objectives/runes.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_SMALLEST` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (wk skeleton / bex cosmic horror / undying zombie)
    pub HULL_SMALLEST: (i32, i32) = (4, 2),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_SMALL` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (ranged creep / wards / brewlings / imp / spiderling / nimbus)
    pub HULL_SMALL: (i32, i32) = (18, 8),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_REGULAR` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (melee creep / treant / banner / ice spire / tombstone / anchor)
    pub HULL_REGULAR: (i32, i32) = (36, 16),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_SIEGE` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (siege creep / witch doctor death ward)
    pub HULL_SIEGE: (i32, i32) = (40, 16),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_HERO` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (heroes / spirit bear / golem / turret / mad barrel / psionic trap / homing missile)
    pub HULL_HERO: (i32, i32) = (27, 24),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_HUGE` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (power cog / furion tree fey / ringmaster wheel)
    pub HULL_HUGE: (i32, i32) = (80, 80),
    live = "crates/dotaoss_scenarios/tests/movement/pathfinding.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_FILLER` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (base filler building)
    pub HULL_FILLER: (i32, i32) = (112, 96),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_TOWER` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (lane towers)
    pub HULL_TOWER: (i32, i32) = (144, 144),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

measured! {
    /// `DOTA_HULL_SIZE_BARRACKS` `(padded_collision, bound)` radii measured on build 7029.
    // ORACLE-VERIFIED: build 7029 vscript_oracle (melee / ranged barracks)
    pub HULL_BARRACKS: (i32, i32) = (160, 144),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

measured! {
    /// Book of the Dead (`item_demonicon`) `modifier_demonicon_bonus` flat damage approximation
    /// added on top of `npc_dota_necronomicon_warrior_3` base `70..85`.
    // MODELLED: build 7029 vscript_oracle `DEMON_MOD`/`DEMON_HIT` (avg 134.0 over 70..85 base)
    pub DEMONICON_WARRIOR_BONUS_DAMAGE: i32 = 57,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/demonicon/legacy_non_vscript.rs",
}

measured! {
    /// Book of the Dead (`item_demonicon`) `modifier_demonicon_bonus` flat damage approximation
    /// added on top of `npc_dota_necronomicon_archer_3` base `70..80`.
    // MODELLED: build 7029 vscript_oracle `DEMON_MOD`/`DEMON_HIT` (avg 131.0 over 70..80 base)
    pub DEMONICON_ARCHER_BONUS_DAMAGE: i32 = 56,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/demonicon/legacy_non_vscript.rs",
}

measured! {
    /// Observer Ward kill base XP at 0:00 (binary-enforced; `npc_dota_observer_wards.BountyXP`
    /// retains a stale `100` in `npc_units.txt` while live `GetDeathXP()` is `70`).
    // ORACLE-VERIFIED: build 7029 vscript_oracle (npc_dota_observer_wards gold=100 xp=70)
    pub OBSERVER_WARD_BASE_XP: i32 = 70,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}

measured! {
    /// Observer Ward kill gold growth per elapsed match minute (`100 + floor(4 * min)`).
    // MODELLED: Liquipedia *Observer Ward* / Dota 7.42a C++ ward bounty scaling (absent from VPK KV)
    pub OBSERVER_WARD_GOLD_PER_MIN: i32 = 4,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}

measured! {
    /// Observer Ward kill XP growth per elapsed match minute (`70 + floor(8 * min)`).
    // MODELLED: Liquipedia *Observer Ward* / Dota 7.42a C++ ward bounty scaling (absent from VPK KV)
    pub OBSERVER_WARD_XP_PER_MIN: i32 = 8,
    live = "crates/dotaoss_scenarios/tests/vision/wards_and_true_sight.rs",
}

measured! {
    /// Warlock Minor Imp active hero-chase search radius measured on build 7029.
    // MODELLED: bounded by build 7029 vscript_oracle `IMP_LIVE`/`IMP_END`/`IMP_B` (chases <=1280u, idle at 1400u)
    pub WARLOCK_IMP_CHASE_RADIUS: i32 = 1200,
    live = "crates/dotaoss_scenarios/tests/heroes/warlock/stats_eldritch.rs",
}

measured! {
    /// Wraith King Bone Guard skeleton active visible-enemy seek radius measured on build 7029.
    // MODELLED: build 7029 vscript_oracle `WKAI`/`WKRNG`/`WKCAP` (2500u = farthest visible distance tested)
    pub BONE_GUARD_SKELETON_SEEK_RADIUS: i32 = 2500,
    live = "crates/dotaoss_scenarios/tests/heroes/wraith_king.rs",
}

measured! {
    /// World units of both hulls an attacker walking in on its target walks through before it strikes.
    // ORACLE-VERIFIED: heroes, lane creeps and towers walked in on, build 7029
    pub ATTACK_APPROACH_INSET: i32 = 60,
    live = "crates/dotaoss_scenarios/tests/combat/attacks.rs",
}

measured! {
    /// Centaur Warrunner Hitch a Ride cart hitch/tongue distance behind Centaur when towed.
    // ORACLE-VERIFIED: build 7029 `CDOTA_Modifier_Centaur_Cart::UpdateHorizontalMotion`
    pub CENTAUR_CART_TONGUE_LENGTH: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/heroes/centaur/stampede_and_work_horse.rs::hitch_a_ride_cart_wagon_physics_turn_in_place_tow_arc_and_blink",
}

measured! {
    /// Centaur Warrunner Hitch a Ride cart pull threshold: the cart stays stationary until
    /// Centaur moves farther than `151` units from the cart center.
    // ORACLE-VERIFIED: build 7029 `CDOTA_Modifier_Centaur_Cart::UpdateHorizontalMotion`
    pub CENTAUR_CART_PULL_THRESHOLD: i32 = 151,
    live = "crates/dotaoss_scenarios/tests/heroes/centaur/stampede_and_work_horse.rs::hitch_a_ride_cart_wagon_physics_turn_in_place_tow_arc_and_blink",
}

measured! {
    /// Centaur Warrunner Hitch a Ride passenger offset behind the cart center along the tongue
    /// ray (`150 + 90 = 240` units behind Centaur on straight towing).
    // ORACLE-VERIFIED: build 7029 `CDOTA_Modifier_Centaur_Mounted::UpdateHorizontalMotion`
    pub CENTAUR_CART_PASSENGER_OFFSET: i32 = 90,
    live = "crates/dotaoss_scenarios/tests/heroes/centaur/stampede_and_work_horse.rs::hitch_a_ride_cart_wagon_physics_turn_in_place_tow_arc_and_blink",
}

measured! {
    /// Centaur Warrunner Hitch a Ride passenger vertical lift height above the cart (`+82` units).
    // ORACLE-VERIFIED: build 7029 `CDOTA_Modifier_Centaur_Mounted::UpdateVerticalMotion`
    pub CENTAUR_CART_PASSENGER_HEIGHT: i32 = 82,
    live = "crates/dotaoss_scenarios/tests/heroes/centaur/stampede_and_work_horse.rs::hitch_a_ride_cart_wagon_physics_turn_in_place_tow_arc_and_blink",
}

measured! {
    /// Ratio between cast Epicenter slow duration (`linger_duration`, 3.0 s) and the Aghanim's
    /// Shard passive pulse slow duration (1.5 s).
    pub EPICENTER_SHARD_SLOW_DIVISOR: u32 = 2,
    live = "crates/dotaoss_scenarios/tests/heroes/sand_king/epicenter.rs::epicenter_shard_pulse_slows_for_a_second_and_a_half",
}
measured! {
    /// Adaptive Strike constant knockback speed in units/s (40 u/tick at 30 Hz = 1200 u/s).
    pub ADAPTIVE_STRIKE_KNOCKBACK_SPEED: i32 = 1200,
    live = "crates/dotaoss_scenarios/tests/heroes/morphling/waveform_adaptive.rs::adaptive_strike_pushes_its_target_at_1200_units_a_second",
}
