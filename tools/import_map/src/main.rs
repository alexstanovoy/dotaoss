//! Regenerates landmarks, terrain, forests and vision blockers from the map packages.
//!
//! `--dota` selects an asset folder. Without it the tool reads `BOTA_MAP_SOURCE_PATH`,
//! then `BOTA_DOTA_PATH`, then the first available library. `--check` verifies the
//! install's build, the package fingerprints and the generated tables without writing them.

mod emit;
mod entity;
mod forest;
mod frame;
mod ground;
mod install;
mod overrides;
mod places;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The bota checkout this tool belongs to.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The generated landmark table.
fn places_path() -> PathBuf {
    repo().join("crates/bota_core/src/map_data.rs")
}

/// The generated ground, forest and blocker wrapper.
fn ground_path() -> PathBuf {
    repo().join("crates/bota_server/src/game/config/dota_map.rs")
}

/// The generated ground, forest and blocker binary blob.
fn ground_bin_path() -> PathBuf {
    repo().join("crates/bota_server/src/game/config/dota_map.bin")
}

/// The hero demo map's generated ground, forest and blocker wrapper.
fn demo_ground_path() -> PathBuf {
    repo().join("crates/bota_server/src/game/config/demo_map.rs")
}

/// The hero demo map's generated ground, forest and blocker binary blob.
fn demo_ground_bin_path() -> PathBuf {
    repo().join("crates/bota_server/src/game/config/demo_map.bin")
}

enum GeneratedContent {
    Text(String),
    Binary(Vec<u8>),
}

struct GeneratedFile {
    path: PathBuf,
    content: GeneratedContent,
}

/// Generate every table and binary map blob with the same formatting as the workspace.
fn generate(dota: Option<&Path>) -> Result<Vec<GeneratedFile>, String> {
    let map = install::Map::open(dota, install::DOTA)?;
    let demo = install::Map::open(dota, install::HERO_DEMO)?;
    let (dota_rs, dota_bin) = ground(&map, &forest::DOTA_NAMES, overrides::DOTA_CELLS)?;
    let (demo_rs, demo_bin) = ground(&demo, &forest::DEMO_NAMES, overrides::DEMO_CELLS)?;
    Ok(vec![
        GeneratedFile {
            path: places_path(),
            content: GeneratedContent::Text(rustfmt(&places::table(&map, &demo)?)?),
        },
        GeneratedFile {
            path: ground_path(),
            content: GeneratedContent::Text(rustfmt(&dota_rs)?),
        },
        GeneratedFile {
            path: ground_bin_path(),
            content: GeneratedContent::Binary(dota_bin),
        },
        GeneratedFile {
            path: demo_ground_path(),
            content: GeneratedContent::Text(rustfmt(&demo_rs)?),
        },
        GeneratedFile {
            path: demo_ground_bin_path(),
            content: GeneratedContent::Binary(demo_bin),
        },
    ])
}

/// A map's generated ground, forest and blocker wrapper and binary blob.
fn ground(
    map: &install::Map,
    names: &forest::Names,
    cells: &[overrides::CellOverride],
) -> Result<(String, Vec<u8>), String> {
    let cells = ground::cells(map, cells)?;
    let runs = ground::runs(&cells, names.runs_by_row);
    let trees = forest::trees(map, names.trees_by_text)?;
    let blockers = forest::blockers(map)?;
    let wrapper = forest::wrapper(names, &map.fingerprint, &map.build);
    let binary = forest::encode_binary(&runs, &trees, &blockers)?;
    Ok((wrapper, binary))
}

struct Args {
    dota: Option<PathBuf>,
    check: bool,
}

