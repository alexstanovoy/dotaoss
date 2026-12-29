//! The maps a match may be played on, and the rule presets layered over them.
//!
//! DotaOSS has exactly two maps: `dota` ([`DOTA_ID`], id `0`) and `demo`
//! ([`DEMO_ID`], id `1`). Legacy map ids `2` and `3` are permanently retired
//! and must never be reused; Solo Mid, Hero Demo, and other modes are
//! [`MatchRules`] applied on top of one of these two maps.
//!
//! Everything in [`MapDef`] is pure geometry that a player may know before the
//! match: where the buildings stand, where the lanes run and which camps the
//! jungle holds. The forest and the ground are published with the match itself.

mod terrain;
pub use dotaoss_data::map::TRM_TO_MAP_TREE;
pub use dotaoss_data::{BuildingPose, HeroStart, PitZone};
pub use terrain::*;

use dotaoss_proto::{
    HeroId, LaneKind, LaneSet, MapId, MatchRules, ObjectiveKind, ObjectiveSet, RulePreset, RuneSet,
    TickRate, Ticks, UnitKind, Vec2,
};

use crate::{
    CampDef, CampKind, DOTA_RUNE_SPOTS, OutpostDef, Protection, RuneSpot, SIMULATED_OBJECTIVES,
    SIMULATED_RUNES, TwinGateDef, camp, objective, rules,
};

/// The full Dota 2 map (`dota`).
pub const DOTA_ID: MapId = MapId(0);

/// The hero demo map (`demo`, from Dota's `hero_demo_main`).
pub const DEMO_ID: MapId = MapId(1);

/// Hero lives lost across a side's seats before that side loses a Solo Mid match.
pub const SOLO_MID_DEATH_LIMIT: u16 = 2;
/// Solo Mid duration on the default game grid, excluding pregame.
pub const SOLO_MID_GAME_TICKS: u32 = 20 * 60 * rules::TICKS_PER_SECOND;
/// Standard Solo Mid training limit, including pregame.
pub const SOLO_MID_TICK_CAP: u32 = rules::SOLO_MID_PREGAME_TICKS + SOLO_MID_GAME_TICKS;

/// Roshan's two pits as Dota's `trigger_boss_attackable` volumes bound them.
pub use crate::map_data::DOTA_BOSS_ZONES;

/// Whether a unit standing at `from` may attack a unit of the kind `target` on `map`: any unit may,
/// except one whose attackers must stand inside a boss pit (Roshan), and then only from inside one
/// [SRV: an attack order from outside does not begin an attack, the attacker walks towards the
/// target instead, and spells and item actives are not asked]. It holds wherever the target stands, in
/// a pit or on his way between them: he is not untargetable or invulnerable then.
pub fn attackable_from(map: &MapDef, target: UnitKind, from: Vec2) -> bool {
    !pit_attacked(target) || map.boss_zones.iter().any(|zone| zone.contains(from))
}

/// Whether the kind is attacked only from inside a boss pit.
pub const fn pit_attacked(kind: UnitKind) -> bool {
    match kind {
        UnitKind::Roshan => crate::ROSHAN.pit_attacked,
        _ => false,
    }
}

