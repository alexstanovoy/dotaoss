#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../rules_source.rs"]
mod rules_source;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn normalized(source: &str) -> String {
    rules_source::canonical("rules.rs", source)
        .expect("valid Rust")
        .0
}

#[test]
fn exporting_roshan_data_preserves_identity_but_edits_to_its_tables_change_it() {
    let sources = Sources::new();
    let root = "crates/dotaoss_core/src/lib.rs";
    let data = "crates/dotaoss_core/src/roshan_data.rs";
    sources.write(root, "mod rules; mod data; mod roshan_data;");
    sources.write(data, "pub const ROSHAN_TEAM_GOLD: i32 = 125;");
    let before = sources.identity();
    sources.write(root, "mod rules; mod data; pub mod roshan_data;");
    assert_eq!(before, sources.identity());
    sources.write(data, "pub const ROSHAN_TEAM_GOLD: i32 = 126;");
    assert_ne!(before, sources.identity());
}

#[test]
fn formatting_docs_and_test_only_declarations_leave_the_identity_unchanged() {
    let plain = "use a::{x, y}; fn f(x: u8) -> [u8; 2] { match x { 0 => [1, 2], _ => [x, 2] } }";
    let editorial = "//! docs\nuse a::{ y,x, }; /// function\nfn f(x:u8,)->[u8;2]{ match x{0=>{[1,2,]},_=>[x,2,],} }\n\
        #[cfg(all(test, feature = \"anything\"))] const TEST: u8 = 5;\n\
        #[cfg(test)] mod tests { #[test] fn t() { panic!(\"anything\"); } }";
    assert_eq!(normalized(plain), normalized(editorial));
    let lines = format!("{plain}\n");
    assert_eq!(normalized(&lines), normalized(&lines.replace('\n', "\r\n")));
}

#[test]
fn tuple_commas_and_macro_matching_punctuation_remain_significant() {
    assert_ne!(
        normalized("fn f() { let _ = (1,); }"),
        normalized("fn f() { let _ = (1); }")
    );
    assert_ne!(
        normalized("fn f() { m![1,]; }"),
        normalized("fn f() { m![1]; }")
    );
    assert_ne!(
        normalized("fn f() { m![a => b]; }"),
        normalized("fn f() { m![a = > b]; }")
    );
    assert_ne!(
        normalized("const X: &str = r#\"// a comment\"#;"),
        normalized("const X: &str = r#\"// a different comment\"#;")
    );
}

#[test]
fn docs_and_test_only_items_inside_macros_do_not_count_as_rules() {
    let plain = "macro_rules! f { () => { fn g() {} }; }";
    let editorial = "macro_rules! f { () => { /// docs\nfn g() {} #[cfg(test)] impl Test { fn f() { panic!(\"test\"); } } #[test] fn generated_test() { panic!(\"test\"); } }; }";
    assert_eq!(normalized(plain), normalized(editorial));
}

#[test]
fn macro_matchers_and_stringified_attributes_remain_significant() {
    let matcher = "macro_rules! f { (#[cfg(test)] x) => { 1 }; }";
    assert_ne!(
        normalized(matcher),
        normalized(&matcher.replace("x)", "y)"))
    );
    let expanded = "macro_rules! f { () => { stringify!(#[doc = \"first\"]); }; }";
    assert_ne!(
        normalized(expanded),
        normalized(&expanded.replace("first", "second"))
    );
    let argument = "const X: &str = stringify!(#[doc = \"first\"]);";
    assert_ne!(
        normalized(argument),
        normalized(&argument.replace("first", "second"))
    );
}