fn args() -> Result<Args, String> {
    let mut parsed = Args {
        dota: None,
        check: false,
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--dota" => parsed.dota = Some(words.next().ok_or("--dota needs a folder")?.into()),
            "--check" => parsed.check = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(parsed)
}

/// Verify the install's build and the map package identity before decoding either input: an
/// install of another build is refused by both builds' names, as `tools/import_items` refuses it.
fn same_packages(dota: Option<&Path>) -> Result<(), String> {
    let game = install::game_dir(dota)?;
    let committed =
        std::fs::read_to_string(places_path()).map_err(|e| format!("{:?}: {e}", places_path()))?;
    let committed_build =
        emit::build_of(&committed).ok_or("the map table names no build it was read from")?;
    let build = install::build(&game)?;
    if committed_build != build {
        return Err(format!(
            "the committed map was read from {committed_build}; the install at {} is {build}",
            game.display()
        ));
    }
    let expected = emit::source_of(&committed).ok_or("the map table has no package fingerprint")?;
    let actual = format!(
        "{}/{}",
        install::fingerprint(&game, install::DOTA)?,
        install::fingerprint(&game, install::HERO_DEMO)?,
    );
    if expected != actual {
        return Err(format!(
            "map package mismatch: expected {expected}, got {actual}"
        ));
    }
    Ok(())
}

fn check_generated(file: &GeneratedFile) -> Result<(), String> {
    let matches = match &file.content {
        GeneratedContent::Text(made) => {
            let committed =
                std::fs::read_to_string(&file.path).map_err(|e| format!("{:?}: {e}", file.path))?;
            emit::same(&committed, made)
        }
        GeneratedContent::Binary(made) => {
            let committed =
                std::fs::read(&file.path).map_err(|e| format!("{:?}: {e}", file.path))?;
            committed == *made
        }
    };
    if !matches {
        return Err(format!(
            "{:?} differs from the package data: run import_map",
            file.path
        ));
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args = args()?;
    if args.check {
        same_packages(args.dota.as_deref())?;
    }
    for file in generate(args.dota.as_deref())? {
        if args.check {
            check_generated(&file)?;
            continue;
        }
        let bytes: &[u8] = match &file.content {
            GeneratedContent::Text(made) => made.as_bytes(),
            GeneratedContent::Binary(made) => made,
        };
        std::fs::write(&file.path, bytes).map_err(|e| format!("{:?}: {e}", file.path))?;
    }
    Ok(())
}

/// `source` as `cargo fmt` leaves it in this repository, so a formatting pass never changes a
/// committed table.
fn rustfmt(source: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .current_dir(repo())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("rustfmt: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("rustfmt: no stdin")?;
    stdin
        .write_all(source.as_bytes())
        .map_err(|e| format!("rustfmt: {e}"))?;
    drop(stdin);
    let out = child
        .wait_with_output()
        .map_err(|e| format!("rustfmt: {e}"))?;
    if !out.status.success() {
        return Err(format!("rustfmt failed on a table: {}", out.status));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("rustfmt: {e}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("import_map: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs the source map packages"]
    fn the_committed_map_matches_its_packages() {
        crate::same_packages(None).expect("the selected packages match the committed map");
        for file in crate::generate(None).expect("readable packages") {
            crate::check_generated(&file).expect("committed file matches package data");
        }
    }

    #[test]
    fn another_build_or_package_is_refused_before_decoding() {
        let folder = std::env::temp_dir().join(format!("import_map-{}", std::process::id()));
        let game = folder.join("game/dota");
        let demo = folder.join("game/dota_addons/hero_demo/maps");
        std::fs::create_dir_all(game.join("maps")).expect("scratch map folder");
        std::fs::create_dir_all(&demo).expect("scratch demo folder");
        let lacking = crate::install::game_dir(Some(&folder)).unwrap_err();
        assert!(
            lacking.ends_with("has no game/dota/pak01_dir.vpk"),
            "{lacking}"
        );
        std::fs::write(game.join("pak01_dir.vpk"), b"").expect("package directory");
        std::fs::write(game.join("maps/dota.vpk"), b"new map").expect("wrong map bytes");
        std::fs::write(demo.join("hero_demo_main.vpk"), b"demo").expect("demo bytes");
        let committed = std::fs::read_to_string(crate::places_path()).expect("the map table");
        let build = crate::emit::build_of(&committed).expect("the map table's build");
        let (version, date) = build
            .strip_prefix("client ")
            .and_then(|rest| rest.split_once(" ("))
            .expect("client N (date)");
        let steam_inf = |version: &str| {
            let inf = format!(
                "ClientVersion={version}\nVersionDate={}\n",
                date.trim_end_matches(')')
            );
            std::fs::write(game.join("steam.inf"), inf).expect("version file");
        };
        steam_inf("1");
        let refusal = crate::same_packages(Some(&folder)).unwrap_err();
        assert_eq!(
            refusal,
            format!(
                "the committed map was read from {build}; the install at {} is client 1 ({}",
                game.display(),
                date
            ),
            "another build is refused by both names before any package is read"
        );
        steam_inf(version);
        let refusal = crate::same_packages(Some(&folder)).unwrap_err();
        assert!(
            refusal.starts_with("map package mismatch: expected "),
            "{refusal}"
        );
        assert!(refusal.contains(", got "), "{refusal}");
        let relative = crate::install::game_dir(Some(std::path::Path::new("dota 2 beta")));
        assert!(relative.unwrap_err().contains("is not an absolute path"));
        std::fs::remove_dir_all(&folder).expect("scratch folder removed");
    }

    #[test]
    fn runs_hold_the_cells_in_order_none_longer_than_a_row() {
        let cells: Vec<u8> = (0..crate::frame::CELLS * 3)
            .map(|i| u8::from(i >= crate::frame::CELLS / 2))
            .collect();
        let runs = crate::ground::runs(&cells, false);
        assert!(
            runs.iter()
                .all(|&(length, _)| usize::from(length) <= crate::frame::CELLS)
        );
        let rebuilt: Vec<u8> = runs
            .iter()
            .flat_map(|&(length, cell)| std::iter::repeat_n(cell, usize::from(length)))
            .collect();
        assert_eq!(rebuilt, cells);
        assert_eq!(runs, [(144, 0), (288, 1), (288, 1), (144, 1)]);
        let by_row = crate::ground::runs(&cells, true);
        assert_eq!(
            by_row,
            [(144, 0), (144, 1), (288, 1), (288, 1)],
            "split at each row's end"
        );
    }

    #[test]
    fn binary_encoding_matches_bmap_v1_layout_and_committed_blobs_have_valid_header() {
        let blob = crate::forest::encode_binary(
            &[(65_535, 0x84), (17_409, 0x03)],
            &[(-128, 256)],
            &[("wall_a".to_owned(), vec![(10, -20), (30, 40)])],
        )
        .expect("encode BMAP v1");
        let mut expected = Vec::new();
        expected.extend_from_slice(b"BMAP");
        expected.extend_from_slice(&1u16.to_le_bytes());
        expected.extend_from_slice(&2u32.to_le_bytes());
        expected.extend_from_slice(&65_535u16.to_le_bytes());
        expected.push(0x84);
        expected.extend_from_slice(&17_409u16.to_le_bytes());
        expected.push(0x03);
        expected.extend_from_slice(&1u32.to_le_bytes());
        expected.extend_from_slice(&(-128i16).to_le_bytes());
        expected.extend_from_slice(&256i16.to_le_bytes());
        expected.extend_from_slice(&1u32.to_le_bytes());
        expected.extend_from_slice(&2u32.to_le_bytes());
        expected.extend_from_slice(&10i16.to_le_bytes());
        expected.extend_from_slice(&(-20i16).to_le_bytes());
        expected.extend_from_slice(&30i16.to_le_bytes());
        expected.extend_from_slice(&40i16.to_le_bytes());
        assert_eq!(blob, expected);

        for path in [crate::ground_bin_path(), crate::demo_ground_bin_path()] {
            let bytes = std::fs::read(&path).expect("committed map blob");
            assert!(
                bytes.starts_with(b"BMAP\x01\x00"),
                "{path:?} must begin with BMAP v1 header"
            );
        }
    }
}