/// One playable map's geometry. Game-mode rules live in [`MatchRules`].
#[derive(Clone, Copy, Debug)]
pub struct MapDef {
    /// Which map this is on the wire (`0` = `dota`, `1` = `demo`).
    pub id: MapId,
    /// Canonical CLI name (`"dota"` or `"demo"`).
    pub name: &'static str,
    /// Fountain centres, Radiant first.
    pub fountains: [Vec2; 2],
    /// Authored fountain facings and elevations, Radiant first.
    pub fountain_poses: [BuildingPose; 2],
    /// Where each side's couriers stand up and wait, Radiant first: the
    /// map's courier spawns. Absent, where the heroes do
    /// ([`courier_home_pos`](crate::courier_home_pos)).
    pub courier_spots: Option<[crate::CourierSpots; 2]>,
    /// The volumes of the home shops: a unit touching one reaches its stash
    /// ([`reaches_stash`](crate::reaches_stash)).
    pub home_shops: &'static [PitZone],
    /// Neutral secret shops, usable by either side.
    pub secret_shops: &'static [crate::ShopZone],
    /// Ancient positions, Radiant first. Absent for a side that has none.
    pub ancients: [Option<Vec2>; 2],
    /// Authored Ancient facings and elevations, Radiant first.
    pub ancient_poses: [Option<BuildingPose>; 2],
    /// Radiant towers as lane, tier and position.
    pub radiant_towers: &'static [(u8, u8, Vec2)],
    /// Radiant tower facings and elevations, matching [`Self::radiant_towers`].
    pub radiant_tower_poses: &'static [BuildingPose],
    /// Dire towers as lane, tier and position.
    pub dire_towers: &'static [(u8, u8, Vec2)],
    /// Dire tower facings and elevations, matching [`Self::dire_towers`].
    pub dire_tower_poses: &'static [BuildingPose],
    /// Barracks as lane, whether ranged, and position; Radiant first. Empty
    /// for a map that runs none.
    pub barracks: [&'static [(u8, bool, Vec2)]; 2],
    /// Barracks facings and elevations, matching [`Self::barracks`].
    pub barracks_poses: [&'static [BuildingPose]; 2],
    /// Filler statue positions; Radiant first. Empty for a map that has none.
    pub fillers: [&'static [Vec2]; 2],
    /// Filler statue facings and elevations, matching [`Self::fillers`].
    pub filler_poses: [&'static [BuildingPose]; 2],
    /// Which structures wait on which, and how (the map's base structure DAG).
    pub protection: &'static [Protection],
    /// Where waves appear, by team then lane.
    pub creep_spawns: [[Vec2; 3]; 2],
    /// Geometric lanes, from lane zero up, including lanes without waves.
    pub lanes: u8,
    /// Corners a lane bends through between the two tier-one towers, by lane
    /// index. Empty for a lane that runs straight.
    pub lane_corners: &'static [&'static [Vec2]],
    /// Whether the lane centerline is drawn through the lane's towers. A map
    /// whose corners trace the real road keeps its towers beside it.
    pub lane_through_towers: bool,
    /// Bosses which the selected objectives can stand up.
    pub lairs: &'static [crate::LairDef],
    /// The ground volumes from which attacks may hit pit-bound units.
    pub boss_zones: &'static [PitZone],
    /// Installed map volumes that forbid wards and banners.
    pub no_wards: &'static [PitZone],
    /// The jungle camps.
    pub camps: &'static [CampDef],
    /// The Outposts.
    pub outposts: &'static [OutpostDef],
    /// Where the Watchers stand.
    pub watchers: &'static [Vec2],
    /// Where the Shrines of Wisdom stand.
    pub shrines: &'static [Vec2],
    /// Where the Lotus Pools stand.
    pub lotus_pools: &'static [Vec2],
    /// Team-conditioned, permanent base exits. Empty on maps without them.
    pub base_blockers: &'static [crate::BaseBlockerDef],
    /// The Twin Gates: none, or two, each carrying to the other.
    pub twin_gates: &'static [TwinGateDef],
    /// Tormentor's two corner chasms, `[day, night]`. Absent on maps without them.
    pub tormentor_chasms: Option<[Vec2; 2]>,
    /// Where runes appear.
    pub rune_spots: &'static [RuneSpot],
    /// The map's player starts in entity order, Radiant then Dire.
    pub hero_starts: [&'static [HeroStart]; 2],
    /// Wandering Waters streams (`dota_movespeed_modifier_path` type 1).
    pub water_streams: &'static [&'static [crate::StreamNode]],
    /// Lane creep out-of-lane corridors (`dota_movespeed_modifier_path` type 2).
    pub lane_corridors: &'static [&'static [crate::StreamNode]],
}

/// The Dota lanes follow their imported `path_corner` chains from `dota.vpk`.
const DOTA_CORNERS: &[&[Vec2]] = &[
    &rules::DOTA_MID_CORNERS,
    &rules::DOTA_TOP_CORNERS,
    &rules::DOTA_BOT_CORNERS,
];

/// The demo lane bends through its own path corners, straight from the map.
const DEMO_CORNERS: &[&[Vec2]] = &[&rules::DEMO_LANE_CORNERS];

/// The demo map's two camps, in the wooded pockets either side of the
/// lane, both pullable.
const DEMO_CAMPS: [CampDef; 2] = [
    camp(
        Vec2::from_ints(8992, 7968),
        CampKind::Small,
        true,
        (1, 6),
        0,
        camp::spawn_box(8692, 7668, 9292, 8268),
    ),
    camp(
        Vec2::from_ints(8864, 9952),
        CampKind::Small,
        true,
        (1, 6),
        0,
        camp::spawn_box(8564, 9652, 9164, 10252),
    ),
];

/// Roshan's pit on the demo map as its two `trigger_boss_attackable`
/// volumes bound it: both hold the one hull of `maps/hero_demo_main/
/// entities/trigger_boss_attackable_2_6561.vmdl` (and `unnamed_6563.vmdl`),
/// turned by the entities' yaw 91.62 about their origin (-3712, 128), shifted
/// as the map is and rounded to the unit.
const DEMO_BOSS_ZONES: [PitZone; 1] = [PitZone {
    corners: &[
        Vec2::from_ints(5556, 9505),
        Vec2::from_ints(5591, 9302),
        Vec2::from_ints(5824, 9081),
        Vec2::from_ints(6140, 9186),
        Vec2::from_ints(6289, 9638),
        Vec2::from_ints(5911, 9980),
        Vec2::from_ints(5629, 9764),
    ],
}];

/// Roshan on the demo map: one pit, his home by day and by night, so he
/// never walks; his respawn and drops are the game's.
const DEMO_ROSHAN_LAIR: crate::LairDef = crate::LairDef {
    day: rules::DEMO_ROSHAN_PIT,
    night: rules::DEMO_ROSHAN_PIT,
    moving: None,
    ..crate::ROSHAN_LAIR
};

/// Every playable map, indexed by [`MapId`]: `dota` (0) and `demo` (1).
pub const MAPS: [MapDef; 2] = [DOTA, DEMO];

/// The Dota 2 map (`dota`).
const DOTA: MapDef = MapDef {
    id: DOTA_ID,
    name: "dota",
    fountains: [rules::RADIANT_FOUNTAIN_POS, rules::DIRE_FOUNTAIN_POS],
    fountain_poses: [
        crate::map_data::RADIANT_FOUNTAIN_POSE,
        crate::map_data::DIRE_FOUNTAIN_POSE,
    ],
    courier_spots: Some([rules::RADIANT_COURIER_SPOTS, rules::DIRE_COURIER_SPOTS]),
    home_shops: crate::DOTA_HOME_SHOPS,
    secret_shops: &crate::DOTA_SECRET_SHOPS,
    ancients: [
        Some(rules::RADIANT_ANCIENT_POS),
        Some(rules::DIRE_ANCIENT_POS),
    ],
    ancient_poses: [
        Some(crate::map_data::RADIANT_ANCIENT_POSE),
        Some(crate::map_data::DIRE_ANCIENT_POSE),
    ],
    radiant_towers: &rules::RADIANT_TOWERS,
    radiant_tower_poses: &crate::map_data::RADIANT_TOWER_POSES,
    dire_towers: &rules::DIRE_TOWERS,
    dire_tower_poses: &crate::map_data::DIRE_TOWER_POSES,
    barracks: [&rules::RADIANT_BARRACKS, &rules::DIRE_BARRACKS],
    barracks_poses: [
        &crate::map_data::RADIANT_BARRACKS_POSES,
        &crate::map_data::DIRE_BARRACKS_POSES,
    ],
    fillers: [&rules::RADIANT_FILLERS, &rules::DIRE_FILLERS],
    filler_poses: [
        &crate::map_data::RADIANT_FILLER_POSES,
        &crate::map_data::DIRE_FILLER_POSES,
    ],
    protection: &crate::DOTA_PROTECTION,
    creep_spawns: [rules::RADIANT_CREEP_SPAWNS, rules::DIRE_CREEP_SPAWNS],
    lanes: 3,
    lane_corners: DOTA_CORNERS,
    lane_through_towers: false,
    camps: &crate::CAMPS,
    lairs: &[crate::ROSHAN_LAIR],
    boss_zones: &DOTA_BOSS_ZONES,
    no_wards: crate::DOTA_NO_WARDS,
    outposts: &objective::DOTA_OUTPOSTS,
    watchers: &objective::DOTA_WATCHERS,
    shrines: &objective::DOTA_SHRINES,
    lotus_pools: &crate::DOTA_LOTUS_POOLS,
    twin_gates: &objective::DOTA_TWIN_GATES,
    tormentor_chasms: Some([
        crate::map_data::TORMENTOR_DAY_CHASM,
        crate::map_data::TORMENTOR_NIGHT_CHASM,
    ]),
    base_blockers: &crate::DOTA_BASE_BLOCKERS,
    rune_spots: &DOTA_RUNE_SPOTS,
    hero_starts: [
        &crate::map_data::RADIANT_HERO_STARTS,
        &crate::map_data::DIRE_HERO_STARTS,
    ],
    water_streams: crate::map_data::DOTA_WATER_STREAMS,
    lane_corridors: crate::map_data::DOTA_LANE_CORRIDORS,
};

/// The hero demo map (`demo`): one short lane with a single tower a side, two
/// fountains, Roshan's pit, no Ancients, and the real forest and ground.
/// Everything comes from the game's own `hero_demo_main`, shifted like the big map.
const DEMO: MapDef = MapDef {
    id: DEMO_ID,
    name: "demo",
    secret_shops: &[],
    fountains: [
        rules::DEMO_RADIANT_FOUNTAIN_POS,
        rules::DEMO_DIRE_FOUNTAIN_POS,
    ],
    fountain_poses: [
        crate::map_data::DEMO_RADIANT_FOUNTAIN_POSE,
        crate::map_data::DEMO_DIRE_FOUNTAIN_POSE,
    ],
    courier_spots: Some([
        rules::DEMO_RADIANT_COURIER_SPOTS,
        rules::DEMO_DIRE_COURIER_SPOTS,
    ]),
    home_shops: crate::DEMO_HOME_SHOPS,
    ancients: [None, None],
    ancient_poses: [None, None],
    radiant_towers: &rules::DEMO_RADIANT_TOWERS,
    radiant_tower_poses: &crate::map_data::DEMO_RADIANT_TOWER_POSES,
    dire_towers: &rules::DEMO_DIRE_TOWERS,
    dire_tower_poses: &crate::map_data::DEMO_DIRE_TOWER_POSES,
    barracks: [&[], &[]],
    barracks_poses: [&[], &[]],
    fillers: [&[], &[]],
    filler_poses: [&[], &[]],
    protection: &[],
    creep_spawns: [
        [rules::DEMO_RADIANT_CREEP_SPAWN; 3],
        [rules::DEMO_DIRE_CREEP_SPAWN; 3],
    ],
    lanes: 1,
    lane_corners: DEMO_CORNERS,
    lane_through_towers: false,
    camps: &DEMO_CAMPS,
    lairs: &[DEMO_ROSHAN_LAIR],
    boss_zones: &DEMO_BOSS_ZONES,
    no_wards: &[],
    outposts: &[],
    watchers: &[],
    shrines: &[],
    lotus_pools: &[],
    twin_gates: &[],
    tormentor_chasms: None,
    base_blockers: &[],
    rune_spots: &[],
    hero_starts: [
        &crate::map_data::DEMO_RADIANT_HERO_STARTS,
        &crate::map_data::DEMO_DIRE_HERO_STARTS,
    ],
    water_streams: &[],
    lane_corridors: &[],
};

struct MapEntry {
    def: &'static MapDef,
    default_rules: MatchRules,
}

const fn default_pregame(map: MapId, rate: TickRate) -> u32 {
    let span = if map.0 == DEMO_ID.0 {
        rules::SOLO_MID_PREGAME
    } else {
        rules::DOTA_PREGAME
    };
    rate.ticks(span).count()
}

/// Single authoritative table of supported maps and their default rules.
const MAP_TABLE: [MapEntry; 2] = [
    MapEntry {
        def: &MAPS[0],
        default_rules: MatchRules {
            preset: RulePreset::Default,
            wave_lanes: LaneSet::ALL,
            objectives: SIMULATED_OBJECTIVES,
            runes: SIMULATED_RUNES,
            opening_runes: true,
            pregame_ticks: Ticks::new(default_pregame(DOTA_ID, TickRate::DOTA)),
            universal_shop: false,
            shop_range: rules::SHOP_RANGE,
            free_purchases: false,
            death_limit: 0,
            tower_ends_it: false,
            side_towers_invulnerable: false,
            base_blockers: true,
            simultaneous_end: false,
            default_hero: None,
            fixed_respawn_ticks: None,
            respawn_where_fell: false,
            use_hero_starts: true,
            needs_cheats: false,
            easy_buy: false,
        },
    },
    MapEntry {
        def: &MAPS[1],
        default_rules: MatchRules {
            preset: RulePreset::Default,
            wave_lanes: LaneSet::of(LaneKind::Mid),
            objectives: ObjectiveSet::NONE,
            runes: RuneSet::NONE,
            opening_runes: true,
            pregame_ticks: Ticks::new(default_pregame(DEMO_ID, TickRate::DOTA)),
            // hero_demo/scripts/vscripts/addon_game_mode.lua: SetUseUniversalShopMode(true).
            universal_shop: true,
            shop_range: rules::SHOP_RANGE,
            free_purchases: false,
            death_limit: 0,
            tower_ends_it: false,
            side_towers_invulnerable: false,
            base_blockers: false,
            simultaneous_end: false,
            default_hero: None,
            fixed_respawn_ticks: None,
            respawn_where_fell: false,
            use_hero_starts: false,
            needs_cheats: false,
            easy_buy: false,
        },
    },
];

const fn entry_by_id(id: MapId) -> Option<&'static MapEntry> {
    let mut i = 0;
    while i < MAP_TABLE.len() {
        if MAP_TABLE[i].def.id.0 == id.0 {
            return Some(&MAP_TABLE[i]);
        }
        i += 1;
    }
    None
}

/// Plain default match rules for a map (`dota` 5v5 or `demo` sandbox).
pub const fn default_rules(map: &MapDef) -> MatchRules {
    match entry_by_id(map.id) {
        Some(entry) => entry.default_rules,
        None => MAP_TABLE[0].default_rules,
    }
}

/// 1v1 Solo Mid rules layered on top of a map (normally `dota`): mid-only waves,
/// invulnerable side tier-one towers, two hero deaths or first tower ends the
/// match, 30s pregame, no default objectives or runes, no opening runes, and
/// Shadow Fiend as default hero.
pub const fn solo_mid_rules(map: &MapDef) -> MatchRules {
    MatchRules {
        preset: RulePreset::SoloMid,
        wave_lanes: LaneSet::of(LaneKind::Mid),
        objectives: ObjectiveSet::NONE,
        runes: RuneSet::NONE,
        opening_runes: false,
        pregame_ticks: Ticks::new(rules::SOLO_MID_PREGAME_TICKS),
        universal_shop: map.id.0 == DEMO_ID.0,
        shop_range: rules::SHOP_RANGE,
        free_purchases: false,
        death_limit: SOLO_MID_DEATH_LIMIT,
        tower_ends_it: true,
        side_towers_invulnerable: true,
        base_blockers: false,
        simultaneous_end: true,
        default_hero: Some(HeroId::SHADOW_FIEND),
        fixed_respawn_ticks: None,
        respawn_where_fell: false,
        use_hero_starts: map.id.0 == DOTA_ID.0,
        needs_cheats: false,
        easy_buy: false,
    }
}

/// Dota's Hero Demo (`dota_addons/hero_demo`) rules layered on top of a map:
/// every objective the map holds, no pregame (`SetPreGameTime(0)`),
/// fixed 4s respawn (`SetFixedRespawnTime(4)`) at the side's player start, free
/// universal shop (`SetUseUniversalShopMode(true)`) with every shop in range everywhere
/// (`dota_easybuy 1`), player-start spawns, and cheats required.
pub const fn hero_demo_rules(map: &MapDef) -> MatchRules {
    MatchRules {
        preset: RulePreset::HeroDemo,
        wave_lanes: map.playable_lanes(),
        objectives: map.objectives_held(),
        runes: RuneSet::NONE,
        opening_runes: true,
        // No pregame: the horn sounds on the match's first tick.
        pregame_ticks: Ticks::new(1),
        universal_shop: true,
        shop_range: rules::SHOP_RANGE,
        free_purchases: true,
        death_limit: 0,
        tower_ends_it: false,
        side_towers_invulnerable: false,
        base_blockers: false,
        simultaneous_end: false,
        default_hero: None,
        fixed_respawn_ticks: Some(Ticks::new(rules::dota_ticks(rules::DEMO_RESPAWN))),
        respawn_where_fell: false,
        use_hero_starts: true,
        needs_cheats: true,
        // The addon's `SendToServerConsole("dota_easybuy 1")`.
        easy_buy: true,
    }
}

/// Permanent team-conditioned base blockers active under `rules` on `map`.
#[inline]
pub const fn active_base_blockers(
    map: &MapDef,
    rules: &MatchRules,
) -> &'static [crate::BaseBlockerDef] {
    if rules.base_blockers {
        map.base_blockers
    } else {
        &[]
    }
}

