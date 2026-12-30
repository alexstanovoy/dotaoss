//! An entity's position is written by exactly two rules: `Transform::step_to` (a step of movement,
//! however long) and `World::place_unit` (a unit put down at once, told as a jump by its cause).
//! This test reads the game's sources and counts the raw `.pos =` writes left in each file, so that
//! a new teleport, pull or landing cannot be written without naming its cause.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The raw writes each file may keep. They are all either `Transform::step_to` / `set_down` or
/// something that is not an entity's own live `Transform`: a saved copy of a transform, a flight's
/// own point, a wave, a ball, a projectile. Every other file has none.
const CEILINGS: [(&str, usize); 38] = [
    ("components/death_prophet.rs", 4),
    ("components/transform.rs", 2),
    ("owned_effect.rs", 1),
    ("specialist.rs", 2),
    ("kits/dotaoss_kit01/ancient_apparition.rs", 2),
    ("kits/dotaoss_kit02/bristleback.rs", 1),
    ("kits/dotaoss_kit02/dark_willow.rs", 2),
    ("kits/dotaoss_kit02/dawnbreaker.rs", 3),
    ("kits/dotaoss_kit03/earth_spirit.rs", 3),
    ("kits/dotaoss_kit03/ember_spirit.rs", 1),
    ("kits/dotaoss_kit03/furion.rs", 1),
    ("kits/dotaoss_kit04/grimstroke.rs", 1),
    ("kits/dotaoss_kit04/hoodwink.rs", 3),
    ("kits/dotaoss_kit04/invoker_ticks.rs", 1),
    ("kits/dotaoss_kit04/kunkka.rs", 3),
    ("kits/dotaoss_kit05/magnataur.rs", 1),
    ("kits/dotaoss_kit05/mars.rs", 1),
    ("kits/dotaoss_kit06/medusa.rs", 2),
    ("kits/dotaoss_kit06/mirana.rs", 1),
    ("kits/dotaoss_kit06/muerta.rs", 1),
    ("kits/dotaoss_kit06/nyx_assassin.rs", 1),
    ("kits/dotaoss_kit07/phoenix.rs", 1),
    ("kits/dotaoss_kit07/ringmaster.rs", 3),
    ("kits/dotaoss_kit08/rubick_steal.rs", 1),
    ("kits/dotaoss_kit08/shadow_shaman.rs", 1),
    ("kits/dotaoss_kit08/shredder.rs", 1),
    ("kits/dotaoss_kit08/spectre.rs", 1),
    ("kits/dotaoss_kit09/storm_spirit.rs", 1),
    ("kits/dotaoss_kit09/techies.rs", 3),
    ("kits/dotaoss_kit09/templar_assassin.rs", 2),
    ("kits/dotaoss_kit09/tinker.rs", 2),
    ("kits/dotaoss_kit09/tiny.rs", 1),
    ("kits/dotaoss_kit09/treant.rs", 1),
    ("kits/dotaoss_kit09/tusk.rs", 2),
    ("kits/dotaoss_kit10/venomancer.rs", 1),
    ("kits/dotaoss_kit10/viper.rs", 1),
    ("kits/dotaoss_kit10/void_spirit.rs", 1),
    ("kits/dotaoss_kit10/weaver.rs", 3),
];

fn crates_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory")
        .to_path_buf()
}

fn game_root() -> PathBuf {
    crates_root().join("dotaoss_sim/src/game")
}

fn resolve_entry(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("kits/") {
        let (kit, file) = rest.split_once('/').expect("kits/<crate>/<file>");
        crates_root().join("kits").join(kit).join("src").join(file)
    } else {
        game_root().join(path)
    }
}

fn collect_all_sources() -> Vec<(String, PathBuf)> {
    let root = game_root();
    let mut sim_files = Vec::new();
    rust_files(&root, &mut sim_files).unwrap();
    let mut out: Vec<(String, PathBuf)> = sim_files
        .into_iter()
        .map(|file| {
            let rel = file
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, file)
        })
        .collect();
    let kits_dir = crates_root().join("kits");
    let mut kit_crates: Vec<PathBuf> = fs::read_dir(&kits_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    kit_crates.sort_unstable();
    for kit_crate in kit_crates {
        let kit_name = kit_crate
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let kit_src = kit_crate.join("src");
        let mut kit_files = Vec::new();
        rust_files(&kit_src, &mut kit_files).unwrap();
        for file in kit_files {
            let rel = file
                .strip_prefix(&kit_src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((format!("kits/{kit_name}/{rel}"), file));
        }
    }
    out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    out
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if entry.file_name() != "tests" {
                rust_files(&path, files)?;
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

/// Counts `.pos = x`, `.pos += x` and `.pos -= x` in the production code of `source` (stopping at
/// a top-level `#[cfg(test)]` `mod` block), not in its comments, and not the comparison `.pos == x`.
fn raw_writes(source: &str) -> usize {
    let mut count = 0;
    let lines: Vec<&str> = source.lines().collect();
    for (idx, &line) in lines.iter().enumerate() {
        if line == "#[cfg(test)]"
            && lines
                .get(idx + 1)
                .is_some_and(|next| next.starts_with("mod "))
        {
            break;
        }
        let code = line.split("//").next().unwrap_or_default();
        let mut rest = code;
        while let Some(at) = rest.find(".pos") {
            let after = rest[at + ".pos".len()..].trim_start();
            let after_name = rest[at + ".pos".len()..].chars().next();
            let is_field = !after_name.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let writes = after.starts_with("+=")
                || after.starts_with("-=")
                || (after.starts_with('=') && !after.starts_with("=="));
            if is_field && writes {
                count += 1;
            }
            rest = &rest[at + ".pos".len()..];
        }
    }
    count
}

#[test]
fn positions_are_written_through_a_step_or_a_placement() {
    let mut over = Vec::new();
    for (path, file) in collect_all_sources() {
        let ceiling = CEILINGS
            .iter()
            .find(|(name, _)| *name == path)
            .map_or(0, |&(_, ceiling)| ceiling);
        let actual = raw_writes(&fs::read_to_string(&file).unwrap());
        if actual > ceiling {
            over.push(format!(
                "{path}: {actual} raw position writes, ceiling {ceiling}"
            ));
        }
    }
    assert!(
        over.is_empty(),
        "write positions through Transform::step_to or World::place_unit; raise a ceiling only \
         for a position that is not an entity's:\n{}",
        over.join("\n")
    );
}

#[test]
fn the_ceilings_are_tight() {
    for (path, ceiling) in CEILINGS {
        let actual = raw_writes(&fs::read_to_string(resolve_entry(path)).unwrap());
        assert_eq!(
            actual, ceiling,
            "{path}: lower its ceiling to the writes it has"
        );
    }
}

#[test]
fn the_counter_sees_a_write_and_not_a_comparison_or_a_comment() {
    assert_eq!(raw_writes("a.pos = b;\nc.pos += d;"), 2);
    assert_eq!(
        raw_writes("if a.pos == b {}\n// a.pos = b\nlet p = a.pos;"),
        0
    );
    assert_eq!(raw_writes("a.position = b;\nx.pos_of = 1;"), 0);
    assert_eq!(
        raw_writes("a.pos = b;\n#[cfg(test)]\nmod tests { x.pos = y; }"),
        1
    );
}