#[test]
fn lint_attributes_preserve_build_id_while_semantic_attributes_change_it() {
    let base = "pub struct Foo { pub x: u8 } pub fn bar(v: u8) -> u8 { v }";
    let with_lints = "\
        #[allow(dead_code)] \
        #[expect(clippy::all, reason = \"hygiene\")] \
        #[warn(missing_docs)] \
        #[deny(unused_variables)] \
        #[forbid(unsafe_code)] \
        #[cfg_attr(target_pointer_width = \"64\", expect(clippy::large_enum_variant, reason = \"size\"))] \
        pub struct Foo { pub x: u8 } \
        #[allow(clippy::needless_return)] pub fn bar(v: u8) -> u8 { v }";
    assert_eq!(
        normalized(base),
        normalized(with_lints),
        "pure lint attributes must not perturb BUILD_ID"
    );
    for semantic in [
        "#[repr(C)] pub struct Foo { pub x: u8 } pub fn bar(v: u8) -> u8 { v }",
        "#[derive(Debug)] pub struct Foo { pub x: u8 } pub fn bar(v: u8) -> u8 { v }",
        "#[serde(default)] pub struct Foo { pub x: u8 } pub fn bar(v: u8) -> u8 { v }",
        "#[cfg(feature = \"extra\")] pub struct Foo { pub x: u8 } pub fn bar(v: u8) -> u8 { v }",
        "pub struct Foo { pub x: u8 } #[must_use] pub fn bar(v: u8) -> u8 { v }",
    ] {
        assert_ne!(
            normalized(base),
            normalized(semantic),
            "semantic attribute must change BUILD_ID: {semantic}"
        );
    }
}

#[test]
fn wire_layout_limits_and_item_data_changes_move_build_id() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_proto/src/lib.rs", "mod ids; mod limits;");
    sources.write(
        "crates/dotaoss_proto/src/limits.rs",
        "pub const MAX_CHAT_BYTES: usize = 512;",
    );
    let initial = sources.identity();

    sources.write(
        "crates/dotaoss_proto/registry/wire.txt",
        "# test wire\nfield Foo 0 a: u8\n",
    );
    assert_ne!(sources.identity(), initial, "wire.txt must move BUILD_ID");
    sources.write("crates/dotaoss_proto/registry/wire.txt", "# test wire\n");
    assert_eq!(sources.identity(), initial);

    sources.write(
        "crates/dotaoss_proto/src/limits.rs",
        "pub const MAX_CHAT_BYTES: usize = 513;",
    );
    assert_ne!(sources.identity(), initial, "limits.rs must move BUILD_ID");
    sources.write(
        "crates/dotaoss_proto/src/limits.rs",
        "pub const MAX_CHAT_BYTES: usize = 512;",
    );
    assert_eq!(sources.identity(), initial);

    sources.write(
        "crates/dotaoss_core/src/data/item_mechanics.rs",
        "pub(crate) const ITEM_ROWS: &[u8] = &[1];",
    );
    assert_ne!(sources.identity(), initial, "item data must move BUILD_ID");
}

struct Sources(PathBuf);

impl Sources {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "rules-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        for path in [
            "crates/dotaoss_core/src",
            "crates/dotaoss_proto/src",
            "crates/dotaoss_world/src/game",
            "crates/dotaoss_world/src/engine",
        ] {
            std::fs::create_dir_all(root.join(path)).unwrap();
        }
        let sources = Self(root);
        sources.write("crates/dotaoss_core/src/lib.rs", "mod rules; mod data;");
        sources.write("crates/dotaoss_core/src/rules.rs", "const RULE: u8 = 1;");
        sources.write(
            "crates/dotaoss_core/src/data/mod.rs",
            "mod item_mechanics; pub(crate) use item_mechanics::ITEM_ROWS;",
        );
        sources.write(
            "crates/dotaoss_core/src/data/item_mechanics.rs",
            "pub(crate) const ITEM_ROWS: &[u8] = &[];",
        );
        sources.write("crates/dotaoss_proto/registry/wire.txt", "# test wire\n");
        sources.write("crates/dotaoss_proto/src/lib.rs", "mod ids;");
        sources.write("crates/dotaoss_proto/src/ids.rs", "");
        sources.write(
            "crates/dotaoss_world/src/lib.rs",
            "pub mod chat; pub mod engine; pub mod game; pub mod lobby; pub mod local; pub mod profile;",
        );
        sources.write("crates/dotaoss_world/src/game/mod.rs", "");
        sources.write("crates/dotaoss_world/src/engine/mod.rs", "");
        sources.write("crates/dotaoss_wire/src/unpack.rs", "");
        sources.write("crates/dotaoss_wire/src/frame.rs", "");
        sources.write("crates/dotaoss_wire/src/server/deflate.rs", "");
        sources
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn identity(&self) -> [u8; 32] {
        rules_source::identity(&self.0).unwrap().build_id
    }
}

