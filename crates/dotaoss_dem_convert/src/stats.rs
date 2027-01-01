//! Conversion diagnostics, throughput metrics, and coverage statistics (`--stats-json`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Order decoding coverage across opcodes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderCoverage {
    pub total_messages: u64,
    pub mapped_total: u64,
    pub unmapped_total: u64,
    pub ignored_total: u64,
    pub mapped_by_opcode: BTreeMap<String, u64>,
    pub unmapped_by_reason: BTreeMap<String, u64>,
    /// The same unmapped orders, split by the entity key they named and the unit that issued
    /// them: `<opcode>:<entity key or "entity_unknown">:<"hero" or "other_unit">`. A move names
    /// its destination slot too, and an order that never reached its opcode keeps its reason.
    /// It sums to `unmapped_total`.
    #[serde(default)]
    pub unmapped_detail: BTreeMap<String, u64>,
    pub ignored_by_opcode: BTreeMap<String, u64>,
}

impl OrderCoverage {
    pub(crate) fn record_mapped(&mut self, name: &str) {
        self.mapped_total += 1;
        *self.mapped_by_opcode.entry(name.to_owned()).or_insert(0) += 1;
    }

    pub(crate) fn record_unmapped(&mut self, reason: &str) {
        self.record_unmapped_detail(reason, reason.to_owned());
    }

    pub(crate) fn record_unmapped_detail(&mut self, reason: &str, detail: String) {
        self.unmapped_total += 1;
        *self
            .unmapped_by_reason
            .entry(reason.to_owned())
            .or_insert(0) += 1;
        *self.unmapped_detail.entry(detail).or_insert(0) += 1;
    }

    pub(crate) fn record_ignored(&mut self, name: &str) {
        self.ignored_total += 1;
        *self.ignored_by_opcode.entry(name.to_owned()).or_insert(0) += 1;
    }
}

/// Fog-of-war `seen_by` statistics across all emitted unit observations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityStats {
    pub enemy_hero_obs_total: u64,
    pub enemy_hero_obs_visible: u64,
    pub enemy_hero_obs_hidden: u64,
    pub enemy_ward_obs_total: u64,
    pub enemy_ward_obs_visible: u64,
    pub neutral_obs_total: u64,
    pub neutral_obs_visible_radiant: u64,
    pub neutral_obs_visible_dire: u64,
}

/// Complete per-match conversion statistics returned by [`crate::convert_file`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertStats {
    pub match_id: u64,
    pub build_num: i32,
    pub winner: String,
    pub finished: bool,
    pub truncated: bool,
    pub pregame_swaps_discarded: u32,
    pub input_bytes: u64,
    pub output_drp_bytes: u64,
    pub output_unpacked_bytes: u64,
    pub elapsed_ms: u64,
    pub demo_frames: u64,
    pub snapshots_emitted: u64,
    pub last_tick: u32,
    pub duration_ticks: u32,
    pub events_emitted: u64,
    pub order_batches_emitted: u64,
    pub orders_emitted: u64,
    pub leaves_emitted: u64,
    pub heroes: Vec<String>,
    pub unit_observations_by_kind: BTreeMap<String, u64>,
    pub unmapped_unit_classes: BTreeMap<String, u64>,
    pub items_mapped: u64,
    pub items_unmapped: u64,
    pub abilities_mapped: u64,
    pub abilities_unmapped: u64,
    pub effects_mapped: u64,
    pub effects_unmapped: u64,
    pub neutrals_mapped: u64,
    pub neutrals_unmapped: u64,
    pub projectiles_emitted: u64,
    pub runes_emitted: u64,
    pub loot_emitted: u64,
    pub trees_felled_max: u32,
    pub structures_destroyed: u64,
    pub hero_deaths: u64,
    pub boss_falls: u64,
    #[serde(default)]
    pub combat_log_errors: u64,
    #[serde(default)]
    pub modifier_errors: u64,
    pub orders: OrderCoverage,
    pub visibility: VisibilityStats,
}

/// Summary of one file in a batch conversion.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchFileResult {
    pub input: String,
    pub output: String,
    pub ok: bool,
    pub error: Option<String>,
    pub stats: Option<ConvertStats>,
}

/// Aggregated report returned by [`crate::convert_batch`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatchReport {
    pub total_files: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub total_input_bytes: u64,
    pub total_output_drp_bytes: u64,
    pub elapsed_ms: u64,
    pub files: Vec<BatchFileResult>,
}
