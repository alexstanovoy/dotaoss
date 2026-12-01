//! Convert Dota 2 Source 2 `.dem` (and `.dem.zst`) replays into valid `bota` `.brp` replays
//! with optional `bota_replay::meta` trailers.
//!
//! # Guarantees
//! - **Deterministic**: converting the same `.dem` input twice yields byte-for-byte identical
//!   `.brp` and `.meta` output.
//! - **Bounded**: untrusted or truncated/corrupted inputs fail cleanly with [`ConvertError`]
//!   without panicking, under explicit file-size, unpacked-size, and tick caps.
//! - **Isolated dependency**: only this crate depends on `dotadem`; core `bota` crates remain
//!   independent of Source 2 replay decoding.

#![forbid(unsafe_code)]

mod catalogue;
mod convert;
mod events;
mod fields;
mod kit;
mod map_data;
mod modifiers;
mod orders;
mod projectiles;
pub mod stats;
mod tree_crosswalk;
mod valve_heroes;
mod valve_items;

use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;
use thiserror::Error;

pub use convert::{convert_file, convert_reader};
pub use stats::{BatchFileResult, BatchReport, ConvertStats, OrderCoverage, VisibilityStats};

/// Default hard cap on compressed/raw input file size (512 MiB).
pub const DEFAULT_MAX_INPUT_BYTES: u64 = 512 << 20;
/// Default hard cap on unpacked `.dem` byte stream size (1 GiB).
pub const DEFAULT_MAX_UNPACKED_DEM_BYTES: u64 = 1024 << 20;
/// Default hard cap on emitted simulation ticks (3 hours at 30 Hz).
pub const DEFAULT_MAX_TICKS: u32 = 3 * 60 * 60 * 30;

/// Options controlling `.dem` -> `.brp` conversion.
#[derive(Clone, Debug)]
pub struct ConvertOptions {
    /// Maximum size of the input file in bytes.
    pub max_input_bytes: u64,
    /// Maximum unpacked `.dem` stream bytes allowed from `.dem` or `.dem.zst`.
    pub max_unpacked_dem_bytes: u64,
    /// Optional cap on the written `.brp` file size (defaults to `DEFAULT_REPLAY_MAX_BYTES`).
    pub max_brp_bytes: Option<u64>,
    /// Hard cap on emitted snapshots/ticks.
    pub max_ticks: u32,
    /// Whether to append the `bota_replay::meta` trailer to the `.brp` file.
    pub trailer: bool,
    /// Optional standalone `.meta` file output path.
    pub meta_path: Option<PathBuf>,
    /// Replace player display names with anonymous team/seat labels (default `true`).
    pub anonymize_names: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_unpacked_dem_bytes: DEFAULT_MAX_UNPACKED_DEM_BYTES,
            max_brp_bytes: None,
            max_ticks: DEFAULT_MAX_TICKS,
            trailer: true,
            meta_path: None,
            anonymize_names: true,
        }
    }
}

/// Options for batch conversion of a directory or explicit file list.
#[derive(Clone, Debug, Default)]
pub struct BatchOptions {
    /// Per-file conversion options (`meta_path` is ignored in batch mode; use `write_meta`).
    pub convert: ConvertOptions,
    /// Number of parallel worker threads (`0` uses available CPU parallelism).
    pub workers: usize,
    /// Also write a sibling `.meta` file next to each `.brp`.
    pub write_meta: bool,
}

/// Errors returned when converting a `.dem` replay fails.
#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("input file size {size} bytes exceeds limit of {limit} bytes")]
    InputTooLarge { size: u64, limit: u64 },
    #[error("input stream is truncated before header")]
    TruncatedInput,
    #[error("zstd decompression error: {0}")]
    Decompress(String),
    #[error("Source 2 demo decode error: {0}")]
    Demo(String),
    #[error("demo contained no playable match roster or ticks")]
    NoMatchData,
    #[error("thread pool error: {0}")]
    ThreadPool(String),
}