#[test]
fn hero_slots_follow_the_imported_row_through_comments_and_layout_changes() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_core/src/lib.rs", "mod data; mod heroes;");
    sources.write("crates/dotaoss_core/src/heroes/mod.rs", "mod axe;");
    sources.write(
        "crates/dotaoss_core/src/heroes/axe/mod.rs",
        r#"pub mod data { include!(concat!(env!("OUT_DIR"), "/axe_data.rs")); }
include!(concat!(env!("OUT_DIR"), "/hero_axe.rs"));"#,
    );
    sources.write(
        "crates/dotaoss_core/src/heroes/axe/definition.rs",
        "hero_entry!(hero_def!(data, imported, None, None), declared, &[]);",
    );
    sources.write(
        "crates/dotaoss_proto/registry/ids.txt",
        "hero 0 live npc_dota_hero_axe\nability 0 live axe_first\nability 1 live axe_second",
    );
    sources.write("crates/dotaoss_proto/registry/rust-names.txt", "");
    let path = "crates/dotaoss_core/src/heroes/axe/data.rs";
    let data = r#"hero_row! {
    AXE = "npc_dota_hero_axe" { primary: Strength, }
    abilities: [AXE_FIRST, AXE_SECOND],
    script_slots: [],
    talents: [],
}
ability_row! { AXE_FIRST = "axe_first" { innate: true, } }
ability_row! { AXE_SECOND = "axe_second" { ultimate: true, } }"#;
    sources.write(path, data);
    let original = rules_source::identity(&sources.0).unwrap();
    let example = r#"/* hero_row! {
    EXAMPLE = "example" { primary: Strength, }
    abilities: [AXE_SECOND],
    script_slots: [],
    talents: [],
}
*/
"#;
    for edited in [
        format!("{example}{data}"),
        data.replace("abilities: ", "abilities /* rows */ : "),
    ] {
        sources.write(path, &edited);
        let result = rules_source::identity(&sources.0).unwrap();
        assert_eq!(
            original.generated["hero_axe.rs"],
            result.generated["hero_axe.rs"]
        );
        assert_eq!(original.build_id, result.build_id);
    }
}

#[test]
fn an_imported_hero_number_moves_the_identity_and_its_layout_does_not() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_core/src/lib.rs", "mod data; mod heroes;");
    sources.write("crates/dotaoss_core/src/heroes/mod.rs", "mod axe;");
    sources.write(
        "crates/dotaoss_core/src/heroes/axe/mod.rs",
        r#"pub mod data { include!(concat!(env!("OUT_DIR"), "/axe_data.rs")); }"#,
    );
    let path = "crates/dotaoss_core/src/heroes/axe/data.rs";
    let row = r#"hero_row! {
    AXE = "npc_dota_hero_axe" { strength: 25, melee: true, }
    abilities: [AXE_HUNGER],
    script_slots: ["axe_hunger"],
    talents: ["special_bonus_axe", "special_bonus_axe"],
}
ability_row! {
    AXE_HUNGER = "axe_hunger" { mana: [50, 60], }
    AXE_HUNGER_V: AxeHungerValues {
        slow = [16, 19; shard add 1],
        damage = [7; talent(0, "special_bonus_axe") add 3],
    }
}"#;
    sources.write(path, row);
    let original = rules_source::identity(&sources.0).unwrap();
    assert!(original.files.contains(path), "the build watches the table");
    assert!(original.generated["axe_data.rs"].contains("Dec(19000)"));

    let laid_out = row.replace("slow = [16, ", "// A comment, not a rule.\n slow = [16,\n ");
    sources.write(path, &laid_out);
    assert_eq!(sources.identity(), original.build_id, "layout is no rule");

    for (number, edited) in [
        ("60", "61"),
        ("19", "19.5"),
        ("add 1", "add 2"),
        ("shard", "scepter"),
        ("strength: 25", "strength: 25.5"),
        ("melee: true", "melee: false"),
        ("talent(0, ", "talent(1, "),
        ("talent(0, ", "talent("),
        ("damage = [7", "blow = [\"damage\": 7"),
    ] {
        sources.write(path, &row.replacen(number, edited, 1));
        assert_ne!(
            sources.identity(),
            original.build_id,
            "{number} to {edited}"
        );
    }

    sources.write(path, &row.replace("slow = [16", "slow = [sixteen"));
    let refused = rules_source::identity(&sources.0).err().expect("refused");
    assert!(refused.starts_with(path), "{refused}");
}

