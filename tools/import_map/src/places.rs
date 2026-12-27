//! Every landmark of the map: `crates/dotaoss_core/src/map_data.rs`.

use std::fmt::Write;

use heatel::kv3::Value;
use heatel::physics::Physics;

use crate::entity::{Entity, named, of_class};
use crate::frame::{MAP_SIZE, whole};
use crate::install::{Map, int};

/// Most hulls, parts and corners the volumes of one map may have.
const MAX_HULLS: usize = 256;
const MAX_CORNERS: usize = 65_536;

/// How far a secret shop's keeper may stand from its volume's origin.
const SHOP_KEEPER_REACH: f64 = 1000.0;

const LANES: [(&str, &str); 3] = [
    ("mid", "LANE_MID"),
    ("top", "LANE_TOP"),
    ("bot", "LANE_BOT"),
];
const SIDES: [(&str, &str, &str); 2] =
    [("goodguys", "good", "RADIANT"), ("badguys", "bad", "DIRE")];

/// The source of the generated landmark table: the Dota map's, then the hero demo map's.
pub fn table(map: &Map, demo: &Map) -> Result<String, String> {
    let mut out = crate::emit::header(
        "Every landmark of the Dota map and of the hero demo map, as the map packages' entities place \
         them, in DotaOSS's frame (Dota's shifted by half the map). Each cites the entity it comes from \
         by its map editor id.",
        &format!("{}/{}", map.fingerprint, demo.fingerprint),
        &map.build,
    );
    out.push_str(
        "\nuse dotaoss_proto::{Angle, Team, Vec2};\n\nuse crate::map_types::raw_blocker as blocker;\nuse \
         crate::map_types::shop_point as point;\nuse crate::map_types::twin_gate;\nuse \
         crate::map_types::{LANE_BOT, LANE_MID, LANE_TOP};\nuse crate::map_types::{camp, spawn_box};\nuse \
         crate::{BuildingPose, CampDef, CampKind, CourierSpots, HeroStart, OutpostDef, PitZone, RawBaseBlocker, \
         RuneSpot, RuneSpotKind, ShopZone, StreamNode, TwinGateDef};\n",
    );
    out.push_str(&format!(
        "\n/// The SHA-256 of the Dota map package every table of the Dota map was read from: the map a\n\
         /// recording made with this build plays on.\npub const DOTA_MAP_PACKAGE: &str = \"{}\";\n",
        map.fingerprint
    ));
    let e = &map.entities;
    let mut volumes = 0;
    bases(&mut out, e)?;
    lanes(&mut out, e)?;
    camps(&mut out, map, &mut volumes)?;
    objectives(&mut out, e)?;
    zones(&mut out, map, &mut volumes)?;
    movespeed_paths(&mut out, e)?;
    home_shops(&mut out, map, &mut volumes, "DOTA_HOME_SHOPS")?;
    couriers_stand_in_a_home_shop(map, &mut volumes)?;
    hero_demo(&mut out, demo)?;
    hero_starts(&mut out, &demo.entities, "DEMO_")?;
    Ok(out)
}

/// Where each side's couriers stand up and rise again, as the game looks them up: the courier
/// spawn numbered by the player's slot in the side (`info_courier_spawn_<side>_<n>`, 1 to 5), else
/// the side's own (`info_courier_spawn_<side>`), with map-authored spawn angles.
fn courier_spots(out: &mut String, e: &[Value], prefix: &str) -> Result<(), String> {
    let yaw_brads = |yaw: f64| (whole(yaw.rem_euclid(360.0) / 360.0 * 65536.0) % 65536) as u16;
    for (side, name, start_class) in [
        ("RADIANT", "radiant", "info_player_start_goodguys"),
        ("DIRE", "dire", "info_player_start_badguys"),
    ] {
        let fallback_yaw = of_class(e, start_class)
            .next()
            .map(|ent| ent.yaw())
            .transpose()?
            .unwrap_or(0.0);
        let facing_of = |ent: Entity| -> Result<u16, String> {
            let yaw = ent.yaw()?;
            Ok(yaw_brads(if yaw == 0.0 { fallback_yaw } else { yaw }))
        };
        let class = format!("info_courier_spawn_{name}");
        let mut found = of_class(e, &class);
        let team = found.next().ok_or(format!("no {class}"))?;
        if found.next().is_some() {
            return Err(format!("two {class}"));
        }
        let mut slot_spawns = Vec::new();
        for slot in 1..=5 {
            let class = format!("info_courier_spawn_{name}_{slot}");
            let mut found = e.iter().map(Entity).filter(|ent| ent.class() == class);
            let Some(spawn) = found.next() else {
                break;
            };
            if found.next().is_some() {
                return Err(format!("two {class}"));
            }
            slot_spawns.push(spawn);
        }
        let _ = write!(
            out,
            "\n/// Where {} couriers stand up: by the player's slot in the side, else the side's spawn.\n\
             pub const {prefix}{side}_COURIER_SPOTS: CourierSpots = CourierSpots {{\n{}team: {},\nteam_facing: Angle {{ brads: {} }},\nslots: &[\n",
            title(side),
            cite(team),
            point_of(team)?,
            facing_of(team)?
        );
        for &spawn in &slot_spawns {
            let _ = writeln!(out, "{}{},", cite(spawn), point_of(spawn)?);
        }
        out.push_str("],\nslot_facings: &[\n");
        for &spawn in &slot_spawns {
            let _ = writeln!(out, "Angle {{ brads: {} }},", facing_of(spawn)?);
        }
        out.push_str("],\n};\n");
    }
    Ok(())
}

