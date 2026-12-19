//! CLI binary converting Dota 2 `.dem` / `.dem.zst` replays into `DotaOSS` `.drp` replays.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use dotaoss_dem_convert::{
    BatchOptions, ConvertOptions, DotaHighlightReceipt, convert_batch, convert_file,
    discover_dem_files, output_drp_path,
};

/// Convert Dota 2 Source 2 `.dem` / `.dem.zst` replays into valid `DotaOSS` `.drp` replays.
#[derive(Debug, Parser)]
#[command(name = "dotaoss_dem_convert", version, about)]
struct Cli {
    /// Single input `.dem` or `.dem.zst` file (mutually exclusive with `--input-dir`).
    input: Option<PathBuf>,

    /// Output `.drp` file path (for single-file conversion).
    #[arg(short = 'o', long = "output")]
    output: Option<PathBuf>,

    /// Batch mode: directory containing `.dem` / `.dem.zst` files.
    #[arg(long = "input-dir")]
    input_dir: Option<PathBuf>,

    /// Batch mode: directory where `.drp` files are written.
    #[arg(long = "output-dir")]
    output_dir: Option<PathBuf>,

    /// Batch mode: maximum number of files to convert (`0` = all).
    #[arg(long = "limit", default_value_t = 0)]
    limit: usize,

    /// Batch mode: parallel worker threads (`0` = automatic).
    #[arg(short = 'j', long = "workers", default_value_t = 0)]
    workers: usize,

    /// Write standalone match metadata to this path (single-file) or sibling `.meta` files (batch).
    #[arg(long = "meta")]
    meta: Option<PathBuf>,

    /// Batch mode: also write a sibling `.meta` file next to each `.drp`.
    #[arg(long = "write-meta", default_value_t = false)]
    write_meta: bool,

    /// Disable embedding the `dotaoss_replay::meta` trailer inside the `.drp` file.
    #[arg(long = "no-trailer", default_value_t = false)]
    no_trailer: bool,

    /// Embed seek destinations recorded from Dota for the exact input replay.
    #[arg(long, requires = "input", conflicts_with_all = ["input_dir", "no_trailer"])]
    highlight_receipt: Option<PathBuf>,

    /// Optional JSON summary output path (conversion metrics & coverage stats).
    #[arg(long = "stats-json")]
    stats_json: Option<PathBuf>,

    /// Maximum output `.drp` file size in MiB (defaults to `dotaoss_replay`'s 256 MiB ceiling).
    #[arg(long = "max-drp-mib")]
    max_drp_mib: Option<u64>,

    /// Maximum simulation ticks to emit per match.
    #[arg(long = "max-ticks")]
    max_ticks: Option<u32>,
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let mut invalid_env = None;
    let filter = match std::env::var_os(EnvFilter::DEFAULT_ENV) {
        Some(_) => match EnvFilter::try_from_default_env() {
            Ok(filter) => filter,
            Err(err) => {
                invalid_env = Some(err.to_string());
                EnvFilter::new("warn")
            }
        },
        None => EnvFilter::new("warn"),
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    if let Some(error) = invalid_env {
        tracing::warn!(error = %error, "invalid RUST_LOG filter; falling back to warn");
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_tracing();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("dotaoss_dem_convert: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    let mut conv_opts = ConvertOptions {
        trailer: !cli.no_trailer,
        meta_path: cli.meta.clone(),
        max_drp_bytes: cli.max_drp_mib.map(|m| m.saturating_mul(1 << 20)),
        dota_highlights: cli
            .highlight_receipt
            .as_deref()
            .map(DotaHighlightReceipt::open)
            .transpose()
            .map_err(|error| error.to_string())?,
        ..ConvertOptions::default()
    };
    if let Some(max_ticks) = cli.max_ticks {
        conv_opts.max_ticks = max_ticks;
    }

    if let Some(in_dir) = cli.input_dir {
        let out_dir = cli
            .output_dir
            .ok_or_else(|| "--output-dir is required with --input-dir".to_owned())?;
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;
        let mut files = discover_dem_files(&in_dir).map_err(|e| e.to_string())?;
        if cli.limit > 0 && files.len() > cli.limit {
            files.truncate(cli.limit);
        }
        let pairs: Vec<(PathBuf, PathBuf)> = files
            .into_iter()
            .map(|inp| {
                let out = output_drp_path(&inp, &out_dir);
                (inp, out)
            })
            .collect();
        let batch_opts = BatchOptions {
            convert: conv_opts,
            workers: cli.workers,
            write_meta: cli.write_meta || cli.meta.is_some(),
        };
        let report = convert_batch(&pairs, &batch_opts).map_err(|e| e.to_string())?;
        if let Some(stats_path) = cli.stats_json {
            let json = serde_json::to_string_pretty(&report)
                .map_err(|e| format!("failed to serialize batch stats: {e}"))?;
            std::fs::write(&stats_path, json)
                .map_err(|e| format!("failed to write {}: {e}", stats_path.display()))?;
        }
        eprintln!(
            "converted {}/{} files ({} failed) in {} ms ({} -> {} bytes)",
            report.succeeded,
            report.total_files,
            report.failed,
            report.elapsed_ms,
            report.total_input_bytes,
            report.total_output_drp_bytes,
        );
        if report.failed > 0 {
            return Err(format!("{} file(s) failed to convert", report.failed));
        }
        return Ok(());
    }

    let input = cli.input.ok_or_else(|| {
        "specify either <INPUT> -o <OUTPUT.drp> or --input-dir/--output-dir".to_owned()
    })?;
    let output = cli.output.unwrap_or_else(|| {
        output_drp_path(&input, input.parent().unwrap_or(std::path::Path::new(".")))
    });
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let stats = convert_file(&input, &output, &conv_opts).map_err(|e| e.to_string())?;
    if let Some(stats_path) = cli.stats_json {
        let json = serde_json::to_string_pretty(&stats)
            .map_err(|e| format!("failed to serialize stats: {e}"))?;
        std::fs::write(&stats_path, json)
            .map_err(|e| format!("failed to write {}: {e}", stats_path.display()))?;
    }
    eprintln!(
        "match {} ({}): {} snapshots, {} events, {} orders, {} -> {} bytes in {} ms",
        stats.match_id,
        stats.winner,
        stats.snapshots_emitted,
        stats.events_emitted,
        stats.orders_emitted,
        stats.input_bytes,
        stats.output_drp_bytes,
        stats.elapsed_ms,
    );
    Ok(())
}