#[test]
fn an_imported_table_its_module_does_not_include_is_refused() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_core/src/lib.rs", "mod heroes;");
    sources.write("crates/dotaoss_core/src/heroes/mod.rs", "mod axe;");
    let module = "crates/dotaoss_core/src/heroes/axe/mod.rs";
    sources.write(module, "pub const NO_TABLE: u8 = 1;");
    assert!(rules_source::identity(&sources.0).is_ok(), "no table yet");

    let table = "crates/dotaoss_core/src/heroes/axe/data.rs";
    sources.write(table, r#"ability_row! { AXE_HUNGER = "axe_hunger" {} }"#);
    for not_included in [
        "pub const NO_TABLE: u8 = 1;",
        r#"pub mod data { include!(concat!(env!("OUT_DIR"), "/bane_data.rs")); }"#,
        r#"pub mod rows { include!(concat!(env!("OUT_DIR"), "/axe_data.rs")); }"#,
    ] {
        sources.write(module, not_included);
        let refused = rules_source::identity(&sources.0).err().expect("refused");
        assert!(refused.starts_with(table), "{not_included}: {refused}");
    }
    sources.write(
        module,
        r#"pub mod data { include!(concat!(env!("OUT_DIR"), "/axe_data.rs")); }"#,
    );
    assert!(rules_source::identity(&sources.0).is_ok());
}

#[test]
fn review_module_graph_ignores_plumbing_tests_and_unreferenced_sources() {
    let sources = Sources::new();
    let initial = sources.identity();
    for path in [
        "crates/dotaoss_server/src/net/mod.rs",
        "crates/dotaoss_world/src/chat.rs",
        "crates/dotaoss_world/src/local.rs",
        "crates/dotaoss_world/src/profile/mod.rs",
        "crates/dotaoss_server/src/main.rs",
        "crates/dotaoss_server/src/spectators.rs",
        "crates/dotaoss_world/src/lobby.rs",
        "crates/dotaoss_world/src/game/tests/extra.rs",
        "crates/dotaoss_world/src/game/unreferenced.rs",
        "crates/dotaoss_proto/src/codec.rs",
    ] {
        sources.write(path, "const UNRELATED: u8 = 1;");
        assert_eq!(
            sources.identity(),
            initial,
            "{path} is not a simulation module"
        );
    }
    sources.write("crates/dotaoss_world/src/game/mod.rs", "mod decision;");
    sources.write(
        "crates/dotaoss_world/src/game/decision.rs",
        "const RULE: u8 = 1;",
    );
    let bound = sources.identity();
    sources.write(
        "crates/dotaoss_world/src/game/decision.rs",
        "const RULE: u8 = 2;",
    );
    assert_ne!(sources.identity(), bound);

    // Deterministic draft, pause, and session modules are classified as rule inputs;
    // lobby (network roster metadata) stays excluded, and unclassified root modules are refused.
    sources.write(
        "crates/dotaoss_world/src/lib.rs",
        "pub mod chat; pub mod draft; pub mod engine; pub mod game; pub mod lobby; pub mod local; pub mod pause; pub mod profile; mod session;",
    );
    sources.write("crates/dotaoss_world/src/draft.rs", "const DRAFT: u32 = 1;");
    sources.write("crates/dotaoss_world/src/pause.rs", "const PAUSE: u32 = 1;");
    sources.write(
        "crates/dotaoss_world/src/session.rs",
        "const SESSION: u32 = 1;",
    );
    let with_match_rules = sources.identity();
    sources.write("crates/dotaoss_world/src/draft.rs", "const DRAFT: u32 = 2;");
    assert_ne!(
        sources.identity(),
        with_match_rules,
        "draft.rs rule changes must move BUILD_ID"
    );
    sources.write("crates/dotaoss_world/src/draft.rs", "const DRAFT: u32 = 1;");
    sources.write("crates/dotaoss_world/src/pause.rs", "const PAUSE: u32 = 2;");
    assert_ne!(
        sources.identity(),
        with_match_rules,
        "pause.rs rule changes must move BUILD_ID"
    );
    sources.write("crates/dotaoss_world/src/pause.rs", "const PAUSE: u32 = 1;");
    sources.write(
        "crates/dotaoss_world/src/lobby.rs",
        "pub struct RosterSeat { pub slot: u8 }",
    );
    assert_eq!(
        sources.identity(),
        with_match_rules,
        "lobby.rs stays outside BUILD_ID"
    );
    sources.write(
        "crates/dotaoss_world/src/lib.rs",
        "pub mod engine; pub mod game; mod mystery;",
    );
    sources.write("crates/dotaoss_world/src/mystery.rs", "const X: u8 = 1;");
    let err = rules_source::identity(&sources.0).err().expect("refused");
    assert!(
        err.contains("unclassified dotaoss_world root module `mystery`"),
        "unexpected error: {err}"
    );
}