/// Converts a list of `(input, output)` pairs in parallel using a bounded `rayon` pool,
/// returning a deterministic report ordered by input path.
pub fn convert_batch(
    pairs: &[(PathBuf, PathBuf)],
    options: &BatchOptions,
) -> Result<BatchReport, ConvertError> {
    let start = Instant::now();
    let mut sorted: Vec<(PathBuf, PathBuf)> = pairs.to_vec();
    sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    let run = || -> Vec<BatchFileResult> {
        sorted
            .par_iter()
            .map(|(inp, out)| {
                if let Some(parent) = out.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                let mut opts = options.convert.clone();
                opts.meta_path = options.write_meta.then(|| out.with_extension("meta"));
                match convert_file(inp, out, &opts) {
                    Ok(stats) => BatchFileResult {
                        input: inp.display().to_string(),
                        output: out.display().to_string(),
                        ok: true,
                        error: None,
                        stats: Some(stats),
                    },
                    Err(err) => BatchFileResult {
                        input: inp.display().to_string(),
                        output: out.display().to_string(),
                        ok: false,
                        error: Some(err.to_string()),
                        stats: None,
                    },
                }
            })
            .collect()
    };

    let files = if options.workers > 0 {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(options.workers)
            .build()
            .map_err(|e| ConvertError::ThreadPool(e.to_string()))?;
        pool.install(run)
    } else {
        run()
    };

    let mut report = BatchReport {
        total_files: files.len(),
        elapsed_ms: start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
        ..BatchReport::default()
    };
    for f in &files {
        if f.ok {
            report.succeeded += 1;
            if let Some(s) = &f.stats {
                report.total_input_bytes += s.input_bytes;
                report.total_output_brp_bytes += s.output_brp_bytes;
            }
        } else {
            report.failed += 1;
        }
    }
    report.files = files;
    Ok(report)
}