/// Refuses a map where a courier spawn stands outside every home shop's volume: there a courier
/// could never reach its stash without walking, which the game's spawn lookup does not expect.
fn couriers_stand_in_a_home_shop(map: &Map, volumes: &mut usize) -> Result<(), String> {
    let mut hulls = Vec::new();
    for shop in of_class(&map.entities, "trigger_shop").filter(|s| s.text("shoptype") == "0") {
        hulls.extend(turned_hulls(map, shop, volumes, 1.0)?);
    }
    let inside = |hull: &[(i64, i64)], (x, y): (i64, i64)| {
        (0..hull.len()).all(|at| {
            let (a, b) = (hull[at], hull[(at + 1) % hull.len()]);
            i128::from(b.0 - a.0) * i128::from(y - a.1)
                - i128::from(b.1 - a.1) * i128::from(x - a.0)
                >= 0
        })
    };
    for spawn in map
        .entities
        .iter()
        .map(Entity)
        .filter(|e| e.class().starts_with("info_courier_spawn"))
    {
        let [x, y, _] = spawn.at()?;
        let at = (whole(x), whole(y));
        if !hulls.iter().any(|hull| inside(hull, at)) {
            return Err(format!(
                "{} {} at {at:?} stands in no home shop's volume",
                spawn.class(),
                spawn.id()
            ));
        }
    }
    Ok(())
}

/// The volumes of the map's home shops (`trigger_shop` of shop type 0), in the order of their
/// editor ids: a unit touching one reaches its stash.
fn home_shops(
    out: &mut String,
    map: &Map,
    volumes: &mut usize,
    constant: &str,
) -> Result<(), String> {
    let _ = write!(
        out,
        "\n/// The volumes of the map's home shops (`trigger_shop` of shop type 0): a unit touching one \
         reaches its stash.\npub const {constant}: &[PitZone] = &[\n"
    );
    let mut any = false;
    for shop in by_id(of_class(&map.entities, "trigger_shop"))? {
        if shop.text("shoptype") != "0" {
            continue;
        }
        for hull in turned_hulls(map, shop, volumes, 1.0)? {
            any = true;
            let _ = writeln!(
                out,
                "{}PitZone {{ corners: &[{}] }},",
                cite(shop),
                ints(&hull)
            );
        }
    }
    if !any {
        return Err("the map has no home shop volume".into());
    }
    out.push_str("];\n");
    Ok(())
}

/// The hero demo map's landmarks: one tower and one wave spawner a side on its one lane, the
/// fountains, and the corners the lane bends through.
fn hero_demo(out: &mut String, map: &Map) -> Result<(), String> {
    let e = &map.entities;
    out.push_str("\n// The hero demo map, `hero_demo_main`.\n");
    courier_spots(out, e, "DEMO_")?;
    let mut volumes = 0;
    home_shops(out, map, &mut volumes, "DEMO_HOME_SHOPS")?;
    couriers_stand_in_a_home_shop(map, &mut volumes)?;
    for (long, short, side) in SIDES {
        let fountain = named(
            e,
            "ent_dota_fountain",
            &format!("ent_dota_fountain_{short}"),
        )?;
        let _ = write!(
            out,
            "\n/// The hero demo map's {} fountain.\n{}pub const DEMO_{side}_FOUNTAIN_POS: Vec2 = {};\n",
            title(side),
            cite(fountain),
            point_of(fountain)?
        );
        let _ = write!(
            out,
            "/// The hero demo map's {} fountain facing and elevation.\npub const DEMO_{side}_FOUNTAIN_POSE: BuildingPose = {};\n",
            title(side),
            pose_of(fountain)?
        );
        let tower = named(e, "npc_dota_tower", &format!("dota_{long}_tower1_mid"))?;
        let _ = write!(
            out,
            "\n/// The hero demo map's one {} tower.\n{}pub const DEMO_{side}_TOWERS: [(u8, u8, Vec2); 1] = \
             [(LANE_MID, 1, {})];\n",
            title(side),
            cite(tower),
            point_of(tower)?
        );
        let _ = write!(
            out,
            "/// The hero demo map's {} tower facing and elevation.\npub const DEMO_{side}_TOWER_POSES: [BuildingPose; 1] = [{}];\n",
            title(side),
            pose_of(tower)?
        );
        let class = format!("npc_dota_spawner_{short}_mid");
        let mut found = of_class(e, &class);
        let spawner = found.next().ok_or(format!("no {class}"))?;
        if found.next().is_some() {
            return Err(format!("two {class}"));
        }
        let _ = write!(
            out,
            "\n/// Where the hero demo map's {} wave appears.\n{}pub const DEMO_{side}_CREEP_SPAWN: Vec2 = {};\n",
            title(side),
            cite(spawner),
            point_of(spawner)?
        );
    }
    let mut corners = Vec::new();
    let mut next = "lane_mid_pathcorner_goodguys_1".to_owned();
    while !next.is_empty() {
        let corner = corner_named(e, &next)?;
        corners.push(corner);
        if corners.len() > 64 {
            return Err("a lane of more than 64 corners".into());
        }
        let target = corner.text("target");
        next = target.strip_prefix("[PR#]").unwrap_or(target).to_owned();
    }
    let [_, inner @ .., _] = &corners[..] else {
        return Err("a lane of fewer than two corners".into());
    };
    let _ = write!(
        out,
        "\n/// The corners the hero demo map's lane bends through between the two towers: the Radiant \
         wave's path corners but its first and last.\npub const DEMO_LANE_CORNERS: [Vec2; {}] = [\n",
        inner.len()
    );
    for corner in inner {
        let _ = writeln!(out, "{}{},", cite(*corner), point_of(*corner)?);
    }
    out.push_str("];\n");
    Ok(())
}

