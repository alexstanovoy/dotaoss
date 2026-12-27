//! Live-measured constants that do not live in any VPK KeyValues file.
//!
//! Every constant declared through [`measured!`] cites the live scenario or parity test path
//! backing it (`live = "..."`). `tools/check_measured.py` enforces in the gate that every
//! referenced path exists in the repository and that `measured!` is never invoked outside
//! `crates/dotaoss_data/`.

use dotaoss_proto::Fixed;

use crate::{Dec, Ms, PerSecond, PerTick, fixed, turn_rate_brads};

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
    /// How long Natural Order stays on an enemy that has left its aura, twice as long as other
    /// auras do. The script has no value for it (Dota 7.42a, build 7029).
    pub NATURAL_ORDER_LINGER: Ms = Ms::secs("1"),
    live = "crates/dotaoss_scenarios/tests/heroes/elder_titan/natural_order.rs",
}

measured! {
    /// How long Keeper of the Light's Illuminate starts ahead of its cast point (0.3 s).
    pub ILLUMINATE_HEAD_START: Ms = Ms::secs("0.3"),
    live = "crates/dotaoss_scenarios/tests/heroes/keeper_of_the_light/illuminate_blinding.rs",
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
    /// Legacy per-tick HP regeneration preserved on Venomancer's Plague Ward so determinism
    /// pins and pending parity contracts remain bit-identical until the dedicated Plague Ward
    /// parity fix lands.
    pub PLAGUE_WARD_LEGACY_HP_REGEN_PER_TICK: PerTick = PerTick::from_fixed(fixed(Dec::of("0.25"))),
    live = "crates/dotaoss_scenarios/tests/heroes/venomancer/legacy_non_vscript.rs",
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
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Speed threshold (units/s) at or below which a running target receives no cast-reach lead.
    pub RUNNER_LEAD_MIN_SPEED: i32 = 133,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Numerator of the `3/4` runner-lead slope measured on build 7029.
    pub RUNNER_LEAD_NUM: i32 = 3,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Denominator of the `3/4` runner-lead slope measured on build 7029.
    pub RUNNER_LEAD_DEN: i32 = 4,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Constant intercept subtracted in `(speed * 3 / 4 - 100)` for runner lead on build 7029.
    pub RUNNER_LEAD_OFFSET: i32 = 100,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Minimum non-zero runner lead (units) above the speed threshold on build 7029.
    pub RUNNER_LEAD_FLOOR: i32 = 24,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Maximum runner lead (units) on build 7029.
    pub RUNNER_LEAD_CAP: i32 = 150,
    live = "crates/dotaoss_scenarios/tests/heroes/dazzle/poison_touch.rs::dazzle_poison_touch_cast_range_boundaries_and_aether_lens",
}

measured! {
    /// Primary ability-bar button slots (`Q/W/E/D/F/R`) on the hero HUD panel.
    pub ABILITY_BAR_PRIMARY_SLOTS: usize = 6,
    live = "crates/dotaoss_scenarios/tests/heroes/techies/dotaoss_only.rs::techies_shard_ability_bar_order_and_focused_detonate_swap",
}

measured! {
    /// Measured peak height of Scepter Enchant Totem leap (`607.5` units, build 7029).
    pub ENCHANT_TOTEM_FLIGHT_PEAK: Fixed = fixed(Dec::of("607.5")),
    live = "crates/dotaoss_scenarios/tests/heroes/earthshaker.rs::earthshaker_enchant_totem_scepter_self_cast_leap_and_cleave",
}

measured! {
    /// Measured peak height of Slark Pounce (`164` units, build 7029).
    pub POUNCE_FLIGHT_PEAK: Fixed = fixed(Dec::of("164")),
    live = "crates/dotaoss_scenarios/tests/heroes/slark/pounce.rs::pounce_rank_sweep_mana_cd_leash_duration_and_essence_shift_stacks",
}

measured! {
    /// Measured peak height of Mirana Leap (`186.7` units, build 7029).
    pub LEAP_FLIGHT_PEAK: Fixed = fixed(Dec::of("186.7")),
    live = "crates/dotaoss_scenarios/tests/heroes/mirana/leap_and_moonlight.rs::mirana_leap_all_ranks_distance_ms_and_charges",
}

measured! {
    /// Measured peak height of Techies Blast Off! (`281` units, build 7029).
    pub BLAST_OFF_FLIGHT_PEAK: Fixed = fixed(Dec::of("281")),
    live = "crates/dotaoss_scenarios/tests/heroes/techies/mod.rs::techies_blast_off_ranks_leap_root_bkb_tp_and_talents",
}

measured! {
    /// Measured peak height of Tiny Toss (`604` units, build 7029).
    pub TINY_TOSS_FLIGHT_PEAK: Fixed = fixed(Dec::of("604")),
    live = "crates/dotaoss_scenarios/tests/heroes/tiny/avalanche_toss.rs::toss_rank_sweep_grow_scaling_airtime_and_kaya",
}

measured! {
    /// Measured peak height of Snapfire Firesnap Cookie (`257` units, build 7029).
    pub FIRESNAP_COOKIE_FLIGHT_PEAK: Fixed = fixed(Dec::of("257")),
    live = "crates/dotaoss_scenarios/tests/heroes/snapfire/mod.rs::snapfire_firesnap_cookie_hop_lands_at_kv_425u_distance",
}

measured! {
    /// Measured distance divisor for Monkey King Tree Dance jump height (`distance / 3`, build 7029).
    pub TREE_DANCE_FLIGHT_DIVISOR: u8 = 3,
    live = "crates/dotaoss_scenarios/tests/heroes/monkey_king/tree_dance_primal_spring.rs::monkey_king_tree_dance_leap_interrupted_by_root_hex_and_banish",
}

measured! {
    /// Measured maximum peak height for Monkey King Tree Dance (`200` units, build 7029).
    pub TREE_DANCE_FLIGHT_MAX_HEIGHT: i32 = 200,
    live = "crates/dotaoss_scenarios/tests/heroes/monkey_king/tree_dance_primal_spring.rs::monkey_king_tree_dance_leap_interrupted_by_root_hex_and_banish",
}

measured! {
    /// Measured peak height of Pangolier Shield Crash (`250` units, build 7029).
    pub SHIELD_CRASH_FLIGHT_PEAK: Fixed = fixed(Dec::of("250")),
    live = "crates/dotaoss_scenarios/tests/heroes/pangolier/mod.rs::pangolier_shield_crash_rank_sweep_barrier_dispel_talents_gleipnir_and_scepter",
}

/// Compile-time parity check matching `turn_rate_brads(2.5) == turn_rate_brads(1.0)` (capped at 1.0).
const _: () = {
    assert!(TURN_RATE_05_BRADS == 3495);
    assert!(TURN_RATE_09_BRADS == 4424);
    assert!(TURN_RATE_10_BRADS == 4588);
    assert!(turn_rate_brads(Dec::of("2.5")) == TURN_RATE_10_BRADS);
    assert!(PLAGUE_WARD_LEGACY_HP_REGEN_PER_TICK.fixed().raw == Fixed::from_ratio(1, 4).raw);
};