/// Dota 7.42a Captains Mode (`GAMEMODE_CM`) rules layered on top of a map:
/// identical gameplay rules to [`default_rules`], paired with the Captains Mode draft.
pub const fn captains_mode_rules(map: &MapDef) -> MatchRules {
    MatchRules {
        preset: RulePreset::CaptainsMode,
        ..default_rules(map)
    }
}

/// Resolves a named rule preset on top of `map`.
pub const fn preset_rules(map: &MapDef, preset: RulePreset) -> MatchRules {
    match preset {
        RulePreset::Default => default_rules(map),
        RulePreset::SoloMid => solo_mid_rules(map),
        RulePreset::HeroDemo => hero_demo_rules(map),
        RulePreset::CaptainsMode => captains_mode_rules(map),
    }
}

/// Resolves a named rule preset for a validated [`MapId`].
#[inline]
pub fn rules_for(map: MapId, preset: RulePreset) -> MatchRules {
    rules_for_rate(map, preset, TickRate::DOTA)
}

/// Quantize only the preset defaults. Overrides in a MatchInfo already use its tick grid.
pub fn rules_for_rate(map: MapId, preset: RulePreset, rate: TickRate) -> MatchRules {
    let mut setup = preset_rules(map_of(map), preset);
    match preset {
        RulePreset::HeroDemo => setup.fixed_respawn_ticks = Some(rate.ticks(rules::DEMO_RESPAWN)),
        RulePreset::SoloMid => setup.pregame_ticks = rate.ticks(rules::SOLO_MID_PREGAME),
        RulePreset::Default | RulePreset::CaptainsMode => {
            setup.pregame_ticks = Ticks::new(default_pregame(map, rate));
        }
    }
    setup
}