/// `Vec2::from_ints(x, y)` of a point of DotaOSS's frame, and the entity it came from.
fn point_of(entity: Entity) -> Result<String, String> {
    let [x, y, _] = entity.at()?;
    let (x, y) = (whole(x), whole(y));
    Ok(format!("Vec2::from_ints({x}, {y})"))
}

/// `BuildingPose { facing, height }` of a map building entity (yaw in brads and whole world elevation `z`).
fn pose_of(entity: Entity) -> Result<String, String> {
    let [_, _, z] = entity.at()?;
    let height = i16::try_from(whole(z)).map_err(|_| {
        format!(
            "{} {}: elevation {z} out of i16 range",
            entity.class(),
            entity.id()
        )
    })?;
    let brads = (whole(entity.yaw()?.rem_euclid(360.0) / 360.0 * 65536.0) % 65536) as u16;
    Ok(format!(
        "BuildingPose {{ facing: Angle {{ brads: {brads} }}, height: {height} }}"
    ))
}

fn cite(entity: Entity) -> String {
    let name = match entity.name() {
        "" => entity.class(),
        name => name,
    };
    format!("// {name} [{}]\n", entity.id())
}

/// A team's starts in map order, with the slot assigned by each entity.
fn hero_starts(out: &mut String, entities: &[Value], prefix: &str) -> Result<(), String> {
    for ((long, _, side), team) in SIDES.into_iter().zip([2, 3]) {
        let side_class = format!("info_player_start_{long}");
        let starts: Vec<_> = entities
            .iter()
            .map(Entity)
            .filter(|start| {
                start.class() == side_class
                    || (start.class() == "info_player_start_dota"
                        && int(start.0, "teamnumber") == Some(team))
            })
            .collect();
        if starts.is_empty() || starts.len() > 32 {
            return Err(format!(
                "{side}: expected 1 to 32 player starts, got {}",
                starts.len()
            ));
        }
        let mut assigned_slots = [false; 256];
        let _ = writeln!(
            out,
            "\npub const {prefix}{side}_HERO_STARTS: [HeroStart; {}] = [",
            starts.len()
        );
        for start in starts {
            let team_slot = match int(start.0, "team_slot") {
                None if start.0.get("team_slot").is_none() => None,
                Some(0) => None,
                Some(slot @ 1..=255) if !assigned_slots[slot as usize] => {
                    assigned_slots[slot as usize] = true;
                    Some(slot)
                }
                _ => return Err(format!("{}: invalid or repeated team_slot", start.id())),
            };
            let _ = writeln!(
                out,
                "{}HeroStart {{ at: {}, team_slot: {team_slot:?} }},",
                cite(start),
                point_of(start)?
            );
        }
        out.push_str("];\n");
    }
    Ok(())
}

