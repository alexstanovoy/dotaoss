//! Reads `scripts/nav_hulls.vdata_c` from the installed Dota 2 VPK via `heatel` and maps
//! `DOTA_HULL_SIZE_*` names to `(collision, bound)` constant expressions.
//!
//! In Dota 7.42a (build 7029), `scripts/nav_hulls.vdata_c` contains only
//! `{ generic_data_type: "CNavHullVData" }` (empty Source 2 stub); `DOTA_HULL_SIZE_*` radii are
//! engine-side values verified live via `GetPaddedCollisionRadius()` / `GetHullRadius()`.
//! Reading `scripts/nav_hulls.vdata_c` on every import guarantees that if a future patch populates
//! hull definitions in VPK, the importer immediately detects and surfaces them.

use std::collections::BTreeMap;

use heatel::Resource;
use heatel::kv3::Value;

use crate::install::MainPackage;

/// Parsed hull radii from `scripts/nav_hulls.vdata_c` (empty in build 7029).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavHulls {
    pub entries: BTreeMap<String, i32>,
}

/// Loads and validates `scripts/nav_hulls.vdata_c` from `package`.
pub fn load(package: &MainPackage) -> Result<NavHulls, String> {
    let bytes = package.bytes("scripts/nav_hulls.vdata_c")?;
    let resource =
        Resource::parse(&bytes).map_err(|e| format!("scripts/nav_hulls.vdata_c: {e}"))?;
    let root = resource
        .data()
        .ok_or("scripts/nav_hulls.vdata_c: missing DATA block")?
        .map_err(|e| format!("scripts/nav_hulls.vdata_c: {e}"))?;
    parse_value(&root)
}

fn parse_value(root: &Value) -> Result<NavHulls, String> {
    let Some(obj) = root.unflagged().as_object() else {
        return Err("scripts/nav_hulls.vdata_c: root is not a KV3 object".into());
    };
    let mut entries = BTreeMap::new();
    for (key, val) in obj.iter() {
        if key == "generic_data_type" {
            continue;
        }
        let Some(sub) = val.unflagged().as_object() else {
            return Err(format!(
                "scripts/nav_hulls.vdata_c: unexpected non-object entry {key:?}"
            ));
        };
        let Some(radius) = sub
            .get("m_flRadius")
            .and_then(|v| v.unflagged().finite_f64())
        else {
            return Err(format!(
                "scripts/nav_hulls.vdata_c: entry {key:?} lacks numeric m_flRadius"
            ));
        };
        entries.insert(key.to_owned(), radius.round() as i32);
    }
    Ok(NavHulls { entries })
}

/// Maps a VPK `BoundsHullName` value to `(collision_expr, bound_expr)` in `dotaoss_core`.
///
/// If `nav_hulls` is populated by a future Dota patch, fails loudly so the importer switches to
/// emitting VPK hull entries directly rather than silently ignoring them.
pub fn hull_expr(
    key: &str,
    hull_name: &str,
    nav_hulls: &NavHulls,
) -> Result<(&'static str, &'static str), String> {
    if !nav_hulls.entries.is_empty() {
        return Err(format!(
            "scripts/nav_hulls.vdata_c now defines {} hull(s) ({:?}); update nav_hulls::hull_expr \
             to consume them directly",
            nav_hulls.entries.len(),
            nav_hulls.entries.keys().collect::<Vec<_>>()
        ));
    }
    match hull_name {
        "DOTA_HULL_SIZE_SMALLEST" => Ok((
            "crate::engine_constants::HULL_SMALLEST.0",
            "crate::engine_constants::HULL_SMALLEST.1",
        )),
        "DOTA_HULL_SIZE_SMALL" => Ok((
            "crate::engine_constants::HULL_SMALL.0",
            "crate::engine_constants::HULL_SMALL.1",
        )),
        "DOTA_HULL_SIZE_REGULAR" => Ok((
            "crate::engine_constants::HULL_REGULAR.0",
            "crate::engine_constants::HULL_REGULAR.1",
        )),
        "DOTA_HULL_SIZE_SIEGE" => Ok((
            "crate::engine_constants::HULL_SIEGE.0",
            "crate::engine_constants::HULL_SIEGE.1",
        )),
        "DOTA_HULL_SIZE_HERO" => Ok((
            "crate::engine_constants::HULL_HERO.0",
            "crate::engine_constants::HULL_HERO.1",
        )),
        "DOTA_HULL_SIZE_HUGE" => Ok((
            "crate::engine_constants::HULL_HUGE.0",
            "crate::engine_constants::HULL_HUGE.1",
        )),
        "DOTA_HULL_SIZE_FILLER" => Ok((
            "crate::engine_constants::HULL_FILLER.0",
            "crate::engine_constants::HULL_FILLER.1",
        )),
        "DOTA_HULL_SIZE_TOWER" => Ok((
            "crate::engine_constants::HULL_TOWER.0",
            "crate::engine_constants::HULL_TOWER.1",
        )),
        "DOTA_HULL_SIZE_BARRACKS" => Ok((
            "crate::engine_constants::HULL_BARRACKS.0",
            "crate::engine_constants::HULL_BARRACKS.1",
        )),
        other => Err(format!("{key}: unknown BoundsHullName {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_expr_maps_smallest_and_huge_distinctly() {
        let empty = NavHulls::default();
        assert_eq!(
            hull_expr("u", "DOTA_HULL_SIZE_SMALLEST", &empty),
            Ok((
                "crate::engine_constants::HULL_SMALLEST.0",
                "crate::engine_constants::HULL_SMALLEST.1"
            ))
        );
        assert_eq!(
            hull_expr("u", "DOTA_HULL_SIZE_HUGE", &empty),
            Ok((
                "crate::engine_constants::HULL_HUGE.0",
                "crate::engine_constants::HULL_HUGE.1"
            ))
        );
        assert!(hull_expr("u", "DOTA_HULL_SIZE_BOGUS", &empty).is_err());
    }

    #[test]
    fn populated_nav_hulls_vdata_triggers_loud_error() {
        let mut populated = NavHulls::default();
        populated.entries.insert("DOTA_HULL_SIZE_HUGE".into(), 80);
        let err = hull_expr("u", "DOTA_HULL_SIZE_HUGE", &populated).expect_err("must fail");
        assert!(
            err.contains("scripts/nav_hulls.vdata_c now defines"),
            "{err}"
        );
    }

    #[test]
    #[ignore = "reads scripts/nav_hulls.vdata_c from the configured install"]
    fn installed_nav_hulls_vdata_parses_cleanly() {
        let pkg = MainPackage::open(crate::pinned_install().as_deref()).expect("open vpk");
        let hulls = load(&pkg).expect("parse nav_hulls.vdata_c");
        assert!(
            hulls.entries.is_empty(),
            "7029 nav_hulls.vdata_c is expected to be empty stub; got {:?}",
            hulls.entries
        );
    }
}
