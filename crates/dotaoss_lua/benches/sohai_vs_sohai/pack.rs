//! Where the scripts come from: a directory that holds those of the pinned commit, and no others.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::workshop::{PackDigest, compute_pack_digest};

pub const DIRECTORY_OPTION: &str = "--bot-dir";
pub const DIRECTORY_VARIABLE: &str = "DOTAOSS_SOHAI_DIR";

const PACKS: &str = include_str!("packs.json");
const PACKS_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/benches/sohai_vs_sohai/packs.json"
);
const FETCHER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/bisect_workshop_determinism.py"
);

/// The pack of both sides, as `packs.json` names it to the fetcher.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Pack {
    name: String,
    repo: String,
    commit: String,
    subdir: String,
    lua_file_count: usize,
    content_digest: String,
}

#[derive(Deserialize)]
struct Packs {
    radiant: Pack,
    dire: Pack,
}

/// What the fetcher answers in JSON: a directory for each side.
#[derive(Deserialize)]
struct Fetched {
    radiant: PathBuf,
}

impl Pack {
    pub fn pinned() -> Result<Self, String> {
        Self::parse(PACKS).map_err(|error| format!("{PACKS_FILE}: {error}"))
    }

    /// The one pack that both sides of the document name, at a whole commit.
    pub fn parse(document: &str) -> Result<Self, String> {
        let Packs { radiant, dire } =
            serde_json::from_str(document).map_err(|error| error.to_string())?;
        if radiant != dire {
            return Err("the two sides name different packs".to_owned());
        }
        let commit = &radiant.commit;
        if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!("{commit:?} is no whole commit of 40 hex digits"));
        }
        Ok(radiant)
    }

    pub fn label(&self) -> String {
        format!("{}@{}", self.name, &self.commit[..7])
    }

    /// The directory of the scripts: the one that [`DIRECTORY_OPTION`] names, else the `variable` of the environment unless
    /// it is empty, else the cached checkout.
    pub fn directory(
        &self,
        option: Option<&str>,
        variable: Option<OsString>,
    ) -> Result<PathBuf, String> {
        if option == Some("") {
            return Err(format!(
                "{DIRECTORY_OPTION} is empty: name the directory of the bots"
            ));
        }
        let variable = variable.filter(|value| !value.is_empty());
        let named = option.map(PathBuf::from).or(variable.map(PathBuf::from));
        let directory = match named {
            Some(directory) if directory.is_relative() => {
                return Err(format!(
                    "{} is relative, and cargo runs a bench in the directory of its crate: name the bots by an absolute path",
                    directory.display()
                ));
            }
            Some(directory) => self.scripts_in(directory),
            None => fetch()?,
        };
        self.check(&directory)?;
        Ok(directory)
    }

    /// A checkout may be named as well as the directory of the scripts in it.
    fn scripts_in(&self, directory: PathBuf) -> PathBuf {
        let inner = directory.join(&self.subdir);
        if inner.is_dir() { inner } else { directory }
    }

    fn check(&self, directory: &Path) -> Result<(), String> {
        let PackDigest {
            lua_file_count,
            content_digest,
        } = compute_pack_digest(directory)?;
        if (lua_file_count, &content_digest) == (self.lua_file_count, &self.content_digest) {
            return Ok(());
        }
        Err(format!(
            "{} does not hold the scripts of {}: {lua_file_count} files with {content_digest}, not {} with {}",
            directory.display(),
            self.label(),
            self.lua_file_count,
            self.content_digest
        ))
    }
}

/// The checkout in the cache of Workshop packs, cloned the first time.
fn fetch() -> Result<PathBuf, String> {
    let hint = format!("name a checkout with {DIRECTORY_OPTION} or {DIRECTORY_VARIABLE}");
    let fetched = Command::new("python3")
        .args(["-B", FETCHER, "fetch", "--format", "json"])
        .args(["--pin", PACKS_FILE])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("python3 {FETCHER}: {error}; {hint}"))?;
    if !fetched.status.success() {
        return Err(format!(
            "the bots were not fetched ({}); {hint}",
            fetched.status
        ));
    }
    fetched_directory(&fetched.stdout).map_err(|error| format!("{error}; {hint}"))
}

pub fn fetched_directory(answer: &[u8]) -> Result<PathBuf, String> {
    serde_json::from_slice(answer)
        .map(|fetched: Fetched| fetched.radiant)
        .map_err(|error| format!("{FETCHER} named no directory: {error}"))
}