const _: () =
    assert!(SOLO_MID_TICK_CAP == solo_mid_rules(&DOTA).pregame_ticks.count() + SOLO_MID_GAME_TICKS);

/// Looks up a registered map by id, returning `None` for retired (`2`, `3`) or unknown ids.
#[inline]
pub const fn map_by_id(id: MapId) -> Option<&'static MapDef> {
    match entry_by_id(id) {
        Some(entry) => Some(entry.def),
        None => None,
    }
}

fn supported_map_ids() -> String {
    MAP_TABLE
        .iter()
        .map(|entry| format!("{} ('{}')", entry.def.id.0, entry.def.name))
        .collect::<Vec<_>>()
        .join(" or ")
}

fn supported_map_names() -> String {
    MAP_TABLE
        .iter()
        .map(|entry| format!("'{}'", entry.def.name))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// Error returned by [`validate_map_id`] when a wire [`MapId`] is retired or unsupported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MapIdError {
    /// A retired legacy map id that was replaced by a map plus a rule preset.
    #[error(
        "map id {id} is retired; use map '{replacement_map}' (id {replacement_id}) with --rules {rules_preset}"
    )]
    Retired {
        id: u16,
        replacement_map: &'static str,
        replacement_id: u16,
        rules_preset: &'static str,
    },
    /// Any other unrecognized wire map id.
    #[error("unsupported map id {id}; expected {}", supported_map_ids())]
    Unsupported { id: u16 },
}