#[test]
fn review_production_path_attributes_are_refused_and_test_paths_are_ignored() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        "#[path = \"outside.rs\"] mod rules;",
    );
    let error = rules_source::identity(&sources.0)
        .err()
        .expect("path attributes must not escape discovery");
    assert!(error.contains("#[path]"), "{error}");
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        "mod rules; #[cfg(test)] #[path = \"outside.rs\"] mod tests;",
    );
    assert!(rules_source::identity(&sources.0).is_ok());
}

#[test]
fn review_qualified_includes_are_hashed() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/rules.rs",
        "const MAP: &[u8] = std::include_bytes!(\"../map.bin\");",
    );
    sources.write("crates/dotaoss_core/map.bin", "one");
    let initial = sources.identity();
    sources.write("crates/dotaoss_core/map.bin", "two");
    assert_ne!(sources.identity(), initial);
}

#[test]
fn review_anonymous_constants_with_items_keep_their_rule_code() {
    let source = "const _: () = { impl Rule { fn decide() -> u8 { 1 } } };";
    assert_ne!(
        normalized(source),
        normalized(&source.replace("{ 1 }", "{ 2 }"))
    );
}

#[test]
fn review_cfg_test_macro_fragments_cannot_swallow_following_rule_siblings() {
    let source =
        "macro_rules! m { ($test:item) => { #[cfg(test)] $test fn decide() -> u8 { 1 } }; }";
    assert_ne!(
        normalized(source),
        normalized(&source.replace("{ 1 }", "{ 2 }"))
    );
}

#[test]
fn review_parse_failures_fall_back_to_crlf_normalized_raw_source() {
    let source = "fn broken( {\n";
    let unix =
        rules_source::canonical("broken.rs", source).expect("defer the real syntax error to rustc");
    let windows = rules_source::canonical("broken.rs", &source.replace('\n', "\r\n")).unwrap();
    assert_eq!(unix.0, windows.0);
}

#[test]
fn review_nested_names_do_not_inherit_root_module_exclusions() {
    let sources = Sources::new();
    let source = "mod rules; mod data; mod nested { mod text { fn decide() -> u8 { 1 } } }";
    sources.write("crates/dotaoss_core/src/lib.rs", source);
    let initial = sources.identity();
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        &source.replace("{ 1 }", "{ 2 }"),
    );
    assert_ne!(sources.identity(), initial);
}

#[test]
fn documentation_in_audited_rule_declaration_macros_is_not_a_rule() {
    for (path, source) in [
        (
            "crates/dotaoss_world/src/game/world.rs",
            "world_tables! { /// first\n pub struct World; state {} tables {} derived {} scratch {} }",
        ),
        (
            "crates/dotaoss_proto/src/match_rule.rs",
            "kind_set! { /// first\n SomeSet of SomeKind }",
        ),
    ] {
        assert_eq!(
            rules_source::canonical(path, source).unwrap().0,
            rules_source::canonical(path, &source.replace("first", "second"))
                .unwrap()
                .0
        );
    }
}

