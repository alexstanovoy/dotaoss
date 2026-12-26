//! Failing replay converter parity contracts.

#![forbid(unsafe_code)]
#![allow(clippy::too_many_lines)]

mod support;

mod suite_01_derived_stats;
mod suite_02_projection;
mod suite_03_stats;
mod suite_04_tail;
mod suite_05_projection2;
mod suite_06_fow;
mod suite_07_modes_heroes;
mod suite_08_security;
mod suite_09_orders_events;
mod suite_10_zones_barriers_scans;
mod suite_11_recap_learnable_orders;
mod suite_12_stats_mana_pause;
#[cfg(feature = "viewer")]
mod suite_13_aggro_orders_events;
mod suite_14_fow_events_lifecycle;
mod suite_15_procs_projectiles_orders;
mod suite_16_stats_vision_effects;
mod suite_17_security_stats_forms;
mod suite_18_forms_speed_controls;
mod suite_19_replay_invariants;
mod suite_20_forced_speed_combat;
mod suite_21_sessions_procs_state;
mod suite_22_channels_items_projectiles;
#[cfg(feature = "viewer")]
mod suite_23_draft_swap_terms_activity;
mod suite_24_procs_aggro_kit_shrine;
mod suite_25_targeting_controls_zones_jumps;
#[cfg(feature = "viewer")]
mod suite_26_jumps_ranges_stats_procs;
#[cfg(feature = "viewer")]
mod suite_27_status_kit_barriers_zones;
#[cfg(feature = "viewer")]
mod suite_28_fow_teleports_stats_events;
#[cfg(feature = "viewer")]
mod suite_29_stats_illusions_status_objectives;
#[cfg(feature = "viewer")]
mod suite_30_banish_auras_objectives_clones;
#[cfg(feature = "viewer")]
mod suite_31_illusions_procs_stats_kit;
#[cfg(feature = "viewer")]
mod suite_32_kit_lifecycle_modifiers;
#[cfg(feature = "viewer")]
mod suite_33_reveal_runes_levels_bodies;
#[cfg(feature = "viewer")]
mod suite_34_stats_vision_kit_orders;
#[cfg(feature = "viewer")]
mod suite_35_lairs_bounties_recap_status;
#[cfg(feature = "viewer")]
mod suite_36_bodies_cache_stats_combat;
#[cfg(feature = "viewer")]
mod suite_37_hud_orders_waves_stats;
#[cfg(feature = "viewer")]
mod suite_38_status_controls_orders_stats;
#[cfg(feature = "viewer")]
mod suite_39_aggro_chat_mana_stats_kit;
#[cfg(feature = "viewer")]
mod suite_40_modifiers_kit_aggro_teleports;