fn bases(out: &mut String, e: &[Value]) -> Result<(), String> {
    for (_, short, side) in SIDES {
        let fountain = named(
            e,
            "ent_dota_fountain",
            &format!("ent_dota_fountain_{short}"),
        )?;
        let _ = write!(
            out,
            "\n/// The {} fountain.\n{}pub const {side}_FOUNTAIN_POS: Vec2 = {};\n",
            title(side),
            cite(fountain),
            point_of(fountain)?
        );
        let _ = write!(
            out,
            "/// The {} fountain's authored facing and elevation.\npub const {side}_FOUNTAIN_POSE: BuildingPose = {};\n",
            title(side),
            pose_of(fountain)?
        );
    }
    hero_starts(out, e, "")?;
    courier_spots(out, e, "")?;
    for (long, _, side) in SIDES {
        let fort = named(e, "npc_dota_fort", &format!("dota_{long}_fort"))?;
        let _ = write!(
            out,
            "\n/// The {} Ancient.\n{}pub const {side}_ANCIENT_POS: Vec2 = {};\n",
            title(side),
            cite(fort),
            point_of(fort)?
        );
        let _ = write!(
            out,
            "/// The {} Ancient's authored facing and elevation.\npub const {side}_ANCIENT_POSE: BuildingPose = {};\n",
            title(side),
            pose_of(fort)?
        );
    }
    for (long, short, side) in SIDES {
        let _ = write!(
            out,
            "\n/// {} towers: lane, tier and position; mid's tier one to three, top's, bottom's, then \
             the two tier fours.\npub const {side}_TOWERS: [(u8, u8, Vec2); 11] = [\n",
            title(side)
        );
        let mut tower_entities = Vec::with_capacity(11);
        for (lane, constant) in LANES {
            for tier in 1..=3 {
                let tower = named(
                    e,
                    "npc_dota_tower",
                    &format!("dota_{long}_tower{tier}_{lane}"),
                )?;
                let _ = writeln!(
                    out,
                    "{}({constant}, {tier}, {}),",
                    cite(tower),
                    point_of(tower)?
                );
                tower_entities.push(tower);
            }
        }
        for end in ["top", "bot"] {
            let tower = named(e, "npc_dota_tower", &format!("dota_{long}_tower4_{end}"))?;
            let _ = writeln!(out, "{}(LANE_MID, 4, {}),", cite(tower), point_of(tower)?);
            tower_entities.push(tower);
        }
        out.push_str("];\n");
        let _ = write!(
            out,
            "\n/// {} tower facings and elevations, matching [`{side}_TOWERS`].\npub const {side}_TOWER_POSES: [BuildingPose; 11] = [\n",
            title(side)
        );
        for tower in tower_entities {
            let _ = writeln!(out, "{}{},", cite(tower), pose_of(tower)?);
        }
        out.push_str("];\n");
        let _ = write!(
            out,
            "\n/// {} barracks: lane, whether it feeds the ranged creeps, and position.\npub const \
             {side}_BARRACKS: [(u8, bool, Vec2); 6] = [\n",
            title(side)
        );
        let mut rax_entities = Vec::with_capacity(6);
        for (lane, constant) in LANES {
            for (kind, ranged) in [("melee", false), ("range", true)] {
                let rax = named(
                    e,
                    "npc_dota_barracks",
                    &format!("{short}_rax_{kind}_{lane}"),
                )?;
                let _ = writeln!(
                    out,
                    "{}({constant}, {ranged}, {}),",
                    cite(rax),
                    point_of(rax)?
                );
                rax_entities.push(rax);
            }
        }
        out.push_str("];\n");
        let _ = write!(
            out,
            "\n/// {} barracks facings and elevations, matching [`{side}_BARRACKS`].\npub const {side}_BARRACKS_POSES: [BuildingPose; 6] = [\n",
            title(side)
        );
        for rax in rax_entities {
            let _ = writeln!(out, "{}{},", cite(rax), pose_of(rax)?);
        }
        out.push_str("];\n");
        let mut fillers: Vec<(u32, Entity)> = Vec::new();
        for building in of_class(e, "npc_dota_building") {
            let Some(number) = building.name().strip_prefix(&format!("{short}_filler_")) else {
                continue;
            };
            let number = number
                .parse()
                .map_err(|_| format!("filler {} has no number", building.name()))?;
            fillers.push((number, building));
        }
        fillers.sort_by_key(|(number, _)| *number);
        if fillers.len() != 7 {
            return Err(format!("{} {side} fillers, not 7", fillers.len()));
        }
        let _ = write!(
            out,
            "\n/// {} fillers, by the number in their names.\npub const {side}_FILLERS: [Vec2; 7] = [\n",
            title(side)
        );
        for (_, filler) in &fillers {
            let _ = writeln!(out, "{}{},", cite(*filler), point_of(*filler)?);
        }
        out.push_str("];\n");
        let _ = write!(
            out,
            "\n/// {} filler facings and elevations, matching [`{side}_FILLERS`].\npub const {side}_FILLER_POSES: [BuildingPose; 7] = [\n",
            title(side)
        );
        for (_, filler) in &fillers {
            let _ = writeln!(out, "{}{},", cite(*filler), pose_of(*filler)?);
        }
        out.push_str("];\n");
    }
    Ok(())
}

fn lanes(out: &mut String, e: &[Value]) -> Result<(), String> {
    for (_, short, side) in SIDES {
        let _ = write!(
            out,
            "\n/// Where {} creep waves appear, by lane: the map's lane spawners.\npub const \
             {side}_CREEP_SPAWNS: [Vec2; 3] = [\n",
            title(side)
        );
        for (lane, _) in LANES {
            let class = format!("npc_dota_spawner_{short}_{lane}");
            let mut found = of_class(e, &class);
            let spawner = found.next().ok_or(format!("no {class}"))?;
            if found.next().is_some() {
                return Err(format!("two {class}"));
            }
            let _ = writeln!(out, "{}{},", cite(spawner), point_of(spawner)?);
        }
        out.push_str("];\n");
    }
    for (lane, _) in LANES {
        let mut corners = Vec::new();
        let mut next = format!("lane_{lane}_pathcorner_goodguys_1");
        while !next.is_empty() {
            let corner = corner_named(e, &next)?;
            corners.push(corner);
            if corners.len() > 64 {
                return Err(format!("lane {lane} has more than 64 corners"));
            }
            let target = corner.text("target");
            let trimmed = target.strip_prefix("[PR#]").unwrap_or(target);
            if trimmed == corner.name() {
                break;
            }
            next = trimmed.to_owned();
        }
        let [_, inner @ .., _] = &corners[..] else {
            return Err(format!("lane {lane} has fewer than two corners"));
        };
        let upper = lane.to_ascii_uppercase();
        let _ = write!(
            out,
            "\n/// The corners the Dota {lane} lane follows (`path_corner` chain, excluding first and last base endpoints).\n\
             pub const DOTA_{upper}_CORNERS: [Vec2; {}] = [\n",
            inner.len()
        );
        for corner in inner {
            let _ = writeln!(out, "{}{},", cite(*corner), point_of(*corner)?);
        }
        out.push_str("];\n");
    }
    Ok(())
}