#[test]
fn review_io_errors_name_the_input_path() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/rules.rs",
        "const X: &str = include_str!(\"missing.txt\");",
    );
    let error = rules_source::identity(&sources.0).err().unwrap();
    assert!(error.contains("missing.txt"), "{error}");
}

impl Drop for Sources {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove this test's sources");
    }
}

#[test]
fn new_deleted_server_sources_and_included_map_data_change_the_identity() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        "mod rules; mod data; mod map;",
    );
    sources.write(
        "crates/dotaoss_core/src/map.rs",
        "const MAP: &[u8] = include_bytes!(\"../map.bin\");",
    );
    sources.write("crates/dotaoss_core/map.bin", "first map");
    assert!(
        rules_source::identity(&sources.0)
            .unwrap()
            .files
            .contains("crates/dotaoss_core/map.bin")
    );
    let initial = sources.identity();
    sources.write("crates/dotaoss_world/src/game/mod.rs", "mod new_system;");
    sources.write(
        "crates/dotaoss_world/src/game/new_system.rs",
        "const RULE: u8 = 1;",
    );
    assert_ne!(sources.identity(), initial);
    sources.write("crates/dotaoss_world/src/game/mod.rs", "");
    std::fs::remove_file(
        sources
            .0
            .join("crates/dotaoss_world/src/game/new_system.rs"),
    )
    .unwrap();
    assert_eq!(sources.identity(), initial);
    sources.write("crates/dotaoss_core/map.bin", "second map");
    assert_ne!(sources.identity(), initial);
}

#[test]
fn source_discovery_ignores_tests_and_unrelated_client_files() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_core/src/rules.rs", "const RULE: u8 = 1;");
    let initial = sources.identity();
    for path in [
        "crates/dotaoss_server/src/tests.rs",
        "crates/dotaoss_world/src/game/tests/new.rs",
        "crates/dotaoss_client/src/lib.rs",
    ] {
        sources.write(path, "not even Rust");
    }
    assert_eq!(sources.identity(), initial);
}

#[test]
fn escaping_or_dynamic_includes_are_refused_before_reading_them() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/rules.rs",
        "const X: &str = include_str!(\"../../../../outside\");",
    );
    assert_eq!(
        rules_source::identity(&sources.0).err().as_deref(),
        Some("crates/dotaoss_core/src/rules.rs: rule include escapes the repository")
    );
    sources.write(
        "crates/dotaoss_core/src/rules.rs",
        "const X: &str = include_str!(env!(\"SECRET\"));",
    );
    assert_eq!(
        rules_source::identity(&sources.0).err().as_deref(),
        Some(
            "crates/dotaoss_core/src/rules.rs: rule includes must name a literal repository-relative path"
        )
    );
}

#[cfg(unix)]
#[test]
fn symlinked_rule_inputs_are_refused() {
    let sources = Sources::new();
    sources.write("crates/dotaoss_world/src/game/mod.rs", "mod rules;");
    std::os::unix::fs::symlink(
        "/outside",
        sources.0.join("crates/dotaoss_world/src/game/rules.rs"),
    )
    .unwrap();
    assert_eq!(
        rules_source::identity(&sources.0).err().as_deref(),
        Some("crates/dotaoss_world/src/game/rules.rs: rule inputs must not be symlinks")
    );
}

#[test]
fn the_build_uses_the_same_identity_as_the_source_contract() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let identity = rules_source::identity(&root).unwrap();
    assert_eq!(identity.build_id, dotaoss_core::BUILD_ID);
    assert_eq!(
        dotaoss_proto::build_fingerprint(identity.build_id),
        dotaoss_core::BUILD_FINGERPRINT
    );
    assert_eq!(
        identity.generated["hero_zeus.rs"],
        include_str!(concat!(env!("OUT_DIR"), "/hero_zeus.rs"))
    );
}

#[test]
fn the_real_simulation_tree_has_no_raw_source_fallbacks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let identity = rules_source::identity(&root).unwrap();
    assert!(
        identity.raw_sources.is_empty(),
        "update the pinned parser before merging unsupported syntax: {:?}",
        identity.raw_sources
    );
}

#[test]
fn parse_fallbacks_are_observable_to_the_source_gate() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/rules.rs",
        "pub const VALUE: u8 = ;",
    );
    assert!(
        rules_source::identity(&sources.0)
            .unwrap()
            .raw_sources
            .contains("crates/dotaoss_core/src/rules.rs")
    );
}