/// Error returned by [`parse_map_name`] when a CLI map name is retired or unsupported.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MapNameError {
    /// A retired legacy map or mode name that was replaced by `--map` plus `--rules`.
    #[error(
        "unsupported map '{input}'; expected {} (use --map {replacement_map} --rules {rules_preset})",
        supported_map_names()
    )]
    Retired {
        input: String,
        replacement_map: &'static str,
        rules_preset: &'static str,
    },
    /// Any other unrecognized map name.
    #[error("unsupported map '{input}'; expected {}", supported_map_names())]
    Unsupported { input: String },
}

/// Validates a wire [`MapId`], rejecting retired legacy ids (`2`, `3`) and unknown ids
/// with a clear error naming the supported maps and rule presets.
pub fn validate_map_id(id: MapId) -> Result<&'static MapDef, MapIdError> {
    if let Some(map) = map_by_id(id) {
        return Ok(map);
    }
    match id.0 {
        2 => Err(MapIdError::Retired {
            id: 2,
            replacement_map: "dota",
            replacement_id: 0,
            rules_preset: "solo_mid",
        }),
        3 => Err(MapIdError::Retired {
            id: 3,
            replacement_map: "demo",
            replacement_id: 1,
            rules_preset: "hero_demo",
        }),
        other => Err(MapIdError::Unsupported { id: other }),
    }
}

