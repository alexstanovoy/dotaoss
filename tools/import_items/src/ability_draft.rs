//! Generator for `crates/dotaoss_core/src/ability_draft_data.rs` directly from Dota 2 VPK
//! `AbilityDraftAbilities`, `AbilityDraftExtraAbilities`, `AbilityDraftUltShardAbility`,
//! `DependentOnAbility` (`IsGrantedByShard`/`IsGrantedByScepter`), and
//! `ad_special_bonus_gold_lvl{10,15,20,25}_{l,r}`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use heatel::keyvalues::Kv;

use crate::install::HeroSource;
use crate::registry;

/// Retired VPK parent keys that still carry stale `AbilityDraftExtraAbilities` blocks in 7029
/// but are not live registered abilities in DotaOSS. Every entry must be encountered during
/// import or the importer fails loudly so retired lists never go stale.
const RETIRED_AD_PARENT_KEYS: &[&str] = &["abyssal_underlord_dark_rift", "clinkz_bone_and_arrow"];

/// Ability Draft fallback talent gold ability keys by tier (`lvl 10 / 15 / 20 / 25`), checked
/// across both left (`_l`) and right (`_r`) variants.
const AD_GOLD_TALENT_KEYS: [(&str, &str); 4] = [
    (
        "ad_special_bonus_gold_lvl10_l",
        "ad_special_bonus_gold_lvl10_r",
    ),
    (
        "ad_special_bonus_gold_lvl15_l",
        "ad_special_bonus_gold_lvl15_r",
    ),
    (
        "ad_special_bonus_gold_lvl20_l",
        "ad_special_bonus_gold_lvl20_r",
    ),
    (
        "ad_special_bonus_gold_lvl25_l",
        "ad_special_bonus_gold_lvl25_r",
    ),
];

type GrantMap = BTreeMap<u16, Vec<(u16, String, String)>>;

fn record_grant(map: &mut GrantMap, parent: u16, child: u16, pkey: &str, ckey: &str) {
    let slot = map.entry(parent).or_default();
    if !slot.iter().any(|(id, _, _)| *id == child) {
        slot.push((child, pkey.to_owned(), ckey.to_owned()));
    }
}

/// Resolves one `AbilityDraftAbilities` VPK entry to its registered [`AbilityId`].
///
/// - Standard entries resolve directly in `ability_ids`.
/// - Comma-paired stance entries (e.g. Kez `"kez_echo_slash,kez_falcon_rush_ad"`) resolve to the
///   primary ability ID while validating that the paired secondary ability (stripping `_ad`) is
///   also registered.
/// - Standalone `*_ad` aliases (e.g. Invoker `"invoker_chaos_meteor_ad"`) resolve via their
///   registered base ability key.
fn resolve_draft_entry(
    hero_key: &str,
    entry: &str,
    ability_ids: &BTreeMap<String, u16>,
) -> Result<u16, String> {
    if let Some((primary, secondary)) = entry.split_once(',') {
        let primary = primary.trim();
        let secondary = secondary.trim();
        let secondary_base = secondary.strip_suffix("_ad").unwrap_or(secondary);
        if !ability_ids.contains_key(secondary_base) {
            return Err(format!(
                "ability_draft: unregistered paired secondary {secondary:?} in {hero_key}"
            ));
        }
        return ability_ids.get(primary).copied().ok_or_else(|| {
            format!("ability_draft: unregistered paired primary {primary:?} in {hero_key}")
        });
    }
    if let Some(&id) = ability_ids.get(entry) {
        return Ok(id);
    }
    if let Some(base) = entry.strip_suffix("_ad")
        && let Some(&id) = ability_ids.get(base)
    {
        return Ok(id);
    }
    Err(format!(
        "ability_draft: unregistered AbilityDraftAbilities entry {entry:?} in {hero_key}"
    ))
}