#[test]
fn wire_view_impls_cannot_hide_new_simulation_helpers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    rules_source::validate_wire_view(&root).unwrap();
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_proto/src/view.rs",
        "struct ClockShift; impl ClockShift { fn decide() -> u8 { 1 } }",
    );
    assert!(
        rules_source::validate_wire_view(&sources.0)
            .unwrap_err()
            .contains("simulation helper")
    );
}

#[test]
fn compatibility_helpers_are_outside_the_simulation_graph() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        "mod rules; mod data; mod fingerprint; mod text;",
    );
    let path = "crates/dotaoss_core/src/fingerprint.rs";
    let source = "pub const BUILD_ID: [u8; 32] = include!(concat!(env!(\"OUT_DIR\"), \"/build_id.rs\")); fn decide() -> u8 { 1 }";
    sources.write(path, source);
    let initial = sources.identity();
    sources.write(path, &source.replace("{ 1 }", "{ 2 }"));
    assert_eq!(sources.identity(), initial);
}

#[test]
fn identical_sources_have_a_fixed_digest_independent_of_their_directory() {
    let first = Sources::new();
    let other = Sources::new();
    for sources in [&first, &other] {
        sources.write("crates/dotaoss_core/src/rules.rs", "const RULE: u8 = 1;");
    }
    assert_eq!(first.identity(), other.identity());
    assert_ne!(first.identity(), [0; 32]);
}

#[test]
fn banner_construction_policy_remains_in_the_rules_identity() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_core/src/lib.rs",
        "mod rules; mod data; mod banner;",
    );
    let policy = include_str!("../src/banner.rs");
    let changed = policy.replace(".with_spell_immune(true)", ".with_spell_immune(false)");
    assert_ne!(
        changed, policy,
        "the production construction policy is present"
    );
    sources.write("crates/dotaoss_core/src/banner.rs", policy);
    let initial = sources.identity();
    sources.write("crates/dotaoss_core/src/banner.rs", &changed);
    assert_ne!(
        sources.identity(),
        initial,
        "a Banner rule change must move its identity"
    );
}

