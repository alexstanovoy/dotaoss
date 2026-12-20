//! Shared Dota 2 install resolution, main-package VPK reading, build metadata, and `rustfmt`
//! formatting for `tools/import_items` and `tools/import_map`.

#![forbid(unsafe_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use heatel::keyvalues::{Kv, parse_kv, text};
use heatel::{DirSource, Vpk};
use heatel_dota::find_game_dir;

/// Environment variable naming an explicit `dota 2 beta` install folder.
pub const DOTA_PATH_VARIABLE: &str = "DOTAOSS_DOTA_PATH";

/// Prefix of the generated header line naming the client build a table was read from.
pub const BUILD_LINE: &str = "//! Read from ";

/// Longest `steam.inf` read; Dota's is a few hundred bytes.
const MAX_STEAM_INF: u64 = 64 << 10;

/// Resolves the `game/dota` folder of the install to read.
///
/// A named folder (`Some(dota)`) is validated strictly without falling back to Steam libraries so
/// an invalid or relative path never silently reads a different client build.
pub fn game_dir(dota: Option<&Path>, require_steam_inf: bool) -> Result<PathBuf, String> {
    let Some(folder) = dota else {
        return find_game_dir(None).ok_or_else(|| {
            format!(
                "no Dota 2 install found in a Steam library; pass --dota or set \
                 {DOTA_PATH_VARIABLE}"
            )
        });
    };
    if !folder.is_absolute() {
        return Err(format!(
            "the install {folder:?} is not an absolute path: name the \"dota 2 beta\" folder in \
             full"
        ));
    }
    let game = folder.join("game/dota");
    let required: &[&str] = if require_steam_inf {
        &["pak01_dir.vpk", "steam.inf"]
    } else {
        &["pak01_dir.vpk"]
    };
    for file in required {
        if !game.join(file).is_file() {
            return Err(format!("the install {folder:?} has no game/dota/{file}"));
        }
    }
    Ok(game)
}

/// `client <ClientVersion> (<VersionDate>)` read from `game/steam.inf`.
pub fn build(game: &Path) -> Result<String, String> {
    let path = game.join("steam.inf");
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("{path:?}: {e}"))?
        .len();
    if size > MAX_STEAM_INF {
        return Err(format!(
            "{path:?}: {size} bytes, expected at most {MAX_STEAM_INF}"
        ));
    }
    let inf = std::fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
    let field = |name: &str| {
        inf.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(str::trim)
            .filter(|value| {
                !value.is_empty() && value.chars().all(|c| c.is_ascii_graphic() || c == ' ')
            })
            .ok_or_else(|| format!("{path:?}: no {name}"))
    };
    Ok(format!(
        "client {} ({})",
        field("ClientVersion")?,
        field("VersionDate")?
    ))
}

/// Read the client build named in a generated table's header.
pub fn build_of(source: &str) -> Option<&str> {
    source
        .lines()
        .find_map(|line| line.strip_prefix(BUILD_LINE))
        .map(|named| named.trim_end_matches('.'))
}

/// An install's main `pak01_dir.vpk` package and its client build string.
pub struct MainPackage {
    pub build: String,
    source: DirSource,
    vpk: Vpk,
}

impl MainPackage {
    /// Opens `pak01_dir.vpk` from the install under `dota`, else the first Steam library's.
    pub fn open(dota: Option<&Path>) -> Result<Self, String> {
        let game = game_dir(dota, true)?;
        let build = build(&game)?;
        let source = DirSource::new(&game);
        let vpk = Vpk::open(&source, "pak01_dir.vpk").map_err(|e| format!("pak01_dir.vpk: {e}"))?;
        Ok(Self { build, source, vpk })
    }

    /// Underlying VPK directory index.
    pub fn vpk(&self) -> &Vpk {
        &self.vpk
    }

    /// Reads raw bytes of a file at `path` inside the package.
    pub fn bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.vpk
            .read_file(&self.source, path)
            .map_err(|e| format!("{path}: {e}"))
    }

    /// Reads and decodes a UTF-8/UTF-16 text file at `path` inside the package.
    pub fn text(&self, path: &str) -> Result<String, String> {
        let bytes = self.bytes(path)?;
        Ok(text(&bytes).map_err(|e| format!("{path}: {e}"))?.to_owned())
    }

    /// Reads and parses a Valve KeyValues file at `path` inside the package.
    pub fn kv(&self, path: &str) -> Result<Kv, String> {
        let content = self.text(path)?;
        parse_kv(&content).map_err(|e| format!("{path}: {e}"))
    }
}

/// Formats `source` with `rustfmt --edition 2024` in `repo`, matching `cargo fmt`.
pub fn rustfmt(repo: &Path, source: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .current_dir(repo)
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
