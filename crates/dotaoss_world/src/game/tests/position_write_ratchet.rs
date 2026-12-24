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
    ("components/death_prophet.rs", 2),
    ("components/transform.rs", 2),
    ("owned_effect.rs", 1),
    ("specialist.rs", 2),
    ("systems/ancient_apparition.rs", 2),
    ("systems/bristleback.rs", 1),
    ("systems/dark_willow.rs", 2),
    ("systems/dawnbreaker.rs", 3),
    ("systems/earth_spirit.rs", 3),
    ("systems/ember_spirit.rs", 1),
    ("systems/furion.rs", 1),
    ("systems/grimstroke.rs", 1),
    ("systems/hoodwink.rs", 3),
    ("systems/invoker_ticks.rs", 1),
    ("systems/kunkka.rs", 3),
    ("systems/magnataur.rs", 1),
    ("systems/mars.rs", 1),
    ("systems/medusa.rs", 2),
    ("systems/mirana.rs", 1),
    ("systems/muerta.rs", 1),
    ("systems/nyx_assassin.rs", 1),
    ("systems/phoenix.rs", 1),
    ("systems/ringmaster.rs", 3),
    ("systems/rubick_steal.rs", 1),
    ("systems/shadow_shaman.rs", 1),
    ("systems/shredder.rs", 1),
    ("systems/spectre.rs", 1),
    ("systems/storm_spirit.rs", 1),
    ("systems/techies.rs", 3),
    ("systems/templar_assassin.rs", 2),
    ("systems/tinker.rs", 2),
    ("systems/tiny.rs", 1),
    ("systems/treant.rs", 1),
    ("systems/tusk.rs", 2),
    ("systems/venomancer.rs", 1),
    ("systems/viper.rs", 1),
    ("systems/void_spirit.rs", 1),
    ("systems/weaver.rs", 3),
];

fn game_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/game")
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
    let root = game_root();
    let mut files = Vec::new();
    rust_files(&root, &mut files).unwrap();
    files.sort_unstable();
    let mut over = Vec::new();
    for file in files {
        let path = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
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
    let root = game_root();
    for (path, ceiling) in CEILINGS {
        let actual = raw_writes(&fs::read_to_string(root.join(path)).unwrap());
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
