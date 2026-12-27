mod rules_source;

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo supplies the manifest directory");
    let root = Path::new(&manifest)
        .join("../..")
        .canonicalize()
        .expect("the repository root");
    println!("cargo:rerun-if-changed=canonical_source.rs");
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
    for path in &identity.files {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }
    let output = std::env::var_os("OUT_DIR").expect("Cargo supplies the output directory");
    let output = Path::new(&output);
    let mut build_hex = String::with_capacity(64);
    for byte in identity.build_id {
        write!(build_hex, "{byte:02x}").expect("format build_id hex byte");
    }
    println!("cargo:build_id={build_hex}");
    let mut generated = identity.generated;
    generated.insert("build_id.rs".into(), format_build_id(identity.build_id));
    for (path, source) in generated {
        write_generated(&output.join(&path), &source);
    }
}

fn format_build_id(id: [u8; 32]) -> String {
    let mut out = String::from("[");
    for (i, byte) in id.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        write!(out, "{byte:#04x}").expect("format build_id byte");
    }
    out.push_str("]\n");
    out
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
