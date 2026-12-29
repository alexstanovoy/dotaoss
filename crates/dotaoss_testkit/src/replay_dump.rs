//! Opt-in, zero-overhead deterministic `.drp` replay dump hook (`DOTAOSS_DUMP_REPLAY_DIR`).
//!
//! When `DOTAOSS_DUMP_REPLAY_DIR` is unset or empty, [`dump_replay_dir`] returns `None` from a
//! cached [`OnceLock`], so [`crate::TestServer`] performs zero extra recording and zero filesystem
//! operations. When configured (requires `feature = "parity"`), every [`crate::TestServer`]
//! streams its canonical spectator [`dotaoss_proto::ReplayRecord`] tape through
//! [`dotaoss_replay::writer::ReplayWriter`] and atomically writes
//! `<dir>/<binary>/<stem>[.<n>].drp` on normal drop (never while panicking) or via explicit
//! [`crate::TestServer::dump_replay`].

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use dotaoss_proto::{ReplayRecord, ServerMsg};
use dotaoss_replay::writer::ReplayWriter;

/// Environment variable selecting the directory where [`crate::TestServer`] dumps deterministic
/// spectator `.drp` replay files on successful drop.
pub const DUMP_REPLAY_DIR_ENV: &str = "DOTAOSS_DUMP_REPLAY_DIR";

/// Maximum byte length of a sanitized base stem before adding an optional `.<seq>` suffix,
/// `.drp` extension, or atomic `.tmp` suffix, keeping every generated filename well within
/// standard 255-byte `NAME_MAX` filesystem limits.
const MAX_STEM_LEN: usize = 160;
/// Maximum byte length allowed for any single generated filename component (binary dir, final
/// `.drp`, or `.tmp`).
const MAX_FILENAME_LEN: usize = 240;
/// Maximum characters retained from the formatted thread identifier in atomic temp filenames.
const MAX_TID_TOKEN_LEN: usize = 16;
/// Maximum collision-retry attempts when creating an exclusive atomic temporary file.
const MAX_TMP_ATTEMPTS: usize = 64;
const FALLBACK_STEM: &str = "unnamed_scenario";
const FALLBACK_BINARY: &str = "unknown_binary";

static DUMP_REPLAY_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static CURRENT_BINARY_DIR: OnceLock<String> = OnceLock::new();
static REPLAY_SEQ: Mutex<BTreeMap<(PathBuf, String), usize>> = Mutex::new(BTreeMap::new());
static NEXT_TMP_NONCE: AtomicU64 = AtomicU64::new(0);

/// Returns the configured replay dump directory if [`DUMP_REPLAY_DIR_ENV`] is set and non-empty.
#[must_use]
pub fn dump_replay_dir() -> Option<&'static Path> {
    DUMP_REPLAY_DIR
        .get_or_init(|| {
            let raw = std::env::var_os(DUMP_REPLAY_DIR_ENV)?;
            if raw.is_empty() {
                return None;
            }
            Some(PathBuf::from(raw))
        })
        .as_deref()
}

/// Deterministic 64-bit FNV-1a hash used to disambiguate truncated or sanitized filenames
/// identically across processes and platforms.
const fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(PRIME);
        i += 1;
    }
    hash
}

/// Strips Cargo's trailing `-<16-lowercase-hex>` test-binary hash suffix when present.
fn strip_cargo_hash(exe_stem: &str) -> &str {
    if let Some((prefix, suffix)) = exe_stem.rsplit_once('-')
        && !prefix.is_empty()
        && suffix.len() == 16
        && suffix
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        prefix
    } else {
        exe_stem
    }
}

/// Converts a raw executable stem into a deterministic, sanitized binary subdirectory name.
#[must_use]
pub(crate) fn sanitize_binary_dir_name(raw_exe_stem: &str) -> String {
    if raw_exe_stem.is_empty() {
        return FALLBACK_BINARY.to_string();
    }
    let stripped = strip_cargo_hash(raw_exe_stem);
    let stem = sanitize_replay_stem(stripped);
    if stem == FALLBACK_STEM {
        FALLBACK_BINARY.to_string()
    } else {
        stem
    }
}

/// Returns the sanitized subdirectory name for the current test/executable binary, cached for the
/// lifetime of the process.
fn current_binary_dir_name() -> &'static str {
    CURRENT_BINARY_DIR
        .get_or_init(|| {
            let raw = std::env::current_exe()
                .ok()
                .and_then(|p| p.file_stem().and_then(|s| s.to_str()).map(str::to_owned))
                .unwrap_or_default();
            sanitize_binary_dir_name(&raw)
        })
        .as_str()
}