#[test]
fn read_only_ability_projection_does_not_change_the_simulation_identity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let candidate = rules_source::identity(&root).expect("real simulation sources");
    let control = Sources::new();
    for path in &candidate.files {
        let destination = control.0.join(path);
        std::fs::create_dir_all(destination.parent().expect("source parent"))
            .expect("control directory");
        std::fs::copy(root.join(path), destination).expect("copy authoritative rule input");
    }
    let path = "crates/dotaoss_core/src/lib.rs";
    let library = std::fs::read_to_string(control.0.join(path)).expect("core declarations");
    let rules_only = library
        .lines()
        .filter(|line| {
            !matches!(
                line.trim(),
                "mod ability_read;" | "pub use ability_read::*;"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    control.write(path, &rules_only);
    let expected = control.identity();
    assert_eq!(
        candidate.build_id, expected,
        "read-only ability projections must not change simulation identity"
    );
    assert!(
        !candidate
            .modules
            .contains("crates/dotaoss_core/src/ability_read.rs")
    );
    assert!(
        !candidate
            .modules
            .contains("crates/dotaoss_core/src/tactics.rs"),
        "bot-heuristic tactics module must stay outside the simulation identity"
    );
    assert!(
        candidate
            .modules
            .contains("crates/dotaoss_core/src/roshan_data.rs"),
        "authoritative shared data remains in the rules graph"
    );
    control.write(
        "crates/dotaoss_core/src/tactics.rs",
        "pub const LINEAR_RADIUS_KEYS: &[&str] = &[\"changed\"];",
    );
    assert_eq!(
        control.identity(),
        expected,
        "editing core tactics heuristics must not move BUILD_ID"
    );
    control.write(
        "crates/dotaoss_bot_sdk/src/ability_read.rs",
        "fn read_only_projection() -> u8 { 1 }",
    );
    assert_eq!(
        control.identity(),
        expected,
        "bot projections are outside the rules graph"
    );
    control.write(
        "crates/dotaoss_bot_sdk/src/ability_read.rs",
        "fn read_only_projection() -> u8 { 2 }",
    );
    assert_eq!(
        control.identity(),
        expected,
        "changing a projection must not change rules"
    );
    let rule_path = "crates/dotaoss_core/src/rules.rs";
    let rules = std::fs::read_to_string(control.0.join(rule_path)).expect("actual rules");
    control.write(
        rule_path,
        &format!("{rules}\nconst RULE_VIEW_TEST_SENTINEL: u8 = 1;\n"),
    );
    assert_ne!(
        control.identity(),
        expected,
        "actual core rule declarations remain protected"
    );
}

#[test]
fn proto_deserialization_bounds_and_transport_codec_move_build_id() {
    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_proto/src/lib.rs",
        "mod ids; mod msg; mod identity;",
    );
    sources.write(
        "crates/dotaoss_proto/src/msg.rs",
        r#"pub struct Hello { #[serde(deserialize_with = "crate::bounded::string::<_, 64>")] pub name: String }"#,
    );
    sources.write(
        "crates/dotaoss_proto/src/identity.rs",
        "pub fn valid_version(s: &str) -> bool { s.len() <= 32 }",
    );
    sources.write(
        "crates/dotaoss_wire/src/unpack.rs",
        "const STEP: usize = 16 * 1024;",
    );
    let initial = sources.identity();

    sources.write(
        "crates/dotaoss_proto/src/msg.rs",
        r#"pub struct Hello { #[serde(deserialize_with = "crate::bounded::string::<_, 32>")] pub name: String }"#,
    );
    assert_ne!(
        sources.identity(),
        initial,
        "proto deserialize_with bounds must move BUILD_ID"
    );
    sources.write(
        "crates/dotaoss_proto/src/msg.rs",
        r#"pub struct Hello { #[serde(deserialize_with = "crate::bounded::string::<_, 64>")] pub name: String }"#,
    );
    assert_eq!(sources.identity(), initial);

    sources.write(
        "crates/dotaoss_proto/src/identity.rs",
        "pub fn valid_version(s: &str) -> bool { s.len() <= 16 }",
    );
    assert_ne!(
        sources.identity(),
        initial,
        "proto acceptance rules must move BUILD_ID"
    );
    sources.write(
        "crates/dotaoss_proto/src/identity.rs",
        "pub fn valid_version(s: &str) -> bool { s.len() <= 32 }",
    );
    assert_eq!(sources.identity(), initial);

    sources.write(
        "crates/dotaoss_wire/src/unpack.rs",
        "const STEP: usize = 8 * 1024;",
    );
    assert_ne!(
        sources.identity(),
        initial,
        "transport codec changes must move BUILD_ID"
    );
}

#[test]
fn included_binary_map_blobs_are_hashed_into_rules_identity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let identity = rules_source::identity(&root).unwrap();
    assert!(
        identity
            .files
            .contains("crates/dotaoss_core/src/map/dota_map.bin"),
        "dota_map.bin must be part of the rules identity"
    );
    assert!(
        identity
            .files
            .contains("crates/dotaoss_core/src/map/demo_map.bin"),
        "demo_map.bin must be part of the rules identity"
    );

    let sources = Sources::new();
    sources.write(
        "crates/dotaoss_world/src/game/mod.rs",
        "pub const BLOB: &[u8] = include_bytes!(\"map.bin\");",
    );
    std::fs::write(
        sources.0.join("crates/dotaoss_world/src/game/map.bin"),
        b"DMAP\x01\x00",
    )
    .unwrap();
    let before = sources.identity();
    std::fs::write(
        sources.0.join("crates/dotaoss_world/src/game/map.bin"),
        b"DMAP\x01\x01",
    )
    .unwrap();
    assert_ne!(
        sources.identity(),
        before,
        "changing a byte in an included binary map blob must change the rules identity"
    );
    assert_eq!(
        rules_source::hash_name("crates/dotaoss_world/src/game/world.rs"),
        "world/game/world.rs",
    );
    assert_eq!(
        rules_source::hash_name("crates/dotaoss_server/src/game_loop.rs"),
        "crates/dotaoss_server/src/game_loop.rs",
    );
}
