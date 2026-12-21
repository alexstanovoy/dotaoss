//! The crate's build refuses a registry that leaves a number out: a decoder takes every number below
//! the count of its space for a registered one.

#[allow(dead_code, reason = "the build script uses the rest")]
#[path = "../id_codegen.rs"]
mod id_codegen;

#[test]
fn a_registry_with_a_missing_number_does_not_build() {
    let build = |registry| id_codegen::parse(registry, "").map(|_| ());
    let dense = "hero 0 live npc_dota_hero_axe\nunit 1 live npc_dota_b\nunit 0 retired npc_dota_a";
    assert_eq!(build(dense), Ok(()));
    for (registry, missing) in [
        ("hero 1 live npc_dota_hero_axe", "hero 0"),
        ("unit 0 live npc_dota_a\nunit 2 live npc_dota_c", "unit 1"),
    ] {
        let refusal = format!("registry/ids.txt: {missing} is missing");
        assert_eq!(build(registry), Err(refusal), "{registry}");
    }
}
