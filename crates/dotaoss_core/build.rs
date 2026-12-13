mod rules_source;

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo supplies the manifest directory");
    let root = Path::new(&manifest)
        .join("../..")
        .canonicalize()
        .expect("the repository root");
    println!("cargo:rerun-if-changed=rules_source.rs");
    println!("cargo:rerun-if-changed=generated_include.rs");
    println!("cargo:rerun-if-changed=hero_codegen.rs");
    println!("cargo:rerun-if-changed=neutral_codegen.rs");
    let identity = rules_source::identity(&root).expect("contained, valid rule sources");
    if !identity.raw_sources.is_empty() {
        println!(
            "cargo:warning={} raw-source fallbacks; the source contract must pass before merge",
            identity.raw_sources.len()
        );
    }
    let mut manifest = String::new();
    for path in &identity.files {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
        let bytes = rules_source::read(&root, Path::new(path)).expect("validated rules input");
        record(&mut manifest, path, &bytes);
    }
    let output = std::env::var_os("OUT_DIR").expect("Cargo supplies the output directory");
    let output = Path::new(&output);
    let mut generated = identity.generated;
    generated.insert(
        "rules_identity.rs".into(),
        format!("{:#018x}_u64\n", identity.digest),
    );
    generated.insert("item_identity.rs".into(), identity.item_identifiers);
    for (path, source) in generated {
        write_generated(&output.join(&path), &source);
        record(
            &mut manifest,
            &format!("generated/{path}"),
            source.as_bytes(),
        );
    }
    // Source preparation packages only these outputs. A stale OUT_DIR is never a valid snapshot.
    write_generated(&output.join("rules-package.txt"), &manifest);
}

fn record(manifest: &mut String, path: &str, bytes: &[u8]) {
    for byte in Sha256::digest(bytes) {
        write!(manifest, "{byte:02x}").unwrap();
    }
    writeln!(manifest, " {path}").unwrap();
}

fn write_generated(output: &Path, contents: &str) {
    if output
        .symlink_metadata()
        .is_ok_and(|meta| !meta.file_type().is_file())
    {
        panic!("generated rule source must be a regular file");
    }
    if std::fs::read_to_string(output).ok().as_deref() != Some(contents) {
        std::fs::write(output, contents).expect("write rule source in Cargo's output directory");
    }
}
