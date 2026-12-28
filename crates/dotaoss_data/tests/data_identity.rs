//! Proves `dotaoss_data::DATA_ID` is derived solely from `crates/dotaoss_data/**`:
//! editing a rule in `dotaoss_core` does not move `DATA_ID`, while editing a data file in
//! `dotaoss_data` does.

use std::path::Path;

#[path = "../data_source.rs"]
mod data_source;

#[test]
fn compiled_data_id_matches_data_source_identity() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let identity = data_source::identity(crate_dir).expect("valid dotaoss_data tree");
    assert_eq!(identity.data_id, dotaoss_data::DATA_ID);
    assert_eq!(
        dotaoss_proto::build_fingerprint(identity.data_id),
        dotaoss_data::DATA_FINGERPRINT
    );
    assert!(identity.files.contains("src/items.rs"));
    assert!(identity.files.contains("src/map/dota_map.bin"));
    assert!(identity.files.contains("src/map/demo_map.bin"));
    assert!(identity.files.contains("data/unit_facing.tsv"));
    assert!(identity.dirs.contains("src"));
    assert!(identity.dirs.contains("data"));
    assert!(identity.dirs.contains("src/heroes"));
    assert!(identity.dirs.contains("src/map"));
}

#[test]
fn editing_a_core_rule_does_not_change_data_id_while_editing_data_does() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scratch = std::env::temp_dir().join(format!("dotaoss_data_id_test_{}", std::process::id()));
    if scratch.exists() {
        std::fs::remove_dir_all(&scratch).expect("clear stale scratch");
    }
    let data_copy = scratch.join("crates/dotaoss_data");
    let core_copy = scratch.join("crates/dotaoss_core/src");
    std::fs::create_dir_all(&core_copy).expect("core copy dir");

    // Copy a self-contained slice of `dotaoss_data` sufficient to exercise `data_source::identity`.
    copy_dir(&crate_dir.join("src"), &data_copy.join("src"));
    copy_dir(&crate_dir.join("data"), &data_copy.join("data"));
    for root_file in [
        "build.rs",
        "data_files.rs",
        "data_source.rs",
        "hero_codegen.rs",
    ] {
        std::fs::copy(crate_dir.join(root_file), data_copy.join(root_file))
            .expect("copy root data file");
    }
    std::fs::write(core_copy.join("rules.rs"), "pub const RULE: i32 = 1;\n")
        .expect("write core rule");

    let initial = data_source::identity(&data_copy)
        .expect("initial data identity")
        .data_id;
    assert_eq!(initial, dotaoss_data::DATA_ID);

    // Mutating a rule file in `dotaoss_core` must NOT change `DATA_ID`.
    std::fs::write(core_copy.join("rules.rs"), "pub const RULE: i32 = 999;\n")
        .expect("mutate core rule");
    let after_core_edit = data_source::identity(&data_copy)
        .expect("after core rule edit")
        .data_id;
    assert_eq!(
        after_core_edit, initial,
        "editing a rule in dotaoss_core must NOT change DATA_ID"
    );

    // Mutating a data file in `dotaoss_data` MUST change `DATA_ID`.
    let roshan_path = data_copy.join("src/roshan_data.rs");
    let original_roshan = std::fs::read_to_string(&roshan_path).expect("read roshan_data.rs");
    std::fs::write(
        &roshan_path,
        format!("{original_roshan}\n// probe mutation\n"),
    )
    .expect("mutate roshan_data.rs");
    let after_data_edit = data_source::identity(&data_copy)
        .expect("after data edit")
        .data_id;
    assert_ne!(
        after_data_edit, initial,
        "editing a data file in dotaoss_data MUST change DATA_ID"
    );

    // Adding a brand-new file inside `data/` or `src/` MUST also move `DATA_ID` and appear in
    // `files` (and `build.rs` watches `src` and `data` directories so Cargo always reruns it).
    let added_tsv = data_copy.join("data/zz_added.tsv");
    std::fs::write(&added_tsv, "col1\tcol2\n1\t2\n").expect("write new data file");
    let after_add = data_source::identity(&data_copy).expect("after adding data file");
    assert!(after_add.files.contains("data/zz_added.tsv"));
    assert_ne!(
        after_add.data_id, after_data_edit,
        "adding a new file under data/ MUST change DATA_ID"
    );

    if scratch.exists() {
        std::fs::remove_dir_all(&scratch).expect("clear stale scratch");
    }
}

#[test]
fn tree_crosswalk_matches_dota_map_tree_count() {
    let bytes = dotaoss_data::map::DOTA_MAP_BYTES;
    assert_eq!(&bytes[0..4], b"DMAP");
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 1);
    let rle_len = u32::from_le_bytes(bytes[6..10].try_into().expect("rle count")) as usize;
    let tree_count_offset = 10 + rle_len * 3;
    let tree_count = u32::from_le_bytes(
        bytes[tree_count_offset..tree_count_offset + 4]
            .try_into()
            .expect("tree count"),
    ) as usize;
    assert_eq!(dotaoss_data::map::TRM_TO_MAP_TREE.len(), tree_count);
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("readdir") {
        let entry = entry.expect("entry");
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy file");
        }
    }
}