/// Imports `dota_movespeed_modifier_path` splines: Type 1 (Wandering Waters streams) and
/// Type 2 (lane-creep out-of-lane corridors).
fn movespeed_paths(out: &mut String, e: &[Value]) -> Result<(), String> {
    let mut streams = Vec::new();
    let mut corridors = Vec::new();
    for path in by_id(of_class(e, "dota_movespeed_modifier_path"))? {
        let ms_type = path
            .text("pathNodeMoveSpeedTypes")
            .split('"')
            .nth(1)
            .unwrap_or_default();
        let [ox, oy, _] = path.at()?;
        let (sin, cos) = path.yaw()?.to_radians().sin_cos();
        let radii: Vec<f64> = path
            .text("pathNodeRadiusScales")
            .split(|c: char| c == '[' || c == ']' || c == ',' || c.is_whitespace())
            .filter(|tok| !tok.is_empty())
            .map(|tok| {
                tok.parse::<f64>()
                    .map_err(|_| format!("path {}: bad radius {tok:?}", path.id()))
            })
            .collect::<Result<_, _>>()?;
        let mut nodes = Vec::new();
        for block in path.text("pathNodes").split("[\n\t\t").skip(1) {
            let nums: Vec<f64> = block
                .split(|c: char| c == ',' || c.is_whitespace() || c == ']')
                .filter(|tok| !tok.is_empty())
                .take(3)
                .map(|tok| {
                    tok.parse::<f64>()
                        .map_err(|_| format!("path {}: bad node coord {tok:?}", path.id()))
                })
                .collect::<Result<_, _>>()?;
            if nums.len() < 2 {
                return Err(format!("path {}: truncated pathNode", path.id()));
            }
            let wx = ox + nums[0] * cos - nums[1] * sin;
            let wy = oy + nums[0] * sin + nums[1] * cos;
            nodes.push((whole(wx), whole(wy)));
        }
        if nodes.len() != radii.len() || nodes.len() < 2 {
            return Err(format!(
                "path {}: {} nodes vs {} radii",
                path.id(),
                nodes.len(),
                radii.len()
            ));
        }
        let paired: Vec<(i64, i64, i64)> = nodes
            .into_iter()
            .zip(radii)
            .map(|((x, y), r)| (x, y, whole(r)))
            .collect();
        match ms_type {
            "1" => streams.push((path, paired)),
            "2" => corridors.push((path, paired)),
            other => {
                return Err(format!(
                    "path {}: unknown MoveSpeedType {other:?}",
                    path.id()
                ));
            }
        }
    }
    if streams.is_empty() || corridors.is_empty() {
        return Err(format!(
            "expected water streams and lane corridors, got {} and {}",
            streams.len(),
            corridors.len()
        ));
    }
    for (constant, doc, list) in [
        (
            "DOTA_WATER_STREAMS",
            "Wandering Waters streams (`dota_movespeed_modifier_path` type 1), ordered downstream.",
            streams,
        ),
        (
            "DOTA_LANE_CORRIDORS",
            "Lane creep out-of-lane corridors (`dota_movespeed_modifier_path` type 2).",
            corridors,
        ),
    ] {
        let _ = write!(
            out,
            "\n/// {doc}\npub const {constant}: &[&[StreamNode]] = &[\n"
        );
        for (entity, nodes) in list {
            let _ = writeln!(out, "{}&[", cite(entity));
            for (x, y, r) in nodes {
                let _ = writeln!(
                    out,
                    "StreamNode {{ at: Vec2::from_ints({x}, {y}), radius: {r} }},"
                );
            }
            out.push_str("],\n");
        }
        out.push_str("];\n");
    }
    Ok(())
}

