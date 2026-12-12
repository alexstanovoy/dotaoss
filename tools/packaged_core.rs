//! Build script for the prepared crate. Regenerate in the full workspace after any rule change.

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

fn main() {
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"));
    println!("cargo:rerun-if-changed=rules-package.txt");
    for row in include_str!("rules-package.txt").lines() {
        let (digest, name) = row.split_once(' ').expect("rules package entry");
        let path = Path::new(name);
        assert!(
            path.components()
                .all(|part| matches!(part, Component::Normal(_)))
        );
        println!("cargo:rerun-if-changed={name}");
        let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mut actual = String::with_capacity(64);
        for byte in Sha256::digest(&bytes) {
            write!(actual, "{byte:02x}").unwrap();
        }
        assert_eq!(actual, digest, "stale rules package: {name}");
        if let Ok(filename) = path.strip_prefix("generated") {
            assert_eq!(filename.components().count(), 1);
            std::fs::write(output.join(filename), bytes).expect("restore verified rule output");
        }
    }
}