/// Generates `crates/dotaoss_core/src/ability_draft_data.rs` from `hero_source` and `ids.txt`.
pub fn table(hero_source: &HeroSource, registry_text: &str) -> Result<String, String> {
    let hero_ids: BTreeMap<String, u16> = registry::heroes(registry_text)?
        .into_iter()
        .filter(|entry| !entry.retired)
        .map(|entry| (entry.key, entry.id))
        .collect();
    let ability_ids: BTreeMap<String, u16> = registry::abilities(registry_text)?
        .into_iter()
        .filter(|entry| !entry.retired)
        .map(|entry| (entry.key, entry.id))
        .collect();

    let talent_gold = read_talent_gold(hero_source)?;

    let mut hero_pools: BTreeMap<u16, (String, Vec<u16>)> = BTreeMap::new();
    let mut scepter_grants: GrantMap = BTreeMap::new();
    let mut shard_grants: GrantMap = BTreeMap::new();
    let mut seen_retired: BTreeSet<&str> = BTreeSet::new();

    for hero_key in hero_source.keys() {
        let Some(&hero_id) = hero_ids.get(hero_key) else {
            return Err(format!("ability_draft: unregistered hero {hero_key:?}"));
        };
        let hero_block = hero_source
            .hero(hero_key)
            .ok_or_else(|| format!("ability_draft: missing hero block {hero_key:?}"))?;

        if let Some(entries) = hero_block.get("AbilityDraftAbilities").and_then(Kv::block) {
            let mut list = Vec::new();
            for (_, val) in entries {
                if let Kv::Text(text) = val {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        list.push(resolve_draft_entry(hero_key, trimmed, &ability_ids)?);
                    }
                }
            }
            hero_pools.insert(hero_id, (hero_key.to_owned(), list));
        }

        if let Some(defs) = hero_block.get("AbilityDefinitions").and_then(Kv::block) {
            for (ab_key, ab_block) in defs {
                if let Some(extra) = ab_block
                    .get("AbilityDraftExtraAbilities")
                    .and_then(Kv::block)
                {
                    let Some(&parent_id) = ability_ids.get(ab_key.as_str()) else {
                        if let Some(&retired) = RETIRED_AD_PARENT_KEYS
                            .iter()
                            .find(|&&k| k == ab_key.as_str())
                        {
                            seen_retired.insert(retired);
                            continue;
                        }
                        return Err(format!(
                            "ability_draft: unregistered parent {ab_key:?} in {hero_key}"
                        ));
                    };
                    for (child_key, kind_kv) in extra {
                        let Kv::Text(kind) = kind_kv else {
                            return Err(format!(
                                "ability_draft: non-text extra kind for {ab_key}.{child_key}"
                            ));
                        };
                        let Some(&child_id) = ability_ids.get(child_key.as_str()) else {
                            return Err(format!(
                                "ability_draft: unregistered child {child_key:?} on {ab_key}"
                            ));
                        };
                        match kind.trim() {
                            "scepter" => record_grant(
                                &mut scepter_grants,
                                parent_id,
                                child_id,
                                ab_key,
                                child_key,
                            ),
                            "shard" => record_grant(
                                &mut shard_grants,
                                parent_id,
                                child_id,
                                ab_key,
                                child_key,
                            ),
                            "" | "hidden" => {}
                            other => {
                                return Err(format!(
                                    "ability_draft: unknown extra kind {other:?} on {ab_key}.{child_key}"
                                ));
                            }
                        }
                    }
                }

                if let Some(child_key) = ab_block.nonempty("AbilityDraftUltShardAbility") {
                    let Some(&parent_id) = ability_ids.get(ab_key.as_str()) else {
                        return Err(format!(
                            "ability_draft: unregistered ult-shard parent {ab_key:?}"
                        ));
                    };
                    let Some(&child_id) = ability_ids.get(child_key) else {
                        return Err(format!(
                            "ability_draft: unregistered ult-shard child {child_key:?} on {ab_key}"
                        ));
                    };
                    record_grant(&mut shard_grants, parent_id, child_id, ab_key, child_key);
                }

                // Import explicit VPK `DependentOnAbility` + `IsGrantedByShard`/`IsGrantedByScepter`
                // sub-abilities (e.g. `dazzle_nothl_projection -> dazzle_through_the_realm`).
                // Fail loudly on unregistered parent or child just like `AbilityDraftExtraAbilities`.
                let granted_shard = ab_block.nonempty("IsGrantedByShard") == Some("1");
                let granted_scepter = ab_block.nonempty("IsGrantedByScepter") == Some("1");
                if (granted_shard || granted_scepter)
                    && let Some(parent_key) = ab_block.nonempty("DependentOnAbility")
                {
                    let Some(&parent_id) = ability_ids.get(parent_key) else {
                        if let Some(&retired) =
                            RETIRED_AD_PARENT_KEYS.iter().find(|&&k| k == parent_key)
                        {
                            seen_retired.insert(retired);
                            continue;
                        }
                        return Err(format!(
                            "ability_draft: unregistered DependentOnAbility parent {parent_key:?} on {ab_key} in {hero_key}"
                        ));
                    };
                    let Some(&child_id) = ability_ids.get(ab_key.as_str()) else {
                        return Err(format!(
                            "ability_draft: unregistered DependentOnAbility child {ab_key:?} (parent {parent_key:?}) in {hero_key}"
                        ));
                    };
                    if granted_shard {
                        record_grant(&mut shard_grants, parent_id, child_id, parent_key, ab_key);
                    }
                    if granted_scepter {
                        record_grant(&mut scepter_grants, parent_id, child_id, parent_key, ab_key);
                    }
                }
            }
        }
    }

    // Check RETIRED_AD_PARENT_KEYS for staleness only on full multi-hero imports (not 1-hero unit fixtures).
    if hero_pools.len() > 1 {
        for &retired in RETIRED_AD_PARENT_KEYS {
            if !seen_retired.contains(retired) {
                return Err(format!(
                    "ability_draft: RETIRED_AD_PARENT_KEYS entry {retired:?} no longer appears in VPK; remove it"
                ));
            }
        }
    }

    Ok(emit(
        &hero_source.build,
        talent_gold,
        &hero_pools,
        &scepter_grants,
        &shard_grants,
    ))
}

