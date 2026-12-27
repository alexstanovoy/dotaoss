//! The units of Dota's the definitions stand for.

use dotaoss_proto::{Team, UnitTemplateId, Vec2};

use crate::{
    BARRACKS_MELEE, DEMO_ID, DOTA_ID, HEROES, NEUTRALS, Template, barracks_key, map_of, tower_def,
    tower_key, unit_template, unit_template_key,
};

#[test]
fn every_hero_is_the_unit_of_its_own_dota_key() {
    for hero in &HEROES {
        assert_eq!(hero.unit.template, Template::Unit(hero.key), "{}", hero.key);
        assert!(UnitTemplateId::of_key(hero.key).is_some(), "{}", hero.key);
    }
}

#[test]
fn every_neutral_is_the_unit_of_its_own_dota_key() {
    for neutral in &NEUTRALS {
        assert_eq!(
            neutral.def.template,
            Template::Unit(neutral.unit),
            "{}",
            neutral.unit
        );
        assert!(
            UnitTemplateId::of_key(neutral.unit).is_some(),
            "{}",
            neutral.unit
        );
    }
}

#[test]
fn a_template_id_names_the_key_it_was_found_by() {
    for hero in &HEROES {
        let id = UnitTemplateId::of_key(hero.key).expect("registered");
        assert_eq!(id.key(), Some(hero.key));
    }
    assert_eq!(UnitTemplateId::of_key("npc_dota_nothing_at_all"), None);
    assert_eq!(UnitTemplateId(u16::MAX).key(), None);
}

#[test]
fn a_sided_template_is_one_unit_for_each_side() {
    let key = |def: &crate::UnitDef, team| crate::template_key(def, team);
    assert_eq!(
        key(&crate::MELEE_CREEP, Team::Radiant),
        Some("npc_dota_creep_goodguys_melee")
    );
    assert_eq!(
        key(&crate::MELEE_CREEP, Team::Dire),
        Some("npc_dota_creep_badguys_melee")
    );
    assert_eq!(key(&crate::MELEE_CREEP, Team::Neutral), None);
}

#[test]
fn every_tower_and_barracks_of_both_maps_resolves_to_a_registered_unit() {
    for map_id in [DOTA_ID, DEMO_ID] {
        let map = map_of(map_id);
        for (team, towers, barracks) in [
            (Team::Radiant, map.radiant_towers, map.barracks[0]),
            (Team::Dire, map.dire_towers, map.barracks[1]),
        ] {
            for &(lane, tier, at) in towers {
                let def = tower_def(tier);
                assert_eq!(
                    unit_template_key(map, def, team, at),
                    tower_key(team, lane, tier),
                    "{map_id:?} {team:?} lane {lane} tier {tier}"
                );
                assert!(unit_template(map, def, team, at).is_some());
            }
            for &(lane, ranged, at) in barracks {
                let def = if ranged {
                    &crate::BARRACKS_RANGED
                } else {
                    &BARRACKS_MELEE
                };
                assert_eq!(
                    unit_template_key(map, def, team, at),
                    barracks_key(team, lane, ranged),
                    "{map_id:?} {team:?} lane {lane} ranged {ranged}"
                );
                assert!(unit_template(map, def, team, at).is_some());
            }
        }
    }
}

#[test]
fn a_tower_standing_where_the_map_has_none_has_no_template() {
    let map = map_of(DOTA_ID);
    let nowhere = Vec2::from_ints(1, 1);
    assert_eq!(
        unit_template(map, tower_def(1), Team::Radiant, nowhere),
        None
    );
}

