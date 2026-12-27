mod data_source;

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo supplies the manifest directory");
    let crate_dir = Path::new(&manifest);
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=data_files.rs");
    println!("cargo:rerun-if-changed=data_source.rs");
    println!("cargo:rerun-if-changed=hero_codegen.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=data");
    let identity = data_source::identity(crate_dir).expect("valid dotaoss_data sources");
    for dir in &identity.dirs {
        println!("cargo:rerun-if-changed={}", crate_dir.join(dir).display());
    }
    for path in &identity.files {
        println!("cargo:rerun-if-changed={}", crate_dir.join(path).display());
    }
    let output = std::env::var_os("OUT_DIR").expect("Cargo supplies the output directory");
    let output = Path::new(&output);
    let mut generated = identity.generated;
    generated.insert("data_id.rs".into(), format_data_id(identity.data_id));
    for (path, source) in generated {
        write_generated(&output.join(&path), &source);
    }
}

fn format_data_id(id: [u8; 32]) -> String {
    let mut out = String::from("[");
    for (i, byte) in id.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        write!(out, "{byte:#04x}").expect("format data_id byte");
    }
    out.push_str("]\n");
    out
}

fn write_generated(output: &Path, contents: &str) {
    if output
        .symlink_metadata()
        .is_ok_and(|meta| !meta.file_type().is_file())
    {
        panic!("generated data source must be a regular file");
    }
    if std::fs::read_to_string(output).ok().as_deref() != Some(contents) {
        std::fs::write(output, contents).expect("write generated data source in OUT_DIR");
    }
}