fn read_single_gold(hero_source: &HeroSource, key: &str) -> Result<i32, String> {
    let ab = hero_source
        .shared_ability(key)
        .ok_or_else(|| format!("npc_abilities.txt: missing {key}"))?;
    let raw = ab
        .get("AbilityValues")
        .and_then(|vals| vals.get("value"))
        .and_then(|val| match val {
            Kv::Text(t) => Some(t.as_str()),
            Kv::Block(_) => val.nonempty("value"),
        })
        .ok_or_else(|| format!("npc_abilities.txt: {key} missing AbilityValues.value"))?;
    raw.trim()
        .parse::<i32>()
        .map_err(|_| format!("npc_abilities.txt: invalid {key} gold {raw:?}"))
}

fn read_talent_gold(hero_source: &HeroSource) -> Result<[i32; 4], String> {
    let mut out = [0i32; 4];
    for (idx, &(left, right)) in AD_GOLD_TALENT_KEYS.iter().enumerate() {
        let l = read_single_gold(hero_source, left)?;
        let r = read_single_gold(hero_source, right)?;
        if l != r {
            return Err(format!(
                "npc_abilities.txt: AD talent gold mismatch {left}={l} vs {right}={r}"
            ));
        }
        out[idx] = l;
    }
    Ok(out)
}

fn emit_pairs(out: &mut String, doc: &str, name: &str, grants: &GrantMap) {
    let _ = writeln!(
        out,
        "\n/// {doc}\npub const {name}: &[(AbilityId, AbilityId)] = &["
    );
    for (&parent, children) in grants {
        for (child, pkey, ckey) in children {
            let _ = writeln!(out, "    (A({parent}), A({child})), // {pkey} -> {ckey}");
        }
    }
    out.push_str("];\n");
}