/// Converts a raw thread or test name into a deterministic, strictly safe, bounded-length
/// filename stem containing only ASCII `[A-Za-z0-9_-]` (never `.`).
///
/// - Rust module separators `::` map cleanly to `__` (e.g. `heroes::axe::berserkers_call` ->
///   `heroes__axe__berserkers_call`).
/// - Raw names containing `__`, a lone `:` (or `:::`), or `::` at boundaries/adjacent to `_`
///   receive a deterministic 64-bit hash suffix so `a::b`, `a__b`, `a:b`, and `a_b` never collide.
/// - Path separators (`/`, `\`), dots (`.`, `..`), NULs, control characters, non-ASCII
///   characters, and leading hyphens are stripped/replaced and disambiguated with the same
///   deterministic 64-bit hash so hostile names can never escape the target directory or collide.
/// - Names exceeding [`MAX_STEM_LEN`] bytes are truncated and suffixed with the deterministic
///   16-hex-digit hash so the total stem stays `<= MAX_STEM_LEN` bytes.
#[must_use]
pub(crate) fn sanitize_replay_stem(raw: &str) -> String {
    if raw.is_empty() {
        return FALLBACK_STEM.to_string();
    }

    let mut sanitized = String::with_capacity(raw.len().min(MAX_STEM_LEN));
    let mut needs_hash = raw.contains("__");
    let mut has_alnum = false;
    let chars: Vec<char> = raw.chars().collect();
    let mut idx = 0usize;

    while idx < chars.len() {
        let ch = chars[idx];
        if ch == ':' {
            let start = idx;
            while idx < chars.len() && chars[idx] == ':' {
                idx += 1;
            }
            let run = idx - start;
            let prev_is_underscore = start > 0 && chars[start - 1] == '_';
            let next_is_underscore = idx < chars.len() && chars[idx] == '_';
            if run == 2
                && start > 0
                && idx < chars.len()
                && !prev_is_underscore
                && !next_is_underscore
            {
                sanitized.push_str("__");
            } else {
                needs_hash = true;
                for _ in 0..run {
                    sanitized.push('_');
                }
            }
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            has_alnum = true;
            sanitized.push(ch);
        } else if ch == '_' || ch == '-' {
            sanitized.push(ch);
        } else {
            needs_hash = true;
            if !sanitized.ends_with('_') {
                sanitized.push('_');
            }
        }
        idx += 1;
    }

    if sanitized.starts_with('-') || !has_alnum {
        needs_hash = true;
    }

    if needs_hash {
        let trimmed = sanitized.trim_matches(|c| c == '_' || c == '-');
        let base = if trimmed.is_empty() || !trimmed.bytes().any(|b| b.is_ascii_alphanumeric()) {
            FALLBACK_STEM
        } else {
            trimmed
        };
        let suffix = format!("_{:016x}", fnv1a_64(raw.as_bytes()));
        let prefix_budget = MAX_STEM_LEN.saturating_sub(suffix.len());
        let prefix = &base[..base.len().min(prefix_budget)];
        let prefix = prefix.trim_end_matches('_');
        let prefix = if prefix.is_empty() {
            FALLBACK_STEM
        } else {
            prefix
        };
        return format!("{prefix}{suffix}");
    }

    if sanitized.len() > MAX_STEM_LEN {
        let suffix = format!("_{:016x}", fnv1a_64(raw.as_bytes()));
        let prefix_budget = MAX_STEM_LEN.saturating_sub(suffix.len());
        let prefix = sanitized[..prefix_budget].trim_end_matches('_');
        let prefix = if prefix.is_empty() {
            FALLBACK_STEM
        } else {
            prefix
        };
        return format!("{prefix}{suffix}");
    }

    sanitized
}

/// Allocates a deterministic, collision-free filename stem inside `target_dir` (`<dir>/<binary>`),
/// appending `.<seq>` for subsequent [`crate::TestServer`] instances under the same stem.
/// Because sanitized stems never contain `.`, `.<seq>` cannot collide with any test name.
pub(crate) fn allocate_replay_stem(target_dir: &Path, raw_name: Option<&str>) -> String {
    let base = sanitize_replay_stem(raw_name.unwrap_or(FALLBACK_STEM));
    let seq = {
        let mut map = REPLAY_SEQ
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = map
            .entry((target_dir.to_path_buf(), base.clone()))
            .or_insert(0);
        *entry += 1;
        *entry
    };
    if seq <= 1 {
        base
    } else {
        format!("{base}.{seq}")
    }
}