/// Parses a CLI map name (`dota` or `demo`), rejecting numeric ids and retired mode names
/// with a typed error naming the supported values.
pub fn parse_map_name(value: &str) -> Result<MapId, MapNameError> {
    let trimmed = value.trim();
    if let Some(entry) = MAP_TABLE.iter().find(|entry| entry.def.name == trimmed) {
        return Ok(entry.def.id);
    }
    match trimmed {
        "2" | "solo_mid" | "solo-mid" => Err(MapNameError::Retired {
            input: trimmed.to_owned(),
            replacement_map: "dota",
            rules_preset: "solo_mid",
        }),
        "3" | "hero_demo" | "hero-demo" => Err(MapNameError::Retired {
            input: trimmed.to_owned(),
            replacement_map: "demo",
            rules_preset: "hero_demo",
        }),
        _ => Err(MapNameError::Unsupported {
            input: trimmed.to_owned(),
        }),
    }
}

/// The map a match is played on. An unknown id falls back on the Dota map;
/// untrusted wire and CLI entry points must call [`validate_map_id`] first.
#[inline]
pub fn map_of(id: MapId) -> &'static MapDef {
    map_by_id(id).unwrap_or(&MAPS[0])
}

impl MapDef {
    /// Every geometric lane, including lanes without creep waves.
    pub fn lanes(&self) -> impl Iterator<Item = u8> {
        0..self.lanes
    }