fn camps(out: &mut String, map: &Map, volumes: &mut usize) -> Result<(), String> {
    let spawners = by_id(of_class(&map.entities, "npc_dota_neutral_spawner"))?;
    let _ = write!(
        out,
        "\n/// Every camp, in the order of its spawner's map editor id: its `npc_dota_neutral_spawner` (`origin`, `NeutralType`, \
         `AggroType` 1 for pullable, `MinSpawnType` and `MaxSpawnType` the rosters drawn from, 7 for a flooded camp's \
         amphibians, `MaxUpgradeCount` the evolutions) and the box of its spawn volume, the \
         `trigger_multiple` the spawner names: the volume's hull corners about its origin, least and \
         greatest.\npub const CAMPS: [CampDef; {}] = [\n",
        spawners.len()
    );
    for spawner in spawners {
        let kind = match spawner.text("NeutralType") {
            "0" => "Small",
            "1" => "Medium",
            "2" => "Large",
            "3" => "Ancient",
            other => return Err(format!("camp {}: NeutralType {other:?}", spawner.id())),
        };
        let pullable = match spawner.text("AggroType") {
            "0" => false,
            "1" => true,
            other => return Err(format!("camp {}: AggroType {other:?}", spawner.id())),
        };
        let (low, high) = (
            int(spawner.0, "MinSpawnType"),
            int(spawner.0, "MaxSpawnType"),
        );
        let (rosters, evolutions) = match (low, high) {
            (Some(7), Some(7)) => (
                (0, 0),
                int(spawner.0, "MaxUpgradeCount")
                    .ok_or(format!("flooded camp {}: no MaxUpgradeCount", spawner.id()))?,
            ),
            (Some(first @ 1..=6), Some(last @ 1..=6)) if first <= last => ((first, last), 0),
            _ => {
                return Err(format!(
                    "camp {}: spawn types {low:?}..{high:?}",
                    spawner.id()
                ));
            }
        };
        let wanted = spawner.text("VolumeName");
        let volume = named(
            &map.entities,
            "trigger_multiple",
            wanted.strip_prefix("[PR#]").unwrap_or(wanted),
        )?;
        if volume.yaw()? != 0.0 {
            return Err(format!("camp volume {} is turned", volume.id()));
        }
        let [ox, oy, _] = volume.at()?;
        let physics = map.volume(volume.text("model"), volumes)?;
        let corners = corners(&physics)?;
        let least = |axis: usize| {
            corners
                .iter()
                .map(|c| f64::from(c[axis]))
                .fold(f64::INFINITY, f64::min)
        };
        let most = |axis: usize| {
            corners
                .iter()
                .map(|c| f64::from(c[axis]))
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let _ = write!(
            out,
            "// {} [{}], its volume [{}]\ncamp({}, CampKind::{kind}, {pullable}, {rosters:?}, {evolutions}, \
             spawn_box({}, {}, {}, {})),\n",
            volume.name(),
            spawner.id(),
            volume.id(),
            point_of(spawner)?,
            whole(ox + least(0)),
            whole(oy + least(1)),
            whole(ox + most(0)),
            whole(oy + most(1)),
        );
    }
    out.push_str("];\n");
    Ok(())
}

fn objectives(out: &mut String, e: &[Value]) -> Result<(), String> {
    out.push_str("\n/// The Outposts, each held at the start by the side on whose half of the map it stands.\npub const DOTA_OUTPOSTS: [OutpostDef; 2] = [\n");
    let outposts: Vec<Entity> = of_class(e, "npc_dota_watch_tower").collect();
    count(&outposts, 2, "Outposts")?;
    for outpost in outposts {
        let _ = writeln!(
            out,
            "{}OutpostDef {{ at: {}, home: Team::{} }},",
            cite(outpost),
            point_of(outpost)?,
            half(outpost)?
        );
    }
    out.push_str("];\n");
    list(
        out,
        e,
        "npc_dota_lantern",
        "DOTA_WATCHERS",
        "Where the Watchers stand.",
        10,
    )?;
    list(
        out,
        e,
        "npc_dota_xp_fountain",
        "DOTA_SHRINES",
        "Where the Shrines of Wisdom stand.",
        2,
    )?;
    list(
        out,
        e,
        "npc_dota_lotus_pool",
        "DOTA_LOTUS_POOLS",
        "Where the Lotus Pools stand.",
        2,
    )?;
    out.push_str(
        "\n/// The Twin Gates, each carrying to the other; `npc_dota_portal1` takes on the Dire's look, \
         the other the Radiant's.\npub const DOTA_TWIN_GATES: [TwinGateDef; 2] = [\n",
    );
    let gates: Vec<Entity> = of_class(e, "npc_dota_unit_twin_gate").collect();
    count(&gates, 2, "Twin Gates")?;
    for gate in gates {
        let look = match gate.name() {
            "npc_dota_portal1" => "Dire",
            "npc_dota_portal2" => "Radiant",
            other => return Err(format!("Twin Gate {other:?}")),
        };
        let [x, y, _] = gate.at()?;
        let _ = writeln!(
            out,
            "{}twin_gate({}, {}, {}, Team::{look}),",
            cite(gate),
            whole(x * 100.0),
            whole(y * 100.0),
            whole(gate.yaw()?.rem_euclid(360.0) * 100.0)
        );
    }
    out.push_str("];\n");
    runes_and_bosses(out, e)
}

fn named_target<'a>(e: &'a [Value], name: &str) -> Result<Entity<'a>, String> {
    let mut found = e.iter().map(Entity).filter(|ent| ent.name() == name);
    let first = found.next().ok_or(format!("no entity named {name}"))?;
    match found.next() {
        None => Ok(first),
        Some(_) => Err(format!("two entities named {name}")),
    }
}

fn runes_and_bosses(out: &mut String, e: &[Value]) -> Result<(), String> {
    out.push_str("\n/// Where runes appear: the river's power-up spots, then each side's jungle Bounty spot.\npub const DOTA_RUNE_SPOTS: [RuneSpot; 4] = [\n");
    let rivers: Vec<Entity> = of_class(e, "dota_item_rune_spawner_powerup").collect();
    let jungles: Vec<Entity> = of_class(e, "dota_item_rune_spawner_bounty").collect();
    count(&rivers, 2, "river rune spots")?;
    count(&jungles, 2, "bounty rune spots")?;
    for river in rivers {
        let _ = writeln!(
            out,
            "{}RuneSpot {{ at: {}, kind: RuneSpotKind::River }},",
            cite(river),
            point_of(river)?
        );
    }
    for jungle in jungles {
        let team = team(jungle.text("RuneTeam"))?;
        let _ = writeln!(
            out,
            "{}RuneSpot {{ at: {}, kind: RuneSpotKind::Jungle(Team::{team}) }},",
            cite(jungle),
            point_of(jungle)?
        );
    }
    out.push_str("];\n");
    for (name, constant, what) in [
        (
            "roshan_location_2",
            "ROSHAN_DAY_PIT",
            "Roshan's pit by day, top-left of the river.",
        ),
        (
            "roshan_location_1",
            "ROSHAN_NIGHT_PIT",
            "Roshan's pit by night, bottom-right of the river.",
        ),
    ] {
        let spot = named(e, "info_player_start_dota", name)?;
        let _ = write!(
            out,
            "\n/// {what}\n{}pub const {constant}: Vec2 = {};\n",
            cite(spot),
            point_of(spot)?
        );
    }
    for (name, constant, what) in [
        (
            "miniboss_location_1",
            "TORMENTOR_DAY_CHASM",
            "Tormentor's chasm by day, bottom-right corner.",
        ),
        (
            "miniboss_location_2",
            "TORMENTOR_NIGHT_CHASM",
            "Tormentor's chasm by night, top-left corner.",
        ),
    ] {
        let spot = named_target(e, name)?;
        let _ = write!(
            out,
            "\n/// {what}\n{}pub const {constant}: Vec2 = {};\n",
            cite(spot),
            point_of(spot)?
        );
    }
    base_blockers(out, e)
}