/// Defense-in-depth validator ensuring `name` is a single bounded ASCII filename component that
/// cannot traverse directories or inject control bytes.
pub(crate) fn validate_safe_filename(name: &str) -> io::Result<()> {
    if name.is_empty() || name.len() > MAX_FILENAME_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "replay filename length {} outside 1..={MAX_FILENAME_LEN}",
                name.len()
            ),
        ));
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.starts_with('-')
        || name.contains("..")
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsafe replay filename rejected: {name:?}"),
        ));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("replay filename contains disallowed bytes: {name:?}"),
        ));
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("replay filename must be a single path component: {name:?}"),
        )),
    }
}

fn current_tid_token() -> String {
    let debug = format!("{:?}", std::thread::current().id());
    let mut token: String = debug
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(MAX_TID_TOKEN_LEN)
        .collect();
    if token.is_empty() {
        token.push('0');
    }
    token
}

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take()
            && let Err(err) = fs::remove_file(&path)
            && err.kind() != io::ErrorKind::NotFound
        {
            eprintln!(
                "dotaoss_testkit: failed to remove temporary replay file '{}': {err}",
                path.display()
            );
        }
    }
}

fn create_exclusive_temp_file(dir: &Path, stem: &str) -> io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    let tid = current_tid_token();
    for attempt in 0..MAX_TMP_ATTEMPTS {
        let tmp_name = if attempt == 0 {
            format!("{stem}.{pid}.{tid}.tmp")
        } else {
            let nonce = NEXT_TMP_NONCE.fetch_add(1, Ordering::Relaxed);
            format!("{stem}.{pid}.{tid}.{nonce}.tmp")
        };
        validate_safe_filename(&tmp_name)?;
        let tmp_path = dir.join(&tmp_name);
        match OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
        {
            Ok(file) => return Ok((tmp_path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(io::Error::new(
                    err.kind(),
                    format!(
                        "failed to create temporary replay file '{}': {err}",
                        tmp_path.display()
                    ),
                ));
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!(
            "exhausted temporary filename attempts for '{stem}' in '{}'",
            dir.display()
        ),
    ))
}

/// Atomically writes `bytes` into `root_dir/<binary_dir>/<stem_with_seq>.drp` using an exclusive
/// temporary file (`<stem>.<pid>.<tid>.tmp`) followed by [`fs::rename`].
pub(crate) fn write_replay_atomic_in_dir(
    root_dir: &Path,
    binary_dir: &str,
    stem_with_seq: &str,
    bytes: &[u8],
) -> io::Result<PathBuf> {
    if root_dir.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "replay dump directory path is empty",
        ));
    }
    validate_safe_filename(binary_dir)?;
    let file_name = format!("{stem_with_seq}.drp");
    validate_safe_filename(&file_name)?;
    let target_dir = root_dir.join(binary_dir);
    fs::create_dir_all(&target_dir).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "failed to create replay dump directory '{}': {err}",
                target_dir.display()
            ),
        )
    })?;
    let dest_path = target_dir.join(&file_name);
    let (tmp_path, mut file) = create_exclusive_temp_file(&target_dir, stem_with_seq)?;
    let mut guard = TempFileGuard::new(tmp_path.clone());
    file.write_all(bytes).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "failed to write replay bytes to '{}': {err}",
                tmp_path.display()
            ),
        )
    })?;
    file.flush().map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "failed to flush replay file '{}': {err}",
                tmp_path.display()
            ),
        )
    })?;
    drop(file);
    fs::rename(&tmp_path, &dest_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "failed to rename '{}' to '{}': {err}",
                tmp_path.display(),
                dest_path.display()
            ),
        )
    })?;
    guard.disarm();
    Ok(dest_path)
}

/// Streaming per-[`crate::TestServer`] `.drp` recorder active only when replay dumping is enabled.
pub(crate) struct ReplayDumper {
    root_dir: PathBuf,
    binary_dir: String,
    stem_with_seq: String,
    writer: ReplayWriter,
}

