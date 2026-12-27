mod sim_source;

use std::fmt::Write as _;
use std::path::Path;

fn format_hex_32(bytes: [u8; 32]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("format digest byte");
    }
    hex
}

fn main() {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo supplies the manifest directory");
    let manifest_dir = Path::new(&manifest);
    let root = sim_source::workspace_root(manifest_dir).expect("enclosing workspace root");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=sim_source.rs");
    println!(
        "cargo:rerun-if-changed={}",
        root.join("crates/dotaoss_core/canonical_source.rs")
            .display()
    );

    let core_build_hex = std::env::var("DEP_DOTAOSS_CORE_IDENTITY_BUILD_ID")
        .expect("dotaoss_core build script supplies DEP_DOTAOSS_CORE_IDENTITY_BUILD_ID");
    let core_build_id =
        sim_source::decode_hex_32(&core_build_hex, "DEP_DOTAOSS_CORE_IDENTITY_BUILD_ID")
            .expect("valid 64-hex core BUILD_ID");

    let identity =
        sim_source::identity(&root, manifest_dir).expect("contained, valid simulation sources");
    if !identity.raw_sources.is_empty() {
        println!(
            "cargo:warning={} simulation raw-source fallbacks; the source contract must pass before merge",
            identity.raw_sources.len()
        );
    }
    for path in &identity.watched_files {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }

    let sim_id = sim_source::combine_sim_id(core_build_id, identity.sim_sources_id);
    println!(
        "cargo:rustc-env=DOTAOSS_SIM_SOURCES_ID={}",
        format_hex_32(identity.sim_sources_id)
    );
    println!("cargo:rustc-env=DOTAOSS_SIM_ID={}", format_hex_32(sim_id));
}
