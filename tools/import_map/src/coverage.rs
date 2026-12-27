//! Fail-closed entity-class coverage policy for `.vmap` packages read by `tools/import_map`.
//!
//! Every entity in `dota.vpk` and `hero_demo_main.vpk` is admitted by [`admit`] against
//! [`POLICY`]. Any unknown `.vmap` classname fails closed so new map objectives or volumes
//! introduced by a Dota patch are never silently ignored.

use std::collections::BTreeMap;
use std::fmt::Write;

use heatel::kv3::Value;

use crate::entity::Entity;

/// Why a `.vmap` entity class is left out of generated map tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Visual, audio, lighting, camera, skybox, or client-only prop/particle entity with no simulation effect.
    Presentation,
    /// Handled by another data source (terrain/gridnav, world physics, VPK rules, or other map entities).
    ModelledElsewhere,
    /// Unused Source 2 / Hammer authoring glue or legacy spawn marker with no live 7.42a simulation role.
    Retired,
}

/// What `import_map` does with an entity class found in a `.vmap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Imported into `crates/dotaoss_data/src/map_data.rs` or `crates/dotaoss_data/src/map/*.bin`.
    Read,
    /// Audited and intentionally left out.
    LeftOut(Reason),
}

/// Coverage policy over `.vmap` entity classes.
pub struct Policy {
    pub classes: &'static [(&'static str, Fate)],
}