/// Discovers `.dem` and `.dem.zst` files directly inside `dir`, sorted deterministically.
pub fn discover_dem_files(dir: &Path) -> Result<Vec<PathBuf>, ConvertError> {
    let entries = std::fs::read_dir(dir).map_err(|e| ConvertError::Io {
        path: dir.display().to_string(),
        source: e,
    })?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| ConvertError::Io {
            path: dir.display().to_string(),
            source: e,
        })?;
        let path = entry.path();
        if path.is_file() && is_dem_path(&path) {
            files.push(path);
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// Computes the `.brp` output path inside `output_dir` for an input `.dem` or `.dem.zst` file.
pub fn output_brp_path(input: &Path, output_dir: &Path) -> PathBuf {
    let fname = input
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("replay");
    let stem = fname
        .strip_suffix(".dem.zst")
        .or_else(|| fname.strip_suffix(".dem"))
        .unwrap_or(fname);
    output_dir.join(format!("{stem}.brp"))
}

fn is_dem_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.ends_with(".dem") || n.ends_with(".dem.zst"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{Fixed, Vec2};

    #[test]
    fn source2_coord_conversion_clamps_within_map_bounds() {
        let center = fields::source2_to_vec2(0.0, 0.0);
        assert_eq!(center, Vec2::from_ints(9216, 9216));

        let low = fields::source2_to_vec2(-50_000.0, -50_000.0);
        assert_eq!(low, Vec2::ZERO);

        let high = fields::source2_to_vec2(50_000.0, 50_000.0);
        let max_raw =
            (bota_core::rules::GRID_CELLS as i32 * bota_core::rules::GRID_CELL_SIZE) * 65536 - 1;
        assert_eq!(high.x.raw, max_raw);
        assert_eq!(high.y.raw, max_raw);

        let nan = fields::source2_to_vec2(f64::NAN, f64::INFINITY);
        assert_eq!(nan, Vec2::ZERO);
    }

    #[test]
    fn yaw_degrees_convert_to_brads() {
        assert_eq!(fields::yaw_deg_to_angle(0.0).brads, 0);
        assert_eq!(fields::yaw_deg_to_angle(90.0).brads, 16384);
        assert_eq!(fields::yaw_deg_to_angle(180.0).brads, 32768);
        assert_eq!(fields::yaw_deg_to_angle(-90.0).brads, 49152);
        assert_eq!(fields::yaw_deg_to_angle(f32::NAN).brads, 0);
    }

    #[test]
    fn valve_item_and_hero_tables_resolve_core_entries() {
        let cat = catalogue::catalogue();
        assert_eq!(
            cat.item_by_valve_id(1),
            Some(bota_proto::ItemId::BLINK_DAGGER)
        );
        assert_eq!(
            cat.item_by_valve_id(46),
            Some(bota_proto::ItemId::TOWN_PORTAL_SCROLL)
        );
        assert_eq!(cat.item_by_valve_id(41), Some(bota_proto::ItemId::BOTTLE));
        assert_eq!(
            cat.item_by_valve_id(63),
            Some(bota_proto::ItemId::POWER_TREADS)
        );
        assert_eq!(cat.hero_by_valve_id(1), Some(bota_proto::HeroId::ANTIMAGE));
        assert_eq!(cat.hero_by_valve_id(2), Some(bota_proto::HeroId::AXE));
        assert_eq!(
            cat.hero_by_name("CDOTA_Unit_Hero_Nevermore"),
            Some(bota_proto::HeroId::SHADOW_FIEND)
        );
        assert_eq!(
            cat.hero_by_name("CDOTA_Unit_Hero_QueenOfPain"),
            Some(bota_proto::HeroId::QUEEN_OF_PAIN)
        );
    }

    #[test]
    fn dota_map_data_and_tree_crosswalk_are_bijective() {
        let map = map_data::dota_map_data();
        assert_eq!(map.trees.len(), map_data::world_tree_count());
        assert!(!map.terrain_rle.is_empty());
        assert!(!map.opaque_cells.is_empty());
        let mut seen = vec![false; map.trees.len()];
        for trm_id in 0..map.trees.len() {
            let bota_idx = map_data::trm_to_bota_tree(trm_id).expect("valid tree index") as usize;
            assert!(!seen[bota_idx], "duplicate crosswalk target {bota_idx}");
            seen[bota_idx] = true;
        }
        assert!(seen.into_iter().all(|v| v));
    }

    #[test]
    fn modifier_ticks_respect_left_le_total_invariant() {
        assert_eq!(fields::modifier_ticks(10.0, 5.0, 12.0), Some((90, 150)));
        assert_eq!(fields::modifier_ticks(10.0, 5.0, 9.0), Some((150, 150)));
        assert_eq!(fields::modifier_ticks(10.0, 5.0, 20.0), Some((0, 150)));
        assert_eq!(fields::modifier_ticks(10.0, -1.0, 12.0), None);
        assert_eq!(fields::modifier_ticks(f32::NAN, 5.0, 12.0), None);
    }

    #[test]
    fn truncated_and_corrupted_inputs_return_err_without_panicking() {
        let out = std::env::temp_dir().join(format!("bota-dem-corrupt-{}.brp", std::process::id()));
        let opts = ConvertOptions::default();

        // Empty input
        assert!(convert_reader(std::io::Cursor::new(Vec::<u8>::new()), &out, &opts).is_err());

        // Bad magic
        assert!(
            convert_reader(
                std::io::Cursor::new(b"NOTADEM!1234567890".to_vec()),
                &out,
                &opts
            )
            .is_err()
        );

        // Valid PBDEMS2 magic but truncated header
        assert!(
            convert_reader(
                std::io::Cursor::new(b"PBDEMS2\0\x01\x02".to_vec()),
                &out,
                &opts
            )
            .is_err()
        );

        // Valid PBDEMS2 16-byte header with corrupt frame varint/payload
        let mut bad_dem = b"PBDEMS2\0\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        bad_dem.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        assert!(convert_reader(std::io::Cursor::new(bad_dem), &out, &opts).is_err());

        // Valid zstd magic followed by garbage
        let bad_zst = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 0x01, 0x02, 0x03];
        assert!(convert_reader(std::io::Cursor::new(bad_zst), &out, &opts).is_err());

        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn fixed_and_pct_conversions_guard_non_finite() {
        assert_eq!(
            fields::f32_to_fixed(2.5),
            Fixed {
                raw: 2 * 65536 + 32768
            }
        );
        assert_eq!(fields::f32_to_fixed(f32::NAN), Fixed::ZERO);
        assert_eq!(fields::pct_to_fixed(25.0), Fixed { raw: 16384 });
        assert_eq!(fields::pct_to_fixed(f32::INFINITY), Fixed::ZERO);
    }
}
