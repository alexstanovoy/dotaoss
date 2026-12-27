//! Deterministic `DATA_ID` input discovery and hashing for `crates/dotaoss_data/`.
//!
//! Kept free of `hero_codegen` so callers that only need `DATA_ID` and the tracked file list
//! (such as `dotaoss_core`'s `rules_source` integration test) never load `hero_codegen.rs` twice.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sha2::{Digest, Sha256};

pub struct DataFiles {
    pub data_id: [u8; 32],
    pub files: BTreeSet<String>,
    #[allow(
        dead_code,
        reason = "shared between build.rs and core rules_source test"
    )]
    pub dirs: BTreeSet<String>,
}

/// Scans `crates/dotaoss_data/` and computes `DATA_ID`, every tracked file, and every watched
/// directory under `src/` and `data/`.
pub fn scan(crate_dir: &Path) -> Result<DataFiles, String> {
    let mut files = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut hashed_inputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();

    collect_dir(
        crate_dir,
        Path::new("src"),
        &mut files,
        &mut dirs,
        &mut hashed_inputs,
    )?;
    collect_dir(
        crate_dir,
        Path::new("data"),
        &mut files,
        &mut dirs,
        &mut hashed_inputs,
    )?;

    for root_file in [
        "hero_codegen.rs",
        "data_files.rs",
        "data_source.rs",
        "build.rs",
    ] {
        let full = crate_dir.join(root_file);
        if full.is_file() {
            let bytes = normalize_if_text(root_file, read_regular(&full, root_file)?);
            files.insert(root_file.to_owned());
            hashed_inputs.insert(root_file.to_owned(), bytes);
        }
    }

    let mut hash = Sha256::new();
    frame(&mut hash, b"dotaoss-data/v1");
    for (rel, bytes) in &hashed_inputs {
        frame(&mut hash, rel.as_bytes());
        frame(&mut hash, bytes);
    }
    let data_id: [u8; 32] = hash.finalize().into();

    Ok(DataFiles {
        data_id,
        files,
        dirs,
    })
}

fn collect_dir(
    crate_dir: &Path,
    rel_dir: &Path,
    files: &mut BTreeSet<String>,
    dirs: &mut BTreeSet<String>,
    hashed_inputs: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let dir = crate_dir.join(rel_dir);
    if !dir.is_dir() {
        return Ok(());
    }
    let mut stack = vec![rel_dir.to_path_buf()];
    while let Some(current_rel) = stack.pop() {
        let portable_dir = current_rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        dirs.insert(portable_dir);
        let current = crate_dir.join(&current_rel);
        let mut entries: Vec<_> = std::fs::read_dir(&current)
            .map_err(|e| format!("{}: {e}", current_rel.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{}: {e}", current_rel.display()))?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                return Err("non-UTF-8 path in dotaoss_data".into());
            };
            let child_rel = current_rel.join(name_str);
            let meta = entry
                .path()
                .symlink_metadata()
                .map_err(|e| format!("{}: {e}", child_rel.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!("{}: symlinks are forbidden", child_rel.display()));
            }
            if meta.is_dir() {
                if name_str == "tests" {
                    continue;
                }
                stack.push(child_rel);
            } else if meta.is_file() {
                let portable = child_rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let raw = read_regular(&entry.path(), &portable)?;
                let bytes = normalize_if_text(&portable, raw);
                files.insert(portable.clone());
                hashed_inputs.insert(portable, bytes);
            }
        }
    }
    Ok(())
}

fn read_regular(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{label}: {e}"))
}

fn normalize_if_text(rel: &str, bytes: Vec<u8>) -> Vec<u8> {
    if rel.ends_with(".rs") || rel.ends_with(".tsv") {
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
                at += 1;
            }
            out.push(bytes[at]);
            at += 1;
        }
        out
    } else {
        bytes
    }
}

fn frame(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
