mod id_codegen;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=id_codegen.rs");
    println!("cargo:rerun-if-changed={}", id_codegen::REGISTRY);
    println!("cargo:rerun-if-changed={}", id_codegen::RUST_NAMES);
    let registry =
        std::fs::read_to_string(id_codegen::REGISTRY).expect("read the wire ID registry");
    let names = std::fs::read_to_string(id_codegen::RUST_NAMES).expect("read the Rust ID names");
    let ids = id_codegen::parse(&registry, &names).expect("valid Rust names for registered IDs");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"));
    for (ty, entries) in id_codegen::TYPES.into_iter().zip(ids) {
        let path = output.join(format!("{ty}.rs"));
        let source = id_codegen::declarations(ty, &entries);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(&source) {
            std::fs::write(path, source).expect("write generated ID declarations");
        }
    }
}