    /// The lanes that exist on this map's geometry.
    pub const fn playable_lanes(&self) -> LaneSet {
        let mut set = LaneSet::NONE;
        if self.lanes > 0 {
            set = set.with(LaneKind::Mid);
        }
        if self.lanes > 1 {
            set = set.with(LaneKind::Top);
        }
        if self.lanes > 2 {
            set = set.with(LaneKind::Bot);
        }
        set
    }

    /// The objectives the map has the data to stand up: those it has a
    /// place for.
    pub const fn objectives_held(&self) -> ObjectiveSet {
        let mut held = ObjectiveSet::NONE;
        if !self.outposts.is_empty() {
            held = held.with(ObjectiveKind::Outposts);
        }
        if !self.watchers.is_empty() {
            held = held.with(ObjectiveKind::Watchers);
        }
        if !self.shrines.is_empty() {
            held = held.with(ObjectiveKind::Shrines);
        }
        if !self.lotus_pools.is_empty() {
            held = held.with(ObjectiveKind::LotusPools);
        }
        let mut at = 0;
        while at < self.lairs.len() {
            held = held.with(self.lairs[at].objective);
            at += 1;
        }
        if !self.twin_gates.is_empty() {
            held = held.with(ObjectiveKind::TwinGates);
        }
        if self.tormentor_chasms.is_some() {
            held = held.with(ObjectiveKind::Tormentor);
        }
        held
    }

    /// The kinds of rune the map has spots for: none on a map without any,
    /// the water, power and bounty runes where there are river spots, the
    /// bounty runes alone where there are only jungle ones.
    pub const fn runes_held(&self) -> RuneSet {
        let mut river = false;
        let mut jungle = false;
        let mut at = 0;
        while at < self.rune_spots.len() {
            match self.rune_spots[at].kind {
                crate::RuneSpotKind::River => river = true,
                crate::RuneSpotKind::Jungle(_) => jungle = true,
            }
            at += 1;
        }
        let mut held = RuneSet::NONE;
        if jungle || river {
            held = held.with(dotaoss_proto::RuneKind::Bounty);
        }
        if river {
            held = RuneSet {
                bits: held.bits | crate::POWER_RUNES.bits,
            }
            .with(dotaoss_proto::RuneKind::Water);
        }
        held
    }

    /// The objectives a match on this map may stand up: those it holds the
    /// data for and the simulation plays.
    pub const fn playable_objectives(&self) -> ObjectiveSet {
        self.objectives_held().and(SIMULATED_OBJECTIVES)
    }

    /// The runes a match on this map may spawn: those it has spots for and
    /// the simulation plays.
    pub const fn playable_runes(&self) -> RuneSet {
        self.runes_held().and(SIMULATED_RUNES)
    }