impl ReplayDumper {
    pub(crate) fn new(root_dir: PathBuf, match_start: &ServerMsg) -> io::Result<Self> {
        let binary_dir = current_binary_dir_name().to_owned();
        let target_dir = root_dir.join(&binary_dir);
        let stem_with_seq = allocate_replay_stem(&target_dir, std::thread::current().name());
        let mut writer = ReplayWriter::buffered(None, false)?;
        writer.record(&ReplayRecord::Msg(match_start.clone()));
        Ok(Self {
            root_dir,
            binary_dir,
            stem_with_seq,
            writer,
        })
    }

    pub(crate) fn record(&mut self, record: &ReplayRecord) {
        self.writer.record(record);
    }

    fn finish_bytes(self) -> io::Result<Vec<u8>> {
        let dest = self
            .root_dir
            .join(&self.binary_dir)
            .join(format!("{}.drp", self.stem_with_seq));
        let (stats, buffers) = self.writer.finish_buffered();
        if stats.truncated {
            return Err(io::Error::other(format!(
                "replay stream truncated before dump to '{}' (compressed={}B, unpacked={}B)",
                dest.display(),
                stats.compressed_bytes,
                stats.unpacked_bytes
            )));
        }
        let buffers = buffers.ok_or_else(|| {
            io::Error::other(format!(
                "buffered replay writer produced no output for '{}'",
                dest.display()
            ))
        })?;
        Ok(buffers.replay)
    }

