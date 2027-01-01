//! Convert Dota 2 Source 2 `.dem` (and `.dem.zst`) replays into valid `DotaOSS` `.drp` replays
//! with optional `dotaoss_replay::meta` trailers.
//!
//! # Guarantees
//! - **Deterministic**: converting the same `.dem` input twice yields byte-for-byte identical
//!   `.drp` and `.meta` output.
//! - **Bounded**: untrusted or truncated/corrupted inputs fail cleanly with [`ConvertError`]
//!   without panicking, under explicit file-size, unpacked-size, and tick caps.
//! - **Isolated dependency**: only this crate depends on `dotadem`; core `DotaOSS` crates remain
//!   independent of Source 2 replay decoding.

#![forbid(unsafe_code)]

mod ability_bar;
mod attack_damage;
mod barriers;
#[cfg(feature = "viewer")]
mod camera;
mod catalogue;
mod chat;
mod combat_units;
mod convert;
mod derived_stats;
mod draft;
mod effect_terms;
mod events;
mod fields;
mod ground_effects;
mod highlights;
mod kit;
mod map_data;
mod modifiers;
mod orders;
mod projectiles;
pub mod stats;
mod upgrade_choice;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;
use thiserror::Error;

pub use convert::{convert_buffered, convert_file, convert_reader, convert_reader_buffered};
pub use highlights::DotaHighlightReceipt;
pub use stats::{BatchFileResult, BatchReport, ConvertStats, OrderCoverage, VisibilityStats};

/// The single Dota 2 replay header build number (`CDemoFileHeader::build_num`) supported by this
/// converter (the current Dota 7.42a header build).
pub const SUPPORTED_BUILD_NUM: i32 = 10_996;

/// Default hard cap on compressed/raw input file size (512 MiB).
pub const DEFAULT_MAX_INPUT_BYTES: u64 = 512 << 20;
/// Default hard cap on unpacked `.dem` byte stream size (1 GiB).
pub const DEFAULT_MAX_UNPACKED_DEM_BYTES: u64 = 1024 << 20;
/// Default hard cap on emitted simulation ticks (3 hours at 30 Hz).
pub const DEFAULT_MAX_TICKS: u32 = 3 * 60 * 60 * 30;

/// Options controlling `.dem` -> `.drp` conversion.
#[derive(Clone, Debug)]
pub struct ConvertOptions {
    /// Maximum size of the input file in bytes.
    pub max_input_bytes: u64,
    /// Maximum unpacked `.dem` stream bytes allowed from `.dem` or `.dem.zst`.
    pub max_unpacked_dem_bytes: u64,
    /// Optional cap on the written `.drp` file size (defaults to `DEFAULT_REPLAY_MAX_BYTES`).
    pub max_drp_bytes: Option<u64>,
    /// Hard cap on emitted snapshots/ticks.
    pub max_ticks: u32,
    /// Whether to append the `dotaoss_replay::meta` trailer to the `.drp` file.
    pub trailer: bool,
    /// Optional standalone `.meta` file output path.
    pub meta_path: Option<PathBuf>,
    /// Replace player display names with anonymous team/seat labels (default `true`).
    pub anonymize_names: bool,
    /// Optional seek destinations witnessed in Dota for these exact input bytes.
    ///
    /// Populating this field requires the `viewer` feature; passing `Some(_)` without `viewer`
    /// fails with [`ConvertError::Highlights`].
    pub dota_highlights: Option<DotaHighlightReceipt>,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_unpacked_dem_bytes: DEFAULT_MAX_UNPACKED_DEM_BYTES,
            max_drp_bytes: None,
            max_ticks: DEFAULT_MAX_TICKS,
            trailer: true,
            meta_path: None,
            anonymize_names: true,
            dota_highlights: None,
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
    /// Also write a sibling `.meta` file next to each `.drp`.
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
    #[error("Dota highlight receipt: {0}")]
    Highlights(String),
    /// The converter supports only [`SUPPORTED_BUILD_NUM`].
    #[error(
        "unsupported Dota replay build (demo header build {}); only build {supported} is supported",
        build.map_or("missing".to_owned(), |build| build.to_string())
    )]
    UnsupportedBuild { build: Option<i32>, supported: i32 },
    #[error("the replay has a second demo header")]
    RepeatedHeader,
    #[error(
        "the replay's map has {found} trees where that of its build (demo header build {build}) has {expected}"
    )]
    UnknownForest {
        build: i32,
        found: usize,
        expected: usize,
    },
    #[error("demo contained no playable match roster or ticks")]
    NoMatchData,
    #[error("thread pool error: {0}")]
    ThreadPool(String),
    /// Only in a batch, where a recording that trips the converter must not end the others.
    #[error("the converter panicked on this replay, the place is in its error output")]
    Panicked,
}