fn base_blockers(out: &mut String, e: &[Value]) -> Result<(), String> {
    out.push_str("\n/// The permanent base exits that let their own side through.\npub const DOTA_BASE_BLOCKERS: [RawBaseBlocker; 4] = [\n");
    let blockers: Vec<Entity> = of_class(e, "npc_dota_base_blocker").collect();
    count(&blockers, 4, "base blockers")?;
    for field in blockers {
        let [x, y, z] = field.at()?;
        let brads = whole(field.yaw()?.rem_euclid(360.0) / 360.0 * 65536.0) % 65536;
        let _ = writeln!(
            out,
            "{}blocker({}, {}, {brads}, Team::{}, {}),",
            cite(field),
            whole(x * 100.0),
            whole(y * 100.0),
            team(field.text("teamnumber"))?,
            whole(z * 100.0)
        );
    }
    out.push_str("];\n");
    Ok(())
}

/// The convex volumes of the map's triggers: Roshan's pits, the secret shops, the no-ward zones.
fn zones(out: &mut String, map: &Map, volumes: &mut usize) -> Result<(), String> {
    let e = &map.entities;
    out.push_str("\n/// Roshan's two pits as the map's `trigger_boss_attackable` volumes bound them.\npub const DOTA_BOSS_ZONES: [PitZone; 2] = [\n");
    let pits: Vec<Entity> = of_class(e, "trigger_boss_attackable").collect();
    count(&pits, 2, "boss pits")?;
    for pit in pits {
        for hull in turned_hulls(map, pit, volumes, 1.0)? {
            let _ = writeln!(
                out,
                "{}PitZone {{ corners: &[{}] }},",
                cite(pit),
                ints(&hull)
            );
        }
    }
    out.push_str("];\n");
    out.push_str(
        "\n/// The secret shops, west first: each keeper's spot and its `trigger_shop` volume of shop \
         type 2, in raw fixed-point (16 fraction bits).\npub const DOTA_SECRET_SHOPS: [ShopZone; 2] = [\n",
    );
    let keepers: Vec<Entity> = of_class(e, "ent_dota_shop")
        .filter(|s| s.text("shoptype") == "2")
        .collect();
    let mut shops: Vec<(Entity, Entity)> = Vec::new();
    for trigger in of_class(e, "trigger_shop").filter(|s| s.text("shoptype") == "2") {
        let [tx, ty, _] = trigger.at()?;
        let mut nearest = None;
        for keeper in &keepers {
            let [kx, ky, _] = keeper.at()?;
            let distance = (kx - tx).hypot(ky - ty);
            if nearest.is_none_or(|(d, _)| distance < d) {
                nearest = Some((distance, *keeper));
            }
        }
        let (distance, keeper) = nearest.ok_or("a secret shop volume without a keeper")?;
        // The keeper stands in or by its volume; one further off is another shop's.
        if distance > SHOP_KEEPER_REACH {
            return Err(format!(
                "secret shop volume {}: the nearest keeper stands {distance:.0} units off",
                trigger.id()
            ));
        }
        shops.push((keeper, trigger));
    }
    count(&shops, 2, "secret shops")?;
    let mut keyed = Vec::new();
    for (keeper, trigger) in shops {
        keyed.push((keeper.at()?[0], keeper, trigger));
    }
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, keeper, trigger) in keyed {
        let [x, y, _] = keeper.at()?;
        let hulls = turned_hulls(map, trigger, volumes, 65536.0)?;
        let [hull] = &hulls[..] else {
            return Err(format!(
                "secret shop volume {} is not one hull",
                trigger.id()
            ));
        };
        let corners: Vec<String> = hull
            .iter()
            .map(|(x, y)| format!("point({x}, {y})"))
            .collect();
        let _ = write!(
            out,
            "// the keeper [{}], its volume [{}]\nShopZone {{ pos: point({}, {}), corners: &[{}] }},\n",
            keeper.id(),
            trigger.id(),
            whole(x * 65536.0),
            whole(y * 65536.0),
            corners.join(", ")
        );
    }
    out.push_str("];\n");
    out.push_str("\n/// The map's `trigger_no_wards` volumes, which forbid wards and banners.\npub const DOTA_NO_WARDS: &[PitZone] = &[\n");
    for zone in by_id(of_class(e, "trigger_no_wards"))? {
        if zone.0.get("StartDisabled").and_then(Value::as_bool) != Some(false)
            || !zone.text("filtername").is_empty()
        {
            return Err(format!(
                "no-ward volume {}: conditional exclusion is unsupported",
                zone.id()
            ));
        }
        for hull in turned_hulls(map, zone, volumes, 1.0)? {
            let _ = writeln!(
                out,
                "{}PitZone {{ corners: &[{}] }},",
                cite(zone),
                ints(&hull)
            );
        }
    }
    out.push_str("];\n");
    Ok(())
}