/// Authoritative fail-closed entity-class policy for Dota 7.42a (`dota.vpk` and `hero_demo_main.vpk`).
pub const POLICY: Policy = Policy {
    classes: &[
        ("ambient_creatures", Fate::LeftOut(Reason::Presentation)),
        ("ambient_generic", Fate::LeftOut(Reason::Presentation)),
        ("dota_item_rune_spawner_bounty", Fate::Read),
        ("dota_item_rune_spawner_powerup", Fate::Read),
        ("dota_minimap_boundary", Fate::LeftOut(Reason::Presentation)),
        ("dota_movespeed_modifier_path", Fate::Read),
        (
            "dota_reflection_skybox",
            Fate::LeftOut(Reason::Presentation),
        ),
        (
            "dota_world_particle_system",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("ent_dota_fountain", Fate::Read),
        ("ent_dota_game_events", Fate::LeftOut(Reason::Presentation)),
        ("ent_dota_halloffame", Fate::LeftOut(Reason::Presentation)),
        ("ent_dota_lightinfo", Fate::LeftOut(Reason::Presentation)),
        (
            "ent_dota_neutral_item_stash",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("ent_dota_shop", Fate::Read),
        ("ent_dota_tree", Fate::Read),
        ("ent_fow_blocker_node", Fate::Read),
        ("ent_fow_revealer", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("env_deferred_light", Fate::LeftOut(Reason::Presentation)),
        (
            "env_deferred_light_client_only",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("env_fog_controller", Fate::LeftOut(Reason::Presentation)),
        ("env_global_light", Fate::LeftOut(Reason::Presentation)),
        ("env_soundscape", Fate::LeftOut(Reason::Presentation)),
        (
            "env_tonemap_controller",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("filter_activator_model", Fate::LeftOut(Reason::Retired)),
        ("game_ragdoll_manager", Fate::LeftOut(Reason::Presentation)),
        ("info_courier_spawn_dire", Fate::Read),
        ("info_courier_spawn_dire_1", Fate::Read),
        ("info_courier_spawn_dire_2", Fate::Read),
        ("info_courier_spawn_dire_3", Fate::Read),
        ("info_courier_spawn_dire_4", Fate::Read),
        ("info_courier_spawn_dire_5", Fate::Read),
        ("info_courier_spawn_radiant", Fate::Read),
        ("info_courier_spawn_radiant_1", Fate::Read),
        ("info_courier_spawn_radiant_2", Fate::Read),
        ("info_courier_spawn_radiant_3", Fate::Read),
        ("info_courier_spawn_radiant_4", Fate::Read),
        ("info_courier_spawn_radiant_5", Fate::Read),
        ("info_particle_system", Fate::LeftOut(Reason::Presentation)),
        ("info_player_start", Fate::LeftOut(Reason::Retired)),
        ("info_player_start_badguys", Fate::Read),
        ("info_player_start_dota", Fate::Read),
        ("info_player_start_goodguys", Fate::Read),
        ("info_target", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("info_world_layer", Fate::LeftOut(Reason::Presentation)),
        ("logic_auto", Fate::LeftOut(Reason::Retired)),
        ("logic_relay", Fate::LeftOut(Reason::Retired)),
        ("npc_dota_barracks", Fate::Read),
        ("npc_dota_base_blocker", Fate::Read),
        ("npc_dota_building", Fate::Read),
        ("npc_dota_fort", Fate::Read),
        ("npc_dota_lantern", Fate::Read),
        ("npc_dota_lotus_pool", Fate::Read),
        (
            "npc_dota_miniboss_spawner",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("npc_dota_neutral_spawner", Fate::Read),
        (
            "npc_dota_roshan_spawner",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("npc_dota_spawner_bad_bot", Fate::Read),
        ("npc_dota_spawner_bad_mid", Fate::Read),
        ("npc_dota_spawner_bad_top", Fate::Read),
        ("npc_dota_spawner_good_bot", Fate::Read),
        ("npc_dota_spawner_good_mid", Fate::Read),
        ("npc_dota_spawner_good_top", Fate::Read),
        ("npc_dota_tower", Fate::Read),
        ("npc_dota_unit_twin_gate", Fate::Read),
        ("npc_dota_watch_tower", Fate::Read),
        ("npc_dota_xp_fountain", Fate::Read),
        ("path_corner", Fate::Read),
        ("point_prefab", Fate::LeftOut(Reason::Retired)),
        ("prop_dynamic", Fate::LeftOut(Reason::Presentation)),
        (
            "prop_dynamic_client_fadeout",
            Fate::LeftOut(Reason::Presentation),
        ),
        (
            "prop_dynamic_clientside",
            Fate::LeftOut(Reason::Presentation),
        ),
        ("trigger_boss_attackable", Fate::Read),
        ("trigger_multiple", Fate::Read),
        ("trigger_no_wards", Fate::Read),
        (
            "trigger_roshan_obstruction",
            Fate::LeftOut(Reason::ModelledElsewhere),
        ),
        ("trigger_shop", Fate::Read),
        ("water_lod_control", Fate::LeftOut(Reason::Presentation)),
        ("world_bounds", Fate::LeftOut(Reason::ModelledElsewhere)),
        ("worldspawn", Fate::Read),
    ],
};

/// Format a [`Fate`] for `tools/import_map/coverage.tsv`.
pub fn fate_name(fate: Fate) -> &'static str {
    match fate {
        Fate::Read => "read",
        Fate::LeftOut(Reason::Presentation) => "left_out:presentation",
        Fate::LeftOut(Reason::ModelledElsewhere) => "left_out:modelled_elsewhere",
        Fate::LeftOut(Reason::Retired) => "left_out:retired",
    }
}

/// Admit a single entity's `classname` under `policy`, failing closed on unknown classes.
pub fn admit(policy: &Policy, map: &str, classname: &str) -> Result<Fate, String> {
    policy
        .classes
        .iter()
        .find(|&&(known, _)| known == classname)
        .map(|&(_, fate)| fate)
        .ok_or_else(|| format!("{map}: unknown .vmap entity classname {classname:?}"))
}

/// `(map_name, classname)` mapped to `(fate, entity_count)`.
pub type ClassCounts = BTreeMap<(String, String), (Fate, usize)>;

/// Count every entity class across `maps` (`(map_name, entities)`) and admit each through `policy`.
pub fn audit_maps(policy: &Policy, maps: &[(&str, &[Value])]) -> Result<ClassCounts, String> {
    let mut counts: ClassCounts = BTreeMap::new();
    for &(map_name, entities) in maps {
        for raw in entities {
            let class = Entity(raw).class();
            let fate = admit(policy, map_name, class)?;
            counts
                .entry((map_name.to_owned(), class.to_owned()))
                .and_modify(|(_, n)| *n += 1)
                .or_insert((fate, 1));
        }
    }
    Ok(counts)
}

/// Render `tools/import_map/coverage.tsv` with the build provenance line.
pub fn manifest(build_line: &str, counts: &ClassCounts) -> String {
    let mut out = format!(
        "# What becomes of every entity class present in the Dota and hero demo .vmap packages:\n\
         # map, classname, fate, and entity count. Every entity class must be admitted by\n\
         # tools/import_map/src/coverage.rs (fail-closed; zero silently skipped classes).\n\
         # Generated by tools/import_map; do not edit, run the tool.\n\
         {build_line}\n"
    );
    for ((map, class), &(fate, count)) in counts {
        let _ = writeln!(out, "{map}\t{class}\t{}\t{count}", fate_name(fate));
    }
    out
}

/// Verify a committed `coverage.tsv` matches `policy`: every row valid with positive count,
/// every policy class seen at least once across the committed maps (no dead policy entries).
#[cfg(test)]
pub fn manifest_errors(text: &str, policy: &Policy) -> Vec<String> {
    let mut errors = Vec::new();
    let policy_map: BTreeMap<&str, Fate> = policy.classes.iter().copied().collect();
    if policy_map.len() != policy.classes.len() {
        errors.push("duplicate classname in import_map coverage POLICY".to_owned());
    }
    let mut seen_classes: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut seen_rows: std::collections::BTreeSet<(String, String)> =
        std::collections::BTreeSet::new();
    for line in text.lines() {
        if line.starts_with('#') || line.starts_with("//!") || line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let [map, class, fate, count] = parts[..] else {
            errors.push(format!("malformed row {line:?}"));
            continue;
        };
        if !count.parse::<u64>().is_ok_and(|n| n > 0) {
            errors.push(format!("{map} {class}: {count:?} is not a positive count"));
        }
        if !seen_rows.insert((map.to_owned(), class.to_owned())) {
            errors.push(format!("{map} {class}: duplicate row"));
        }
        match policy_map.get(class) {
            None => errors.push(format!("{map} {class}: not in POLICY")),
            Some(&expected) if fate_name(expected) != fate => errors.push(format!(
                "{map} {class}: manifest says {fate}, policy says {}",
                fate_name(expected)
            )),
            Some(_) => {
                seen_classes.insert(class.to_owned());
            }
        }
    }
    for &(class, _) in policy.classes {
        if !seen_classes.contains(class) {
            errors.push(format!("{class}: dead policy entry (seen in 0 map rows)"));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_coverage_manifest_matches_policy_with_positive_counts() {
        let path = crate::coverage_path();
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let errors = manifest_errors(&text, &POLICY);
        assert!(
            errors.is_empty(),
            "{path:?} does not match import_map coverage POLICY:\n{}",
            errors.join("\n")
        );
    }

    #[test]
    fn unknown_vmap_entity_class_fails_closed() {
        let mut fields = heatel::kv3::Object::new();
        fields.push(
            "classname".to_owned(),
            Value::String("npc_dota_mystery_objective".to_owned()),
        );
        let unknown = vec![Value::Object(fields)];
        let err = audit_maps(&POLICY, &[("dota", &unknown)])
            .expect_err("unknown .vmap entity class must fail closed");
        assert!(err.contains("npc_dota_mystery_objective"), "{err}");
    }

    #[test]
    fn manifest_errors_catches_drift_dead_policy_and_zero_counts() {
        const SAMPLE: Policy = Policy {
            classes: &[
                ("ent_dota_tree", Fate::Read),
                ("ambient_creatures", Fate::LeftOut(Reason::Presentation)),
            ],
        };
        let valid =
            "dota\tent_dota_tree\tread\t10\ndota\tambient_creatures\tleft_out:presentation\t3\n";
        assert!(manifest_errors(valid, &SAMPLE).is_empty());

        let broken = "dota\tent_dota_tree\tread\t0\ndota\tunknown_cls\tread\t2\n";
        let errs = manifest_errors(broken, &SAMPLE);
        assert!(
            errs.iter().any(|e| e.contains("not a positive count")),
            "{errs:?}"
        );
        assert!(errs.iter().any(|e| e.contains("not in POLICY")), "{errs:?}");
        assert!(
            errs.iter().any(|e| e.contains("dead policy entry")),
            "{errs:?}"
        );
    }
}