fn emit(
    build: &str,
    talent_gold: [i32; 4],
    hero_pools: &BTreeMap<u16, (String, Vec<u16>)>,
    scepter_grants: &GrantMap,
    shard_grants: &GrantMap,
) -> String {
    let mut out = format!(
        "//! Generated by `tools/import_items` from the installed Dota scripts.\n\
         //! Internal keys, IDs, and Ability Draft metadata only. Run the importer to update.\n\
         //! Read from {build}.\n\
         \n\
         use dotaoss_proto::{{AbilityId as A, AbilityId, HeroId as H, HeroId}};\n\
         \n\
         /// Dota Ability Draft gold fallback awarded when learning a hero talent whose\n\
         /// corresponding ability is not owned (`ad_special_bonus_gold_lvl{{10,15,20,25}}_{{l,r}}`).\n\
         pub const AD_TALENT_GOLD: [i32; 4] = {talent_gold:?};\n"
    );
    emit_pairs(
        &mut out,
        "VPK `AbilityDraftExtraAbilities` `\"scepter\"` (and `DependentOnAbility` + `IsGrantedByScepter`) mappings.",
        "VPK_SCEPTER_GRANTS",
        scepter_grants,
    );
    emit_pairs(
        &mut out,
        "VPK `AbilityDraftExtraAbilities` `\"shard\"`, `AbilityDraftUltShardAbility`, and `DependentOnAbility` + `IsGrantedByShard` mappings.",
        "VPK_SHARD_GRANTS",
        shard_grants,
    );
    out.push_str(
        "\n/// Resolved VPK `AbilityDraftAbilities` per registered hero, sorted by [`HeroId`].\n\
         #[rustfmt::skip]\n\
         pub const VPK_HERO_DRAFT_ABILITIES: &[(HeroId, &[AbilityId])] = &[\n",
    );
    for (&hero_id, (hero_key, list)) in hero_pools {
        let _ = write!(out, "    (H({hero_id}), &[");
        for (i, id) in list.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "A({id})");
        }
        let _ = writeln!(out, "]), // {hero_key}");
    }
    out.push_str("];\n");
    out
}

/// Output path for `ability_draft_data.rs`.
pub fn output_path(repo: &Path) -> std::path::PathBuf {
    repo.join("crates/dotaoss_core/src/ability_draft_data.rs")
}

#[cfg(test)]
mod tests {
    use crate::install::HeroSource;