    /// This map's place in per-map tables: its id.
    pub fn index(&self) -> usize {
        self.id.0 as usize
    }
}

/// Pit walls separate sight even for flying viewers (Valve 7.41c).
pub fn pit_sight_clear(pits: &[PitZone], from: Vec2, to: Vec2) -> bool {
    pits.iter()
        .all(|pit| pit.contains(from) == pit.contains(to))
}

/// The ordinary sight this body supplies from its current position.
pub fn pit_vision(
    radius: dotaoss_proto::Fixed,
    pit_blind: bool,
    at: Vec2,
    pits: &[PitZone],
) -> dotaoss_proto::Fixed {
    if pit_blind && pits.iter().any(|zone| zone.contains(at)) {
        dotaoss_proto::Fixed::ZERO
    } else {
        radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_table_drives_id_lookup_validation_default_rules_and_name_parsing() {
        for map in &MAPS {
            assert_eq!(map_by_id(map.id).map(|def| def.id), Some(map.id));
            assert_eq!(validate_map_id(map.id).map(|def| def.id), Ok(map.id));
            assert_eq!(parse_map_name(map.name), Ok(map.id));
            assert_eq!(default_rules(map).preset, RulePreset::Default);
        }
        assert!(default_rules(&MAPS[0]).base_blockers);
        assert!(!default_rules(&MAPS[1]).base_blockers);

        for bad in ["0", "1", "4"] {
            let err = parse_map_name(bad).expect_err("numeric and unknown names must fail");
            assert_eq!(
                err,
                MapNameError::Unsupported {
                    input: bad.to_owned()
                }
            );
            assert_eq!(
                err.to_string(),
                format!("unsupported map '{bad}'; expected 'dota' or 'demo'")
            );
        }
        for retired_mid in ["2", "solo_mid", "solo-mid"] {
            let err = parse_map_name(retired_mid).expect_err("retired solo_mid name must fail");
            assert_eq!(
                err,
                MapNameError::Retired {
                    input: retired_mid.to_owned(),
                    replacement_map: "dota",
                    rules_preset: "solo_mid",
                }
            );
            assert_eq!(
                err.to_string(),
                format!(
                    "unsupported map '{retired_mid}'; expected 'dota' or 'demo' (use --map dota --rules solo_mid)"
                )
            );
        }
        for retired_demo in ["3", "hero_demo", "hero-demo"] {
            let err = parse_map_name(retired_demo).expect_err("retired hero_demo name must fail");
            assert_eq!(
                err,
                MapNameError::Retired {
                    input: retired_demo.to_owned(),
                    replacement_map: "demo",
                    rules_preset: "hero_demo",
                }
            );
            assert_eq!(
                err.to_string(),
                format!(
                    "unsupported map '{retired_demo}'; expected 'dota' or 'demo' (use --map demo --rules hero_demo)"
                )
            );
        }

        let err2 = validate_map_id(MapId(2)).expect_err("retired map id 2 must fail");
        assert_eq!(
            err2,
            MapIdError::Retired {
                id: 2,
                replacement_map: "dota",
                replacement_id: 0,
                rules_preset: "solo_mid",
            }
        );
        assert_eq!(
            err2.to_string(),
            "map id 2 is retired; use map 'dota' (id 0) with --rules solo_mid"
        );

        let err3 = validate_map_id(MapId(3)).expect_err("retired map id 3 must fail");
        assert_eq!(
            err3,
            MapIdError::Retired {
                id: 3,
                replacement_map: "demo",
                replacement_id: 1,
                rules_preset: "hero_demo",
            }
        );
        assert_eq!(
            err3.to_string(),
            "map id 3 is retired; use map 'demo' (id 1) with --rules hero_demo"
        );

        let err99 = validate_map_id(MapId(99)).expect_err("unknown map id must fail");
        assert_eq!(err99, MapIdError::Unsupported { id: 99 });
        assert_eq!(
            err99.to_string(),
            "unsupported map id 99; expected 0 ('dota') or 1 ('demo')"
        );
    }

    #[test]
    fn hero_demo_rules_enable_all_objectives_held_by_each_map() {
        let full = hero_demo_rules(&DOTA);
        assert_eq!(full.objectives, SIMULATED_OBJECTIVES);

        let small = hero_demo_rules(&DEMO);
        assert_eq!(small.objectives, ObjectiveSet::of(ObjectiveKind::Roshan));
    }
}