/// Converts a list of `(input, output)` pairs in parallel using a bounded `rayon` pool,
/// returning a deterministic report ordered by input path.
pub fn convert_batch(
    pairs: &[(PathBuf, PathBuf)],
    options: &BatchOptions,
) -> Result<BatchReport, ConvertError> {
    convert_batch_with(pairs, options, convert_file)
}

fn convert_batch_with<F>(
    pairs: &[(PathBuf, PathBuf)],
    options: &BatchOptions,
    convert_one: F,
) -> Result<BatchReport, ConvertError>
where
    F: Fn(&Path, &Path, &ConvertOptions) -> Result<ConvertStats, ConvertError> + Sync,
{
    let start = Instant::now();
    let mut sorted: Vec<(PathBuf, PathBuf)> = pairs.to_vec();
    sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    let run = || -> Vec<BatchFileResult> {
        sorted
            .par_iter()
            .map(|(inp, out)| {
                if let Some(parent) = out.parent()
                    && !parent.as_os_str().is_empty()
                    && let Err(err) = std::fs::create_dir_all(parent)
                {
                    return BatchFileResult {
                        input: inp.display().to_string(),
                        output: out.display().to_string(),
                        ok: false,
                        error: Some(format!(
                            "failed to create output directory {}: {err}",
                            parent.display()
                        )),
                        stats: None,
                    };
                }
                let mut opts = options.convert.clone();
                opts.meta_path = options.write_meta.then(|| out.with_extension("meta"));
                let converted = catch_unwind(AssertUnwindSafe(|| convert_one(inp, out, &opts)));
                match converted.unwrap_or(Err(ConvertError::Panicked)) {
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
                report.total_output_drp_bytes += s.output_drp_bytes;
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

/// Computes the `.drp` output path inside `output_dir` for an input `.dem` or `.dem.zst` file.
pub fn output_drp_path(input: &Path, output_dir: &Path) -> PathBuf {
    let fname = input
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("replay");
    let stem = fname
        .strip_suffix(".dem.zst")
        .or_else(|| fname.strip_suffix(".dem"))
        .unwrap_or(fname);
    output_dir.join(format!("{stem}.drp"))
}

fn is_dem_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.ends_with(".dem") || n.ends_with(".dem.zst"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{Fixed, Vec2};

    #[test]
    fn source2_coord_conversion_clamps_within_map_bounds() {
        let center = fields::source2_to_vec2(0.0, 0.0);
        assert_eq!(center, Vec2::from_ints(9216, 9216));

        let low = fields::source2_to_vec2(-50_000.0, -50_000.0);
        assert_eq!(low, Vec2::ZERO);

        let high = fields::source2_to_vec2(50_000.0, 50_000.0);
        let max_raw =
            (dotaoss_core::rules::GRID_CELLS as i32 * dotaoss_core::rules::GRID_CELL_SIZE) * 65536
                - 1;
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
            Some(dotaoss_proto::ItemId::BLINK_DAGGER)
        );
        assert_eq!(
            cat.item_by_valve_id(46),
            Some(dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL)
        );
        assert_eq!(
            cat.item_by_valve_id(41),
            Some(dotaoss_proto::ItemId::BOTTLE)
        );
        assert_eq!(
            cat.item_by_valve_id(63),
            Some(dotaoss_proto::ItemId::POWER_TREADS)
        );
        assert_eq!(
            cat.hero_by_valve_id(1),
            Some(dotaoss_proto::HeroId::ANTIMAGE)
        );
        assert_eq!(cat.hero_by_valve_id(2), Some(dotaoss_proto::HeroId::AXE));
        assert_eq!(
            cat.hero_by_name("CDOTA_Unit_Hero_Nevermore"),
            Some(dotaoss_proto::HeroId::SHADOW_FIEND)
        );
        assert_eq!(
            cat.hero_by_name("CDOTA_Unit_Hero_QueenOfPain"),
            Some(dotaoss_proto::HeroId::QUEEN_OF_PAIN)
        );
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
        let out =
            std::env::temp_dir().join(format!("dotaoss-dem-corrupt-{}.drp", std::process::id()));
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

        if let Err(err) = std::fs::remove_file(&out) {
            assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
        }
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

    #[test]
    fn a_strike_due_between_two_ticks_falls_on_the_later() {
        let tick = |tick: f32| tick / 30.0;
        assert_eq!(fields::ticks_since(tick(39_341.0), tick(39_342.0)), 1);
        assert_eq!(fields::ticks_since(tick(39_340.67), tick(39_342.0)), 1);
        assert_eq!(fields::ticks_since(tick(39_341.5), tick(39_342.0)), 0);
        assert_eq!(fields::ticks_since(tick(39_343.0), tick(39_342.0)), 0);
    }

    #[test]
    fn resolve_horn_time_preserves_smooth_pregame_clock() {
        let pregame_ticks = 2700;
        let horn = fields::resolve_horn_time(0.0, 219.633, 129.633, 4, pregame_ticks);
        assert!((horn - 219.633).abs() < 1e-3);
        assert_eq!(fields::game_time_to_tick(129.633, horn, pregame_ticks), 0);
        assert_eq!(
            fields::game_time_to_tick(174.633, horn, pregame_ticks),
            1350
        );
        assert_eq!(
            fields::game_time_to_tick(219.633, horn, pregame_ticks),
            2700
        );

        let horn_fb = fields::resolve_horn_time(0.0, 0.0, 129.633, 4, pregame_ticks);
        assert!((horn_fb - 219.633).abs() < 1e-3);

        let horn_live = fields::resolve_horn_time(219.667, 219.633, 129.633, 5, pregame_ticks);
        assert!((horn_live - 219.667).abs() < 1e-3);
    }

    #[test]
    fn item_timers_compute_disassembly_aegis_and_bottle_windows() {
        assert_eq!(fields::disassembly_window_left(100.0, 104.0), 180);
        assert_eq!(fields::disassembly_window_left(100.0, 110.5), 0);
        assert_eq!(fields::disassembly_window_left(0.0, 10.0), 0);

        assert_eq!(fields::aegis_expires_in(200.0, 200.0), Some(9000));
        assert_eq!(fields::aegis_expires_in(200.0, 490.0), Some(300));
        assert_eq!(fields::aegis_expires_in(200.0, 505.0), None);

        assert_eq!(fields::bottle_rune_ticks_left(300.0, 300.0), 2700);
        assert_eq!(fields::bottle_rune_ticks_left(300.0, 330.0), 1800);
        assert_eq!(fields::bottle_rune_ticks_left(300.0, 400.0), 1);
    }

    #[test]
    fn catalogue_aliases_resolve_to_valid_dotaoss_core_ids() {
        let cat = catalogue::catalogue();
        assert_eq!(
            cat.item_by_key("item_divine_regalia_broken"),
            cat.item_by_key("item_divine_regalia")
        );
        assert_eq!(
            cat.ability_by_key("courier_take_stash_and_transfer_items"),
            Some(dotaoss_proto::AbilityId::COURIER_TAKE_STASH_AND_TRANSFER)
        );
        assert_eq!(
            cat.ability_by_key("courier_return_stash_items"),
            Some(dotaoss_proto::AbilityId::COURIER_RETURN_STASH)
        );
        assert_eq!(
            cat.ability_by_key("courier_go_to_secretshop"),
            Some(dotaoss_proto::AbilityId::COURIER_GO_TO_SECRET_SHOP)
        );
        assert_eq!(
            cat.ability_by_key("courier_autodeliver"),
            Some(dotaoss_proto::AbilityId::COURIER_AUTODELIVER)
        );
        assert_eq!(
            cat.effect_by_key("modifier_tower_aura_bonus"),
            cat.effect_by_key("modifier_tower_armor_bonus")
        );
        assert_eq!(
            cat.effect_by_key("modifier_templar_assassin_inner_peace_passive"),
            cat.effect_by_key("modifier_templar_assassin_inner_peace")
        );
    }

    #[test]
    fn ability_learnable_matches_dotaoss_core_rules_including_passives_and_floors() {
        // Passive basic ability (Anti-Mage Mana Break) is learnable at level 1 with 1 skill point.
        assert!(kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_BREAK,
            0,
            4,
            1,
            1,
            true
        ));
        // Second rank requires hero level 3.
        assert!(!kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_BREAK,
            1,
            4,
            2,
            1,
            true
        ));
        assert!(kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_BREAK,
            1,
            4,
            3,
            1,
            true
        ));
        // Ultimate requires hero level 6.
        assert!(!kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_VOID,
            0,
            3,
            5,
            1,
            true
        ));
        assert!(kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_VOID,
            0,
            3,
            6,
            1,
            true
        ));
        // Illusions / clones cannot directly spend skill points.
        assert!(!kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::MANA_BREAK,
            0,
            4,
            1,
            1,
            false
        ));
        // Linked non-learnable sub-abilities (e.g. Morphling Strength Shift) are never learnable.
        assert!(!kit::compute_ability_learnable(
            dotaoss_proto::AbilityId::ATTRIBUTE_SHIFT_STR,
            0,
            4,
            6,
            1,
            true
        ));
    }

    #[test]
    fn talent_eligibility_matches_tier_floors_and_attribute_bonus() {
        use dotaoss_proto::{HeroId, TalentSlot, Talents};

        let (m9, a9) =
            kit::compute_talent_eligibility(HeroId::AXE, Talents::default(), 0, 9, 1, true);
        assert_eq!(m9, Talents::default());
        assert!(a9, "attribute bonus rank 1 opens by level 2");

        let (m10_no_pts, a10_no_pts) =
            kit::compute_talent_eligibility(HeroId::AXE, Talents::default(), 0, 10, 0, true);
        assert!(
            m10_no_pts.has(TalentSlot::of::<0>()) && m10_no_pts.has(TalentSlot::of::<1>()),
            "Dota 7.40+ tier talents do not spend m_iAbilityPoints"
        );
        assert!(!a10_no_pts);

        let (m10, _) =
            kit::compute_talent_eligibility(HeroId::AXE, Talents::default(), 0, 10, 1, true);
        assert!(m10.has(TalentSlot::of::<0>()) && m10.has(TalentSlot::of::<1>()));
        assert!(!m10.has(TalentSlot::of::<2>()));

        let learned0 = Talents::default()
            .with(TalentSlot::of::<0>())
            .expect("valid talent slot");
        let (m10_after, _) = kit::compute_talent_eligibility(HeroId::AXE, learned0, 0, 10, 1, true);
        assert_eq!(m10_after, Talents::default());

        let (m27, _) = kit::compute_talent_eligibility(HeroId::AXE, learned0, 0, 27, 1, true);
        assert!(
            m27.has(TalentSlot::of::<1>()),
            "level 27 unlocks remaining tier-0 talent"
        );
    }

    #[test]
    fn derived_hero_stats_match_dotaoss_core_combat_formulas() {
        use dotaoss_proto::{Attributes, HeroId, HeroUpgrades, ItemId, ItemView, SlotId};

        let attrs = Attributes {
            strength: Fixed::from_int(25),
            agility: Fixed::from_int(30),
            intelligence: Fixed::from_int(20),
        };
        let gem = ItemView {
            id: ItemId::GEM_OF_TRUE_SIGHT,
            charges: None,
            mode: None,
            on: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            level: 1,
            own: Some(dotaoss_proto::OwnItemView {
                cooldown: None,
                recharge_left: dotaoss_proto::Ticks::ZERO,
                mute_left: dotaoss_proto::Ticks::ZERO,
                mana_cost: 0,
                range: Some(0),
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        };
        let boots = ItemView {
            id: catalogue::catalogue()
                .item_by_key("item_boots")
                .expect("item_boots"),
            ..gem
        };
        let items = vec![Some(boots), Some(gem), None, None, None, None];
        let upgrades = HeroUpgrades {
            moon_shard: true,
            ..HeroUpgrades::default()
        };
        let stats = derived_stats::tests::compute_hero_derived_stats(
            HeroId::ANTIMAGE,
            false,
            false,
            true,
            attrs,
            Some(1.0),
            Some(25.0),
            310,
            800,
            Some(1.4),
            &items,
            None,
            None,
            upgrades,
            modifiers::UnitModifierFlags::default(),
            &[],
        );
        // Armor = base(1) + 30 agility / 6.
        // Fixed point rounds the 1/6 armor per agility down: epsilon for that rounding only.
        assert!(
            (stats.armor.to_f32() - 6.0).abs() < 1e-3,
            "{:?}",
            stats.armor
        );
        // Attack speed = base(100) + agi(30) + moon_shard(60) = 190.
        assert_eq!(stats.attack_speed, 190);
        // Magic resist = base(25%) + 20 intelligence * 0.125% = 27.5%.
        assert_eq!(stats.magic_resist, Fixed::from_ratio(275, 1000));
        // Move speed includes Anti-Mage base (315) + Boots of Speed (+45).
        assert_eq!(stats.move_speed, Fixed::from_int(360));
        // Night vision includes consumed Moon Shard (+200).
        assert_eq!(stats.vision_radius, Fixed::from_int(1000));
        // Active Gem grants 900 true sight radius on real hero.
        assert_eq!(stats.true_sight_radius, Fixed::from_int(900));

        // Gem must NOT grant true sight on an illusion.
        let ill_stats = derived_stats::tests::compute_hero_derived_stats(
            HeroId::ANTIMAGE,
            false,
            true,
            true,
            attrs,
            Some(1.0),
            Some(25.0),
            310,
            800,
            Some(1.4),
            &items,
            None,
            None,
            HeroUpgrades::default(),
            modifiers::UnitModifierFlags::default(),
            &[],
        );
        assert_eq!(ill_stats.true_sight_radius, Fixed::ZERO);
    }

    #[test]
    fn kez_sai_and_tiny_toss_tree_resolve_learnable_via_learn_group() {
        use dotaoss_proto::AbilityId;
        // Kez Sai abilities carry `hidden: true` in `dotaoss_core`, but share learn groups with Katana.
        assert!(kit::compute_ability_learnable(
            AbilityId::FALCON_RUSH,
            0,
            4,
            1,
            1,
            true
        ));
        assert!(kit::compute_ability_learnable(
            AbilityId::RAVENS_VEIL,
            0,
            3,
            6,
            1,
            true
        ));
        assert!(!kit::compute_ability_learnable(
            AbilityId::RAVENS_VEIL,
            0,
            3,
            5,
            1,
            true
        ));
        // Tiny Toss Tree replaces Tree Grab while holding a tree and levels the shared group.
        assert!(kit::compute_ability_learnable(
            AbilityId::TINY_TOSS_TREE,
            1,
            4,
            3,
            1,
            true
        ));
    }

    #[test]
    fn projectile_coords_clamp_within_client_margin() {
        let clamped_lo = fields::source2_to_projectile_vec2(-100_000.0, -100_000.0);
        let clamped_hi = fields::source2_to_projectile_vec2(100_000.0, 100_000.0);
        let map_size = dotaoss_core::rules::GRID_CELLS as i32 * dotaoss_core::rules::GRID_CELL_SIZE;
        assert_eq!(clamped_lo.x.raw, -2_048 * 65536);
        assert_eq!(clamped_hi.x.raw, (map_size + 2_048) * 65536 - 1);
    }

    #[test]
    fn a_panicking_file_fails_alone_and_preserves_batch_report_and_siblings() {
        let pairs: Vec<(PathBuf, PathBuf)> = ["a", "b", "c"]
            .into_iter()
            .map(|name| {
                (
                    PathBuf::from(format!("{name}.dem")),
                    PathBuf::from(format!("{name}.drp")),
                )
            })
            .collect();
        for workers in [1, 2] {
            let options = BatchOptions {
                workers,
                ..BatchOptions::default()
            };
            let report = convert_batch_with(&pairs, &options, |inp, _out, _opts| {
                if inp.ends_with("b.dem") {
                    panic!("simulated converter panic");
                }
                Ok(ConvertStats {
                    input_bytes: 100,
                    output_drp_bytes: 50,
                    ..ConvertStats::default()
                })
            })
            .expect("batch report");
            assert_eq!(
                (report.total_files, report.succeeded, report.failed),
                (3, 2, 1)
            );
            assert_eq!(
                (report.total_input_bytes, report.total_output_drp_bytes),
                (200, 100)
            );
            assert!(report.files[0].ok && report.files[2].ok);
            assert!(!report.files[1].ok);
            assert_eq!(
                report.files[1].error.as_deref(),
                Some(ConvertError::Panicked.to_string().as_str())
            );
        }
    }
}