    #[test]
    fn imports_resolved_pools_kez_pairs_dependent_shard_and_ad_gold() {
        let base = r#""DOTAHeroes" { "npc_dota_hero_base" {} }"#;
        let hero = r#""DOTAHeroes" {
            "npc_dota_hero_hoodwink" {
                "AbilityDraftAbilities" {
                    "Ability1" "hoodwink_acorn_shot"
                    "Ability2" "hoodwink_bushwhack"
                    "Ability3" "hoodwink_scurry,hoodwink_decoy_ad"
                    "Ability4" "hoodwink_sharpshooter"
                }
                "AbilityDefinitions" {
                    "hoodwink_sharpshooter" {
                        "AbilityDraftExtraAbilities" {
                            "hoodwink_decoy" "scepter"
                            "hoodwink_hunters_boomerang" "shard"
                        }
                        "AbilityDraftUltShardAbility" "hoodwink_hunters_boomerang"
                    }
                    "hoodwink_dep_shard" {
                        "DependentOnAbility" "hoodwink_acorn_shot"
                        "IsGrantedByShard" "1"
                    }
                }
            }
        }"#;
        let abilities = r#""DOTAAbilities" {
            "ad_special_bonus_gold_lvl10_l" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl10_r" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl15_l" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl15_r" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl20_l" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl20_r" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl25_l" { "AbilityValues" { "value" { "value" "1250" } } }
            "ad_special_bonus_gold_lvl25_r" { "AbilityValues" { "value" { "value" "1250" } } }
        }"#;
        let source = HeroSource::new(
            "client 7029 (Dec 11 2026)".into(),
            base,
            &[("npc_dota_hero_hoodwink", hero)],
            abilities,
        )
        .expect("source");
        let reg = "\
hero 72 live npc_dota_hero_hoodwink
ability 477 live hoodwink_acorn_shot
ability 478 live hoodwink_bushwhack
ability 479 live hoodwink_scurry
ability 480 live hoodwink_sharpshooter
ability 481 live hoodwink_decoy
ability 482 live hoodwink_hunters_boomerang
ability 483 live hoodwink_dep_shard
";
        let out = super::table(&source, reg).expect("table");
        assert!(out.contains("AD_TALENT_GOLD: [i32; 4] = [250, 500, 750, 1250];"));
        assert!(out.contains("(A(480), A(481))"));
        assert!(out.contains("(A(480), A(482))"));
        assert!(out.contains("(A(477), A(483))"));
        assert!(out.contains("(H(72), &[A(477), A(478), A(479), A(480)]),"));
    }

    #[test]
    fn rejects_unregistered_dependent_on_ability_grant() {
        let base = r#""DOTAHeroes" { "npc_dota_hero_base" {} }"#;
        let hero = r#""DOTAHeroes" {
            "npc_dota_hero_hoodwink" {
                "AbilityDraftAbilities" {}
                "AbilityDefinitions" {
                    "hoodwink_unknown_child" {
                        "DependentOnAbility" "hoodwink_acorn_shot"
                        "IsGrantedByShard" "1"
                    }
                }
            }
        }"#;
        let abilities = r#""DOTAAbilities" {
            "ad_special_bonus_gold_lvl10_l" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl10_r" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl15_l" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl15_r" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl20_l" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl20_r" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl25_l" { "AbilityValues" { "value" { "value" "1250" } } }
            "ad_special_bonus_gold_lvl25_r" { "AbilityValues" { "value" { "value" "1250" } } }
        }"#;
        let source = HeroSource::new(
            "client 7029 (Dec 11 2026)".into(),
            base,
            &[("npc_dota_hero_hoodwink", hero)],
            abilities,
        )
        .expect("source");
        let reg = "\
hero 72 live npc_dota_hero_hoodwink
ability 477 live hoodwink_acorn_shot
";
        let err = super::table(&source, reg).expect_err("must reject unregistered child");
        assert!(
            err.contains("unregistered DependentOnAbility child"),
            "{err}"
        );
    }

    #[test]
    fn rejects_unregistered_dependent_on_ability_parent() {
        let base = r#""DOTAHeroes" { "npc_dota_hero_base" {} }"#;
        let hero = r#""DOTAHeroes" {
            "npc_dota_hero_hoodwink" {
                "AbilityDraftAbilities" {}
                "AbilityDefinitions" {
                    "hoodwink_dep_shard" {
                        "DependentOnAbility" "hoodwink_unknown_parent"
                        "IsGrantedByShard" "1"
                    }
                }
            }
        }"#;
        let abilities = r#""DOTAAbilities" {
            "ad_special_bonus_gold_lvl10_l" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl10_r" { "AbilityValues" { "value" { "value" "250" } } }
            "ad_special_bonus_gold_lvl15_l" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl15_r" { "AbilityValues" { "value" { "value" "500" } } }
            "ad_special_bonus_gold_lvl20_l" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl20_r" { "AbilityValues" { "value" { "value" "750" } } }
            "ad_special_bonus_gold_lvl25_l" { "AbilityValues" { "value" { "value" "1250" } } }
            "ad_special_bonus_gold_lvl25_r" { "AbilityValues" { "value" { "value" "1250" } } }
        }"#;
        let source = HeroSource::new(
            "client 7029 (Dec 11 2026)".into(),
            base,
            &[("npc_dota_hero_hoodwink", hero)],
            abilities,
        )
        .expect("source");
        let reg = "\
hero 72 live npc_dota_hero_hoodwink
ability 483 live hoodwink_dep_shard
";
        let err = super::table(&source, reg).expect_err("must reject unregistered parent");
        assert!(
            err.contains("unregistered DependentOnAbility parent"),
            "{err}"
        );
    }
}
