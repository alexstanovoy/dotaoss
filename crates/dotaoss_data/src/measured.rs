//! Live-measured constants that do not live in any VPK KeyValues file.
//!
//! Every constant declared through [`measured!`] cites the live scenario or parity test path
//! backing it (`live = "..."`). `tools/check_measured.py` enforces in the gate that every
//! referenced path exists in the repository and that `measured!` is never invoked outside
//! `crates/dotaoss_data/`.

use dotaoss_proto::Fixed;

use crate::{Dec, Ms, PerSecond, fixed, turn_rate_brads};

/// Declares a binary-only or live-measured constant with a mandatory scenario provenance path.
///
/// The `live` path is verified by `tools/check_measured.py` during `tools/gate`.
#[macro_export]
macro_rules! measured {
    (
        $(#[$meta:meta])*
        $vis:vis $name:ident : $ty:ty = $val:expr, live = $scenario:literal $(,)?
    ) => {
        $(#[$meta])*
        $vis const $name: $ty = $val;
    };
}

measured! {
    /// How long Natural Order stays on an enemy that has left its aura (`1.1` s;
    /// live holds armor 0 through 33 ticks after leaving and releases by tick 36).
    pub NATURAL_ORDER_LINGER: Ms = Ms::secs("1.1"),
    live = "crates/dotaoss_scenarios/tests/heroes/elder_titan/natural_order.rs::natural_order_holds_a_target_for_a_tenth_past_its_second",
}

measured! {
    /// How long Keeper of the Light's Illuminate starts ahead of its cast point (0.3 s).
    pub ILLUMINATE_HEAD_START: Ms = Ms::secs("0.3"),
    live = "crates/dotaoss_scenarios/tests/heroes/keeper_of_the_light/illuminate_blinding.rs",
}

measured! {
    /// The HUD slot that the unit scripts of the creeps leave empty for Anoint and Martyrdom.
    pub ZEALOT_BUTTON_SLOT: usize = 3,
    live = "crates/dotaoss_scenarios/tests/heroes/chen/dotaoss_only.rs::anoint_stands_in_the_fourth_slot_or_behind_four_abilities",
}

measured! {
    /// How long Slardar's river puddle linger lasts after leaving water (0.5 s).
    pub PUDDLE_LINGER: Ms = Ms::secs("0.5"),
    live = "crates/dotaoss_scenarios/tests/heroes/slardar/dotaoss_only.rs",
}

measured! {
    /// How long Sniper's Shrapnel slow lingers after leaving the area (0.05 s).
    pub SHRAPNEL_SLOW_LINGER: Ms = Ms::secs("0.05"),
    live = "crates/dotaoss_scenarios/tests/heroes/sniper/dotaoss_only.rs",
}

measured! {
    /// Angles (in degrees) at which Dota's server cast-aim tolerance was measured.
    pub CAST_TOLERANCE_ANGLES: [i32; 5] = [11, 45, 90, 135, 180],
    live = "crates/dotaoss_core/tests/dota_turns.rs",
}

measured! {
    /// Measured cast-aim tolerance (in tenths of a degree) for the slowest (`0.6`) and fastest
    /// (`1.0`) hero turn rates across [`CAST_TOLERANCE_ANGLES`].
    pub CAST_TOLERANCE_ROWS: [(i32, [i32; 5]); 2] = [
        (turn_rate_brads(Dec::of("0.6")) as i32, [132, 324, 588, 840, 1104]),
        (turn_rate_brads(Dec::of("1.0")) as i32, [132, 384, 732, 1080, 1416]),
    ],
    live = "crates/dotaoss_core/tests/dota_turns.rs",
}

measured! {
    /// Turn rate in brads/tick for `MovementTurnRate = 0.5` (creeps and standard bodies).
    pub TURN_RATE_05_BRADS: u16 = turn_rate_brads(Dec::of("0.5")),
    live = "crates/dotaoss_core/tests/dota_turns.rs",
}

measured! {
    /// Turn rate in brads/tick for `MovementTurnRate = 0.9` (fast-turning heroes).
    pub TURN_RATE_09_BRADS: u16 = turn_rate_brads(Dec::of("0.9")),
    live = "crates/dotaoss_core/tests/dota_turns.rs",
}

measured! {
    /// Turn rate in brads/tick for `MovementTurnRate = 1.0` (towers, Roshan, fastest heroes).
    pub TURN_RATE_10_BRADS: u16 = turn_rate_brads(Dec::of("1")),
    live = "crates/dotaoss_core/tests/dota_turns.rs",
}

measured! {
    /// Default base hero health regeneration per second (`npc_dota_hero_base`: `0.25/s`).
    pub HERO_BASE_HP_REGEN: PerSecond = PerSecond::from_dec(Dec::of("0.25")),
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}

measured! {
    /// Default base hero mana regeneration per second (`npc_dota_hero_base`: `0.25/s`).
    pub HERO_BASE_MANA_REGEN: PerSecond = PerSecond::from_dec(Dec::of("0.25")),
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}

measured! {
    /// Base melee lane creep health regeneration per second (`0.5/s`).
    pub MELEE_CREEP_BASE_HP_REGEN: PerSecond = PerSecond::from_dec(Dec::of("0.5")),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Base ranged lane creep health regeneration per second (`2.0/s`).
    pub RANGED_CREEP_BASE_HP_REGEN: PerSecond = PerSecond::from_dec(Dec::of("2")),
    live = "crates/dotaoss_scenarios/tests/lanes/creeps_and_waves.rs",
}

measured! {
    /// Melee barracks health regeneration per second (`5.0/s`).
    pub RAX_MELEE_BASE_HP_REGEN: PerSecond = PerSecond::from_dec(Dec::of("5")),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

measured! {
    /// Ancient health regeneration per second (`12.0/s`).
    pub ANCIENT_BASE_HP_REGEN: PerSecond = PerSecond::from_dec(Dec::of("12")),
    live = "crates/dotaoss_scenarios/tests/lanes/structures_and_fountain.rs",
}

measured! {
    /// Default template hero attribute gains per level (`2.0 STR / 2.8 AGI / 1.8 INT`).
    pub DEFAULT_HERO_ATTR_GAIN: (Dec, Dec, Dec) = (Dec::of("2.0"), Dec::of("2.8"), Dec::of("1.8")),
    live = "crates/dotaoss_scenarios/tests/combat/modifiers_and_stats.rs",
}

measured! {
    /// Moving-target cast-reach lead law measured on build 7029: zero lead at or below
    /// `min_speed`, otherwise `(speed * num / den - offset)` clamped to `floor..=cap`.
    pub RUNNER_LEAD_ZERO: i32 = 0,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Speed threshold (units/s) at or below which a running target receives no cast-reach lead.
    pub RUNNER_LEAD_MIN_SPEED: i32 = 133,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Numerator of the `3/4` runner-lead slope measured on build 7029.
    pub RUNNER_LEAD_NUM: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Denominator of the `3/4` runner-lead slope measured on build 7029.
    pub RUNNER_LEAD_DEN: i32 = 4,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Constant intercept subtracted in `(speed * 3 / 4 - 100)` for runner lead on build 7029.
    pub RUNNER_LEAD_OFFSET: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Minimum non-zero runner lead (units) above the speed threshold on build 7029.
    pub RUNNER_LEAD_FLOOR: i32 = 24,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Maximum runner lead (units) on build 7029.
    pub RUNNER_LEAD_CAP: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/heroes/axe/culling_blade.rs::culling_blade_begins_from_further_off_a_target_who_runs_away",
}

measured! {
    /// Primary ability-bar button slots (`Q/W/E/D/F/R`) on the hero HUD panel (6 visible buttons).
    pub ABILITY_BAR_PRIMARY_SLOTS: usize = 6,
    live = "crates/dotaoss_scenarios/tests/heroes/dragon_knight/dotaoss_only.rs::fireball_is_hidden_on_the_bar_before_shard",
}

measured! {
    /// Measured peak height of Scepter Enchant Totem leap (`607.5` units, build 7029).
    pub ENCHANT_TOTEM_FLIGHT_PEAK: Fixed = fixed(Dec::of("607.5")),
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::earthshaker_scepter_totem_peak_height_is_about_608_not_950",
}

measured! {
    /// Extra ticks beyond `scepter_leap_duration` (`0.80s` = `24` ticks) for Scepter Enchant Totem
    /// total flight (`1.10s` = `33` ticks).
    pub ENCHANT_TOTEM_LEAP_EXTRA_TICKS: u32 = 9,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::earthshaker_scepter_totem_peak_height_is_about_608_not_950",
}

measured! {
    /// Measured peak height of Slark Pounce (`164` units, build 7029).
    pub POUNCE_FLIGHT_PEAK: Fixed = fixed(Dec::of("164")),
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::slark_pounce_peak_height_is_about_164_not_125",
}

measured! {
    /// Measured peak height of Mirana Leap (`186.7` units, build 7029).
    pub LEAP_FLIGHT_PEAK: Fixed = fixed(Dec::of("186.7")),
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::mirana_leap_techies_blast_off_and_shield_crash_report_airborne_heights",
}

measured! {
    /// Measured peak height of Techies Blast Off! (`281` units, build 7029).
    pub BLAST_OFF_FLIGHT_PEAK: Fixed = fixed(Dec::of("281")),
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::mirana_leap_techies_blast_off_and_shield_crash_report_airborne_heights",
}

measured! {
    /// Measured peak height of Tiny Toss (`604` units, build 7029).
    pub TINY_TOSS_FLIGHT_PEAK: Fixed = fixed(Dec::of("604")),
    live = "crates/dotaoss_scenarios/tests/interactions/dotaoss_only.rs::a_tossed_hero_is_told_as_airborne",
}

measured! {
    /// Measured distance divisor for Monkey King Tree Dance jump height (`distance / 3`, build 7029).
    pub TREE_DANCE_FLIGHT_DIVISOR: u8 = 3,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::monkey_king_tree_dance_leap_height_scales_with_distance_up_to_200",
}

measured! {
    /// Measured maximum peak height for Monkey King Tree Dance (`200` units, build 7029).
    pub TREE_DANCE_FLIGHT_MAX_HEIGHT: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::monkey_king_tree_dance_leap_height_scales_with_distance_up_to_200",
}

measured! {
    /// Measured peak height of Pangolier Shield Crash (`250` units, build 7029; ball-form `350`
    /// comes from VPK `PANGOLIER_SHIELD_CRASH_V.jump_height_gyroshell`).
    pub SHIELD_CRASH_FLIGHT_PEAK: Fixed = fixed(Dec::of("250")),
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::mirana_leap_techies_blast_off_and_shield_crash_report_airborne_heights",
}

measured! {
    /// Number of Fire Spirits summoned by Phoenix (`spirit_count` in VPK is stale at 5; live hands out 4).
    pub PHOENIX_FIRE_SPIRIT_COUNT: u8 = 4,
    live = "crates/dotaoss_scenarios/tests/heroes/phoenix/fire_spirits.rs::fire_spirits_are_spent_after_four_launches",
}

measured! {
    /// Duration of Book of the Dead's Demonic Archer Purge slow in milliseconds.
    pub NECRONOMICON_ARCHER_PURGE_MS: i32 = 4000,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/demonicon/mod.rs::demonicon_archer_purge_lasts_four_seconds",
}

measured! {
    /// Equal decay step count over Book of the Dead's Demonic Archer Purge slow duration.
    pub NECRONOMICON_ARCHER_PURGE_DECAY_STEPS: u32 = 5,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/demonicon/mod.rs::demonicon_archer_purge_lasts_four_seconds",
}

measured! {
    /// Initial movement-speed slow percent of Book of the Dead's Demonic Archer Purge.
    pub NECRONOMICON_ARCHER_PURGE_START_PCT: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/demonicon/mod.rs::demonicon_archer_purge_lasts_four_seconds",
}

measured! {
    /// Minimum effective cast range for any aimed ability with positive script cast range.
    pub MIN_AIMED_CAST_RANGE: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/heroes/techies/dotaoss_only.rs::minefield_sign_tells_its_150_reach",
}

measured! {
    /// Measured projectile travel speed of Ice Shaman Incendiary Bomb (`1000` units/s, matching
    /// `libserver.so`). The cited launch-step parity test remains open; the passing
    /// `ice_shaman_incendiary_bomb_flies_at_1000_units_per_second` regression test pins the speed.
    pub ICE_SHAMAN_INCENDIARY_BOMB_SPEED: i32 = 1000,
    live = "crates/dotaoss_scenarios/tests/neutrals/creep_casts.rs::ice_shaman_incendiary_bomb_projectile_travels_at_1000_units_per_second",
}

measured! {
    /// Measured forward distance (units) ahead of Visage's facing where Summon Familiars spawns.
    pub VISAGE_FAMILIAR_SPAWN_FORWARD: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/heroes/visage/familiars_satg.rs::visage_familiars_both_attack_a_nearby_enemy",
}

measured! {
    /// Measured lateral distance (units) to either side of Visage's facing for the first two Familiars.
    pub VISAGE_FAMILIAR_SPAWN_SIDE: i32 = 60,
    live = "crates/dotaoss_scenarios/tests/heroes/visage/familiars_satg.rs::visage_familiars_both_attack_a_nearby_enemy",
}

measured! {
    /// Measured distance (units) ahead of its host's facing where a latched The Swarm beetle stands.
    pub WEAVER_SWARM_LATCH_OFFSET: i32 = 64,
    live = "crates/dotaoss_scenarios/tests/heroes/weaver/mod.rs::weaver_the_swarm_beetle_stands_64_units_in_front_of_its_host",
}

measured! {
    /// Peak vertical lift height for Cyclone, Wind Waker, and Tornado lifts.
    pub CYCLONE_FORCED_HEIGHT: i32 = 470,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::cyclone_peak_height_is_about_470_not_250",
}

measured! {
    /// Peak vertical knockup height for Kunkka Torrent.
    pub TORRENT_FORCED_HEIGHT: i32 = 350,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::vertical_knockups_torrent_impale_walrus_punch_and_horn_toss_report_airborne_heights",
}

measured! {
    /// Peak vertical knockup height for Lion Earth Spike and Nyx Assassin Impale.
    pub IMPALE_FORCED_HEIGHT: i32 = 350,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::vertical_knockups_torrent_impale_walrus_punch_and_horn_toss_report_airborne_heights",
}

measured! {
    /// Peak vertical knockup height for Tusk Walrus Punch.
    pub WALRUS_PUNCH_FORCED_HEIGHT: i32 = 650,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::vertical_knockups_torrent_impale_walrus_punch_and_horn_toss_report_airborne_heights",
}

measured! {
    /// Peak vertical knockup height for Magnus Horn Toss.
    pub HORN_TOSS_FORCED_HEIGHT: i32 = 300,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::vertical_knockups_torrent_impale_walrus_punch_and_horn_toss_report_airborne_heights",
}

measured! {
    /// Peak vertical knockup height for Tidehunter Ravage.
    pub RAVAGE_FORCED_HEIGHT: i32 = 350,
    live = "crates/dotaoss_scenarios/tests/heroes/tidehunter/dotaoss_only.rs::ravage_tells_how_high_it_throws_its_victims",
}

measured! {
    /// Peak arc height for Tusk Walrus Kick.
    pub WALRUS_KICK_FORCED_HEIGHT: i32 = 474,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::walrus_kick_and_enchantress_sproink_report_nonzero_airborne_heights",
}

measured! {
    /// Peak arc height for Marci Dispose.
    pub MARCI_DISPOSE_FORCED_HEIGHT: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::marci_dispose_rebound_and_cm_crystal_clone_heights_match_live_7029",
}

measured! {
    /// Peak arc height for Marci Rebound.
    pub MARCI_REBOUND_FORCED_HEIGHT: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/interactions/leaps_and_interrupts.rs::marci_dispose_rebound_and_cm_crystal_clone_heights_match_live_7029",
}

measured! {
    /// Measured knockback duration of Pangolier Rolling Thunder (`0.67` s = 20 ticks).
    pub GYROSHELL_KNOCKBACK_TICKS: u32 = 20,
    live = "crates/dotaoss_scenarios/tests/heroes/pangolier/mod.rs::pangolier_rolling_thunder_carries_its_victim_over_two_thirds_of_a_second",
}

measured! {
    /// Measured knockback duration of Primal Beast Onslaught (`1/3` s = 10 ticks).
    pub ONSLAUGHT_KNOCKBACK_TICKS: u32 = 10,
    live = "crates/dotaoss_scenarios/tests/heroes/primal_beast/onslaught.rs::primal_beast_onslaught_throws_its_victim_for_a_third_of_a_second",
}

measured! {
    /// Measured aura linger of Riki Smoke Screen after leaving the cloud (`0.05` s -> 2 ticks).
    pub RIKI_SMOKE_SCREEN_LINGER_TICKS: u32 = 2,
    live = "crates/dotaoss_scenarios/tests/heroes/riki/smoke_blink_strike.rs::smoke_screen_lets_go_of_a_foe_that_leaves_the_cloud",
}

measured! {
    /// Measured clearance gap beyond combined collision radii where Clockwerk lands from Hookshot (`5` units).
    pub HOOKSHOT_LANDING_MARGIN: i32 = 5,
    live = "crates/dotaoss_scenarios/tests/heroes/rattletrap/mod.rs::rattletrap_hookshot_sets_clockwerk_down_59_units_from_his_victim",
}

measured! {
    /// Measured stop distance from Wheel of Wonder's center for mesmerized heroes (`175` units).
    pub RINGMASTER_WHEEL_STOP_DISTANCE: i32 = 175,
    live = "crates/dotaoss_scenarios/tests/heroes/ringmaster/wheel_and_souvenirs.rs::wheel_of_wonder_draws_its_victim_no_nearer_than_a_hundred_seventy_five_units",
}

measured! {
    /// Measured peak vertical arc height of Whoopee Cushion's leap (`120` units).
    pub WHOOPEE_CUSHION_LEAP_HEIGHT: i32 = 120,
    live = "crates/dotaoss_scenarios/tests/heroes/ringmaster/dotaoss_only.rs::whoopee_cushion_leaps_in_arc_rather_than_instant_blink",
}

measured! {
    /// Exorcism spirit steering turn rate in brads per tick (~170 deg/s at 30 Hz).
    pub EXORCISM_SPIRIT_TURN_RATE_BRADS: u16 = 1032,
    live = "crates/dotaoss_scenarios/tests/heroes/death_prophet/exorcism.rs::exorcism_spirits_wander_between_their_hits",
}

measured! {
    /// Inner rim margin (units) inside Kinetic Field's radius where walkers are stopped (345 of 350).
    pub KINETIC_FIELD_INNER_MARGIN: i32 = 5,
    live = "crates/dotaoss_scenarios/tests/heroes/disruptor/kinetic_and_storm.rs::disruptor_kinetic_field_stops_a_walker_at_its_rim",
}

measured! {
    /// Maximum travel time (ticks) per leg of Activate Fire Remnant (`0.4s` = `12` ticks).
    pub ACTIVATE_FIRE_REMNANT_MAX_TRAVEL_TICKS: u32 = 12,
    live = "crates/dotaoss_scenarios/tests/heroes/ember_spirit/fire_remnant.rs::activate_fire_remnant_long_distance_dash_finishes_within_max_travel_time",
}

measured! {
    /// Measured Bloodrage HP-removal beat interval in milliseconds (`0.75` s).
    pub BLOODRAGE_DRAIN_INTERVAL_MS: u32 = 750,
    live = "crates/dotaoss_scenarios/tests/heroes/bloodseeker/bloodrage.rs::bloodrage_drains_health_once_in_three_quarters_of_a_second",
}

measured! {
    /// How long Broodmother's Spin Web buff lingers after leaving a web (`0.2` s).
    pub SPIN_WEB_LINGER: Ms = Ms::secs("0.2"),
    live = "crates/dotaoss_scenarios/tests/heroes/broodmother/hunger_web.rs::broodmother_spin_web_lingers_for_two_tenths_of_a_second_after_leaving",
}

measured! {
    /// Fixed duration of Chen's Penitence allied attack-speed buff (`2.0` s on live 7029).
    pub PENITENCE_ATTACK_SPEED_DURATION: Ms = Ms::secs("2.0"),
    live = "crates/dotaoss_scenarios/tests/heroes/chen/mod.rs::chen_penitence_attack_speed_buff_lingers_after_attack",
}

measured! {
    /// Linear wave travel speed for Clinkz Burning Barrage (`1200` u/s across 250..950u on live 7029).
    pub BURNING_BARRAGE_WAVE_SPEED: i32 = 1200,
    live = "crates/dotaoss_scenarios/tests/heroes/clinkz/mod.rs::clinkz_burning_barrage_waves_travel_faster_than_attack_projectiles",
}

measured! {
    /// Exact peak parabolic apex height for Dawnbreaker Solar Guardian flight (`2500` u above ground on live 7029).
    pub SOLAR_GUARDIAN_FORCED_HEIGHT: i32 = 2500,
    live = "crates/dotaoss_scenarios/tests/heroes/dawnbreaker/dotaoss_only.rs::solar_guardian_flight_tells_how_high_she_is",
}

measured! {
    /// Peak vertical knockup height for Dawnbreaker Starbreaker smash (`90` units).
    pub STARBREAKER_SMASH_FORCED_HEIGHT: i32 = 90,
    live = "crates/dotaoss_scenarios/tests/heroes/dawnbreaker/dotaoss_only.rs::starbreaker_smash_tells_how_high_it_throws_its_victims",
}

measured! {
    /// Vertical knockup duration for Dawnbreaker Starbreaker smash (`0.4` s).
    pub STARBREAKER_SMASH_AIRTIME: Ms = Ms::secs("0.4"),
    live = "crates/dotaoss_scenarios/tests/heroes/dawnbreaker/dotaoss_only.rs::starbreaker_smash_tells_how_high_it_throws_its_victims",
}

measured! {
    /// Starting radius of Tidehunter's Ravage expanding ring on cast.
    pub RAVAGE_START_RADIUS: i32 = 250,
    live = "crates/dotaoss_scenarios/tests/heroes/tidehunter/ravage.rs::tidehunter_ravage_wave_starts_250_units_out",
}

measured! {
    /// Forward offset from Tidehunter toward the victim where Dead in the Water drops its anchor.
    pub DEAD_IN_THE_WATER_ANCHOR_OFFSET: i32 = 50,
    live = "crates/dotaoss_scenarios/tests/heroes/tidehunter/dotaoss_only.rs::dead_in_the_water_drops_anchor_50_units_ahead_of_tidehunter",
}

measured! {
    /// Ticks after Undying Bite's 6-tick lunge completes before the bite attack and silence settle.
    pub UNDYING_BITE_SETTLE_TICKS: u16 = 2,
    live = "crates/dotaoss_scenarios/tests/heroes/undying/tombstone_and_bite.rs::undying_bite_resolves_two_ticks_after_lunge_finishes",
}

measured! {
    /// Initial vertical flight height for Viper Aghanim's Scepter Nose Dive (`200` units).
    pub NOSE_DIVE_FORCED_HEIGHT: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/heroes/viper/dotaoss_only.rs::nose_dive_is_told_as_a_flight",
}

measured! {
    /// Peak vertical lift height for Rubick Telekinesis (`207` units).
    pub TELEKINESIS_FORCED_HEIGHT: i32 = 207,
    live = "crates/dotaoss_scenarios/tests/interactions/dotaoss_only.rs::a_telekinetically_lifted_hero_is_told_as_airborne",
}

measured! {
    /// Peak vertical knockup height for Sand King Burrowstrike (`214` units).
    pub BURROWSTRIKE_FORCED_HEIGHT: i32 = 214,
    live = "crates/dotaoss_scenarios/tests/heroes/sand_king/dotaoss_only.rs::burrowstrike_knockup_marks_target_airborne_in_forced_movement",
}

measured! {
    /// Peak vertical flight height for Snapfire Spit Out passenger travel (`100` units).
    pub SPIT_CREEP_FORCED_HEIGHT: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/heroes/snapfire/dotaoss_only.rs::spit_out_victim_flight_is_told_as_forced_motion",
}

measured! {
    /// Per-tick displacement cap (units) recorded by Dark Seer's Normal Punch movement trail,
    /// fitted to the 155-damage Blink plateau observed on live Dota 7.42a (sub-plateau Blink
    /// distances still sample lower on live).
    pub DARK_SEER_NORMAL_PUNCH_STEP_CAP: i32 = 600,
    live = "crates/dotaoss_scenarios/tests/heroes/dark_seer/normal_punch_wall.rs::normal_punch_blink_dagger_distance_is_capped_below_full_walk_damage",
}

measured! {
    /// Peak visual arc height for Tumbler's Toy hop.
    pub POGO_STICK_FORCED_HEIGHT: i32 = 170,
    live = "crates/dotaoss_scenarios/tests/neutrals/catalog/pogo_stick/dotaoss_only.rs::pogo_stick_vault_is_airborne_and_tells_its_active_modifier",
}

/// Compile-time parity check matching `turn_rate_brads(2.5) == turn_rate_brads(1.0)` (capped at 1.0).
const _: () = {
    assert!(TURN_RATE_05_BRADS == 3495);
    assert!(TURN_RATE_09_BRADS == 4424);
    assert!(TURN_RATE_10_BRADS == 4588);
    assert!(turn_rate_brads(Dec::of("2.5")) == TURN_RATE_10_BRADS);
};