    pub(crate) fn finish_and_write(self) -> io::Result<PathBuf> {
        let root_dir = self.root_dir.clone();
        let binary_dir = self.binary_dir.clone();
        let stem_with_seq = self.stem_with_seq.clone();
        let bytes = self.finish_bytes()?;
        write_replay_atomic_in_dir(&root_dir, &binary_dir, &stem_with_seq, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn sanitize_maps_module_paths_cleanly_and_deterministically() {
        assert_eq!(
            sanitize_replay_stem("heroes::axe::berserkers_call"),
            "heroes__axe__berserkers_call"
        );
        assert_eq!(sanitize_replay_stem("simple_test-1"), "simple_test-1");
        assert_eq!(sanitize_replay_stem(""), FALLBACK_STEM);
    }

    #[test]
    fn sanitize_disambiguates_double_underscores_colons_and_sequence_names() {
        let a_mod_b = sanitize_replay_stem("a::b");
        let a_dunder_b = sanitize_replay_stem("a__b");
        let a_colon_b = sanitize_replay_stem("a:b");
        let a_under_b = sanitize_replay_stem("a_b");
        let a_triple_colon_b = sanitize_replay_stem("a:::b");
        let a_mod_under_b = sanitize_replay_stem("a::_b");
        let a_under_mod_b = sanitize_replay_stem("a_::b");
        let leading_colons = sanitize_replay_stem("::a");
        let trailing_colons = sanitize_replay_stem("a::");

        assert_eq!(a_mod_b, "a__b");
        assert_eq!(a_under_b, "a_b");

        let all = [
            a_mod_b,
            a_dunder_b,
            a_colon_b,
            a_under_b,
            a_triple_colon_b,
            a_mod_under_b,
            a_under_mod_b,
            leading_colons,
            trailing_colons,
        ];
        let mut unique = BTreeSet::new();
        for stem in &all {
            assert!(!stem.contains('.'), "stem must never contain '.': {stem:?}");
            validate_safe_filename(&format!("{stem}.drp")).expect("valid filename");
            assert!(unique.insert(stem.clone()), "collision on stem {stem:?}");
        }

        // `m::foo` (2 servers -> `m__foo.drp`, `m__foo.2.drp`) vs `m::foo__2` vs `m::foo::2`.
        let dir = Path::new("/virtual/bin_a");
        let s1 = allocate_replay_stem(dir, Some("m::foo"));
        let s2 = allocate_replay_stem(dir, Some("m::foo"));
        let explicit_dunder = allocate_replay_stem(dir, Some("m::foo__2"));
        let explicit_mod = allocate_replay_stem(dir, Some("m::foo::2"));
        assert_eq!(s1, "m__foo");
        assert_eq!(s2, "m__foo.2");
        assert_eq!(explicit_mod, "m__foo__2");
        assert_ne!(explicit_dunder, explicit_mod);
        assert_ne!(explicit_dunder, s2);
        let filenames: BTreeSet<String> = [s1, s2, explicit_dunder, explicit_mod]
            .into_iter()
            .map(|s| format!("{s}.drp"))
            .collect();
        assert_eq!(filenames.len(), 4);
    }

    #[test]
    fn binary_dir_name_strips_cargo_hash_and_sanitizes() {
        assert_eq!(
            sanitize_binary_dir_name("heroes_k01-c86db8677a5322dd"),
            "heroes_k01"
        );
        assert_eq!(
            sanitize_binary_dir_name("dotaoss_testkit-748118be18c4e1e3"),
            "dotaoss_testkit"
        );
        assert_eq!(
            sanitize_binary_dir_name("my-test-bin-0123456789abcdef"),
            "my-test-bin"
        );
        assert_eq!(sanitize_binary_dir_name("heroes_k01"), "heroes_k01");
        assert_eq!(
            sanitize_binary_dir_name("heroes_k01-1234"),
            "heroes_k01-1234"
        );
        assert_eq!(
            sanitize_binary_dir_name("heroes_k01-0123456789ABCDEF"),
            "heroes_k01-0123456789ABCDEF"
        );
        assert_eq!(sanitize_binary_dir_name(""), FALLBACK_BINARY);

        for hostile in [
            "-0123456789abcdef",
            "../evil-0123456789abcdef",
            "a/b\\c",
            "..",
        ] {
            let safe = sanitize_binary_dir_name(hostile);
            validate_safe_filename(&safe).expect("sanitized binary dir name must be valid");
        }
    }

    #[test]
    fn sanitize_neutralizes_hostile_paths_nuls_controls_and_long_names() {
        let cases = [
            "../escape",
            "../../etc/passwd",
            "..\\..\\windows\\system32",
            "a/b\0c",
            "\0\0\0",
            ".",
            "..",
            "...",
            "-rf",
            "___",
            "line\nbreak\r\t\x1b[31m",
            "uni/\u{202e}evil/path",
        ];
        let mut seen = BTreeSet::new();
        for raw in cases {
            let stem = sanitize_replay_stem(raw);
            assert!(
                stem.len() <= MAX_STEM_LEN,
                "stem for {raw:?} exceeded max length: {}",
                stem.len()
            );
            assert!(
                !stem.contains("..")
                    && !stem.contains('.')
                    && !stem.contains('/')
                    && !stem.contains('\\')
                    && !stem.contains('\0')
                    && !stem.starts_with('-'),
                "unsafe stem produced for {raw:?}: {stem:?}"
            );
            let file_name = format!("{stem}.drp");
            validate_safe_filename(&file_name).expect("sanitized filename must pass validation");
            assert_eq!(stem, sanitize_replay_stem(raw));
            assert!(
                seen.insert(stem.clone()),
                "distinct hostile inputs collided on {stem:?} for {raw:?}"
            );
        }

        let long_a = format!("heroes::axe::{}", "a".repeat(400));
        let long_b = format!("heroes::axe::{}b", "a".repeat(399));
        let stem_a = sanitize_replay_stem(&long_a);
        let stem_b = sanitize_replay_stem(&long_b);
        assert!(stem_a.len() <= MAX_STEM_LEN);
        assert!(stem_b.len() <= MAX_STEM_LEN);
        assert_ne!(
            stem_a, stem_b,
            "long names with shared prefix must not collide"
        );
        validate_safe_filename(&format!("{stem_a}.drp")).expect("valid long filename");
        validate_safe_filename(&format!("{stem_b}.drp")).expect("valid long filename");
    }

    #[test]
    fn validate_safe_filename_rejects_traversal_and_control_bytes() {
        for bad in [
            "",
            ".",
            "..",
            ".hidden.drp",
            "-flag.drp",
            "../escape.drp",
            "a/b.drp",
            "a\\b.drp",
            "a\0b.drp",
            "a..b.drp",
            "space name.drp",
            &format!("{}.drp", "x".repeat(MAX_FILENAME_LEN)),
        ] {
            assert!(
                validate_safe_filename(bad).is_err(),
                "expected filename {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn atomic_write_uses_binary_subdir_and_handles_errors_and_sequences() {
        let base = std::env::temp_dir().join(format!(
            "dotaoss-replay-dump-unit-{}-{}",
            std::process::id(),
            NEXT_TMP_NONCE.fetch_add(1, Ordering::Relaxed)
        ));
        let root = base.join("dumps");
        let bin_a = sanitize_binary_dir_name("interactions-0123456789abcdef");
        let bin_b = sanitize_binary_dir_name("neutrals-fedcba9876543210");
        assert_eq!(bin_a, "interactions");
        assert_eq!(bin_b, "neutrals");

        // Same test name across two binaries writes to distinct `<root>/<binary>/<stem>.drp`.
        let stem_a1 = allocate_replay_stem(&root.join(&bin_a), Some("dotaoss_only::same_test"));
        let stem_a2 = allocate_replay_stem(&root.join(&bin_a), Some("dotaoss_only::same_test"));
        let stem_b1 = allocate_replay_stem(&root.join(&bin_b), Some("dotaoss_only::same_test"));
        assert_eq!(stem_a1, "dotaoss_only__same_test");
        assert_eq!(stem_a2, "dotaoss_only__same_test.2");
        assert_eq!(stem_b1, "dotaoss_only__same_test");

        let p_a1 = write_replay_atomic_in_dir(&root, &bin_a, &stem_a1, b"bin-a-1")
            .expect("write bin A #1");
        let p_a2 = write_replay_atomic_in_dir(&root, &bin_a, &stem_a2, b"bin-a-2")
            .expect("write bin A #2");
        let p_b1 = write_replay_atomic_in_dir(&root, &bin_b, &stem_b1, b"bin-b-1")
            .expect("write bin B #1");
        assert_eq!(p_a1, root.join("interactions/dotaoss_only__same_test.drp"));
        assert_eq!(
            p_a2,
            root.join("interactions/dotaoss_only__same_test.2.drp")
        );
        assert_eq!(p_b1, root.join("neutrals/dotaoss_only__same_test.drp"));
        assert_eq!(fs::read(&p_a1).expect("read a1"), b"bin-a-1");
        assert_eq!(fs::read(&p_a2).expect("read a2"), b"bin-a-2");
        assert_eq!(fs::read(&p_b1).expect("read b1"), b"bin-b-1");

        // Verify no leftover .tmp files in either binary directory.
        let mut a_entries: Vec<String> = fs::read_dir(root.join(&bin_a))
            .expect("read bin_a")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        a_entries.sort();
        assert_eq!(
            a_entries,
            vec![
                "dotaoss_only__same_test.2.drp",
                "dotaoss_only__same_test.drp"
            ]
        );

        // Writing under a regular file (ENOTDIR, fails even when running as root) must error cleanly.
        let blocker = base.join("not_a_dir");
        fs::write(&blocker, b"file").expect("create blocker file");
        let unwritable = blocker.join("sub");
        let err = write_replay_atomic_in_dir(&unwritable, "bin", "ok_name", b"payload")
            .expect_err("file-as-dir must fail");
        assert!(
            err.to_string()
                .contains("failed to create replay dump directory"),
            "unexpected error diagnostic: {err}"
        );

        let empty_err = write_replay_atomic_in_dir(Path::new(""), "bin", "ok_name", b"payload")
            .expect_err("empty dir must fail");
        assert_eq!(empty_err.kind(), io::ErrorKind::InvalidInput);

        let bad_bin_err = write_replay_atomic_in_dir(&root, "../escape", "ok_name", b"payload")
            .expect_err("unsafe binary dir must fail");
        assert_eq!(bad_bin_err.kind(), io::ErrorKind::InvalidInput);

        fs::remove_dir_all(&base).expect("cleanup temp dir");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_replaces_symlink_without_following_it() {
        let base = std::env::temp_dir().join(format!(
            "dotaoss-replay-dump-symlink-{}-{}",
            std::process::id(),
            NEXT_TMP_NONCE.fetch_add(1, Ordering::Relaxed)
        ));
        let dump_root = base.join("dumps");
        let bin_dir = dump_root.join("unit_bin");
        fs::create_dir_all(&bin_dir).expect("create dump bin dir");
        let victim = base.join("victim.txt");
        fs::write(&victim, b"untouched").expect("create victim");
        let link = bin_dir.join("target.drp");
        std::os::unix::fs::symlink(&victim, &link).expect("create symlink");

        let written = write_replay_atomic_in_dir(&dump_root, "unit_bin", "target", b"fresh-replay")
            .expect("atomic write replaces symlink");
        assert_eq!(written, link);
        assert!(!link.is_symlink(), "destination symlink must be replaced");
        assert_eq!(fs::read(&link).expect("read link"), b"fresh-replay");
        assert_eq!(
            fs::read(&victim).expect("read victim"),
            b"untouched",
            "symlink target must never be modified"
        );

        fs::remove_dir_all(&base).expect("cleanup symlink temp dir");
    }
}