/// The source files of the crates that write what a definition stands for, found from this crate's
/// directory without recursion: a directory stack with a depth bound.
fn definition_sources() -> Vec<std::path::PathBuf> {
    const MAX_DEPTH: usize = 8;
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    let mut pending: Vec<(std::path::PathBuf, usize)> = [
        "dotaoss_data",
        "dotaoss_core",
        "dotaoss_sim",
        "dotaoss_world",
        "dotaoss_server",
    ]
    .iter()
    .map(|name| (crates.join(name).join("src"), 0))
    .collect();
    let kits_dir = crates.join("kits");
    for entry in std::fs::read_dir(&kits_dir).expect("kits directory") {
        let path = entry.expect("kit directory entry").path();
        if path.is_dir() {
            let src = path.join("src");
            if src.is_dir() {
                pending.push((src, 0));
            }
        }
    }
    while let Some((dir, depth)) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("a source directory") {
            let path = entry.expect("a directory entry").path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if path.is_dir() && name != "tests" && depth < MAX_DEPTH {
                pending.push((path, depth + 1));
            } else if name.ends_with(".rs") && name != "tests.rs" {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The unit keys a source file writes as what a definition stands for: the keys inside a
/// `Template::Unit(..)`, a `Template::Sided(..)` or a `template: [..]` list, and the `key:` of
/// a row of the unit data, which a definition takes as its own.
fn unit_keys_written_in(source: &str, is_unit_data: bool) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut keys = Vec::new();
    let quoted = |text: &str| -> Vec<String> {
        text.split('"')
            .skip(1)
            .step_by(2)
            .filter(|word| word.starts_with("npc_dota_") || word.starts_with("ent_dota_"))
            .map(str::to_owned)
            .collect()
    };
    for (at, line) in lines.iter().enumerate() {
        let opens = ["Template::Unit(", "Template::Sided(", "template: ["]
            .iter()
            .find_map(|opening| line.find(opening).map(|from| from + opening.len()));
        if let Some(from) = opens {
            let window = lines[at..lines.len().min(at + 4)].join(" ");
            let start = window.find(&line[from..]).unwrap_or(0);
            let body = &window[start..];
            let end = body.find([')', ']']).unwrap_or(body.len());
            keys.extend(quoted(&body[..end]));
        }
        if is_unit_data
            && (line.trim_start().starts_with("key: ")
                || line.trim_start().starts_with("template: Some("))
        {
            keys.extend(quoted(line));
        }
    }
    keys
}

#[test]
fn every_unit_key_a_definition_names_is_in_the_registry() {
    let mut named = 0;
    for path in definition_sources() {
        let source = std::fs::read_to_string(&path).expect("a source file");
        let is_unit_data = path.ends_with("unit_data.rs");
        for key in unit_keys_written_in(&source, is_unit_data) {
            named += 1;
            assert!(
                UnitTemplateId::of_key(&key).is_some(),
                "{} names {key}, which the unit registry does not have",
                path.display()
            );
        }
    }
    assert!(
        named > 100,
        "the scan reads the definitions' keys, not {named}"
    );
}

#[test]
fn the_scan_for_written_unit_keys_reads_each_form_of_template() {
    let source = "template: crate::Template::Unit(\"npc_dota_a\"),\n\
                  template: Template::Sided(\n    \"npc_dota_b\",\n    \"npc_dota_c\",\n),\n\
                  template: [\"npc_dota_d\", \"npc_dota_e\"][level],\n\
                  name: \"npc_dota_not_a_template\",\n";
    assert_eq!(
        unit_keys_written_in(source, false),
        [
            "npc_dota_a",
            "npc_dota_b",
            "npc_dota_c",
            "npc_dota_d",
            "npc_dota_e"
        ]
    );
    assert_eq!(
        unit_keys_written_in("    key: \"npc_dota_f\",\n", true),
        ["npc_dota_f"]
    );
}

#[test]
fn book_of_the_dead_summons_use_the_appended_rank_three_templates() {
    assert_eq!(
        crate::NECRONOMICON_ARCHER.template,
        Template::Unit("npc_dota_necronomicon_archer_3")
    );
    assert_eq!(
        crate::NECRONOMICON_WARRIOR.template,
        Template::Unit("npc_dota_necronomicon_warrior_3")
    );
    assert_eq!(
        UnitTemplateId::of_key("npc_dota_necronomicon_archer_3"),
        Some(UnitTemplateId(327))
    );
    assert_eq!(
        UnitTemplateId::of_key("npc_dota_necronomicon_warrior_3"),
        Some(UnitTemplateId(328))
    );
    assert_eq!(
        UnitTemplateId::of_key("npc_dota_necronomicon_archer_1"),
        Some(UnitTemplateId(275))
    );
    assert_eq!(
        UnitTemplateId::of_key("npc_dota_necronomicon_warrior_1"),
        Some(UnitTemplateId(276))
    );
    assert_eq!(crate::NECRONOMICON_ARCHER.max_hp, 1300);
    assert_eq!(crate::NECRONOMICON_WARRIOR.max_hp, 1600);
    assert_eq!(
        (
            crate::NECRONOMICON_ARCHER.damage,
            crate::NECRONOMICON_ARCHER.damage_spread,
        ),
        (126, 10)
    );
    assert_eq!(
        (
            crate::NECRONOMICON_WARRIOR.damage,
            crate::NECRONOMICON_WARRIOR.damage_spread,
        ),
        (127, 15)
    );
}
