//! Where the `sohai_vs_sohai` bench takes its scripts from, checked without them and without a network.

#![forbid(unsafe_code)]

#[path = "../benches/sohai_vs_sohai/pack.rs"]
#[allow(
    dead_code,
    reason = "the bench fetches the pack, which needs a network"
)]
mod pack;
#[path = "support/mod.rs"]
mod support;
#[path = "support/workshop.rs"]
#[allow(dead_code, reason = "only the digest of a pack is of use here")]
mod workshop;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use pack::{Pack, fetched_directory};
use serde_json::{Value, json};
use workshop::compute_pack_digest;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A checkout in the directory of this build's tests, with one script in `bots`.
struct Checkout(PathBuf);

impl Checkout {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("bench_pack_{name}_{}", std::process::id()));
        fs::create_dir_all(root.join("bots")).expect("a directory");
        fs::write(root.join("bots/bot_generic.lua"), "function Think() end").expect("a script");
        Self(root)
    }

    fn bots(&self) -> PathBuf {
        self.0.join("bots")
    }

    /// The pack that this checkout holds.
    fn pack(&self) -> Pack {
        let digest = compute_pack_digest(&self.bots()).expect("a digest");
        let mut side = side();
        side["lua_file_count"] = digest.lua_file_count.into();
        side["content_digest"] = digest.content_digest.into();
        Pack::parse(&both(&side, &side)).expect("a pack")
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

fn side() -> Value {
    json!({
        "name": "a-pack",
        "repo": "https://example.invalid/a-pack.git",
        "commit": COMMIT,
        "subdir": "bots",
        "lua_file_count": 1,
        "content_digest": "sha256:0",
    })
}

fn both(radiant: &Value, dire: &Value) -> String {
    json!({"schema_version": 1, "radiant": radiant, "dire": dire}).to_string()
}

fn named(path: &Path) -> Option<&str> {
    Some(path.to_str().expect("a path in UTF-8"))
}

#[test]
fn the_pinned_pack_is_one_pack_at_a_whole_commit() {
    let pinned = Pack::pinned().expect("the pack of the bench");
    assert_eq!(pinned.label(), "supercharged-open-hyper-ai@6163bdd");
}

#[test]
fn a_document_of_two_packs_or_of_part_of_a_commit_is_refused() {
    let mut other = side();
    other["repo"] = "https://example.invalid/another.git".into();
    let told = Pack::parse(&both(&side(), &other)).expect_err("two packs");
    assert_eq!(told, "the two sides name different packs");
    for commit in ["0123456", "", &COMMIT.replace('0', "g")] {
        let mut side = side();
        side["commit"] = commit.into();
        let told = Pack::parse(&both(&side, &side)).expect_err("part of a commit");
        assert_eq!(
            told,
            format!("{commit:?} is no whole commit of 40 hex digits")
        );
    }
    let told = Pack::parse(r#"{"radiant": {}}"#).expect_err("no pack");
    assert!(told.starts_with("missing field `name`"), "{told}");
}

#[test]
fn a_checkout_is_named_by_its_root_or_by_the_directory_of_its_scripts() {
    let checkout = Checkout::new("named");
    let pack = checkout.pack();
    for path in [checkout.0.clone(), checkout.bots()] {
        assert_eq!(pack.directory(named(&path), None), Ok(checkout.bots()));
        assert_eq!(pack.directory(None, Some(path.into())), Ok(checkout.bots()));
    }
}

#[test]
fn the_option_is_taken_before_the_environment() {
    let checkout = Checkout::new("precedence");
    let pack = checkout.pack();
    let elsewhere = checkout.0.join("missing");
    let found = pack.directory(named(&checkout.0), Some(elsewhere.clone().into()));
    assert_eq!(found, Ok(checkout.bots()));
    let told = pack
        .directory(named(&elsewhere), Some(checkout.0.clone().into()))
        .expect_err("the option names nothing");
    assert!(
        told.starts_with(&format!("stat {}", elsewhere.display())),
        "{told}"
    );
}

#[test]
fn an_empty_or_relative_directory_is_refused() {
    let pack = Pack::pinned().expect("the pack of the bench");
    // The environment is not asked in place of an option that is there but empty.
    assert_eq!(
        pack.directory(Some(""), Some("/elsewhere".into())),
        Err("--bot-dir is empty: name the directory of the bots".to_owned())
    );
    for (option, variable) in [(Some("bots"), None), (None, Some(OsString::from("bots")))] {
        let told = pack
            .directory(option, variable)
            .expect_err("a relative path");
        assert!(
            told.starts_with("bots is relative, and cargo runs a bench"),
            "{told}"
        );
    }
}

#[test]
fn other_scripts_than_the_pinned_ones_are_refused() {
    let checkout = Checkout::new("other");
    let pack = checkout.pack();
    fs::write(
        checkout.bots().join("bot_generic.lua"),
        "function Think() return end",
    )
    .expect("a script");
    let told = pack
        .directory(named(&checkout.0), None)
        .expect_err("other scripts");
    let expected = format!(
        "{} does not hold the scripts of a-pack@0123456: 1 files",
        checkout.bots().display()
    );
    assert!(told.starts_with(&expected), "{told}");
}

#[test]
fn the_answer_of_the_fetcher_names_the_directory() {
    let answer =
        json!({"radiant": "/cache/a pack\nwith a break/bots", "dire": "/cache/b"}).to_string();
    let named = fetched_directory(answer.as_bytes());
    assert_eq!(named, Ok(PathBuf::from("/cache/a pack\nwith a break/bots")));
    for answer in ["", "/cache/a/bots\n", r#"{"dire": "/cache/b"}"#] {
        let told = fetched_directory(answer.as_bytes()).expect_err(answer);
        assert!(
            told.contains("bisect_workshop_determinism.py named no directory: "),
            "{told}"
        );
    }
}