/// Entities in the order of their map editor ids (`2699:28170`, numbers compared), which stay
/// with an entity from patch to patch while the lump's own order may not: the order of camps and
/// no-ward volumes is their identity.
fn by_id<'a>(entities: impl Iterator<Item = Entity<'a>>) -> Result<Vec<Entity<'a>>, String> {
    let mut keyed = Vec::new();
    for entity in entities {
        let key = entity
            .id()
            .split(':')
            .map(|part| part.parse::<u64>())
            .collect::<Result<Vec<u64>, _>>()
            .map_err(|_| format!("{} has the editor id {:?}", entity.class(), entity.id()))?;
        keyed.push((key, entity));
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    if keyed.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err("two entities share an editor id".into());
    }
    Ok(keyed.into_iter().map(|(_, entity)| entity).collect())
}

/// The path corner of a name. The hero demo map places its Radiant lane's first corner twice, at
/// one spot: copies at one spot are one corner.
fn corner_named<'a>(e: &'a [Value], name: &str) -> Result<Entity<'a>, String> {
    let mut found = of_class(e, "path_corner").filter(|c| c.name() == name);
    let first = found.next().ok_or(format!("no path_corner {name}"))?;
    for other in found {
        if other.at()? != first.at()? {
            return Err(format!("two path_corner {name} at different spots"));
        }
    }
    Ok(first)
}

fn ints(hull: &[(i64, i64)]) -> String {
    hull.iter()
        .map(|(x, y)| format!("Vec2::from_ints({x}, {y})"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every corner of every hull of a volume, in its model's frame.
fn corners(physics: &Physics) -> Result<Vec<[f32; 3]>, String> {
    if !physics.meshes.is_empty() || physics.unread > 0 || physics.hulls.is_empty() {
        return Err("a volume that is not made of hulls".into());
    }
    let out: Vec<[f32; 3]> = physics
        .hulls
        .iter()
        .flat_map(|h| h.vertices.iter().copied())
        .collect();
    if physics.hulls.len() > MAX_HULLS || out.len() > MAX_CORNERS {
        return Err("a volume larger than any map's".into());
    }
    Ok(out)
}

/// Each hull of an entity's volume seen from above: turned by its yaw, moved to its origin,
/// scaled by `unit` and rounded, its outline anticlockwise from its least corner.
fn turned_hulls(
    map: &Map,
    entity: Entity,
    volumes: &mut usize,
    unit: f64,
) -> Result<Vec<Vec<(i64, i64)>>, String> {
    if !entity.unscaled()? {
        return Err(format!("volume {} is scaled", entity.id()));
    }
    let physics = map.volume(entity.text("model"), volumes)?;
    corners(&physics)?;
    let [ox, oy, _] = entity.at()?;
    let (sin, cos) = entity.yaw()?.to_radians().sin_cos();
    let mut out = Vec::new();
    for hull in &physics.hulls {
        let points: Vec<(i64, i64)> = hull
            .vertices
            .iter()
            .map(|v| {
                let (x, y) = (f64::from(v[0]), f64::from(v[1]));
                (
                    whole((ox + x * cos - y * sin) * unit),
                    whole((oy + x * sin + y * cos) * unit),
                )
            })
            .collect();
        let outline = outline(points);
        if outline.len() < 3 {
            return Err(format!("volume {} has a flat hull", entity.id()));
        }
        out.push(outline);
    }
    Ok(out)
}

/// The convex outline of points, anticlockwise from the least.
fn outline(mut points: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    let cross = |a: (i64, i64), b: (i64, i64), c: (i64, i64)| {
        i128::from(b.0 - a.0) * i128::from(c.1 - a.1)
            - i128::from(b.1 - a.1) * i128::from(c.0 - a.0)
    };
    points.sort_unstable();
    points.dedup();
    let mut hull = Vec::new();
    for half in [points.clone(), points.into_iter().rev().collect()] {
        let start = hull.len();
        for point in half {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0
            {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    hull
}

fn list(
    out: &mut String,
    e: &[Value],
    class: &str,
    constant: &str,
    what: &str,
    expected: usize,
) -> Result<(), String> {
    let found: Vec<Entity> = of_class(e, class).collect();
    count(&found, expected, class)?;
    let _ = write!(
        out,
        "\n/// {what}\npub const {constant}: [Vec2; {expected}] = [\n"
    );
    for entity in found {
        let _ = writeln!(out, "{}{},", cite(entity), point_of(entity)?);
    }
    out.push_str("];\n");
    Ok(())
}

fn count<T>(found: &[T], expected: usize, what: &str) -> Result<(), String> {
    match found.len() == expected {
        true => Ok(()),
        false => Err(format!("{} {what}, not {expected}", found.len())),
    }
}

/// The side whose half of the map a point lies in: the Radiant's below the diagonal from the
/// north-west corner to the south-east one.
fn half(entity: Entity) -> Result<&'static str, String> {
    let [x, y, _] = entity.at()?;
    match x + y {
        sum if sum < f64::from(MAP_SIZE) => Ok("Radiant"),
        sum if sum > f64::from(MAP_SIZE) => Ok("Dire"),
        _ => Err(format!(
            "{} {} stands on the diagonal",
            entity.class(),
            entity.id()
        )),
    }
}

fn team(number: &str) -> Result<&'static str, String> {
    match number {
        "2" => Ok("Radiant"),
        "3" => Ok("Dire"),
        other => Err(format!("team {other:?}")),
    }
}

fn title(side: &str) -> &'static str {
    match side {
        "RADIANT" => "Radiant",
        _ => "Dire",
    }
}
