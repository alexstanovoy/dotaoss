//! Domain-pure tick projection passes orchestrated by `Converter::build_tick_state`.
//!
//! Each snapshot tick flows linearly through five core passes (followed by an optional
//! `#[cfg(feature = "viewer")]` sixth pass `collect_viewer_state` in `process_tick`):
//! 1. `collect_entities` — index active Source 2 entities, map seats/handles, filter live units,
//!    and snapshot dead hero/courier kits.
//! 2. `read_unit_kit_and_modifiers` — classify unit identity, read abilities/items/talents,
//!    compute `SeenBy`, and project active display effects.
//! 3. `derive_unit_stats_and_statuses` — assemble stat modifiers, compute derived combat/vision
//!    stats, resolve status flags/barriers/actions/templates, and emit `UnitView` rows.
//! 4. `compute_visibility` — update world & planted trees, refresh shared
//!    `dotaoss_core::vision::SightCache`, score ground loot/runes/projectiles, and sort views.
//! 5. `step_combat_and_objectives` — emit objective/teleport/crafting state diffs, build
//!    `PlayerView` + `SlotStats`, assemble `WorldView`, project forecasts, and emit `SideFacts`.

use super::*;
use crate::attack_damage::AttackDamage;
use crate::derived_stats::Mark;
use crate::ground_effects::Spot;
use crate::kit::ChannelInProgress;
use crate::modifiers::{IllusionOrigin, LiveModifier, UnitModifierFlags};
use dotaoss_proto::{
    AbilityView, Angle, CastRates, EffectView, ItemView, MatchClock, ObjectiveKind, OwnPlayerView,
    OwnUnitView, UnitUpgrades,
};

/// Stable identity of one active `modifier_lich_sinister_gaze` application for latching its
/// cast-time caster-to-victim distance across ticks.
fn sinister_gaze_key(modifier: &LiveModifier) -> (u32, i32, i32, u32) {
    (
        modifier.parent_handle,
        modifier.mod_index,
        modifier.serial_num,
        modifier.creation_time.to_bits(),
    )
}

/// Whether a unit of this kind is told as nobody's, though someone planted it: a ward or a banner
/// obeys no one.
fn is_nobodys(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::Ward | UnitKind::WardSentry | UnitKind::Banner
    )
}

/// How large a body is taken to be that the server has no unit for: a hero's size.
const UNKNOWN_HULL: Fixed = Fixed::from_int(24);

/// Immutable tick environment shared across all projection passes.
pub(super) struct SnapshotEnv<'a> {
    pub(super) clock: SnapshotClock,
    pub(super) dt_ticks: u32,
    pub(super) entities: &'a Entities,
    pub(super) tables: &'a StringTables,
    pub(super) gr_ent: &'a Entity,
    pub(super) rad_ent: Option<&'a Entity>,
    pub(super) dire_ent: Option<&'a Entity>,
    pub(super) spec_ent: Option<&'a Entity>,
    pub(super) pr_ent: Option<&'a Entity>,
    pub(super) entity_names_table: Option<&'a dotadem::string_tables::Table>,
    pub(super) unit_names_table: Option<&'a dotadem::string_tables::Table>,
    pub(super) map: &'static dotaoss_core::MapDef,
    pub(super) map_data: &'static crate::map_data::DotaMapData,
    pub(super) schedule: rules::Schedule,
    pub(super) time_of_day_override: Option<TimeOfDayOverride>,
    pub(super) is_night: bool,
    pub(super) name_idx_paths: RefCell<Vec<Option<Option<FieldPath>>>>,
    /// By entity index, each until an event tells that its entity changed.
    pub(super) known_inflictors: RefCell<FxHashMap<u32, KnownInflictor>>,
    pub(super) pid_to_slot_snap: FxHashMap<i32, SlotId>,
}

/// The ability or the item an entity is known to be.
#[derive(Clone, Copy)]
pub(super) struct KnownInflictor {
    handle: Handle,
    inflictor: Inflictor,
}

impl<'a> SnapshotEnv<'a> {
    pub(super) fn resolve_inflictor(&self, raw: u32) -> Option<Inflictor> {
        let handle = Handle::from_raw(raw);
        if !handle.is_valid() {
            return None;
        }
        let known = self.known_inflictors.borrow().get(&handle.index()).copied();
        if let Some(known) = known.filter(|known| known.handle == handle) {
            return Some(known.inflictor);
        }
        let ability = self.entities.by_handle(handle)?;
        let inflictor = self.named_inflictor(ability)?;
        // One out of the recorder's sight may change without an event.
        if ability.is_active() {
            let known = KnownInflictor { handle, inflictor };
            let mut all = self.known_inflictors.borrow_mut();
            all.insert(handle.index(), known);
        }
        Some(inflictor)
    }

    /// The ability or the item an entity is, by its name.
    fn named_inflictor(&self, ability: &Entity) -> Option<Inflictor> {
        let class_id = ability.class_id() as usize;
        let path = {
            let mut cache = self.name_idx_paths.borrow_mut();
            if class_id >= cache.len() {
                cache.resize(class_id + 1, None);
            }
            match cache[class_id] {
                Some(p) => p,
                None => {
                    let p = self
                        .entities
                        .path(ability.class_id(), "m_pEntity.m_nameStringTableIndex")
                        .ok();
                    cache[class_id] = Some(p);
                    p
                }
            }
        }?;
        let key = entity_name_in(ability, Some(&path), self.entity_names_table)?;
        let cat = catalogue();
        cat.item_by_key(key)
            .map(Inflictor::Item)
            .or_else(|| cat.ability_by_key(key).map(Inflictor::Ability))
    }

    pub(super) fn pid_lookup(&self, pid: i32) -> Option<SlotId> {
        self.pid_to_slot_snap.get(&pid).copied()
    }
}

/// Per-seat hero and courier state accumulated across dead/live entity passes.
#[derive(Default)]
pub(super) struct SeatTickState {
    dead_hero_kits: FxHashMap<SlotId, Kit>,
    dead_hero_level: FxHashMap<SlotId, u8>,
    dead_hero_mana_rate: FxHashMap<SlotId, i32>,
    dead_neutral_potency: FxHashMap<SlotId, i32>,
    hero_talents: BTreeMap<SlotId, dotaoss_proto::TalentView>,
    hero_upgrades: FxHashMap<SlotId, (dotaoss_proto::HeroUpgrades, bool)>,
    hero_is_dead: FxHashMap<SlotId, bool>,
    seat_respawn_ticks: FxHashMap<SlotId, u32>,
    seat_current_neutral: FxHashMap<SlotId, NeutralEquipmentView>,
    dead_courier_info: FxHashMap<SlotId, (Vec<Option<ItemView>>, u32)>,
    seat_stash: FxHashMap<SlotId, Vec<Option<ItemView>>>,
    seat_backpack: FxHashMap<SlotId, BackpackView>,
    seat_respawn_penalty: FxHashMap<SlotId, u32>,
    seat_bottled_rune: FxHashMap<SlotId, Option<RuneKind>>,
}

/// Which wave a creep or a siege engine marches in, by its unit name
/// (`npc_dota_goodguys_siege_upgraded_mega`).
pub(super) fn wave_creep_tier(name: &str) -> CreepTier {
    if name.contains("upgraded_mega") {
        CreepTier::Mega
    } else if name.contains("upgraded") {
        CreepTier::Super
    } else {
        CreepTier::Normal
    }
}

/// Candidate unit selected during Pass 1 for Pass 2 & Pass 3 projection.
type CandidateUnit<'a> = (&'a Entity, (f64, f64), u32, u64, i32);

/// Saved activity derivation context for units whose final `move_speed` is resolved in
/// `finalize_built_units` (tethered Io and Elder Titan's Astral Spirit).
#[cfg(feature = "viewer")]
#[derive(Clone, Copy)]
struct DeferredActivity {
    moving: bool,
    hasted: bool,
    flies: bool,
    cast_speed: crate::derived_stats::CastSpeed,
}

#[cfg(not(feature = "viewer"))]
#[derive(Clone, Copy)]
struct DeferredActivity;

/// Who holds whom by a Tether.
#[derive(Default)]
struct Tethers {
    /// Its caster, and which of the units built it holds.
    links: Vec<(EntityId, usize)>,
    /// Which of the units built cast one, what their speed comes of, and their activity inputs.
    paces: Vec<(usize, crate::derived_stats::Pace, DeferredActivity)>,
}

/// Output of Pass 1 (`collect_entities`).
pub(super) struct CollectedEntities<'a> {
    active_entities: Vec<&'a Entity>,
    handle_to_team: FxHashMap<u32, Team>,
    alive_reveal_handles: FxHashSet<u32>,
    handle_to_eid: FxHashMap<u32, EntityId>,
    illusion_origins: FxHashMap<u32, IllusionOrigin>,
    sight_markers: Vec<(usize, Vec2, [i32; 2], bool)>,
    primary_hero_by_handle: FxHashMap<Handle, SeatInfo>,
    courier_by_handle: FxHashMap<Handle, SeatInfo>,
    candidate_units: Vec<CandidateUnit<'a>>,
    visible_unit_set: FxHashMap<u32, EntityId>,
    visible_handle_set: FxHashMap<u32, EntityId>,
    standing_barracks: [u8; 2],
    power_cogs: Vec<(u32, Vec2)>,
    tidehunter_anchors: Vec<(u32, Option<u32>, Team, Vec2)>,
    seats: SeatTickState,
}

/// Intermediate per-unit output from Pass 2 (`read_unit_kit_and_modifiers`) consumed by Pass 3.
struct UnitKitAndModifiers<'a> {
    ent: &'a Entity,
    idx: u32,
    sx: f64,
    sy: f64,
    pos: Vec2,
    facing: Angle,
    effects_bits: u32,
    state64: u64,
    max_hp: i32,
    eid: EntityId,
    team: Team,
    base: UnitStats,
    npc_name: Option<&'a str>,
    unit_kind: UnitKind,
    hero_opt: Option<HeroId>,
    neutral_opt: Option<NeutralId>,
    owner_opt: Option<SlotId>,
    creep_tier: Option<CreepTier>,
    is_primary_hero: bool,
    is_illusion_body: bool,
    lit_for: Option<Team>,
    mod_flags: UnitModifierFlags,
    level: u8,
    abilities: Vec<AbilityView>,
    hidden_abilities: Vec<AbilityView>,
    items: Vec<Option<ItemView>>,
    town_portal: Option<ItemView>,
    cast: Option<crate::kit::CastInProgress>,
    channel: Option<ChannelInProgress>,
    active_item: Option<ItemSlot>,
    item_channel_elapsed: Option<u32>,
    hero_neutral_snap: Option<NeutralEquipmentView>,
    neutral_potency: i32,
    stolen_abilities: Vec<AbilityId>,
    hero_learned_talents: Option<Talents>,
    seen_by: SeenBy,
    effects: Vec<EffectView>,
}

/// Output of Passes 2 & 3 (`build_units`).
pub(super) struct BuiltUnits {
    units: Vec<UnitView>,
    units_by_src_idx: FxHashMap<u32, (EntityId, (f64, f64), usize)>,
    pools: Vec<PoolView>,
    side_images: Vec<(EntityId, EntityId)>,
    tower_targets: FxHashMap<EntityId, EntityId>,
    last_attack_times: FxHashMap<EntityId, f32>,
    meat_hook_caught: Vec<(EntityId, EntityId)>,
    stolen_abilities: FxHashMap<EntityId, Vec<AbilityId>>,
    neutral_potency: FxHashMap<EntityId, i32>,
    bex_horrors: Vec<(usize, u32)>,
    /// Whether anyone channels a warp through a Twin Gate.
    gates_are_in_use: bool,
}

/// Output of Pass 4 (`compute_visibility`).
pub(super) struct VisibilityPassOutput {
    felled_trees: Vec<u32>,
    planted_trees: Vec<PlantedTreeView>,
    team_vision_sources: [Vec<PointSight>; 2],
    loot: Vec<LootView>,
    runes: Vec<RuneView>,
    public_ground: BTreeMap<Handle, ItemId>,
    eid_to_u_idx: FxHashMap<EntityId, usize>,
    projectiles: Vec<dotaoss_proto::ProjectileView>,
}

fn has_active_modifier(
    modifiers: &ModifierTracker,
    entity: &Entity,
    name: &str,
    now_secs: f32,
    tables: &StringTables,
) -> bool {
    modifiers
        .for_entity(entity.index(), entity.handle().raw())
        .any(|modifier| {
            modifiers.modifier_name(modifier, tables) == Some(name) && modifier.holds(now_secs)
        })
}

fn neutral_artifact_potency(
    ent: &Entity,
    item_paths_by_slot: &[Option<FieldPath>],
    entities: &Entities,
    kit_cache: &mut KitFieldCache,
    is_illusion: bool,
) -> i32 {
    if is_illusion {
        return 100;
    }
    let Some(handle) = item_paths_by_slot
        .get(dotaoss_proto::NEUTRAL_SLOT)
        .and_then(|p| read_u32(ent, p.as_ref()))
        .map(Handle::from_raw)
        .filter(|h| h.is_valid())
    else {
        return 100;
    };
    let Some(item_ent) = entities.by_handle(handle) else {
        return 100;
    };
    let paths = kit_cache.item_paths(entities, item_ent.class_id());
    if read_u32(item_ent, paths.level.as_ref()).unwrap_or(1) > 1 {
        crate::derived_stats::curio_potency()
    } else {
        100
    }
}

fn stolen_abilities_of(
    ent: &Entity,
    ability_places: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    kit_cache: &mut KitFieldCache,
) -> Vec<AbilityId> {
    let mut stolen = Vec::new();
    for path in ability_places.iter().flatten() {
        let Some(handle) = read_u32(ent, Some(path))
            .map(Handle::from_raw)
            .filter(|h| h.is_valid())
        else {
            continue;
        };
        let Some(ab_ent) = entities.by_handle(handle) else {
            continue;
        };
        let paths = kit_cache.ability_paths(entities, ab_ent.class_id());
        if read_bool(ab_ent, paths.stolen.as_ref()).unwrap_or(false)
            && let Some(key) = crate::kit::resolve_ability_key(ab_ent, paths, tables)
            && let Some(id) = catalogue().ability_by_key(key)
        {
            stolen.push(id);
        }
    }
    stolen
}

/// Whether a seat's hero lies dead: its body tells, and the respawn time on the scoreboard, a frame
/// late when one comes back, stands in only for a body that tells nothing.
fn hero_lies_dead(life_state: Option<u32>, respawn_secs: i32) -> bool {
    life_state.map_or(respawn_secs > 0, |state| state != 0)
}

fn owner_hero_body<'a>(
    layouts: &FxHashMap<u32, UnitClassLayout>,
    entities: &'a Entities,
    entity: &Entity,
    layout: &UnitClassLayout,
) -> Option<&'a Entity> {
    [layout.owner_npc.as_ref(), layout.owner_entity.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|path| entity.handle_at(path))
        .filter_map(|owner_handle| entities.by_handle(owner_handle))
        .find(|owner| {
            layouts
                .get(&owner.class_id())
                .is_some_and(|layout| matches!(layout.kind, ClassKind::Hero(_)))
        })
}

impl Converter {
    pub(super) fn build_snapshot_env<'a>(
        &mut self,
        clock: SnapshotClock,
        dt_ticks: u32,
        entities: &'a Entities,
        tables: &'a StringTables,
        gr_ent: &'a Entity,
    ) -> SnapshotEnv<'a> {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let pregame_ticks = dotaoss_core::default_rules(map).pregame_ticks.count();
        let schedule = rules::Schedule {
            horn: pregame_ticks,
        };
        let base_night = dotaoss_core::time_of_day(clock.dotaoss_tick, schedule).night;
        let ns_night =
            read_bool(gr_ent, self.gamerules.is_nightstalker_night.as_ref()).unwrap_or(false);
        let temp_night =
            read_bool(gr_ent, self.gamerules.is_temporary_night.as_ref()).unwrap_or(false);
        let temp_day = read_bool(gr_ent, self.gamerules.is_temporary_day.as_ref()).unwrap_or(false);
        let time_of_day_override = if temp_day {
            Some(TimeOfDayOverride::Day)
        } else if ns_night || temp_night {
            Some(TimeOfDayOverride::Night)
        } else {
            None
        };
        let is_night =
            time_of_day_override.map_or(base_night, |phase| phase == TimeOfDayOverride::Night);
        SnapshotEnv {
            clock,
            dt_ticks,
            entities,
            tables,
            gr_ent,
            rad_ent: self.radiant_data.handle.and_then(|h| entities.by_handle(h)),
            dire_ent: self.dire_data.handle.and_then(|h| entities.by_handle(h)),
            spec_ent: self
                .spectator_data
                .handle
                .and_then(|h| entities.by_handle(h)),
            pr_ent: self
                .player_resource
                .handle
                .and_then(|h| entities.by_handle(h)),
            entity_names_table: tables.by_name("EntityNames"),
            unit_names_table: tables.by_name("UnitNames"),
            map,
            map_data: self.map_data,
            schedule,
            time_of_day_override,
            is_night,
            name_idx_paths: std::mem::take(&mut self.name_idx_paths),
            known_inflictors: std::mem::take(&mut self.known_inflictors),
            pid_to_slot_snap: self.player_id_to_slot.clone(),
        }
    }

    /// Pass 1: index active Source 2 entities, map primary heroes/couriers, select candidate live
    /// units (truncated to `MAX_VIEW_UNITS`), read dead hero/courier kits, and count Meepo
    /// Geomancy groups.
    pub(super) fn collect_entities<'a>(
        &mut self,
        env: &SnapshotEnv<'a>,
        events: &mut Vec<EventKind>,
    ) -> CollectedEntities<'a> {
        let now_secs = env.clock.now_secs;

        // Keep the decoder's index order while excluding classes that cannot supply view rows.
        let active_entities: Vec<&Entity> = env
            .entities
            .iter()
            .filter(|e| e.is_active())
            .filter(|entity| {
                let class_id = entity.class_id();
                if let Some(layout) = self.layouts.get(&class_id) {
                    return layout.is_in_play();
                }
                let layout = UnitClassLayout::resolve(env.entities, class_id);
                self.layouts.entry(class_id).or_insert(layout).is_in_play()
            })
            .collect();

        // First pass: map source entity index -> stable EntityId + team for all live units so
        // modifier casters, projectiles, and visibility lookups are 100% consistent.
        let most = active_entities.len();
        let mut live_unit_ids: FxHashMap<u32, EntityId> =
            FxHashMap::with_capacity_and_hasher(most, FxBuildHasher);
        let mut handle_to_team: FxHashMap<u32, Team> =
            FxHashMap::with_capacity_and_hasher(most, FxBuildHasher);
        let mut alive_reveal_handles: FxHashSet<u32> =
            FxHashSet::with_capacity_and_hasher(most, FxBuildHasher);
        let mut handle_to_eid: FxHashMap<u32, EntityId> =
            FxHashMap::with_capacity_and_hasher(most, FxBuildHasher);
        let mut illusion_origins = FxHashMap::default();
        let mut sight_markers = Vec::new();
        for &ent in &active_entities {
            let idx = ent.index();
            let (layout_kind, team_path, life_state_path, name_idx, unit_name_st_idx, is_thinker) = {
                let Some(layout) = self.layouts.get(&ent.class_id()) else {
                    continue;
                };
                (
                    layout.kind,
                    layout.team,
                    layout.life_state,
                    layout.name_idx,
                    layout.unit_name_st_idx,
                    layout.is_thinker,
                )
            };
            if is_thinker {
                // Thinker entities (`CDOTA_BaseNPC`) carry caster/aura team for true-sight
                // reveals (Dust, Zeus Cloud, Lightning Bolt) and ground zones.
                if let Some(team) = read_i32(ent, team_path.as_ref()).and_then(team_from_dota) {
                    handle_to_team.insert(ent.handle().raw(), team);
                    alive_reveal_handles.insert(ent.handle().raw());
                }
                continue;
            }
            if matches!(layout_kind, ClassKind::Ignore | ClassKind::PlayerController) {
                continue;
            }
            if matches!(layout_kind, ClassKind::Additive | ClassKind::PointVision) {
                let additive_name = (layout_kind == ClassKind::Additive)
                    .then(|| {
                        unit_name_in(
                            ent,
                            unit_name_st_idx.as_ref(),
                            name_idx.as_ref(),
                            env.unit_names_table,
                            env.entity_names_table,
                        )
                    })
                    .flatten();
                if !is_combat_additive(additive_name) {
                    let remnant = additive_name == Some(STATIC_REMNANT_MARKER);
                    let grants_sight = layout_kind == ClassKind::PointVision
                        || additive_name.is_some_and(|name| POINT_VISION_ADDITIVES.contains(&name));
                    if grants_sight
                        && read_u32(ent, life_state_path.as_ref()).unwrap_or_default() == 0
                        && let Some(side) = read_i32(ent, team_path.as_ref())
                            .and_then(team_from_dota)
                            .and_then(dotaoss_core::side_index)
                        && let Some(layout) = self.layouts.get(&ent.class_id())
                        && let Some(pos) = layout.pos.read_vec2(env.entities, ent)
                    {
                        // Spell actors can grant sight and parent effects without being combat units.
                        handle_to_team.insert(ent.handle().raw(), SCAN_TEAMS[side]);
                        alive_reveal_handles.insert(ent.handle().raw());
                        let [default_day, default_night] = if remnant {
                            let data =
                                &dotaoss_core::heroes::storm_spirit::data::STORM_SPIRIT_STATIC_REMNANT_V;
                            [
                                data.static_remnant_vision_radius_day.first().int(),
                                data.static_remnant_vision_radius_night.first().int(),
                            ]
                        } else {
                            [0; 2]
                        };
                        let day = read_i32(ent, layout.day_vision.as_ref())
                            .filter(|&radius| radius > 0)
                            .unwrap_or(default_day);
                        let night = read_i32(ent, layout.night_vision.as_ref())
                            .filter(|&radius| radius > 0)
                            .unwrap_or(default_night);
                        let state = layout
                            .unit_state64
                            .as_ref()
                            .and_then(|path| ent.u64(path))
                            .unwrap_or_default();
                        let flying = remnant
                            || state & (unit_state::FLYING | unit_state::FORCED_FLYING_VISION) != 0;
                        sight_markers.push((side, pos, [day, night], flying));
                    }
                    continue;
                }
            }
            if matches!(layout_kind, ClassKind::Hero(Some(_)))
                && !self
                    .active_seats
                    .iter()
                    .any(|seat| seat.hero_handle == Some(ent.handle()))
                && let Some((created_at, origin)) =
                    self.modifiers
                        .illusion_birth(ent.handle(), now_secs, env.tables, |raw| {
                            env.resolve_inflictor(raw)
                        })
                && self.note_illusion_birth(ent.handle(), created_at)
                && let Some(origin) = origin
            {
                illusion_origins.insert(idx, origin);
            }
            let eid = self.entity_id(ent);
            let raw_handle = ent.handle().raw();
            let team = read_i32(ent, team_path.as_ref())
                .and_then(team_from_dota)
                .unwrap_or(Team::Neutral);
            handle_to_team.insert(raw_handle, team);
            self.source_events
                .tick_memory
                .handle_team_cache
                .insert(raw_handle, team);
            if read_u32(ent, life_state_path.as_ref()).unwrap_or(0) == 0 {
                alive_reveal_handles.insert(raw_handle);
            }
            if !matches!(
                layout_kind,
                ClassKind::GroundItem | ClassKind::Rune | ClassKind::TempTree
            ) {
                live_unit_ids.insert(idx, eid);
                handle_to_eid.insert(raw_handle, eid);
            }
        }

        // Map primary hero entity handle -> SeatInfo, and courier entity handle -> SeatInfo.
        // Validate that each claimed primary hero handle points to an actual Hero entity,
        // prefer the seat whose roster hero matches the entity class, and never allow a
        // corrupt aliased handle to overwrite an already-claimed seat's primary hero.
        let mut primary_hero_by_handle: FxHashMap<Handle, SeatInfo> = FxHashMap::default();
        let mut courier_by_handle: FxHashMap<Handle, SeatInfo> = FxHashMap::default();
        for pass in [true, false] {
            for seat in &self.active_seats {
                let Some(h) = seat.hero_handle else {
                    continue;
                };
                if primary_hero_by_handle.contains_key(&h) {
                    continue;
                }
                let Some(ent) = env.entities.by_handle(h) else {
                    continue;
                };
                let Some(layout) = self.layouts.get(&ent.class_id()) else {
                    continue;
                };
                let matches_hero = match layout.kind {
                    ClassKind::Hero(Some(cls_hero)) => !pass || cls_hero == seat.hero,
                    ClassKind::Hero(None) => !pass,
                    _ => false,
                };
                if matches_hero {
                    primary_hero_by_handle.insert(h, *seat);
                    handle_to_team.insert(h.raw(), seat.team);
                    self.source_events
                        .tick_memory
                        .handle_team_cache
                        .insert(h.raw(), seat.team);
                }
            }
        }
        for seat in &self.active_seats {
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, env.rad_ent),
                Team::Dire => (&self.dire_data, env.dire_ent),
                Team::Neutral | Team::Demo => (&self.radiant_data, None),
            };
            if let Some(td) = td_ent
                && let Some(ch) = td_paths.courier_handle[seat.team_slot]
                    .as_ref()
                    .and_then(|p| td.handle_at(p))
                    .filter(|h| h.is_valid())
            {
                courier_by_handle.insert(ch, *seat);
            }
        }

        let mut seats = SeatTickState::default();

        // Reset entity->slot caches for orders (rebuilt from live & dead units below).
        self.unit_ability_entity_map.clear();
        self.unit_ability_id_map.clear();
        self.ability_entity_map.clear();
        self.unit_item_entity_map.clear();
        self.item_entity_map.clear();

        // Determine which units will actually appear in `view.units` FIRST, so modifier casters
        // are guaranteed to reference only visible units in `view.units`!
        let mut candidate_units = Vec::new();
        let mut live_creeps = FxHashSet::default();
        for &ent in &active_entities {
            let idx = ent.index();
            let handle = ent.handle();
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            if !has_spawned(ent, layout, &mut self.drawn_creeps, &mut live_creeps) {
                continue;
            }
            match layout.kind {
                ClassKind::Ignore | ClassKind::PlayerController => continue,
                ClassKind::GroundItem
                | ClassKind::Rune
                | ClassKind::TempTree
                | ClassKind::PointVision => continue,
                ClassKind::Additive if !live_unit_ids.contains_key(&idx) => continue,
                _ => {}
            }
            let told_life_state = read_u32(ent, layout.life_state.as_ref());
            let life_state = told_life_state.unwrap_or(0);
            let effects_bits = read_u32(ent, layout.effects.as_ref()).unwrap_or(0);
            let state64 = layout
                .unit_state64
                .as_ref()
                .and_then(|p| ent.u64(p))
                .unwrap_or(0);
            let max_hp = read_i32(ent, layout.max_hp.as_ref()).unwrap_or(0);
            let is_primary_hero = primary_hero_by_handle.contains_key(&handle);
            let is_courier = courier_by_handle.contains_key(&handle);

            // Check hero / courier alive status.
            if is_primary_hero {
                let seat = primary_hero_by_handle[&handle];
                let eid = live_unit_ids[&idx];
                self.hero_entity_id.insert(seat.slot, eid);
                if let Some(def) = dotaoss_core::hero_def(seat.hero) {
                    self.hero_key_map
                        .insert(def.key, (seat.slot, eid, seat.team));
                }
                let respawn_secs = env
                    .pr_ent
                    .and_then(|pr| {
                        read_i32(
                            pr,
                            self.player_resource.respawn_secs[seat.player_id].as_ref(),
                        )
                    })
                    .unwrap_or(0);
                let dead = hero_lies_dead(told_life_state, respawn_secs);
                seats.hero_is_dead.insert(seat.slot, dead);
                if dead {
                    if let Some(level) = read_unit_level(ent, layout.level.as_ref()) {
                        observe_hero_level(
                            &mut self.prev_hero_level,
                            seat.slot,
                            eid,
                            level,
                            false,
                            events,
                        );
                    }
                    self.hero_died_at_secs.entry(seat.slot).or_insert(now_secs);
                    let rt = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                    if rt > 0.0 {
                        seats
                            .seat_respawn_ticks
                            .insert(seat.slot, deadline_to_ticks_left(rt, now_secs));
                    }
                    continue;
                }
                self.hero_died_at_secs.remove(&seat.slot);
            } else if is_courier {
                let respawn_time = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs);
                if life_state != 0 || respawn_ticks > 0 {
                    continue;
                }
            } else {
                // Keep the sheets of live actors during banishment. Hidden helpers are not
                // actor rows. Objectives and tactical summons also have zero-HP representations.
                if life_state != 0 {
                    continue;
                }
                if effects_bits & unit_state::EF_NODRAW != 0
                    && is_put_away_undrawn(&layout.class_name)
                {
                    continue;
                }
                if !matches!(
                    layout.kind,
                    ClassKind::Shrine
                        | ClassKind::LotusPool
                        | ClassKind::TwinGate
                        | ClassKind::Watcher
                        | ClassKind::Outpost
                ) && !is_exempt_tactical_summon(&layout.class_name)
                    && (max_hp <= 0
                        || (!can_hide_world_body(layout)
                            && (effects_bits & unit_state::EF_NODRAW != 0
                                || state64 & unit_state::OUT_OF_GAME != 0)))
                {
                    continue;
                }
                // Pre-allocated dormant hero dummy entities (notably Monkey King's Wukong's
                // Command soldiers before casting) stand alive with `EF_NODRAW | OUT_OF_GAME`
                // and `modifier_monkey_king_fur_army_soldier_hidden` from Level 1.
                if matches!(layout.kind, ClassKind::Hero(_))
                    && (self.modifiers.has_mk_hidden_soldier(
                        idx,
                        handle.raw(),
                        now_secs,
                        env.tables,
                    ) || (effects_bits & unit_state::EF_NODRAW != 0
                        && state64 & unit_state::OUT_OF_GAME != 0
                        && state64 & unit_state::INVULNERABLE != 0
                        && state64 & unit_state::UNTARGETABLE != 0
                        && !self
                            .modifiers
                            .unit_flags(idx, handle.raw(), now_secs, env.tables)
                            .banish_nodraw_exempt))
                {
                    continue;
                }
            }
            if let Some(source_pos) = layout.pos.read_source2(env.entities, ent) {
                candidate_units.push((ent, source_pos, effects_bits, state64, max_hp));
            }
        }

        self.drawn_creeps
            .retain(|handle| live_creeps.contains(handle));

        // Deduplicate live owned couriers so each seat stands with at most one live courier,
        // preferring the handle registered in team data when present.
        let mut chosen_courier_for_seat: [Option<Handle>; dotaoss_proto::MAX_SEATS] =
            [None; dotaoss_proto::MAX_SEATS];
        for &(ent, ..) in &candidate_units {
            if self
                .layouts
                .get(&ent.class_id())
                .is_none_or(|l| l.kind != ClassKind::Courier)
            {
                continue;
            }
            if let Some(seat) = courier_by_handle.get(&ent.handle()) {
                let slot_i = usize::from(seat.slot.index());
                if slot_i < chosen_courier_for_seat.len()
                    && chosen_courier_for_seat[slot_i].is_none()
                {
                    chosen_courier_for_seat[slot_i] = Some(ent.handle());
                }
            }
        }
        candidate_units.retain(|&(ent, ..)| {
            let Some(slot) = self.courier_owner_slot(
                ent,
                &courier_by_handle,
                &primary_hero_by_handle,
                &handle_to_team,
            ) else {
                return true;
            };
            let handle = ent.handle();
            let slot_i = usize::from(slot.index());
            if slot_i >= chosen_courier_for_seat.len() {
                return true;
            }
            match chosen_courier_for_seat[slot_i] {
                None => {
                    chosen_courier_for_seat[slot_i] = Some(handle);
                    true
                }
                Some(chosen) => chosen == handle,
            }
        });

        // Prioritize primary heroes, clones/couriers/Spirit Bear, structures/objectives, and
        // wards/summons ahead of lane/neutral creeps before truncating to `MAX_VIEW_UNITS`.
        if candidate_units.len() > MAX_VIEW_UNITS {
            candidate_units.sort_by_key(|&(ent, ..)| {
                let handle = ent.handle();
                if primary_hero_by_handle.contains_key(&handle) {
                    return 0u8;
                }
                match self.layouts.get(&ent.class_id()).map(|l| l.kind) {
                    Some(ClassKind::Hero(_) | ClassKind::Courier | ClassKind::SpiritBear) => 1,
                    Some(
                        ClassKind::Ancient
                        | ClassKind::Barracks
                        | ClassKind::Tower
                        | ClassKind::Fountain
                        | ClassKind::Roshan
                        | ClassKind::Tormentor
                        | ClassKind::Outpost
                        | ClassKind::Watcher
                        | ClassKind::Shrine
                        | ClassKind::LotusPool
                        | ClassKind::TwinGate
                        | ClassKind::Filler,
                    ) => 2,
                    Some(
                        ClassKind::WardObserver
                        | ClassKind::WardSentry
                        | ClassKind::Banner
                        | ClassKind::Summon
                        | ClassKind::Additive,
                    ) => 3,
                    _ => 4,
                }
            });
            candidate_units.truncate(MAX_VIEW_UNITS);
        }
        let (visible_unit_set, visible_handle_set) = build_visible_unit_sets(
            candidate_units
                .iter()
                .map(|&(ent, ..)| (ent.index(), ent.handle().raw())),
            &live_unit_ids,
            MAX_VIEW_UNITS,
        );
        let live_courier_seats = chosen_courier_for_seat
            .map(|chosen| chosen.is_some_and(|h| visible_handle_set.contains_key(&h.raw())));

        let mut standing_barracks = [0u8; 2];
        let mut power_cogs = Vec::new();
        let mut tidehunter_anchors = Vec::new();
        for &(ent, (sx, sy), _, _, max_hp) in &candidate_units {
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            let hp = read_i32(ent, layout.hp.as_ref()).unwrap_or(max_hp);
            if hp <= 0 {
                continue;
            }
            let team = handle_to_team
                .get(&ent.handle().raw())
                .copied()
                .unwrap_or(Team::Neutral);
            if layout.kind == ClassKind::Barracks && matches!(team, Team::Radiant | Team::Dire) {
                let bucket = team_bucket(team);
                standing_barracks[bucket] = standing_barracks[bucket].saturating_add(1);
            }
            let npc_name = unit_name_in(
                ent,
                layout.unit_name_st_idx.as_ref(),
                layout.name_idx.as_ref(),
                env.unit_names_table,
                env.entity_names_table,
            );
            if npc_name == Some("npc_dota_rattletrap_cog") {
                let cog_owner = owner_hero_body(&self.layouts, env.entities, ent, layout)
                    .map(|owner| owner.handle().raw())
                    .or_else(|| {
                        [layout.owner_npc.as_ref(), layout.owner_entity.as_ref()]
                            .into_iter()
                            .flatten()
                            .find_map(|path| ent.handle_at(path).map(|handle| handle.raw()))
                    });
                if let Some(cog_owner) = cog_owner {
                    power_cogs.push((cog_owner, source2_to_vec2(sx, sy)));
                }
            }
            if npc_name == Some("npc_dota_unit_tidehunter_anchor") {
                let anchor_owner = owner_hero_body(&self.layouts, env.entities, ent, layout)
                    .map(|owner| owner.handle().raw())
                    .or_else(|| {
                        [layout.owner_npc.as_ref(), layout.owner_entity.as_ref()]
                            .into_iter()
                            .flatten()
                            .find_map(|path| {
                                ent.handle_at(path)
                                    .filter(|handle| handle.is_valid())
                                    .map(Handle::raw)
                            })
                    });
                tidehunter_anchors.push((
                    ent.handle().raw(),
                    anchor_owner,
                    team,
                    source2_to_vec2(sx, sy),
                ));
            }
        }

        for side_idx in 0..2 {
            if self.source_events.tick_memory.prev_standing_barracks[side_idx] > 0
                && standing_barracks[side_idx] == 0
            {
                let winner_idx = 1 - side_idx;
                if !self.mega_creeps_emitted[winner_idx] && events.len() < MAX_EVENTS_PER_BATCH {
                    self.mega_creeps_emitted[winner_idx] = true;
                    events.push(EventKind::MegaCreeps {
                        team: SCAN_TEAMS[winner_idx],
                    });
                }
            }
        }
        self.source_events.tick_memory.prev_standing_barracks = standing_barracks;

        self.read_dead_seat_kits(
            env,
            &courier_by_handle,
            &visible_handle_set,
            &live_courier_seats,
            &mut seats,
        );

        CollectedEntities {
            active_entities,
            handle_to_team,
            alive_reveal_handles,
            handle_to_eid,
            illusion_origins,
            sight_markers,
            primary_hero_by_handle,
            courier_by_handle,
            candidate_units,
            visible_unit_set,
            visible_handle_set,
            standing_barracks,
            power_cogs,
            tidehunter_anchors,
            seats,
        }
    }

    fn courier_owner_slot(
        &self,
        ent: &dotadem::Entity,
        courier_by_handle: &FxHashMap<Handle, SeatInfo>,
        primary_hero_by_handle: &FxHashMap<Handle, SeatInfo>,
        handle_to_team: &FxHashMap<u32, Team>,
    ) -> Option<SlotId> {
        let layout = self.layouts.get(&ent.class_id())?;
        if layout.kind != ClassKind::Courier {
            return None;
        }
        let handle = ent.handle();
        let team = handle_to_team
            .get(&handle.raw())
            .copied()
            .unwrap_or(Team::Neutral);
        courier_by_handle
            .get(&handle)
            .map(|s| s.slot)
            .or_else(|| self.resolve_unit_owner(ent, layout, primary_hero_by_handle, team))
    }

    fn read_dead_seat_kits(
        &mut self,
        env: &SnapshotEnv<'_>,
        courier_by_handle: &FxHashMap<Handle, SeatInfo>,
        visible_handle_set: &FxHashMap<u32, EntityId>,
        live_courier_seats: &[bool; dotaoss_proto::MAX_SEATS],
        seats: &mut SeatTickState,
    ) {
        let now_secs = env.clock.now_secs;
        let pid_lookup = |pid: i32| env.pid_lookup(pid);

        // Extract dead hero kits & dead courier bags for seats whose hero/courier did not stand.
        for seat in self.active_seats.clone() {
            if seats.hero_is_dead.get(&seat.slot).copied().unwrap_or(false)
                && let Some(h_handle) = seat.hero_handle
                && let Some(ent) = env.entities.by_handle(h_handle)
                && let Some(layout) = self.layouts.get(&ent.class_id())
            {
                let h_idx = ent.index();
                let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
                let hero_level = read_u32(ent, layout.level.as_ref())
                    .filter(|&l| l > 0)
                    .or_else(|| {
                        env.pr_ent.and_then(|pr| {
                            read_u32(pr, self.player_resource.level[seat.player_id].as_ref())
                        })
                    })
                    .unwrap_or(1)
                    .clamp(1, 30) as u8;
                seats.dead_hero_level.insert(seat.slot, hero_level);
                let mut mod_flags =
                    self.modifiers
                        .unit_flags(h_idx, ent.handle().raw(), now_secs, env.tables);
                if let Some(watch) = self.scepter_choices.get(&seat.slot) {
                    mod_flags.upgrades.scepter_option = watch.option();
                }
                let raw_scepter_active = mod_flags.scepter_active;
                if seat.hero == HeroId::INVOKER && mod_flags.upgrades.scepter_option == 0 {
                    mod_flags.scepter_active = false;
                }
                let s2_reincarnating =
                    read_bool(ent, layout.reincarnating.as_ref()).unwrap_or(false);
                let pen_secs = read_f32(ent, layout.respawn_penalty.as_ref()).unwrap_or(0.0);
                if pen_secs > 0.0 {
                    seats
                        .seat_respawn_penalty
                        .insert(seat.slot, secs_to_ticks(pen_secs));
                }
                let died_at = self.hero_died_at_secs.get(&seat.slot).copied();
                let mut kit_snap = read_hero_kit(
                    ent,
                    seat.hero,
                    seat.slot,
                    hero_level,
                    ab_pts,
                    false,
                    true,
                    died_at,
                    mod_flags,
                    layout.ability_places(ent),
                    &layout.items,
                    env.entities,
                    env.tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.kit_history,
                    &mut self.backpack_seen_items,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                if let Some(option) = observe_scepter_choice(
                    &mut self.scepter_choices,
                    (seat.slot, seat.hero),
                    (
                        read_i32(ent, layout.total_ability_points.as_ref()).unwrap_or(0),
                        ab_pts,
                    ),
                    &mut kit_snap,
                ) {
                    mod_flags.upgrades.scepter_option = option;
                    mod_flags.scepter_active = raw_scepter_active;
                    refresh_abilities_after_scepter_choice(
                        seat.hero,
                        kit_snap.talents.learned,
                        mod_flags,
                        &mut kit_snap.abilities,
                    );
                    if let Some(order) = scepter_choice_order(option) {
                        self.orders.push_synthetic(seat.slot, order);
                        self.stats.orders.total_messages += 1;
                        self.stats.orders.record_mapped("CHOOSE_UPGRADE_SYNTH");
                    }
                }
                if awaits_numbered_scepter_choice(
                    &kit_snap.abilities,
                    &kit_snap.hidden_abilities,
                    mod_flags.upgrades.scepter_option,
                ) {
                    mod_flags.scepter_active = false;
                }
                seats
                    .hero_upgrades
                    .insert(seat.slot, (mod_flags.upgrades, mod_flags.scepter_active));
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    let Some(ab_slot) = AbilitySlot::new(ab_slot) else {
                        continue;
                    };
                    self.unit_ability_entity_map
                        .insert((h_idx, ab_ent), (ab_slot, false));
                    self.ability_entity_map
                        .insert((seat.slot, ab_ent), (ab_slot, false));
                }
                for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                    let Some(ab_slot) = u8::try_from(slot_idx).ok().and_then(AbilitySlot::new)
                    else {
                        continue;
                    };
                    self.unit_ability_id_map
                        .entry((h_idx, ab.id))
                        .or_insert((ab_slot, false));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    let Some(it_slot) = ItemSlot::new(it_slot) else {
                        continue;
                    };
                    self.unit_item_entity_map
                        .insert((h_idx, it_ent), (it_slot, it_id));
                    self.item_entity_map
                        .insert((seat.slot, it_ent), (it_slot, it_id));
                }
                // Preserve stash & backpack even while the hero is dead!
                seats.seat_bottled_rune.insert(
                    seat.slot,
                    find_bottled_rune(&kit_snap.items, &kit_snap.stash),
                );
                seats.seat_stash.insert(seat.slot, kit_snap.stash);
                if let Some(bp) = kit_snap.backpack {
                    seats.seat_backpack.insert(seat.slot, bp);
                }
                seats.hero_talents.insert(seat.slot, kit_snap.talents);
                let neutral = self.switched_neutral(kit_snap.neutral, ent, env);
                if let Some(ns) = neutral {
                    seats.seat_current_neutral.insert(seat.slot, ns);
                }
                let dead_potency = neutral_artifact_potency(
                    ent,
                    &layout.items,
                    env.entities,
                    &mut self.kit_cache,
                    false,
                );
                if dead_potency != 100 {
                    seats.dead_neutral_potency.insert(seat.slot, dead_potency);
                }
                let dead_rate = {
                    let mut seat_teams = [None; dotaoss_proto::MAX_SEATS];
                    for (slot_idx, active_seat) in self
                        .active_seats
                        .iter()
                        .take(dotaoss_proto::MAX_SEATS)
                        .enumerate()
                    {
                        seat_teams[slot_idx] = Some((active_seat.slot, active_seat.team));
                    }
                    let (carried, _, _) = crate::derived_stats::carried_stats_for_holder(
                        &kit_snap.items,
                        neutral,
                        false,
                        false,
                        mod_flags.bauble_rank,
                        Some(seat.slot),
                        Some(seat.team),
                        &seat_teams,
                        dead_potency,
                    );
                    let mut mana_cut_bp = carried.mana_cost_cut_bp;
                    if let Some(keys) = dotaoss_core::hero_talent_keys(seat.hero) {
                        let tal_mana_cut_pct: i32 = keys
                            .iter()
                            .enumerate()
                            .filter_map(|(idx, &key)| {
                                let slot = u8::try_from(idx).ok().and_then(TalentSlot::new)?;
                                kit_snap.talents.learned.has(slot).then_some(key)
                            })
                            .filter_map(|key| match dotaoss_core::stat_talent(key) {
                                Some(dotaoss_core::StatTalent::ManaReduction(v)) => Some(v),
                                _ => None,
                            })
                            .sum();
                        if tal_mana_cut_pct > 0 {
                            mana_cut_bp =
                                dotaoss_core::diminishing_both(mana_cut_bp, tal_mana_cut_pct * 100);
                        }
                    }
                    if has_active_modifier(
                        &self.modifiers,
                        ent,
                        "modifier_rune_arcane",
                        now_secs,
                        env.tables,
                    ) {
                        mana_cut_bp = dotaoss_core::diminishing_both(
                            mana_cut_bp,
                            dotaoss_core::ARCANE_MANA_CUT_BP,
                        );
                    }
                    rules::NOMINAL_BP
                        .saturating_sub(mana_cut_bp)
                        .clamp(2_500, 40_000)
                };
                seats.dead_hero_mana_rate.insert(seat.slot, dead_rate);
                seats.dead_hero_kits.insert(
                    seat.slot,
                    Kit {
                        abilities: kit_snap.abilities,
                        items: kit_snap.items,
                        town_portal: kit_snap.town_portal,
                        sellable_slots: kit_snap.sellable_slots,
                        reincarnating: mod_flags.reincarnating || s2_reincarnating,
                        neutral,
                        max_hp: read_i32(ent, layout.max_hp.as_ref()).unwrap_or(0).max(0),
                        max_mana: read_f32(ent, layout.max_mana.as_ref())
                            .unwrap_or(0.0)
                            .max(0.0) as i32,
                        recap: None,
                    },
                );
            }
        }

        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (&c_handle, &seat) in courier_by_handle {
            if visible_handle_set.contains_key(&c_handle.raw())
                || live_courier_seats
                    .get(usize::from(seat.slot.index()))
                    .copied()
                    .unwrap_or(false)
            {
                continue;
            }
            if let Some(ent) = env.entities.by_handle(c_handle)
                && let Some(layout) = self.layouts.get(&ent.class_id())
            {
                let respawn_time = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs).max(1);
                let ckit = read_courier_kit(
                    ent,
                    seat.slot,
                    layout.ability_places(ent),
                    &layout.items,
                    env.entities,
                    env.tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.kit_history,
                );
                self.stats.items_mapped += ckit.items_mapped;
                self.stats.items_unmapped += ckit.items_unmapped;
                self.stats.abilities_mapped += ckit.abilities_mapped;
                self.stats.abilities_unmapped += ckit.abilities_unmapped;
                seats
                    .dead_courier_info
                    .insert(seat.slot, (ckit.items, respawn_ticks));
            }
        }
    }

    /// Passes 2 & 3: build `UnitView` rows for every live standing unit and run post-loop
    /// resolution (tethers, Roshan movement, Astral Spirits, shrines, gathering, control hosts).
    pub(super) fn build_units<'a>(
        &mut self,
        env: &SnapshotEnv<'a>,
        collected: &mut CollectedEntities<'a>,
        events: &mut Vec<EventKind>,
    ) -> BuiltUnits {
        let candidate_units = std::mem::take(&mut collected.candidate_units);
        let mut current_alive_structures: BTreeSet<EntityId> = BTreeSet::new();
        let mut tethers = Tethers::default();
        let mut astral_spirits = Vec::new();
        let mut roshan_interrupts = None;
        let mut pending_captures = Vec::new();
        let mut capture_channelers = Vec::new();
        let mut built = BuiltUnits {
            units: Vec::new(),
            units_by_src_idx: FxHashMap::default(),
            pools: Vec::new(),
            side_images: Vec::new(),
            tower_targets: FxHashMap::default(),
            last_attack_times: FxHashMap::default(),
            meat_hook_caught: Vec::new(),
            stolen_abilities: FxHashMap::default(),
            neutral_potency: FxHashMap::default(),
            bex_horrors: Vec::new(),
            gates_are_in_use: false,
        };

        self.observe_casters(env, collected);
        self.observe_sinister_gaze(env, &candidate_units);
        for candidate in candidate_units {
            if built.units.len() >= MAX_VIEW_UNITS {
                break;
            }
            let Some(kit_mod) = self.read_unit_kit_and_modifiers(
                env,
                collected,
                candidate,
                &mut current_alive_structures,
                &mut pending_captures,
                &mut capture_channelers,
                events,
            ) else {
                continue;
            };
            built.gates_are_in_use |= kit_mod.mod_flags.warps_through_gate;
            self.derive_unit_stats_and_statuses(
                env,
                collected,
                kit_mod,
                &mut tethers,
                &mut astral_spirits,
                &mut roshan_interrupts,
                &mut built,
            );
        }

        self.finalize_built_units(
            env,
            collected,
            &tethers,
            astral_spirits,
            roshan_interrupts,
            current_alive_structures,
            pending_captures,
            capture_channelers,
            &mut built,
            events,
        );
        built
    }

    /// Takes note of what every seat's hero brings to the values of the modifiers it lays,
    /// reading current-tick learned talents directly from each hero's ability slots so caster
    /// talent bonuses never lag by one tick.
    fn observe_casters(&mut self, env: &SnapshotEnv<'_>, collected: &CollectedEntities<'_>) {
        self.caster_facts.clear();
        self.other_casters.get_mut().clear();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (&handle, seat) in &collected.primary_hero_by_handle {
            let Some(hero) = env.entities.by_handle(handle) else {
                continue;
            };
            let layout = self.layouts.get(&hero.class_id());
            let level = layout
                .and_then(|layout| read_unit_level(hero, layout.level.as_ref()))
                .unwrap_or(1);
            let flags = self.modifiers.unit_flags(
                hero.index(),
                handle.raw(),
                env.clock.now_secs,
                env.tables,
            );
            let talents = layout
                .and_then(|layout| {
                    read_hero_learned_talents(hero, seat.hero, layout, env, &mut self.kit_cache)
                })
                .or_else(|| self.prev_talents.get(&seat.slot).map(|before| before.0))
                .unwrap_or_default();
            self.caster_facts.insert(
                handle.raw(),
                CasterFacts {
                    hero: seat.hero,
                    talents,
                    level,
                    scepter: flags.scepter_active,
                    shard: flags.upgrades.shard,
                },
            );
        }
    }

    /// Latches the initial caster-to-victim distance for each active `modifier_lich_sinister_gaze`
    /// instance when it is first seen and drops entries once the modifier expires or is removed.
    fn observe_sinister_gaze(
        &mut self,
        env: &SnapshotEnv<'_>,
        candidate_units: &[CandidateUnit<'_>],
    ) {
        let now_secs = env.clock.now_secs;
        let mut active_keys = Vec::new();
        for &(ent, (sx, sy), _, _, _) in candidate_units {
            let victim_pos = source2_to_vec2(sx, sy);
            for modifier in self.modifiers.for_entity(ent.index(), ent.handle().raw()) {
                if self.modifiers.modifier_name(modifier, env.tables)
                    != Some("modifier_lich_sinister_gaze")
                    || !self.modifiers.takes_effect(modifier, now_secs)
                {
                    continue;
                }
                let key = sinister_gaze_key(modifier);
                active_keys.push(key);
                if !self.sinister_gaze_dist.contains_key(&key)
                    && let Some(caster_raw) = modifier.caster_handle
                    && let Some(((cx, cy), _)) = projectile_body_position(
                        env.entities,
                        &self.layouts,
                        Handle::from_raw(caster_raw),
                    )
                {
                    let lich_pos = source2_to_vec2(cx, cy);
                    let dist = dotaoss_core::isqrt64(victim_pos.distance_squared(lich_pos)) >> 16;
                    if let Ok(dist) = i32::try_from(dist) {
                        self.sinister_gaze_dist.insert(key, dist);
                    }
                }
            }
        }
        if active_keys.is_empty() {
            self.sinister_gaze_dist.clear();
        } else {
            self.sinister_gaze_dist
                .retain(|key, _| active_keys.contains(key));
        }
    }

    /// What the hero behind a modifier's caster brings to its values: the caster, the one that
    /// summoned it, or the one it is a second body of.
    fn facts_of_caster(&self, entities: &Entities, caster: u32) -> Option<CasterFacts> {
        let known = self.caster_facts.get(&caster).copied();
        known.or_else(|| {
            let mut others = self.other_casters.borrow_mut();
            *others
                .entry(caster)
                .or_insert_with(|| self.facts_of_another(entities, caster))
        })
    }

    fn facts_of_another(&self, entities: &Entities, caster: u32) -> Option<CasterFacts> {
        let known = |handle: u32| self.caster_facts.get(&handle).copied();
        let body = entities.by_handle(Handle::from_raw(caster))?;
        let layout = self.layouts.get(&body.class_id())?;
        let ClassKind::Hero(hero) = layout.kind else {
            let owner = owner_hero_body(&self.layouts, entities, body, layout)?;
            return known(owner.handle().raw());
        };
        let player = [&layout.hero_player_id, &layout.player_owner]
            .into_iter()
            .find_map(|path| read_player_id(body, path.as_ref()))
            .and_then(|player| self.player_id_to_slot.get(&player).copied());
        let seat = seat_of_body(&self.active_seats, hero, player)?;
        known(seat.hero_handle?.raw())
    }

    /// Pass 2: classify one unit, update structure/summon indices, read its kit and modifier
    /// flags, compute `SeenBy`, and project active display effects.
    #[allow(
        clippy::too_many_arguments,
        reason = "pass 2 gathers pending objective captures and channelers alongside unit state"
    )]
    fn read_unit_kit_and_modifiers<'a>(
        &mut self,
        env: &SnapshotEnv<'a>,
        collected: &mut CollectedEntities<'a>,
        candidate: CandidateUnit<'a>,
        current_alive_structures: &mut BTreeSet<EntityId>,
        pending_captures: &mut Vec<(EntityId, UnitKind, Team, Vec2)>,
        capture_channelers: &mut Vec<(EntityId, Team, Vec2, UnitKind)>,
        events: &mut Vec<EventKind>,
    ) -> Option<UnitKitAndModifiers<'a>> {
        let (ent, (sx, sy), effects_bits, state64, max_hp) = candidate;
        let now_secs = env.clock.now_secs;
        let idx = ent.index();
        let handle = ent.handle();
        let layout = self.layouts.get(&ent.class_id())?;
        let base = *self
            .unit_stats
            .entry(idx)
            .or_insert_with(|| UnitStats::read(ent, layout));
        let pos = source2_to_vec2(sx, sy);
        let facing = layout.pos.read_facing(ent);
        let eid = collected.visible_unit_set[&idx];
        let team = collected.handle_to_team[&handle.raw()];
        let ent_name = entity_name_in(ent, layout.name_idx.as_ref(), env.entity_names_table);
        let npc_name = unit_name_in(
            ent,
            layout.unit_name_st_idx.as_ref(),
            layout.name_idx.as_ref(),
            env.unit_names_table,
            env.entity_names_table,
        );

        // Classify UnitKind + hero/neutral/owner/creep_tier.
        let mut hero_opt: Option<HeroId> = None;
        let mut neutral_opt: Option<NeutralId> = None;
        let mut owner_opt: Option<SlotId> = None;
        let mut creep_tier: Option<CreepTier> = None;
        let mut is_primary_hero = false;
        let mut is_illusion_body = false;
        let mut hero_is_clone_flag = false;
        let mut hero_is_phantom_flag = false;
        let mut hero_same_owner_pick = false;
        let mut hero_same_owner_team = false;

        let unit_kind = match layout.kind {
            ClassKind::Hero(hero_from_cls) => {
                if let Some(&seat) = collected.primary_hero_by_handle.get(&handle) {
                    is_primary_hero = true;
                    hero_opt = Some(seat.hero);
                    owner_opt = Some(seat.slot);
                } else {
                    // Illusion, clone (Meepo / Tempest Double / Dazzle Soul), or cross-hero replica.
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                    let actual_hero = hero_from_cls
                        .or_else(|| ent_name.and_then(|n| catalogue().hero_by_name(n)));
                    let owner_pick = owner_opt
                        .and_then(|s| self.active_picks.iter().find(|p| p.slot == s).copied());
                    hero_same_owner_team = owner_pick.is_some_and(|p| p.team == team);
                    hero_same_owner_pick = owner_pick
                        .is_some_and(|p| p.team == team && actual_hero.is_none_or(|h| h == p.hero));
                    hero_opt = actual_hero.or_else(|| owner_pick.map(|p| p.hero));
                    hero_is_phantom_flag =
                        read_bool(ent, layout.is_phantom.as_ref()).unwrap_or(false);
                    hero_is_clone_flag = read_bool(ent, layout.is_clone.as_ref()).unwrap_or(false);
                    is_illusion_body = true;
                }
                UnitKind::Hero
            }
            ClassKind::Courier => {
                owner_opt = collected
                    .courier_by_handle
                    .get(&handle)
                    .map(|s| s.slot)
                    .or_else(|| {
                        self.resolve_unit_owner(
                            ent,
                            layout,
                            &collected.primary_hero_by_handle,
                            team,
                        )
                    });
                UnitKind::Courier
            }
            ClassKind::SpiritBear => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                UnitKind::CreepHero
            }
            ClassKind::LaneCreep => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                let name = npc_name.unwrap_or("");
                creep_tier = Some(wave_creep_tier(name));
                if name.contains("flagbearer") {
                    UnitKind::CreepFlagbearer
                } else if name.contains("ranged") || base.attack_cap.unwrap_or(1) == 2 {
                    UnitKind::CreepRanged
                } else {
                    UnitKind::CreepMelee
                }
            }
            ClassKind::SiegeCreep => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                creep_tier = Some(wave_creep_tier(npc_name.unwrap_or("")));
                UnitKind::CreepSiege
            }
            ClassKind::NeutralCreep => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                if let Some(name) = npc_name {
                    let base_key = name.strip_suffix("_gold").unwrap_or(name);
                    if let Some(nid) = catalogue().neutral_by_key(base_key) {
                        neutral_opt = Some(nid);
                        self.stats.neutrals_mapped += 1;
                    } else if team == Team::Neutral {
                        // Only count actual neutral-team creeps as unmapped neutrals;
                        // hero summons like Lycan wolves (`npc_dota_lycan_wolf*`) reuse
                        // `CDOTA_BaseNPC_Creep_Neutral` on Radiant/Dire.
                        self.stats.neutrals_unmapped += 1;
                    }
                }
                if neutral_opt.is_none() && team != Team::Neutral {
                    summoned_kind(&layout.class_name, npc_name)
                } else {
                    UnitKind::CreepNeutral
                }
            }
            kind @ (ClassKind::WardObserver | ClassKind::WardSentry | ClassKind::Banner) => {
                owner_opt =
                    self.resolve_unit_owner(ent, layout, &collected.primary_hero_by_handle, team);
                match kind {
                    ClassKind::WardObserver => UnitKind::Ward,
                    ClassKind::WardSentry => UnitKind::WardSentry,
                    _ => UnitKind::Banner,
                }
            }
            ClassKind::Tower => UnitKind::Tower,
            ClassKind::Barracks => UnitKind::Barracks,
            ClassKind::Ancient => UnitKind::Ancient,
            ClassKind::Fountain => UnitKind::Fountain,
            ClassKind::Filler => UnitKind::Filler,
            ClassKind::Outpost => UnitKind::Outpost,
            ClassKind::Watcher => UnitKind::Watcher,
            ClassKind::Shrine => UnitKind::Shrine,
            ClassKind::LotusPool => UnitKind::LotusPool,
            ClassKind::TwinGate => UnitKind::TwinGate,
            ClassKind::Roshan => {
                self.roshan_entity = Some(eid);
                neutral_opt = Some(dotaoss_core::NeutralKind::Roshan.id());
                UnitKind::Roshan
            }
            ClassKind::Tormentor => {
                self.tormentor_entity = Some(eid);
                UnitKind::Tormentor
            }
            ClassKind::Summon => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                if !is_known_summon_class(&layout.class_name) {
                    *self
                        .stats
                        .unmapped_unit_classes
                        .entry(layout.class_name.clone())
                        .or_insert(0) += 1;
                }
                if npc_name == Some(DEFAULT_ZEALOT) {
                    creep_tier = Some(CreepTier::Normal);
                    UnitKind::CreepMelee
                } else {
                    summoned_kind(&layout.class_name, npc_name)
                }
            }
            ClassKind::Additive => {
                if team != Team::Neutral {
                    owner_opt = self.resolve_unit_owner(
                        ent,
                        layout,
                        &collected.primary_hero_by_handle,
                        team,
                    );
                }
                summoned_kind(&layout.class_name, npc_name)
            }
            _ => return None,
        };

        // Track owned non-hero combat units (Spirit Bear, summons, wards, dominated creeps)
        // so combat-log damage/kills from their NPC template name attribute to the owning hero.
        if !is_primary_hero
            && unit_kind != UnitKind::Hero
            && let Some(owner_slot) = owner_opt
            && let Some(&hero_eid) = self.hero_entity_id.get(&owner_slot)
            && let Some(name) = npc_name
            && matches!(team, Team::Radiant | Team::Dire)
        {
            let bucket = &mut self.summon_owner_map[team_bucket(team)];
            if let Some(slot) = bucket.get_mut(name) {
                *slot = (owner_slot, hero_eid, team);
            } else {
                bucket.insert(name.to_owned(), (owner_slot, hero_eid, team));
            }
        }
        // Emit `EventKind::MegaCreeps` once per side when its first Mega creep spawns.
        if creep_tier == Some(CreepTier::Mega)
            && let Some(side_idx) = dotaoss_core::side_index(team)
            && !self.mega_creeps_emitted[side_idx]
            && events.len() < MAX_EVENTS_PER_BATCH
        {
            self.mega_creeps_emitted[side_idx] = true;
            events.push(EventKind::MegaCreeps { team });
        }
        // Emit `EventKind::Captured` when an Outpost or Watcher changes owning team.
        let lit_for = read_i32(ent, layout.watcher_fow_team.as_ref())
            .and_then(team_from_dota)
            .filter(|&side| side != Team::Neutral);
        if matches!(unit_kind, UnitKind::Outpost | UnitKind::Watcher) {
            let team = if unit_kind == UnitKind::Watcher {
                lit_for.unwrap_or(Team::Neutral)
            } else {
                team
            };
            let prev_team = self.prev_capturable_team.insert(eid, team);
            if let Some(prev) = prev_team
                && prev != team
                && matches!(team, Team::Radiant | Team::Dire)
            {
                pending_captures.push((eid, unit_kind, team, pos));
            }
        }

        // Remember buildings by NPC template name (`npc_dota_goodguys_tower1_top`, matching
        // `CombatLogNames`) as well as `EntityNames` (`dota_goodguys_tower1_top`) so combat
        // log `StructureDestroyed` and structure `Damaged` events resolve 1:1 to exact IDs,
        // including duplicate names (`Tower4`, `Filler`).
        if dotaoss_core::kind_def(unit_kind).structure {
            current_alive_structures.insert(eid);
            let bucket = &mut self.structure_index[team_bucket(team)];
            let mut record_struct = |name: &str| {
                if let Some(list) = bucket.get_mut(name) {
                    if let Some(existing) = list.iter_mut().find(|(id, _, _)| *id == eid) {
                        *existing = (eid, unit_kind, pos);
                    } else {
                        list.push((eid, unit_kind, pos));
                    }
                } else {
                    bucket.insert(name.to_owned(), vec![(eid, unit_kind, pos)]);
                }
            };
            if let Some(name) = npc_name {
                record_struct(name);
            }
            if let Some(name) = ent_name {
                record_struct(name);
            }
        }

        let mut mod_flags =
            self.modifiers
                .unit_flags(idx, ent.handle().raw(), now_secs, env.tables);
        mod_flags.passives_disabled = state64 & unit_state::PASSIVES_DISABLED != 0;

        let level = read_unit_level(ent, layout.level.as_ref()).unwrap_or(0);

        // Read abilities, items, talents, cast/channel for heroes, clones, illusions,
        // couriers, Spirit Bear, summons, and dominated neutrals.
        let pid_lookup = |pid: i32| env.pid_lookup(pid);
        let mut abilities = Vec::new();
        let mut hidden_abilities = Vec::new();
        let mut items = Vec::new();
        let mut town_portal = None;
        let mut cast = None;
        let mut channel = None;
        let mut active_item = None;
        let mut item_channel_elapsed = None;
        let mut hero_neutral_snap: Option<NeutralEquipmentView> = None;
        let mut neutral_potency = 100i32;
        let mut stolen_abilities = Vec::new();
        let mut hero_learned_talents: Option<Talents> = None;

        if is_primary_hero && let (Some(slot), Some(hid)) = (owner_opt, hero_opt) {
            let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
            let pen_secs = read_f32(ent, layout.respawn_penalty.as_ref()).unwrap_or(0.0);
            if pen_secs > 0.0 {
                collected
                    .seats
                    .seat_respawn_penalty
                    .insert(slot, secs_to_ticks(pen_secs));
            }
            if let Some(watch) = self.scepter_choices.get(&slot) {
                mod_flags.upgrades.scepter_option = watch.option();
            }
            let raw_scepter_active = mod_flags.scepter_active;
            if hid == HeroId::INVOKER && mod_flags.upgrades.scepter_option == 0 {
                mod_flags.scepter_active = false;
            }

            // Emit LevelUp event if hero levelled up cleanly while alive.
            observe_hero_level(&mut self.prev_hero_level, slot, eid, level, true, events);

            let mut kit_snap = read_hero_kit(
                ent,
                hid,
                slot,
                level.clamp(1, 30),
                ab_pts,
                true,
                true,
                None,
                mod_flags,
                layout.ability_places(ent),
                &layout.items,
                env.entities,
                env.tables,
                &mut self.kit_cache,
                now_secs,
                &pid_lookup,
                &mut self.kit_history,
                &mut self.backpack_seen_items,
            );
            self.stats.items_mapped += kit_snap.items_mapped;
            self.stats.items_unmapped += kit_snap.items_unmapped;
            self.stats.abilities_mapped += kit_snap.abilities_mapped;
            self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
            if let Some(option) = observe_scepter_choice(
                &mut self.scepter_choices,
                (slot, hid),
                (
                    read_i32(ent, layout.total_ability_points.as_ref()).unwrap_or(0),
                    ab_pts,
                ),
                &mut kit_snap,
            ) {
                mod_flags.upgrades.scepter_option = option;
                mod_flags.scepter_active = raw_scepter_active;
                refresh_abilities_after_scepter_choice(
                    hid,
                    kit_snap.talents.learned,
                    mod_flags,
                    &mut kit_snap.abilities,
                );
                if let Some(order) = scepter_choice_order(option) {
                    self.orders.push_synthetic(slot, order);
                    self.stats.orders.total_messages += 1;
                    self.stats.orders.record_mapped("CHOOSE_UPGRADE_SYNTH");
                }
            }
            if awaits_numbered_scepter_choice(
                &kit_snap.abilities,
                &kit_snap.hidden_abilities,
                mod_flags.upgrades.scepter_option,
            ) {
                mod_flags.scepter_active = false;
            }
            collected
                .seats
                .hero_upgrades
                .insert(slot, (mod_flags.upgrades, mod_flags.scepter_active));
            for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                let Some(ab_slot) = AbilitySlot::new(ab_slot) else {
                    continue;
                };
                self.unit_ability_entity_map
                    .insert((idx, ab_ent), (ab_slot, false));
                self.ability_entity_map
                    .insert((slot, ab_ent), (ab_slot, false));
            }
            for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                let Some(ab_slot) = u8::try_from(slot_idx).ok().and_then(AbilitySlot::new) else {
                    continue;
                };
                self.unit_ability_id_map
                    .entry((idx, ab.id))
                    .or_insert((ab_slot, false));
            }
            for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                let Some(it_slot) = ItemSlot::new(it_slot) else {
                    continue;
                };
                self.unit_item_entity_map
                    .insert((idx, it_ent), (it_slot, it_id));
                self.item_entity_map
                    .insert((slot, it_ent), (it_slot, it_id));
            }
            abilities = kit_snap.abilities;
            hidden_abilities = kit_snap.hidden_abilities;
            items = kit_snap.items;
            collected
                .seats
                .seat_bottled_rune
                .insert(slot, find_bottled_rune(&items, &kit_snap.stash));
            collected.seats.seat_stash.insert(slot, kit_snap.stash);
            if let Some(bp) = kit_snap.backpack {
                collected.seats.seat_backpack.insert(slot, bp);
            }
            town_portal = kit_snap.town_portal;
            cast = kit_snap.active_cast;
            if let Some(c) = cast
                && let Some(ab) = c.ability
            {
                self.orders.note_linear_cast(eid, ab);
            }
            channel = kit_snap.active_channel;
            active_item = kit_snap.active_item;
            item_channel_elapsed = kit_snap.active_item_channel_elapsed;
            hero_neutral_snap = self.switched_neutral(kit_snap.neutral, ent, env);
            if let Some(ns) = hero_neutral_snap {
                collected.seats.seat_current_neutral.insert(slot, ns);
                neutral_potency = neutral_artifact_potency(
                    ent,
                    &layout.items,
                    env.entities,
                    &mut self.kit_cache,
                    false,
                );
            }
            if hid == HeroId::RUBICK {
                stolen_abilities = stolen_abilities_of(
                    ent,
                    layout.ability_places(ent),
                    env.entities,
                    env.tables,
                    &mut self.kit_cache,
                );
            }
            hero_learned_talents = Some(kit_snap.talents.learned);
            collected.seats.hero_talents.insert(slot, kit_snap.talents);
        } else if unit_kind == UnitKind::Hero
            && let Some(hid) = hero_opt
        {
            // Clone (Meepo / Tempest Double) or Illusion: read its snapshotted kit without
            // claiming skill-point learnability or mutating the primary hero's seat state.
            let kit_slot = owner_opt.unwrap_or(SlotId::of::<0>());
            if let Some(watch) = owner_opt.and_then(|s| self.scepter_choices.get(&s)) {
                mod_flags.upgrades.scepter_option = watch.option();
            }
            if hid == HeroId::INVOKER && mod_flags.upgrades.scepter_option == 0 {
                mod_flags.scepter_active = false;
            }
            let kit_snap = read_hero_kit(
                ent,
                hid,
                kit_slot,
                level.clamp(1, 30),
                0,
                true,
                false,
                None,
                mod_flags,
                layout.ability_places(ent),
                &layout.items,
                env.entities,
                env.tables,
                &mut self.kit_cache,
                now_secs,
                &pid_lookup,
                &mut self.kit_history,
                &mut self.backpack_seen_items,
            );
            self.stats.items_mapped += kit_snap.items_mapped;
            self.stats.items_unmapped += kit_snap.items_unmapped;
            self.stats.abilities_mapped += kit_snap.abilities_mapped;
            self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
            for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                let Some(ab_slot) = AbilitySlot::new(ab_slot) else {
                    continue;
                };
                self.unit_ability_entity_map
                    .insert((idx, ab_ent), (ab_slot, false));
            }
            for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                let Some(ab_slot) = u8::try_from(slot_idx).ok().and_then(AbilitySlot::new) else {
                    continue;
                };
                self.unit_ability_id_map
                    .entry((idx, ab.id))
                    .or_insert((ab_slot, false));
            }
            for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                let Some(it_slot) = ItemSlot::new(it_slot) else {
                    continue;
                };
                self.unit_item_entity_map
                    .insert((idx, it_ent), (it_slot, it_id));
            }
            abilities = kit_snap.abilities;
            hidden_abilities = kit_snap.hidden_abilities;
            items = kit_snap.items;
            town_portal = kit_snap.town_portal;
            cast = kit_snap.active_cast;
            channel = kit_snap.active_channel;
            active_item = kit_snap.active_item;
            item_channel_elapsed = kit_snap.active_item_channel_elapsed;
            hero_neutral_snap = self.switched_neutral(kit_snap.neutral, ent, env);
            if hero_neutral_snap.is_some() {
                neutral_potency = neutral_artifact_potency(
                    ent,
                    &layout.items,
                    env.entities,
                    &mut self.kit_cache,
                    is_illusion_body,
                );
            }
            if hid == HeroId::RUBICK {
                stolen_abilities = stolen_abilities_of(
                    ent,
                    layout.ability_places(ent),
                    env.entities,
                    env.tables,
                    &mut self.kit_cache,
                );
            }
            hero_learned_talents = Some(kit_snap.talents.learned);

            let is_clone_body = (hero_is_clone_flag || mod_flags.is_clone_modifier)
                && !hero_is_phantom_flag
                && !mod_flags.is_illusion
                && hero_same_owner_pick
                && (mod_flags.is_clone_modifier
                    || abilities
                        .iter()
                        .any(|a| dotaoss_core::fields_clone_bodies(a.id)));
            is_illusion_body = !is_clone_body;
            if awaits_numbered_scepter_choice(
                &abilities,
                &hidden_abilities,
                mod_flags.upgrades.scepter_option,
            ) {
                mod_flags.scepter_active = false;
            }
            if !is_illusion_body
                && let Some(c) = cast
                && let Some(ab) = c.ability
            {
                self.orders.note_linear_cast(eid, ab);
            }
            // Cross-hero illusions on the creator's own team (Dark Seer Wall of Replica,
            // Shadow Demon Disruption, Grimstroke Dark Portrait) retain their `owner` so
            // player-perspective `OrderContext` accepts orders issued to them; only drop
            // `owner` for opposing-team or uncontrollable Reflection illusions.
            if is_illusion_body && (!hero_same_owner_team || mod_flags.reflection_illusion) {
                owner_opt = None;
            }
        } else if unit_kind == UnitKind::Courier
            && let Some(slot) = owner_opt
        {
            let ckit = read_courier_kit(
                ent,
                slot,
                layout.ability_places(ent),
                &layout.items,
                env.entities,
                env.tables,
                &mut self.kit_cache,
                now_secs,
                &pid_lookup,
                &mut self.kit_history,
            );
            self.stats.items_mapped += ckit.items_mapped;
            self.stats.items_unmapped += ckit.items_unmapped;
            self.stats.abilities_mapped += ckit.abilities_mapped;
            self.stats.abilities_unmapped += ckit.abilities_unmapped;
            for (ab_ent, ab_slot) in ckit.ability_entity_to_slot {
                let Some(ab_slot) = AbilitySlot::new(ab_slot) else {
                    continue;
                };
                // Courier abilities in `dotaoss_core::COURIER_ABILITIES` all have `Aim::Own`.
                self.unit_ability_entity_map
                    .insert((idx, ab_ent), (ab_slot, true));
            }
            for (slot_idx, ab) in ckit.abilities.iter().enumerate() {
                let Some(ab_slot) = u8::try_from(slot_idx).ok().and_then(AbilitySlot::new) else {
                    continue;
                };
                self.unit_ability_id_map
                    .entry((idx, ab.id))
                    .or_insert((ab_slot, true));
            }
            for (it_ent, it_slot, it_id) in ckit.item_entity_to_slot {
                let Some(it_slot) = ItemSlot::new(it_slot) else {
                    continue;
                };
                self.unit_item_entity_map
                    .insert((idx, it_ent), (it_slot, it_id));
            }
            abilities = ckit.abilities;
            hidden_abilities = ckit.hidden_abilities;
            items = ckit.items;
        } else if should_read_controllable_unit_kit(
            layout.kind,
            team,
            owner_opt,
            layout
                .controllable_by_player64
                .as_ref()
                .and_then(|p| ent.u64(p))
                .unwrap_or(0),
        ) {
            let ukit = self.resting_kits.get(handle).cloned().unwrap_or_else(|| {
                let held = |path: &FieldPath| ent.handle_at(path).filter(|held| held.is_valid());
                let held: Vec<Handle> = layout
                    .ability_places(ent)
                    .iter()
                    .flatten()
                    .filter_map(held)
                    .collect();
                let kit = read_controllable_unit_kit(
                    ent,
                    owner_opt,
                    matches!(layout.kind, ClassKind::SpiritBear),
                    &held,
                    &layout.items,
                    env.entities,
                    env.tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.kit_history,
                );
                self.resting_kits.keep(env.entities, ent, &held, &kit);
                kit
            });
            self.stats.items_mapped += ukit.items_mapped;
            self.stats.items_unmapped += ukit.items_unmapped;
            self.stats.abilities_mapped += ukit.abilities_mapped;
            self.stats.abilities_unmapped += ukit.abilities_unmapped;
            for (ab_ent, ab_slot) in ukit.ability_entity_to_slot {
                let Some(ab_slot) = AbilitySlot::new(ab_slot) else {
                    continue;
                };
                self.unit_ability_entity_map
                    .insert((idx, ab_ent), (ab_slot, false));
            }
            for (slot_idx, ab) in ukit.abilities.iter().enumerate() {
                let Some(ab_slot) = u8::try_from(slot_idx).ok().and_then(AbilitySlot::new) else {
                    continue;
                };
                self.unit_ability_id_map
                    .entry((idx, ab.id))
                    .or_insert((ab_slot, false));
            }
            for (it_ent, it_slot, it_id) in ukit.item_entity_to_slot {
                let Some(it_slot) = ItemSlot::new(it_slot) else {
                    continue;
                };
                self.unit_item_entity_map
                    .insert((idx, it_ent), (it_slot, it_id));
            }
            abilities = ukit.abilities;
            hidden_abilities = ukit.hidden_abilities;
            items = ukit.items;
            town_portal = ukit.town_portal;
            cast = ukit.active_cast;
            channel = ukit.active_channel;
            hero_neutral_snap = self.switched_neutral(ukit.neutral, ent, env);
        }

        if unit_kind == UnitKind::Hero
            && !is_illusion_body
            && capture_channelers.len() < dotaoss_proto::MAX_SEATS * 8
            && let Some(target_kind) =
                active_objective_channel(ent, layout, env, &mut self.kit_cache)
        {
            capture_channelers.push((eid, team, pos, target_kind));
        }

        // Compute honest `SeenBy` from Source 2 `m_bNPCVisibleState` + reveal modifiers!
        let seen_by = self.compute_unit_seen_by(
            idx,
            ent.handle().raw(),
            unit_kind,
            layout.kind,
            team,
            effects_bits,
            state64,
            mod_flags.truesight_immune || mod_flags.pa_blur_active,
            mod_flags.banish_nodraw_exempt,
            now_secs,
            env.rad_ent,
            env.dire_ent,
            env.tables,
            &collected.handle_to_team,
            &collected.alive_reveal_handles,
        );
        Self::record_visibility_stats(
            &mut self.stats.visibility,
            unit_kind,
            team,
            seen_by,
            is_illusion_body,
        );

        if unit_kind == UnitKind::Roshan {
            if seen_by.radiant {
                self.roshan_alive_seen.radiant = true;
            }
            if seen_by.dire {
                self.roshan_alive_seen.dire = true;
            }
        }

        // Only display effects may resolve casters through the visible unit set.
        let resolve_caster = |raw: u32| collected.visible_handle_set.get(&raw).copied();
        let (mut effects, eff_mapped, eff_unmapped) = self.modifiers.project_effects(
            idx,
            ent.handle().raw(),
            now_secs,
            env.tables,
            resolve_caster,
            |raw| env.resolve_inflictor(raw),
            |caster| collected.handle_to_team.get(&caster) == Some(&team),
            is_illusion_body,
        );
        if is_nobodys(unit_kind) {
            // Dota has a ward lay its own time on itself.
            let planter = collected
                .primary_hero_by_handle
                .iter()
                .find(|(_, seat)| Some(seat.slot) == owner_opt)
                .and_then(|(handle, _)| resolve_caster(handle.raw()));
            let mut lives = effects.iter_mut();
            if let Some(life) = lives.find(|worn| worn.id == EffectId::TIMED_LIFE) {
                life.caster = planter;
            }
        }
        if matches!(layout.kind, ClassKind::LaneCreep | ClassKind::SiegeCreep) {
            let creep = ent.handle().raw();
            let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
            let tick = env.clock.dotaoss_tick;
            self.early_waves
                .observe(creep, (team, pos), tick, (map, env.schedule));
            let pace = self.early_waves.pace(creep, tick, eid);
            let pace = pace.filter(|pace| effects.iter().all(|worn| worn.id != pace.id));
            unit_bodies::put_on(&mut effects, pace);
        }
        if is_illusion_body
            && (hero_opt == Some(HeroId::TERRORBLADE)
                || collected.illusion_origins.contains_key(&idx))
        {
            attribute_terrorblade_illusion(
                &mut effects,
                collected.illusion_origins.get(&idx).copied(),
                resolve_caster,
            );
        }
        // Once Kez (or Morphling morphed into Kez) holds both weapon passives, the active
        // stance is determined by the equipped weapon abilities rather than the passive modifier.
        if !fights_with_sai(&abilities)
            && has_active_modifier(
                &self.modifiers,
                ent,
                "modifier_kez_katana",
                now_secs,
                env.tables,
            )
        {
            effects.retain(|effect| effect.id != EffectId::KEZ_SAI_STANCE);
        }
        self.stats.effects_mapped += eff_mapped;
        self.stats.effects_unmapped += eff_unmapped;

        Some(UnitKitAndModifiers {
            ent,
            idx,
            sx,
            sy,
            pos,
            facing,
            effects_bits,
            state64,
            max_hp,
            eid,
            team,
            base,
            npc_name,
            unit_kind,
            hero_opt,
            neutral_opt,
            owner_opt,
            creep_tier,
            is_primary_hero,
            is_illusion_body,
            lit_for,
            mod_flags,
            level,
            abilities,
            hidden_abilities,
            items,
            town_portal,
            cast,
            channel,
            active_item,
            item_channel_elapsed,
            hero_neutral_snap,
            neutral_potency,
            stolen_abilities,
            hero_learned_talents,
            seen_by,
            effects,
        })
    }

    /// Pass 3: derive combat/vision stats, status flags, barriers, action phase, and push
    /// `UnitView` for one projected unit.
    #[allow(clippy::too_many_arguments)]
    fn derive_unit_stats_and_statuses<'a>(
        &mut self,
        env: &SnapshotEnv<'a>,
        collected: &CollectedEntities<'a>,
        kit_mod: UnitKitAndModifiers<'a>,
        tethers: &mut Tethers,
        astral_spirits: &mut Vec<(Handle, usize, DeferredActivity)>,
        roshan_interrupts: &mut Option<RoshanMovement>,
        built: &mut BuiltUnits,
    ) {
        let UnitKitAndModifiers {
            ent,
            idx,
            sx,
            sy,
            pos,
            facing,
            effects_bits,
            state64,
            max_hp,
            eid,
            team,
            base,
            npc_name,
            unit_kind,
            hero_opt,
            neutral_opt,
            owner_opt,
            creep_tier,
            is_primary_hero,
            is_illusion_body,
            lit_for,
            mod_flags,
            level,
            mut abilities,
            hidden_abilities,
            items,
            town_portal,
            cast,
            channel,
            active_item,
            item_channel_elapsed,
            hero_neutral_snap,
            neutral_potency,
            stolen_abilities,
            mut hero_learned_talents,
            seen_by,
            mut effects,
        } = kit_mod;

        if !stolen_abilities.is_empty() {
            built.stolen_abilities.insert(eid, stolen_abilities);
        }
        if neutral_potency != 100 {
            built.neutral_potency.insert(eid, neutral_potency);
        }

        let Some(layout) = self.layouts.get(&ent.class_id()) else {
            return;
        };
        let now_secs = env.clock.now_secs;
        let dotaoss_tick = env.clock.dotaoss_tick;

        let max_hp = max_hp.max(1);
        let hp = base.hp.unwrap_or(max_hp).clamp(1, max_hp);
        let max_mana = base.max_mana;
        let mana = base.mana;
        let mut hp_regen = base.hp_regen;
        let mut mana_regen = base.mana_regen;
        let base_damage = if unit_kind == UnitKind::Hero
            && base.damage_min == 0
            && base.damage_max == 0
            && base.damage_bonus.unwrap_or(0) == 0
            && let Some(hdef) = hero_opt.and_then(dotaoss_core::hero_def)
        {
            let attrs = if base.attributes == Attributes::ZERO {
                dotaoss_core::attributes_at_level(hdef.unit, level)
            } else {
                base.attributes
            };
            let min = dotaoss_core::white_damage_least(hdef.unit, level, attrs).max(1);
            let max = min.saturating_add(hdef.unit.damage_spread.max(0));
            (min, max)
        } else {
            (base.damage_min, base.damage_max)
        };
        let base_vision = if env.is_night {
            base.night_vision
        } else {
            base.day_vision
        }
        .unwrap_or_else(|| default_vision(layout.kind, env.is_night))
        .max(0);
        let primary = base.primary;
        let template = resolve_unit_template(npc_name, unit_kind, hero_opt, neutral_opt, team, pos);
        let unit_body = unit_bodies::body_of(
            template,
            env.map,
            UnitIdentity {
                kind: unit_kind,
                hero: hero_opt,
                neutral: neutral_opt,
                team,
                pos,
            },
        );
        let def = hero_opt
            .and_then(dotaoss_core::hero_def)
            .map(|hero| hero.unit)
            .or_else(|| {
                neutral_opt
                    .and_then(dotaoss_core::NeutralKind::of)
                    .map(dotaoss_core::NeutralKind::def)
            })
            .or_else(|| unit_body.map(|body| body.def));
        let body = match (unit_kind, hero_opt, layout.kind) {
            (UnitKind::Hero, Some(hero), _) => DerivedUnit::Hero(hero),
            (UnitKind::CreepHero, _, ClassKind::SpiritBear) => DerivedUnit::SpiritBear {
                level,
                needs_attributes: !base.agility_present,
            },
            _ => DerivedUnit::Other {
                kind: unit_kind,
                def,
            },
        };
        let mut astral_speed = None;
        let mut pending_astral_owner: Option<Handle> = None;
        if layout.class_name == "CDOTA_Unit_Elder_Titan_AncestralSpirit"
            && let Some(owner) = owner_hero_body(&self.layouts, env.entities, ent, layout)
        {
            astral_speed = self
                .modifiers
                .for_entity(idx, ent.handle().raw())
                .filter(|modifier| {
                    self.modifiers.modifier_name(modifier, env.tables)
                        == Some("modifier_elder_titan_ancestral_spirit")
                        && modifier.caster_handle == Some(owner.handle().raw())
                        && modifier
                            .ability_handle
                            .and_then(|raw| env.resolve_inflictor(raw))
                            == Some(Inflictor::Ability(AbilityId::ANCESTRAL_SPIRIT))
                        && modifier.holds(now_secs)
                })
                // This Source carrier uses its move_slow field for the resolved walking pace.
                .find_map(|modifier| {
                    modifier
                        .move_slow
                        .filter(|speed| speed.is_finite() && *speed > 0.0)
                })
                .map(f32_to_fixed);
            if astral_speed.is_none() {
                pending_astral_owner = Some(owner.handle());
            }
        }
        let roshan_stops = if layout.kind == ClassKind::Roshan {
            let moving = has_active_modifier(
                &self.modifiers,
                ent,
                "modifier_roshan_moving",
                now_secs,
                env.tables,
            );
            let grab = self
                .modifiers
                .for_entity(idx, ent.handle().raw())
                .find(|modifier| {
                    modifier.caster_handle == Some(ent.handle().raw())
                        && self.modifiers.modifier_name(modifier, env.tables)
                            == Some("modifier_roshan_grab_self")
                        && modifier.holds(now_secs)
                })
                .map(|modifier| modifier.serial_num);
            let slam = layout
                .ability_places(ent)
                .iter()
                .flatten()
                .filter_map(|path| ent.handle_at(path))
                .find(|handle| {
                    env.resolve_inflictor(handle.raw())
                        == Some(Inflictor::Ability(
                            dotaoss_core::NeutralAbility::RoshanSlam.id(),
                        ))
                })
                .and_then(|handle| env.entities.by_handle(handle))
                .and_then(|ability| {
                    let path = env.entities.path_in(ability, "m_fCooldown").ok()?;
                    read_f32(ability, Some(&path)).map(secs_to_ticks)
                });
            let mut state = self.roshan_movement;
            let stops = state.observe(ent.handle().raw(), moving, grab, slam);
            *roshan_interrupts = Some(state);
            stops
        } else {
            None
        };
        if let DerivedUnit::SpiritBear { .. } = body {
            let bear_talents = &dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS;
            let mut learned = Talents::default();
            let modifier_abilities = self
                .modifiers
                .for_entity(idx, ent.handle().raw())
                .filter(|modifier| modifier.holds(now_secs))
                .filter_map(|modifier| modifier.ability_handle.map(Handle::from_raw));
            for handle in layout
                .ability_places(ent)
                .iter()
                .flatten()
                .filter_map(|path| ent.handle_at(path))
                .chain(modifier_abilities)
            {
                let Some(ability) = env.entities.by_handle(handle) else {
                    continue;
                };
                let paths = self
                    .kit_cache
                    .ability_paths(env.entities, ability.class_id());
                if read_u32(ability, paths.level.as_ref()).unwrap_or(0) > 0
                    && let Some(key) = crate::kit::resolve_ability_key(ability, paths, env.tables)
                    && let Some(slot) = bear_talents.iter().position(|&talent| talent == key)
                    && let Some(slot) = u8::try_from(slot).ok().and_then(TalentSlot::new)
                    && let Some(updated) = learned.with(slot)
                {
                    learned = updated;
                }
            }
            hero_learned_talents = Some(learned);
        }
        let owner_talents = if unit_kind != UnitKind::Hero {
            owner_hero_body(&self.layouts, env.entities, ent, layout).and_then(|owner_hero| {
                let owner_layout = self.layouts.get(&owner_hero.class_id())?;
                let ClassKind::Hero(Some(owner_hero_id)) = owner_layout.kind else {
                    return None;
                };
                let keys = dotaoss_core::hero_talent_keys(owner_hero_id)?;
                let mut learned = Talents::default();
                for path in owner_layout.ability_places(owner_hero).iter().flatten() {
                    let Some(ab_handle) = owner_hero.handle_at(path) else {
                        continue;
                    };
                    let Some(ab_ent) = env.entities.by_handle(ab_handle) else {
                        continue;
                    };
                    let paths = self
                        .kit_cache
                        .ability_paths(env.entities, ab_ent.class_id());
                    if read_u32(ab_ent, paths.level.as_ref()).unwrap_or(0) > 0
                        && let Some(key) =
                            crate::kit::resolve_ability_key(ab_ent, paths, env.tables)
                        && let Some(pos) = keys.iter().position(|&k| k == key)
                        && let Some(slot) = u8::try_from(pos).ok().and_then(TalentSlot::new)
                        && let Some(updated) = learned.with(slot)
                    {
                        learned = updated;
                    }
                }
                Some((owner_hero_id, learned))
            })
        } else {
            None
        };
        let is_ranged = base.attack_cap.map_or_else(
            || def.is_some_and(|unit| unit.projectile_speed.is_some()),
            |cap| cap == 2,
        );
        let mut stat_modifiers =
            self.collect_stat_modifiers(env, collected, ent, idx, team, (pos, facing));
        let pace = self
            .early_waves
            .pace(ent.handle().raw(), env.clock.dotaoss_tick, eid)
            .and_then(|pace| dotaoss_core::effect_def(pace.id));
        if let Some(pace) = pace
            && stat_modifiers.iter().all(|worn| worn.name != pace.key)
        {
            stat_modifiers.push(StatModifier {
                name: pace.key,
                self_cast: true,
                level: 1,
                ..StatModifier::default()
            });
        }
        let mut seat_teams = [None; dotaoss_proto::MAX_SEATS];
        for (slot_idx, seat) in self
            .active_seats
            .iter()
            .take(dotaoss_proto::MAX_SEATS)
            .enumerate()
        {
            seat_teams[slot_idx] = Some((seat.slot, seat.team));
        }
        let crate::derived_stats::DerivedStats {
            attributes,
            armor,
            attack_range,
            attack_speed,
            attack_speed_fraction,
            attack_time,
            attack_point,
            magic_resist,
            status_resist,
            evasion,
            move_speed,
            pace,
            vision_radius,
            true_sight_radius,
            cast_rates,
            cast_speed,
            carried_cast_range_bonus,
            slowed: derived_slowed,
            damage: damage_change,
            regen_gained,
        } = crate::derived_stats::compute_derived_stats_with(
            StatInputs {
                body,
                level,
                is_ranged,
                is_illusion: is_illusion_body,
                is_night: env.is_night,
                attributes: base.attributes,
                base_armor_s2: base.armor,
                base_mr_pct_s2: base.magic_resist,
                base_ms_s2: base.move_speed,
                base_range: if npc_name == Some("npc_dota_invoker_forged_spirit") {
                    crate::derived_stats::forged_spirit_range(max_hp)
                } else {
                    base.attack_range
                },
                base_vision_s2: base_vision,
                base_true_sight: if matches!(layout.kind, ClassKind::Ancient | ClassKind::Outpost) {
                    0
                } else {
                    default_true_sight(layout.kind)
                },
                bat_s2: base.base_attack_time,
                items: &items,
                neutral: hero_neutral_snap,
                talents: hero_learned_talents,
                abilities: &abilities,
                hidden_abilities: &hidden_abilities,
                mod_flags,
                source: SourceStatFacts {
                    current_mana: base.mana_fixed,
                    max_mana: Fixed::from_int(base.max_mana),
                    health: (Fixed::from_int(hp), Fixed::from_int(max_hp)),
                    debuff_immune: state64 & (unit_state::DEBUFF_IMMUNE | unit_state::MAGIC_IMMUNE)
                        != 0,
                    hides: state64 & unit_state::INVISIBLE != 0
                        || self
                            .modifiers
                            .for_entity(idx, ent.handle().raw())
                            .any(|held| held.hides(now_secs)),
                    in_water: env.map_data.in_water(pos)
                        || has_active_modifier(
                            &self.modifiers,
                            ent,
                            "modifier_slardar_puddle",
                            now_secs,
                            env.tables,
                        ),
                    roshan_stops,
                },
            },
            &stat_modifiers,
            crate::derived_stats::WorldStatFacts {
                silenced: state64 & unit_state::SILENCED != 0,
                standing_allied_barracks: if matches!(team, Team::Radiant | Team::Dire) {
                    collected.standing_barracks[team_bucket(team)]
                } else {
                    0
                },
                near_own_cog: {
                    let radius = rules::units(
                        dotaoss_core::heroes::rattletrap::data::RATTLETRAP_OVERCLOCKING_V
                            .cogs_radius
                            .first()
                            .int(),
                    );
                    collected.power_cogs.iter().any(|&(cog_owner, cog_pos)| {
                        cog_owner == ent.handle().raw() && pos.within(cog_pos, radius)
                    })
                },
                natural_day_share: {
                    let natural = dotaoss_core::time_of_day(dotaoss_tick, env.schedule);
                    (!natural.night).then_some((natural.ticks_left, rules::HALF_DAY_TICKS))
                },
                holder: owner_opt,
                holder_team: matches!(team, Team::Radiant | Team::Dire).then_some(team),
                seat_teams,
                artifact_potency: neutral_potency,
                owner_talents,
            },
        );
        // Reconcile ability cast ranges when Dormant Curio potency or foreign item ownership
        // changes the carried cast-range bonus relative to kit projection.
        if !abilities.is_empty() && unit_kind != UnitKind::Courier {
            let kit_cast_range = crate::derived_stats::carried_stats(
                &items,
                hero_neutral_snap,
                is_ranged,
                is_illusion_body,
                mod_flags.bauble_rank,
            )
            .0
            .cast_range_bonus;
            let cast_range_delta = carried_cast_range_bonus - kit_cast_range;
            if cast_range_delta != 0 {
                for ability in &mut abilities {
                    if let Some(range) = ability.range()
                        && range > 0
                    {
                        ability.set_range(Some(range.saturating_add(cast_range_delta).max(0)));
                    }
                }
            }
        }
        // Of a lane creep Dota networks what it mends by itself, whatever mends it besides.
        if creep_tier.is_some() {
            hp_regen += regen_gained.0;
            mana_regen += regen_gained.1;
        }
        // Active Armlet / Berserker's Sabatons Unholy Strength drains HP/s outside Source 2 `m_flHealthThinkRegen`.
        if let Some(unholy) = effects.iter().find(|effect| {
            matches!(
                effect.id,
                EffectId::UNHOLY_STRENGTH | EffectId::BERSERKERS_SABATONS_ACTIVE
            )
        }) {
            let item = match unholy.inflictor {
                Some(Inflictor::Item(id)) => id,
                _ if unholy.id == EffectId::BERSERKERS_SABATONS_ACTIVE => {
                    ItemId::BERSERKERS_SABATONS
                }
                _ => ItemId::ARMLET,
            };
            if let Some(item_def) = dotaoss_core::item_def(item) {
                let drain = item_def.value_int("unholy_health_drain_per_second").max(0);
                hp_regen -= Fixed::from_int(drain);
            }
        }
        let vision_radius = dotaoss_core::pit_vision(
            vision_radius,
            def.is_some_and(|d| d.pit_blind),
            pos,
            env.map.boss_zones,
        );
        let armor = armor
            + unit_bodies::armor_by_the_clock(
                abilities
                    .iter()
                    .chain(&hidden_abilities)
                    .map(|held| held.id),
                env.clock.dotaoss_tick,
                env.schedule,
            );
        let attack_damage = AttackDamage::of(
            base_damage,
            base.damage_bonus,
            damage_change,
            is_illusion_body,
        );
        let u_vec_idx = built.units.len();
        tethers.links.extend(
            stat_modifiers
                .iter()
                .filter_map(|modifier| Some((modifier.tether_caster?, u_vec_idx))),
        );
        let is_tether_caster = stat_modifiers
            .iter()
            .any(|modifier| modifier.mark() == Some(Mark::Tether) && modifier.self_cast);
        drop(stat_modifiers);

        let move_speed = astral_speed.unwrap_or(move_speed);

        let flying_courier =
            layout.kind == ClassKind::Courier && level >= rules::COURIER_FLYING_LEVEL;
        let flying_vision = flying_courier
            || mod_flags.flying_vision
            || (state64 & (unit_state::FLYING | unit_state::FORCED_FLYING_VISION) != 0);

        // Track per-entity visible ability layout epoch (increments on stolen/invoked/swapped
        // ability slots).
        let ability_layout_epoch = if abilities.is_empty() {
            0
        } else {
            let ids = abilities.iter().map(|ability| ability.id);
            match self.prev_ability_layout.get_mut(&idx) {
                Some((prev_ids, epoch)) => {
                    if !prev_ids.iter().copied().eq(ids.clone()) {
                        *prev_ids = ids.collect();
                        *epoch = epoch.saturating_add(1);
                    }
                    *epoch
                }
                None => {
                    self.prev_ability_layout.insert(idx, (ids.collect(), 0));
                    0
                }
            }
        };

        // Build `StatusFlags` strictly consistent with `cast` and `channel`!
        let mut status_bits = compute_unit_status_bits(
            state64,
            mod_flags,
            &effects,
            derived_slowed,
            cast.is_some(),
            channel.is_some() || item_channel_elapsed.is_some(),
        );
        crate::modifiers::populate_effective_controls(&mut effects, status_bits);
        let barriers = self.modifiers.project_barriers(
            idx,
            ent.handle().raw(),
            max_hp,
            now_secs,
            env.tables,
            |raw| env.resolve_inflictor(raw),
            |raw| self.facts_of_caster(env.entities, raw),
        );
        crate::effect_terms::count_what_barriers_have_left(&mut effects, &barriers);

        if can_hide_world_body(layout) && effects_bits & unit_state::EF_NODRAW != 0 {
            status_bits |= StatusFlags::HIDDEN_BODY;
        }
        if flying_vision {
            status_bits |= StatusFlags::FLYING_VISION;
        }
        if flying_courier {
            status_bits |= StatusFlags::FLYING_MOVEMENT;
        }
        let controllable_by = layout
            .controllable_by_player64
            .as_ref()
            .and_then(|path| ent.u64(path))
            .map(|raw| {
                self.active_seats
                    .iter()
                    .filter(|seat| {
                        seat.team == team
                            && seat.player_id < 64
                            && raw & (1u64 << seat.player_id) != 0
                    })
                    .fold(0u16, |mask, seat| mask | (1u16 << seat.slot.index()))
            })
            .filter(|mask| *mask != 0 && *mask != owner_opt.map_or(0, |slot| 1u16 << slot.index()));

        // Only emit `hit_health` for hit-pip units (Observer/Sentry/Serpent wards, Couriers);
        // real-HP wards like Venomancer Plague Wards (450 HP) use normal HP.
        let hit_health = if (dotaoss_core::kind_def(unit_kind).hit_count.is_some()
            || unit_kind == UnitKind::WardCombat)
            && max_hp <= 48
        {
            Some(Fixed::from_int(hp))
        } else {
            None
        };

        // Lotus Pool -> also emit `PoolView` using exact `dotaoss_core` lotus rules (50:00 Greater).
        if unit_kind == UnitKind::LotusPool && built.pools.len() < MAX_LOTUS_POOLS {
            let lotuses =
                Self::read_lotus_count(&mut self.kit_cache, ent, &layout.items, env.entities);
            built.pools.push(PoolView { id: eid, lotuses });
        }

        *self.unit_observations.entry(unit_kind).or_default() += 1;
        // A combat log line names a hero body by its hero and anything else by its NPC name.
        let combat_role = match unit_kind {
            UnitKind::Hero if is_primary_hero => Some(UnitRole::Hero),
            UnitKind::Hero if is_illusion_body => Some(UnitRole::Illusion),
            UnitKind::Hero => Some(UnitRole::Clone),
            // Every other body: lane and neutral creeps, couriers, wards and summons alike,
            // which a line tells apart from their namesakes by health and place.
            _ => Some(UnitRole::Companion),
        };
        let combat_name = if unit_kind == UnitKind::Hero {
            hero_opt.and_then(dotaoss_core::hero_def).map(|def| def.key)
        } else {
            npc_name
        };
        if let (Some(role), Some(name)) = (combat_role, combat_name) {
            let unit = CombatUnit {
                id: eid,
                role,
                owner: owner_opt,
            };
            let health = base.hp.unwrap_or(max_hp);
            self.combat_units
                .observe_at(dotaoss_tick, name, team, unit, Some((pos, health)));
        }

        built
            .units_by_src_idx
            .insert(idx, (eid, (sx, sy), u_vec_idx));
        let is_illusion = dotaoss_core::disclosure::shown_illusion(&effects);
        if is_illusion_body {
            let replicated = layout
                .replicating_hero
                .as_ref()
                .and_then(|p| ent.handle_at(p))
                .filter(|h| h.is_valid())
                .and_then(|h| env.entities.by_handle(h))
                .and_then(|real_ent| self.peek_entity_id(real_ent.index()))
                .or_else(|| {
                    hero_opt.and_then(|hid| {
                        self.active_seats
                            .iter()
                            .find(|s| s.hero == hid)
                            .and_then(|s| self.hero_entity_id.get(&s.slot).copied())
                    })
                });
            if let Some(real_id) = replicated
                && real_id != eid
                && built.side_images.len() < MAX_SIDE_IMAGES
            {
                built.side_images.push((eid, real_id));
            }
        }
        let network_activity = read_i32(ent, layout.network_activity.as_ref());
        let last_attack_time = read_f32(ent, layout.last_attack_time.as_ref());
        if let Some(lat) = last_attack_time
            && lat.is_finite()
            && lat >= 0.0
        {
            built.last_attack_times.insert(eid, lat);
        }
        if unit_kind == UnitKind::Tower
            && let Some(target_handle) = layout
                .tower_attack_target
                .as_ref()
                .and_then(|p| ent.handle_at(p))
                .filter(|h| h.is_valid())
            && let Some(&target_eid) = collected.visible_handle_set.get(&target_handle.raw())
        {
            built.tower_targets.insert(eid, target_eid);
        }
        if let Some(caster_raw) = mod_flags.meat_hook_caster
            && let Some(&caster_eid) = collected
                .visible_handle_set
                .get(&caster_raw)
                .or_else(|| collected.handle_to_eid.get(&caster_raw))
        {
            built.meat_hook_caught.push((eid, caster_eid));
        }
        let shoved_by = mod_flags.shoved.map(|(by, ..)| by);
        let push_inflictor = mod_flags
            .forced_push_ability
            .or(shoved_by)
            .and_then(|raw| env.resolve_inflictor(raw));
        let forced = derive_forced_view(status_bits, now_secs, &effects, mod_flags, push_inflictor);
        let exact_attack_speed = Fixed {
            raw: (attack_speed << Fixed::FRAC_BITS) | i32::from(attack_speed_fraction),
        };
        let active_item_id = active_item.and_then(|slot| {
            let idx = usize::from(slot.index());
            if slot == ItemSlot::TOWN_PORTAL {
                town_portal.map(|item| item.id)
            } else {
                items.get(idx).and_then(|item| item.map(|i| i.id))
            }
        });
        let action = self.action_phases.derive(
            eid,
            dotaoss_tick,
            now_secs,
            cast.as_ref(),
            channel,
            item_channel_elapsed,
            active_item_id,
            network_activity,
            last_attack_time,
            attack_point,
            attack_time,
        );
        #[cfg(feature = "viewer")]
        let (activity, deferred_activity) = {
            let hasted =
                self.is_unit_hasted(env, idx, ent.handle().raw(), unit_kind, state64, mod_flags);
            let grounded_stone_form = effects
                .iter()
                .any(|effect| effect.id == EffectId::FAMILIAR_STONE_FORM);
            let flies = flying_courier
                || state64 & unit_state::FLYING != 0
                || (!grounded_stone_form
                    && (unit_body.is_some_and(|b| b.def.flies)
                        || self.has_visual_flight_effect(env, idx, ent.handle().raw(), &effects)));
            let moving = action.is_none()
                && forced.is_none()
                && matches!(network_activity, Some(1502 | 1506));
            let view = derive_unit_activity(
                unit_kind,
                hero_opt,
                neutral_opt,
                team,
                pos,
                move_speed,
                moving,
                hasted,
                flies,
                action,
                exact_attack_speed,
                cast_speed,
            );
            (
                view,
                DeferredActivity {
                    moving,
                    hasted,
                    flies,
                    cast_speed,
                },
            )
        };
        #[cfg(not(feature = "viewer"))]
        let (activity, deferred_activity) = {
            let _ = cast_speed;
            (dotaoss_proto::ActivityView::default(), DeferredActivity)
        };
        if is_tether_caster {
            tethers.paces.push((u_vec_idx, pace, deferred_activity));
        }
        if let Some(owner_handle) = pending_astral_owner {
            astral_spirits.push((owner_handle, u_vec_idx, deferred_activity));
        }
        if let Some(caster_raw) =
            self.modifiers
                .for_entity(idx, ent.handle().raw())
                .find_map(|modifier| {
                    (self.modifiers.modifier_name(modifier, env.tables)
                        == Some("modifier_bex_cosmic_horror_behavior")
                        && self.modifiers.takes_effect(modifier, now_secs))
                    .then_some(modifier.caster_handle)
                    .flatten()
                })
        {
            built.bex_horrors.push((u_vec_idx, caster_raw));
        }
        let deny = compute_deny_eligibility(
            unit_body.map_or(unit_kind, |body| body.def.kind),
            team,
            hp,
            max_hp,
            status_bits,
            &effects,
            state64 & (unit_state::UNTARGETABLE | unit_state::ATTACK_IMMUNE) != 0,
        );
        let summon_inflictor = mod_flags
            .summon_ability_handle
            .and_then(|raw| env.resolve_inflictor(raw));
        let summoned_by = resolve_summoned_by(
            unit_kind,
            &layout.class_name,
            npc_name,
            is_illusion_body,
            summon_inflictor,
        );
        let rates = cast_rates.map_or(CastRates::NOMINAL, |(cd, mana)| CastRates {
            cooldown_bp: cd,
            item_cooldown_bp: cd,
            mana_cost_bp: mana,
        });
        let mut view = UnitView {
            activity,
            objective_ready: None,
            barriers,
            id: eid,
            kind: unit_kind,
            team,
            pos,
            facing,
            hp,
            max_hp,
            mana,
            max_mana,
            move_speed,
            attack_damage: attack_damage.shown,
            attack_damage_min: attack_damage.least,
            attack_damage_max: attack_damage.most,
            attack_range,
            attack_time: GameSpan::from_millis(attack_time),
            attack_point: GameSpan::from_millis(attack_point),
            attack_speed: exact_attack_speed,
            armor,
            magic_resist,
            collision: UNKNOWN_HULL,
            bound: UNKNOWN_HULL,
            statuses: StatusFlags { bits: status_bits },
            attributes,
            primary,
            hero: hero_opt,
            owner: owner_opt.filter(|_| !is_nobodys(unit_kind)),
            level,
            abilities,
            items,
            effects,
            hp_regen,
            mana_regen,
            town_portal,
            neutral_creep: neutral_opt,
            status_resist,
            evasion,
            seen_by: Some(seen_by),
            hit_health,
            vision_grant: lit_for
                .map(|side| {
                    let radius = if env.is_night {
                        dotaoss_core::WATCHER_NIGHT_VISION
                    } else {
                        dotaoss_core::WATCHER_DAY_VISION
                    };
                    (side, Fixed::from_int(radius))
                })
                .or_else(|| {
                    self.modifiers
                        .for_entity(idx, ent.handle().raw())
                        .find_map(|modifier| {
                            (self.modifiers.modifier_name(modifier, env.tables)
                                == Some("modifier_silencer_last_word")
                                && self.modifiers.takes_effect(modifier, now_secs))
                            .then(|| {
                                let caster = modifier.caster_handle?;
                                let side = collected
                                    .handle_to_team
                                    .get(&caster)
                                    .or_else(|| {
                                        self.source_events
                                            .tick_memory
                                            .handle_team_cache
                                            .get(&caster)
                                    })
                                    .copied()?;
                                (side != team && matches!(side, Team::Radiant | Team::Dire))
                                    .then_some((side, Fixed::from_int(300)))
                            })
                            .flatten()
                        })
                }),
            gathering: None,
            lit_for,
            forced,
            creep_tier,
            action,
            host: None,
            look: 0,
            upgrades: UnitUpgrades {
                scepter: mod_flags.scepter_active,
                shard: mod_flags.upgrades.shard,
            },
            is_illusion,
            neutral: hero_neutral_snap,
            template,
            summoned_by,
            own: Some(OwnUnitView {
                vision_radius,
                true_sight_radius,
                queue: Vec::new(),
                hidden_abilities,
                ability_layout_epoch,
                active_item,
                controllable_by,
                deny,
                rates,
                panel: None,
                courier: None,
            }),
        };
        if let Some(body) = unit_body {
            unit_bodies::settle(&mut view, body);
        }
        built.units.push(view);
    }

    /// The neutral item in the mode its wearer switched it to, which only the modifier it puts on
    /// the wearer tells: the `m_bToggleState` of a Stonefeather Satchel never changes.
    fn switched_neutral(
        &self,
        neutral: Option<NeutralEquipmentView>,
        wearer: &Entity,
        env: &SnapshotEnv<'_>,
    ) -> Option<NeutralEquipmentView> {
        let mut neutral = neutral?;
        if neutral.artifact == Some(dotaoss_core::STONEFEATHER_SATCHEL) {
            let mut worn = self
                .modifiers
                .for_entity(wearer.index(), wearer.handle().raw());
            neutral.set_active(!worn.any(|modifier| {
                modifier.damage == Some(0)
                    && self.modifiers.modifier_name(modifier, env.tables)
                        == Some("modifier_item_stonefeather_satchel")
            }));
        }
        Some(neutral)
    }

    fn collect_stat_modifiers<'s>(
        &'s self,
        env: &'s SnapshotEnv<'s>,
        collected: &CollectedEntities<'_>,
        ent: &Entity,
        idx: u32,
        team: Team,
        stance: (Vec2, Angle),
    ) -> Vec<StatModifier<'s>> {
        let now_secs = env.clock.now_secs;
        let horn_time = env.clock.horn_time;
        self.modifiers
            .for_entity(idx, ent.handle().raw())
            .filter_map(|modifier| {
                let name = self.modifiers.modifier_name(modifier, env.tables)?;
                let change = self.modifiers.named_change(modifier, name);
                let extra_stat_mod = crate::derived_stats::EXTRA_STAT_MODIFIERS.contains(&name);
                if (change.changes_nothing() && !extra_stat_mod)
                    || !self.modifiers.takes_effect(modifier, now_secs)
                {
                    return None;
                }
                let inflictor = modifier
                    .ability_handle
                    .and_then(|raw| env.resolve_inflictor(raw));
                let timing = (!modifier.aura
                    || name == "modifier_brewmaster_liquid_courage_passive")
                    .then(|| modifier_ticks(modifier.creation_time, modifier.duration, now_secs))
                    .flatten();
                let caster_ability_rank = (modifier.ability_level <= 0)
                    .then(|| {
                        let ability = env
                            .entities
                            .by_handle(Handle::from_raw(modifier.ability_handle?))?;
                        let level = self.kit_cache.ability_level(env.entities, ability)?;
                        u8::try_from(level).ok()
                    })
                    .flatten();
                let brew_stance = (name == "modifier_brewmaster_drunken_brawler_passive")
                    .then(|| {
                        let ability = env
                            .entities
                            .by_handle(Handle::from_raw(modifier.ability_handle?))?;
                        let path = env.entities.path_in(ability, "m_iBrawlActive").ok()?;
                        read_i32(ability, Some(&path))
                    })
                    .flatten();
                let stacks = if name == "modifier_flagbearer_creep_aura_effect" {
                    modifier
                        .aura_owner_handle
                        .into_iter()
                        .chain(modifier.caster_handle)
                        .find_map(|raw| {
                            let flagbearer = env.entities.by_handle(Handle::from_raw(raw))?;
                            let layout = self.layouts.get(&flagbearer.class_id())?;
                            if layout.kind != ClassKind::LaneCreep {
                                return None;
                            }
                            let path = env.entities.path_in(flagbearer, "m_flCreateTime").ok()?;
                            let created =
                                read_f32(flagbearer, Some(&path)).filter(|&time| time > 0.0)?;
                            let clock =
                                dotaoss_core::FLAGBEARER_CREEP.auras.first()?.growth_clock?;
                            let schedule = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
                            Some(clock.count(
                                game_time_to_tick(created, horn_time, schedule.horn),
                                schedule,
                            ))
                        })
                        .unwrap_or(modifier.stack_count.max(0) as u32)
                } else {
                    modifier.stack_count.max(0) as u32
                };
                Some(StatModifier {
                    name,
                    change: Some(change),
                    caster: modifier
                        .caster_handle
                        .and_then(|caster| self.facts_of_caster(env.entities, caster)),
                    // The handles known are those of heroes.
                    laid_by_summon: modifier
                        .caster_handle
                        .filter(|caster| !self.caster_facts.contains_key(caster))
                        .and_then(|caster| env.entities.by_handle(Handle::from_raw(caster)))
                        .and_then(|caster| self.layouts.get(&caster.class_id()))
                        .is_some_and(|layout| !matches!(layout.kind, ClassKind::Hero(_))),
                    brew_stance,
                    orb_levels: name
                        .starts_with("modifier_invoker_")
                        .then_some(modifier.caster_handle)
                        .flatten()
                        .map(|invoker| self.modifiers.orb_levels(invoker, env.tables))
                        .filter(|&levels| levels != [0, 0, 0]),
                    told_pace: modifier.told_pace(name).or_else(|| {
                        self.modifiers
                            .pace_of_the_charge(modifier, name, env.tables)
                    }),
                    told_armor: modifier.armor,
                    effectiveness: modifier.told_effectiveness(),
                    charged: modifier.charged_ticks(name),
                    faces_away: name == "modifier_axe_battle_hunger"
                        && modifier
                            .caster_handle
                            .and_then(|axe| {
                                let axe = Handle::from_raw(axe);
                                projectile_body_position(env.entities, &self.layouts, axe)
                            })
                            .is_some_and(|((x, y), _)| {
                                let (at, facing) = stance;
                                dotaoss_core::heroes::axe::faces_away(
                                    at,
                                    facing,
                                    source2_to_vec2(x, y),
                                )
                            }),
                    anchor_dragging: name == "modifier_tidehunter_dead_in_the_water" && {
                        // Allow a small boundary tolerance because dragging clamps the anchor onto
                        // the chain radius (350u) at the end of each tick.
                        let chain = rules::units(
                            dotaoss_core::heroes::tidehunter::data::TIDEHUNTER_DEAD_IN_THE_WATER_V
                                .chain_length
                                .first()
                                .int(),
                        ) - Fixed::from_ratio(1, 2);
                        let (at, _) = stance;
                        let anchor = modifier
                            .custom_entity_handle
                            .and_then(|custom| {
                                collected
                                    .tidehunter_anchors
                                    .iter()
                                    .find(|&&(handle, _, _, _)| handle == custom)
                            })
                            .or_else(|| {
                                let caster = modifier.caster_handle?;
                                collected
                                    .tidehunter_anchors
                                    .iter()
                                    .filter(|&&(_, owner, anchor_team, _)| {
                                        anchor_team != team && owner == Some(caster)
                                    })
                                    .min_by_key(|&&(_, _, _, anchor_pos)| {
                                        at.distance_squared(anchor_pos)
                                    })
                            })
                            .or_else(|| {
                                collected
                                    .tidehunter_anchors
                                    .iter()
                                    .filter(|&&(_, owner, anchor_team, _)| {
                                        anchor_team != team && owner.is_none()
                                    })
                                    .min_by_key(|&&(_, _, _, anchor_pos)| {
                                        at.distance_squared(anchor_pos)
                                    })
                            });
                        anchor.is_some_and(|&(_, _, _, anchor_pos)| !at.within(anchor_pos, chain))
                    },
                    sinister_gaze_dist: (name == "modifier_lich_sinister_gaze")
                        .then(|| {
                            self.sinister_gaze_dist
                                .get(&sinister_gaze_key(modifier))
                                .copied()
                        })
                        .flatten(),
                    caster_ability_rank,
                    caster_team_is_enemy: modifier
                        .caster_handle
                        .and_then(|caster| {
                            collected.handle_to_team.get(&caster).or_else(|| {
                                self.source_events
                                    .tick_memory
                                    .handle_team_cache
                                    .get(&caster)
                            })
                        })
                        .is_some_and(|&caster_team| caster_team != team),
                    level: modifier.ability_level.clamp(0, i32::from(u8::MAX)) as u8,
                    stacks,
                    source_damage: modifier.damage,
                    elapsed: modifier.age(now_secs),
                    ticks_left: timing.map(|(left, _)| left),
                    ticks_total: timing.map(|(_, total)| total),
                    inflictor,
                    self_cast: modifier.caster_handle == Some(ent.handle().raw()),
                    aura: modifier.aura,
                    caster_broken: modifier
                        .aura_owner_handle
                        .or(modifier.caster_handle)
                        .and_then(|source| env.entities.by_handle(Handle::from_raw(source)))
                        .and_then(|source| {
                            let layout = self.layouts.get(&source.class_id())?;
                            layout.unit_state64.as_ref().and_then(|p| source.u64(p))
                        })
                        .is_some_and(|bits| bits & unit_state::PASSIVES_DISABLED != 0),
                    tether_caster: (change.mark == Some(Mark::TetherHaste))
                        .then(|| {
                            collected
                                .visible_handle_set
                                .get(&modifier.caster_handle?)
                                .copied()
                        })
                        .flatten(),
                    source_tower_tier: matches!(
                        name,
                        "modifier_tower_armor_bonus" | "modifier_tower_aura_bonus"
                    )
                    .then(|| {
                        let tower_handle = modifier.caster_handle.or(modifier.aura_owner_handle)?;
                        let tower = env.entities.by_handle(Handle::from_raw(tower_handle))?;
                        let layout = self.layouts.get(&tower.class_id())?;
                        let key = unit_name(
                            tower,
                            layout.unit_name_st_idx.as_ref(),
                            layout.name_idx.as_ref(),
                            env.tables,
                        )?;
                        let (_, suffix) = key.split_once("_tower")?;
                        let tier = suffix.chars().next()?.to_digit(10)?;
                        usize::try_from(tier.checked_sub(1)?).ok()
                    })
                    .flatten(),
                })
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_built_units(
        &mut self,
        env: &SnapshotEnv<'_>,
        collected: &CollectedEntities<'_>,
        tethers: &Tethers,
        astral_spirits: Vec<(Handle, usize, DeferredActivity)>,
        roshan_interrupts: Option<RoshanMovement>,
        current_alive_structures: BTreeSet<EntityId>,
        pending_captures: Vec<(EntityId, UnitKind, Team, Vec2)>,
        capture_channelers: Vec<(EntityId, Team, Vec2, UnitKind)>,
        built: &mut BuiltUnits,
        events: &mut Vec<EventKind>,
    ) {
        let dotaoss_tick = env.clock.dotaoss_tick;
        for &(caster, ally_index) in &tethers.links {
            let Some(&(id, _, caster_index)) = built.units_by_src_idx.get(&caster.index()) else {
                continue;
            };
            let pace = tethers.paces.iter().find(|&&(at, ..)| at == caster_index);
            if let Some(&(_, pace, deferred)) = pace.filter(|_| id == caster) {
                let ally_speed = built.units[ally_index].move_speed;
                let final_speed = pace.tethered_to(ally_speed);
                let unit = &mut built.units[caster_index];
                unit.move_speed = final_speed;
                refresh_unit_activity(unit, deferred);
            }
        }

        if let Some(migration) = roshan_interrupts {
            self.roshan_movement = migration;
        }
        for (owner, spirit_index, deferred) in astral_spirits {
            if let Some(&(owner_id, _, owner_index)) = built.units_by_src_idx.get(&owner.index())
                && collected.visible_handle_set.get(&owner.raw()) == Some(&owner_id)
            {
                let final_speed = built.units[owner_index].move_speed;
                let unit = &mut built.units[spirit_index];
                unit.move_speed = final_speed;
                refresh_unit_activity(unit, deferred);
            }
        }

        // Bex Cosmic Horrors dynamically share 50% of Bex's armor and magic resistance.
        let share_pct = dotaoss_core::heroes::bex::data::BEX_COSMIC_HORRORS_V
            .horror_resistance_share_percent
            .first()
            .int();
        for &(u_idx, caster_raw) in &built.bex_horrors {
            let Some(&caster_id) = collected.visible_handle_set.get(&caster_raw) else {
                continue;
            };
            let Some(&(id, _, owner_index)) = built.units_by_src_idx.get(&caster_id.index()) else {
                continue;
            };
            if id != caster_id || owner_index == u_idx {
                continue;
            }
            let (owner_armor, owner_mr) = (
                built.units[owner_index].armor,
                built.units[owner_index].magic_resist,
            );
            let horror = &mut built.units[u_idx];
            horror.armor += Fixed {
                raw: (i64::from(owner_armor.raw) * i64::from(share_pct) / 100) as i32,
            };
            horror.magic_resist =
                combine_shared_magic_resist(horror.magic_resist, owner_mr, share_pct);
        }

        self.action_phases.retain_live(&built.units_by_src_idx);
        let shrine_ids: Vec<EntityId> = built
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Shrine)
            .map(|u| u.id)
            .collect();
        self.shrine_readiness
            .sync_clock(dotaoss_tick, env.schedule, &shrine_ids);
        let live_twin_gates = built
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Neutral)
            .count();
        for unit in &mut built.units {
            let shrine_ready =
                unit.kind == UnitKind::Shrine && self.shrine_readiness.is_ready(unit.id);
            unit.objective_ready = compute_objective_ready(
                unit,
                dotaoss_tick,
                env.schedule,
                shrine_ready,
                live_twin_gates,
            );
            unit_bodies::settle_objective(unit, env.map, built.gates_are_in_use);
        }
        populate_control_hosts(&mut built.units);
        self.combat_units.retire(dotaoss_tick);
        self.died_structures_this_tick = self
            .prev_alive_structures
            .difference(&current_alive_structures)
            .copied()
            .collect();
        self.prev_alive_structures = current_alive_structures;

        let capture_reach = Fixed::from_int(500);
        for (unit, obj_kind, team, obj_pos) in pending_captures {
            if events.len() >= MAX_EVENTS_PER_BATCH {
                break;
            }
            let pick_from = |list: &[(EntityId, Team, Vec2, UnitKind)]| {
                list.iter()
                    .filter(|&&(_, h_team, h_pos, h_kind)| {
                        h_team == team && h_kind == obj_kind && obj_pos.within(h_pos, capture_reach)
                    })
                    .min_by_key(|&&(id, _, h_pos, _)| (obj_pos.distance_squared(h_pos), id))
                    .map(|&(id, ..)| id)
            };
            let by = pick_from(&capture_channelers)
                .or_else(|| pick_from(&self.source_events.tick_memory.prev_capture_channelers));
            events.push(EventKind::Captured { unit, team, by });
        }
        self.source_events.tick_memory.prev_capture_channelers = capture_channelers;
    }

    /// Pass 4: read world & planted trees, refresh shared `dotaoss_core::vision::SightCache`,
    /// build team vision sources, score ground items/runes/projectiles, sort & deduplicate view
    /// rows, and refresh bag sale marks.
    pub(super) fn compute_visibility(
        &mut self,
        env: &SnapshotEnv<'_>,
        collected: &CollectedEntities<'_>,
        built: &mut BuiltUnits,
        events: &mut Vec<EventKind>,
    ) -> VisibilityPassOutput {
        let now_secs = env.clock.now_secs;
        let dotaoss_tick = env.clock.dotaoss_tick;

        // World trees (`m_bWorldTreeState`) and planted trees (`CDOTA_TempTree`) BEFORE ground
        // items, runes, and projectiles so `self.sight_cache` reflects this tick's exact forest.
        let felled_trees = self.read_felled_trees(env.spec_ent, env.rad_ent, env.dire_ent);
        self.stats.trees_felled_max = self.stats.trees_felled_max.max(felled_trees.len() as u32);
        self.emit_tree_diffs(&felled_trees, events);

        let mut planted_positions: Vec<Vec2> = Vec::new();
        let mut planted_trees: Vec<PlantedTreeView> = Vec::new();
        let mut acorn_sites = None;
        let mut live_temp_tree_handles = FxHashSet::default();
        let mut cur_planted_trees: BTreeMap<u32, Vec2> = BTreeMap::new();
        for &ent in &collected.active_entities {
            if planted_trees.len() >= MAX_PLANTED_TREES {
                break;
            }
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            if layout.kind != ClassKind::TempTree {
                continue;
            }
            let Some(pos) = layout.pos.read_vec2(env.entities, ent) else {
                continue;
            };
            let sites = acorn_sites.get_or_insert_with(|| {
                self.modifiers.acorn_sites(now_secs, env.tables, |handle| {
                    let thinker = env.entities.by_handle(handle).filter(|e| e.is_active())?;
                    self.layouts
                        .get(&thinker.class_id())?
                        .pos
                        .read_vec2(env.entities, thinker)
                })
            });
            let is_acorn = sites
                .iter()
                .any(|at| pos.within(*at, Fixed::from_ratio(1, 16)));
            let handle = ent.handle();
            live_temp_tree_handles.insert(handle.raw());
            cur_planted_trees.insert(handle.raw(), pos);
            let tree_id = self.planted_tree_id(handle);
            planted_positions.push(pos);
            planted_trees.push(PlantedTreeView {
                id: tree_id,
                pos,
                kind: if is_acorn {
                    TreeKind::Acorn
                } else {
                    TreeKind::Ordinary
                },
            });
        }
        for (&handle, &pos) in &self.source_events.tick_memory.prev_planted_trees {
            if !cur_planted_trees.contains_key(&handle) && events.len() < MAX_EVENTS_PER_BATCH {
                events.push(EventKind::TreeFelled { at: pos, by: None });
            }
        }
        self.source_events.tick_memory.prev_planted_trees = cur_planted_trees;
        self.prune_planted_tree_ids(&live_temp_tree_handles);

        // Update shared `dotaoss_core::vision::SightCache` for this tick's exact forest.
        let sight_block = self
            .sight_cache
            .refresh_block(env.map_data.sight_map, &felled_trees, &planted_trees)
            .unwrap_or_else(|_| env.map_data.sight_map.terrain_block())
            .clone();

        let mut team_vision_sources = [Vec::new(), Vec::new()];
        let mut coned_vision: [Vec<(PointSight, Option<dotaoss_core::SightCone>)>; 2] =
            [Vec::new(), Vec::new()];
        for &(side, pos, radius, flying) in &collected.sight_markers {
            let radius = radius[usize::from(env.is_night)];
            if radius > 0 {
                let eye = PointSight {
                    pos,
                    radius: Fixed::from_int(radius),
                    tier: env.map_data.ground_tier(pos),
                    flying,
                };
                team_vision_sources[side].push(eye);
                coned_vision[side].push((eye, None));
            }
        }
        let team_of_eid = |id: EntityId| -> Option<Team> {
            built
                .units_by_src_idx
                .get(&id.index())
                .filter(|&&(eid, ..)| eid == id)
                .map(|&(_, _, u_idx)| built.units[u_idx].team)
                .or_else(|| {
                    self.active_seats
                        .iter()
                        .find(|s| self.hero_entity_id.get(&s.slot).copied() == Some(id))
                        .map(|s| s.team)
                })
        };
        for unit in &built.units {
            let tier = env.map_data.ground_tier(unit.pos);
            let own_cone = dotaoss_core::SightCone::from_unit(unit);
            let mut own_vision_pending = unit.vision_radius().is_some_and(|r| r > Fixed::ZERO);
            for (side, eye) in PointSight::from_unit(unit, env.map, tier) {
                let cone = if own_vision_pending && side == unit.team {
                    own_vision_pending = false;
                    own_cone
                } else {
                    None
                };
                if let Some(index) = SCAN_TEAMS.iter().position(|&team| team == side) {
                    team_vision_sources[index].push(eye);
                    coned_vision[index].push((eye, cone));
                }
            }
            if unit.statuses.bits & (StatusFlags::TRUESIGHT_IMMUNE | StatusFlags::OUT_OF_GAME) == 0
            {
                for effect in &unit.effects {
                    let Some(edef) =
                        dotaoss_core::effect_def(effect.id).filter(|d| d.caster_vision > 0)
                    else {
                        continue;
                    };
                    let Some(caster_team) = effect.caster.and_then(team_of_eid) else {
                        continue;
                    };
                    if caster_team == unit.team {
                        continue;
                    }
                    if let Some(index) = SCAN_TEAMS.iter().position(|&team| team == caster_team) {
                        let vision_radius = if effect.id == EffectId::BOUNTY_HUNTER_TRACK {
                            let has_l25_vision = effect.caster.is_some_and(|caster_eid| {
                                built
                                    .units_by_src_idx
                                    .get(&caster_eid.index())
                                    .filter(|&&(eid, ..)| eid == caster_eid)
                                    .map(|&(_, _, u_idx)| &built.units[u_idx])
                                    .is_some_and(|caster_u| {
                                        caster_u
                                            .hero
                                            .zip(caster_u.owner)
                                            .and_then(|(hero, slot)| {
                                                collected.seats.hero_talents.get(&slot).map(|tv| {
                                                    dotaoss_core::has_talent_key_of(
                                                        hero,
                                                        tv.learned,
                                                        "special_bonus_unique_bounty_hunter_8",
                                                    )
                                                })
                                            })
                                            .unwrap_or(false)
                                    })
                            });
                            if has_l25_vision {
                                i32::from(edef.caster_vision)
                                    .max(unit.vision_radius().map_or(0, |r| r.to_int()))
                            } else {
                                1
                            }
                        } else {
                            i32::from(edef.caster_vision)
                        };
                        let eye = PointSight {
                            pos: unit.pos,
                            radius: Fixed::from_int(vision_radius),
                            tier,
                            flying: true,
                        };
                        team_vision_sources[index].push(eye);
                        coned_vision[index].push((eye, None));
                    }
                }
            }
        }
        let point_seen = |pos, forest: &SightBlock| {
            point_seen_with_cones(
                pos,
                env.map_data.ground_tier(pos),
                env.map.boss_zones,
                &coned_vision,
                forest,
            )
        };

        // Ground items (`CDOTA_Item_Physical`) and runes (`CDOTA_Item_Rune`).
        let mut loot: Vec<LootView> = Vec::new();
        let mut loot_by_src_idx: FxHashMap<u32, EntityId> = FxHashMap::default();
        let mut runes: Vec<RuneView> = Vec::new();
        let mut live_bounty_runes: BTreeMap<u32, u32> = BTreeMap::new();
        let mut public_ground = BTreeMap::new();
        for &ent in &collected.active_entities {
            let idx = ent.index();
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            match layout.kind {
                ClassKind::GroundItem => {
                    let Some(pos) = layout.pos.read_vec2(env.entities, ent) else {
                        continue;
                    };
                    let Some(item_h) = layout
                        .phys_item_handle
                        .as_ref()
                        .and_then(|p| ent.handle_at(p))
                        .filter(|h| h.is_valid())
                    else {
                        continue;
                    };
                    let Some(item_ent) = env.entities.by_handle(item_h) else {
                        continue;
                    };
                    let ip = self.kit_cache.item_paths(env.entities, item_ent.class_id());
                    let Some(item_id) = resolve_item_id(item_ent, ip, env.entities, env.tables)
                    else {
                        let is_tidehunter_fish = env
                            .entities
                            .class_of(item_ent)
                            .is_some_and(|c| c.name() == "CDOTA_Item_Tidehunter_Fish")
                            || entity_name_in(
                                item_ent,
                                ip.name_idx.as_ref(),
                                env.entity_names_table,
                            ) == Some("item_tidehunter_fish");
                        if is_tidehunter_fish && built.units.len() < MAX_VIEW_UNITS {
                            let item_team = env
                                .entities
                                .path_in(item_ent, "m_iTeamNum")
                                .ok()
                                .and_then(|p| read_i32(item_ent, Some(&p)));
                            let team = item_team
                                .or_else(|| read_i32(ent, layout.team.as_ref()))
                                .and_then(team_from_dota)
                                .filter(|&t| matches!(t, Team::Radiant | Team::Dire))
                                .or_else(|| {
                                    self.active_seats
                                        .iter()
                                        .find(|s| s.hero == HeroId::TIDEHUNTER)
                                        .map(|s| s.team)
                                })
                                .unwrap_or(Team::Neutral);
                            let eid = self.entity_id(ent);
                            let seen = point_seen(pos, &sight_block);
                            built
                                .units
                                .push(tidehunter_fish_unit_view(eid, team, pos, seen));
                        }
                        continue;
                    };
                    if loot.len() >= MAX_SNAPSHOT_LOOT {
                        continue;
                    }
                    let item_def = dotaoss_core::item_def(item_id);
                    if item_def.is_some_and(|d| d.public_loot) {
                        public_ground.insert(item_h, item_id);
                    }
                    let raw_charges = read_i32(item_ent, ip.current_charges.as_ref()).unwrap_or(0);
                    let charges = ground_item_charges(item_id, item_def, raw_charges);
                    let level = read_u32(item_ent, ip.level.as_ref())
                        .unwrap_or(1)
                        .clamp(1, u32::from(u8::MAX)) as u8;
                    let eid = self.entity_id(ent);
                    let seen = point_seen(pos, &sight_block);
                    loot_by_src_idx.insert(idx, eid);
                    loot.push(LootView {
                        id: eid,
                        pos,
                        item: item_id,
                        charges,
                        seen_by: Some(seen),
                        level,
                    });
                }
                ClassKind::Rune => {
                    if runes.len() >= MAX_SNAPSHOT_RUNES {
                        continue;
                    }
                    let Some(pos) = layout.pos.read_vec2(env.entities, ent) else {
                        continue;
                    };
                    let Some(rune_kind) =
                        read_i32(ent, layout.rune_type.as_ref()).and_then(rune_from_dota)
                    else {
                        continue;
                    };
                    let eid = self.entity_id(ent);
                    let seen = point_seen(pos, &sight_block);
                    let gold = (rune_kind == RuneKind::Bounty).then(|| {
                        let raw = ent.handle().raw();
                        let spawn_tick = self
                            .source_events
                            .tick_memory
                            .bounty_rune_spawn_tick
                            .get(&raw)
                            .copied()
                            .unwrap_or(dotaoss_tick);
                        live_bounty_runes.insert(raw, spawn_tick);
                        dotaoss_core::bounty_rune_gold(spawn_tick, env.schedule)
                    });
                    let expires_at = dotaoss_core::rune_expires_at(
                        nearest_rune_spot_kind(env.map, pos),
                        dotaoss_tick,
                        env.schedule,
                        true,
                    );
                    runes.push(RuneView {
                        id: eid,
                        pos,
                        kind: rune_kind,
                        gold,
                        seen_by: Some(seen),
                        expires_at: expires_at.map(Tick::new),
                    });
                }
                _ => {}
            }
        }
        self.source_events.tick_memory.bounty_rune_spawn_tick = live_bounty_runes;

        // Sort all `EntityId`-keyed collections strictly ascending!
        built.units.sort_unstable_by_key(|u| u.id);
        built.units.dedup_by_key(|u| u.id);
        // Rebuild `units_by_src_idx` indices after sorting `units` so projectiles resolve accurately!
        let eid_to_u_idx: FxHashMap<EntityId, usize> = built
            .units
            .iter()
            .enumerate()
            .map(|(i, u)| (u.id, i))
            .collect();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (eid, _, u_idx) in built.units_by_src_idx.values_mut() {
            if let Some(&new_i) = eid_to_u_idx.get(eid) {
                *u_idx = new_i;
            }
        }
        self.refresh_bag_sale_marks(env.entities, &built.units, &built.units_by_src_idx);

        loot.sort_unstable_by_key(|l| l.id);
        loot.dedup_by_key(|l| l.id);
        runes.sort_unstable_by_key(|r| r.id);
        runes.dedup_by_key(|r| r.id);
        built.pools.sort_unstable_by_key(|p| p.id);
        built.pools.dedup_by_key(|p| p.id);

        // Projectiles with terrain/tree SightBlock visibility.
        let scene = crate::projectiles::ProjectileScene {
            units_by_src_idx: &built.units_by_src_idx,
            units: &built.units,
            loot_by_src_idx: &loot_by_src_idx,
            is_active: &|handle| {
                env.entities
                    .by_handle(handle)
                    .is_some_and(Entity::is_active)
            },
        };
        let projectile_seen = |pos| point_seen(pos, &sight_block);
        let projectiles = self.projectiles.step_and_project(
            env.entities.server_tick(),
            now_secs,
            env.clock.dt_secs,
            &scene,
            &projectile_seen,
        );
        self.projectiles
            .drain_events(&scene, &projectile_seen, events);
        self.stats.projectiles_emitted += projectiles.len() as u64;
        self.stats.runes_emitted += runes.len() as u64;
        self.stats.loot_emitted += loot.len() as u64;

        VisibilityPassOutput {
            felled_trees,
            planted_trees,
            team_vision_sources,
            loot,
            runes,
            public_ground,
            eid_to_u_idx,
            projectiles,
        }
    }

    /// Pass 5: step teleports, rune/lotus/neutral/public-loot diffs, build `PlayerView` +
    /// `SlotStats`, assemble `WorldView`, project forecasts, and emit `SideFacts`.
    pub(super) fn step_combat_and_objectives(
        &mut self,
        env: &SnapshotEnv<'_>,
        mut collected: CollectedEntities<'_>,
        mut built: BuiltUnits,
        vis: VisibilityPassOutput,
        mut events: Vec<EventKind>,
    ) -> TickBuildOutput {
        let now_secs = env.clock.now_secs;
        let dotaoss_tick = env.clock.dotaoss_tick;

        // Active teleports (`modifier_teleporting`) + `EventKind::Teleported` diffs.
        let teleports = self.build_teleports(
            now_secs,
            env.entities,
            env.tables,
            &collected.primary_hero_by_handle,
            &collected.visible_handle_set,
            &built.units,
        );
        self.diff_teleports(&teleports, &built.units, &mut events);

        // Track current ground rune ids.
        let mut cur_rune_ids = BTreeSet::new();
        for r in &vis.runes {
            cur_rune_ids.insert(r.id);
        }
        self.prev_rune_ids = cur_rune_ids;

        // Track Lotus Pool growth (`dotaoss_core::POOL_GROWTH` schedule) and plucks
        // (`DataTeamPlayer_t::m_iLotusesTaken`), updating `PoolView::{lotuses, next_in}` and
        // emitting `EventKind::LotusPlucked`.
        self.step_lotus_pools(
            dotaoss_tick,
            env.schedule,
            &mut built.pools,
            &built.units,
            env.rad_ent,
            env.dire_ent,
            &mut events,
        );
        self.gathering.step_and_project(
            &mut built.units,
            &built.pools,
            dotaoss_core::grown_at(dotaoss_tick, env.schedule),
            &events,
            env.dt_ticks,
        );

        // Synthesize `Order::LearnTalent` & `Order::LearnAttributeBonus` on entity transitions.
        self.synthesize_talent_orders(&collected.seats.hero_talents);

        // Track Dota 7.42a Neutral Crafting & Madstone offers (`PlayerView::neutral_offer` +
        // synthesized `Order::CraftNeutral`).
        let mut neutral_offers = self.step_neutral_crafting(
            dotaoss_tick,
            env.schedule,
            env.rad_ent,
            env.dire_ent,
            &collected.seats.seat_current_neutral,
        );

        self.diff_public_ground(dotaoss_tick, vis.public_ground, env.entities, &mut events);

        self.prev_bottled_rune = std::mem::take(&mut collected.seats.seat_bottled_rune);

        let (players, new_leaves) = self.build_players_and_slot_stats(
            env,
            &mut collected.seats,
            &built.units,
            &vis.eid_to_u_idx,
            &mut neutral_offers,
        );

        // Glyphs (sorted by Team: Radiant then Dire).
        let glyphs = self.read_glyphs(env.gr_ent, now_secs);

        // Shop stock (sorted strictly by `(team, item)` with no duplicates).
        let stock = self.read_stock(env.gr_ent, now_secs);

        // Talents sorted by SlotId.
        let talents: Vec<dotaoss_proto::TalentView> =
            collected.seats.hero_talents.into_values().collect();

        // Roshan LairView (index 0 on DOTA map).
        let lairs = vec![LairView {
            objective: ObjectiveKind::Roshan,
            lair: 0,
            fell_at: self
                .roshan_fell_at
                .filter(|&t| t <= dotaoss_tick)
                .map(Tick::new),
            alive_known_by: self.roshan_alive_seen,
            falls: if self.roshan_fell_at.is_some() {
                self.roshan_falls
            } else {
                0
            },
            predicted_respawn_at: None,
        }];

        let clock = MatchClock {
            game: (dotaoss_tick as i32).saturating_sub(env.schedule.horn as i32),
            paused: false,
            day: Ticks::new(dotaoss_tick),
            light: env.time_of_day_override,
        };
        let scores = [Team::Radiant, Team::Dire].map(|team| score_of(&players, team));

        let pos_of_entity = |ent_idx: u32| -> Option<(f64, f64)> {
            let ent = env.entities.get(ent_idx)?;
            if !ent.is_active() {
                return None;
            }
            if let Some(layout) = self.layouts.get(&ent.class_id()) {
                return layout.pos.read_source2(env.entities, ent);
            }
            PosPaths::resolve(env.entities, ent.class_id()).read_source2(env.entities, ent)
        };
        let team_of_handle = |raw: u32| collected.handle_to_team.get(&raw).copied();
        let relocate_warnings =
            self.modifiers
                .active_relocate_warnings(now_secs, env.tables, pos_of_entity);
        self.ground_effects
            .advance(now_secs, |unit, serial| self.modifiers.stands(unit, serial));
        // A trail lies where whoever leaves it has just been.
        let trail_side = |spot: Vec2| {
            self.modifiers
                .carriers("modifier_dark_seer_surge", now_secs, env.tables)
                .filter_map(|runner| {
                    let (x, y) = pos_of_entity(runner.index())?;
                    let away = source2_to_vec2(x, y).distance_squared(spot);
                    Some((away, runner.raw(), team_of_handle(runner.raw())?))
                })
                .min_by_key(|&(away, runner, _)| (away, runner))
                .map(|(_, _, team)| team)
        };
        let drawn_zones = self.ground_effects.zones(now_secs, |owner, ability, spot| {
            owner.and_then(team_of_handle).or_else(|| {
                (ability == AbilityId::SURGE)
                    .then(|| trail_side(spot))
                    .flatten()
            })
        });
        let ground_zones = self.modifiers.active_ground_zones(
            now_secs,
            env.tables,
            |thinker, ability, on_units_too| {
                let handle = Handle::from_raw(thinker.parent_handle);
                let Some(body) = env.entities.by_handle(handle) else {
                    return self.ground_effects.spot(thinker, ability);
                };
                if !body.is_active()
                    || (on_units_too && env.entities.class_of(body)?.name() != "CDOTA_BaseNPC")
                {
                    return None;
                }
                let (x, y) = pos_of_entity(body.index())?;
                Some(Spot {
                    center: source2_to_vec2(x, y),
                    radius: None,
                })
            },
            team_of_handle,
            drawn_zones,
        );

        let mut view = WorldView {
            tick: Tick::new(dotaoss_tick),
            viewer: None,
            units: built.units,
            projectiles: vis.projectiles,
            players,
            felled_trees: vis.felled_trees,
            planted_trees: vis.planted_trees,
            loot: vis.loot,
            aggro: Vec::new(),
            order_delays: Vec::new(),
            skipped_ticks: Vec::new(),
            stock,
            talents,
            teleports,
            glyphs,
            scans: Vec::new(),
            clock,
            scores,
            runes: vis.runes,
            pools: built.pools,
            lairs,
            tethers: Vec::new(),
            cheats: None,
            predicted_power_rune: None,
            relocate_warnings,
            ground_zones,
            portals: Vec::new(),
            sights: Vec::new(),
            pause: None,
            later: Vec::new(),
        };
        self.project_forecasts(env.entities, now_secs, &mut view);

        built.side_images.sort_unstable();
        built.side_images.dedup_by_key(|(illusion, _)| *illusion);
        let side_facts = SideFacts {
            tick: Tick::new(dotaoss_tick),
            images: built.side_images,
            enemy_bars: view
                .units
                .iter()
                .filter_map(|unit| opposing_ability_bar(unit).map(|bar| (unit.id, bar)))
                .collect(),
        };
        let side_facts = (!side_facts.is_empty()).then_some(side_facts);
        TickBuildOutput {
            view,
            events,
            leaves: new_leaves,
            side_facts,
            tower_targets: built.tower_targets,
            last_attack_times: built.last_attack_times,
            meat_hook_caught: built.meat_hook_caught,
            team_vision_sources: vis.team_vision_sources,
            mana_context: mana_costs::TickManaContext {
                has_source_stolen: true,
                stolen: built.stolen_abilities,
                neutral_potency: built.neutral_potency,
                dead_rates: collected.seats.dead_hero_mana_rate,
                dead_neutral_potency: collected.seats.dead_neutral_potency,
            },
        }
    }

    fn build_players_and_slot_stats(
        &mut self,
        env: &SnapshotEnv<'_>,
        seats: &mut SeatTickState,
        units: &[UnitView],
        eid_to_u_idx: &FxHashMap<EntityId, usize>,
        neutral_offers: &mut FxHashMap<SlotId, NeutralOfferView>,
    ) -> (Vec<PlayerView>, Vec<SlotId>) {
        let now_secs = env.clock.now_secs;
        let dotaoss_tick = env.clock.dotaoss_tick;
        let mut new_leaves: Vec<SlotId> = Vec::new();
        let mut players: Vec<PlayerView> = Vec::with_capacity(self.active_seats.len());
        let mut slot_stats: Vec<SlotStats> = Vec::with_capacity(self.active_seats.len());

        for seat in self.active_seats.clone() {
            let pid = seat.player_id;
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, env.rad_ent),
                Team::Dire => (&self.dire_data, env.dire_ent),
                Team::Neutral | Team::Demo => (&self.radiant_data, None),
            };
            let ts = seat.team_slot;

            // Detect player abandon -> emit `ReplayRecord::Leave`.
            if let Some(pr) = env.pr_ent
                && read_i32(pr, self.player_resource.connection_state[pid].as_ref())
                    == Some(DOTA_CONNECTION_ABANDONED)
                && self.abandoned_slots.insert(seat.slot)
            {
                new_leaves.push(seat.slot);
                self.leaves.push(MatchLeave {
                    slot: seat.slot,
                    tick: Tick::new(dotaoss_tick),
                });
            }

            let (kills, deaths, assists, pr_level, respawn_secs, last_bb_time) =
                env.pr_ent.map_or((0, 0, 0, 1, 0, 0.0), |pr| {
                    (
                        read_u32(pr, self.player_resource.kills[pid].as_ref())
                            .unwrap_or(0)
                            .min(u32::from(u16::MAX)) as u16,
                        read_u32(pr, self.player_resource.deaths[pid].as_ref())
                            .unwrap_or(0)
                            .min(u32::from(u16::MAX)) as u16,
                        read_u32(pr, self.player_resource.assists[pid].as_ref())
                            .unwrap_or(0)
                            .min(u32::from(u16::MAX)) as u16,
                        read_u32(pr, self.player_resource.level[pid].as_ref())
                            .unwrap_or(1)
                            .clamp(1, 30) as u8,
                        read_i32(pr, self.player_resource.respawn_secs[pid].as_ref())
                            .unwrap_or(0)
                            .max(0) as u32,
                        read_f32(pr, self.player_resource.last_buyback_time[pid].as_ref())
                            .unwrap_or(0.0),
                    )
                });

            let (
                gold,
                xp,
                last_hits,
                denies,
                net_worth_earned,
                current_net_worth,
                bb_cd_time,
                hero_damage,
                structure_damage,
            ) = td_ent.map_or((0, 0, 0, 0, 0, 0, 0.0, 0, 0), |td| {
                let rel = read_i32(td, td_paths.reliable_gold[ts].as_ref()).unwrap_or(0);
                let unrel = read_i32(td, td_paths.unreliable_gold[ts].as_ref()).unwrap_or(0);
                let total_gold = read_i32(td, td_paths.total_earned_gold[ts].as_ref()).unwrap_or(0);
                let lost = read_i32(td, td_paths.gold_lost_to_death[ts].as_ref()).unwrap_or(0);
                let xp = read_i32(td, td_paths.total_earned_xp[ts].as_ref())
                    .unwrap_or(0)
                    .max(0);
                let gold = rel.saturating_add(unrel).max(0);
                let nw = read_i32(td, td_paths.net_worth[ts].as_ref())
                    .unwrap_or(0)
                    .max(0)
                    .max(gold);
                let lh = read_u32(td, td_paths.last_hits[ts].as_ref())
                    .unwrap_or(0)
                    .min(u32::from(u16::MAX)) as u16;
                let dn = read_u32(td, td_paths.denies[ts].as_ref())
                    .unwrap_or(0)
                    .min(u32::from(u16::MAX)) as u16;
                let bb_cd = read_f32(td, td_paths.buyback_cd[ts].as_ref()).unwrap_or(0.0);
                let hdmg = read_f32(td, td_paths.hero_damage[ts].as_ref())
                    .map_or(0, |v| v.max(0.0) as i32);
                let tdmg = read_f32(td, td_paths.tower_damage[ts].as_ref())
                    .map_or(0, |v| v.max(0.0) as i32);
                (
                    gold,
                    xp,
                    lh,
                    dn,
                    total_gold.saturating_sub(lost).max(0),
                    nw,
                    bb_cd,
                    hdmg,
                    tdmg,
                )
            });

            // Enforce exact dead/alive unit consistency with `view.units`!
            let raw_unit_eid = self.hero_entity_id.get(&seat.slot).copied();
            let stands_in_view = raw_unit_eid.is_some_and(|id| eid_to_u_idx.contains_key(&id));
            let respawn_left = if stands_in_view {
                0
            } else if seats.hero_is_dead.get(&seat.slot).copied().unwrap_or(false) {
                seats
                    .seat_respawn_ticks
                    .get(&seat.slot)
                    .copied()
                    .filter(|&t| t > 0)
                    .unwrap_or_else(|| respawn_secs.saturating_mul(30))
                    .max(1)
            } else {
                0
            };
            let has_primal_split_spirit = !stands_in_view
                && respawn_left == 0
                && units.iter().any(|body| {
                    body.team == seat.team
                        && body.owner == Some(seat.slot)
                        && body.effects.iter().any(|effect| {
                            effect.id == EffectId::TIMED_LIFE
                                && effect.inflictor
                                    == Some(Inflictor::Ability(AbilityId::PRIMAL_SPLIT))
                        })
                });
            let unit_eid = if !stands_in_view && respawn_left == 0 && !has_primal_split_spirit {
                None
            } else {
                raw_unit_eid
            };
            let kit = if respawn_left > 0 {
                seats.dead_hero_kits.remove(&seat.slot).or_else(|| {
                    Some(Kit {
                        abilities: Vec::new(),
                        items: vec![None; HERO_ITEM_SLOTS],
                        town_portal: None,
                        sellable_slots: 0,
                        reincarnating: false,
                        neutral: None,
                        max_hp: 0,
                        max_mana: 0,
                        recap: None,
                    })
                })
            } else {
                None
            };
            let stash = seats
                .seat_stash
                .remove(&seat.slot)
                .unwrap_or_else(|| vec![None; STASH_SLOTS]);
            let (mut upgrades, _scepter_active) = seats
                .hero_upgrades
                .get(&seat.slot)
                .copied()
                .unwrap_or_default();
            if let Some(watch) = self.scepter_choices.get(&seat.slot) {
                upgrades.scepter_option = watch.option();
            }
            let bb_ready_left = deadline_to_ticks_left(bb_cd_time, now_secs);
            let bb_ready_at = if bb_ready_left > 0 {
                dotaoss_tick.saturating_add(bb_ready_left)
            } else {
                0
            };
            let bought_back_at = (last_bb_time > 0.0).then_some(
                dotaoss_tick.saturating_sub(deadline_to_ticks_left(now_secs, last_bb_time)),
            );

            let courier_stands = units.iter().any(|u| {
                u.kind == UnitKind::Courier && u.team == seat.team && u.owner == Some(seat.slot)
            });
            let (courier_bag, courier_respawn_left) = if courier_stands {
                let _ = seats.dead_courier_info.remove(&seat.slot);
                (None, None)
            } else {
                match seats.dead_courier_info.remove(&seat.slot) {
                    Some((bag, ticks)) => (Some(bag), Some(ticks.max(1))),
                    None => (None, None),
                }
            };
            let backpack = seats.seat_backpack.remove(&seat.slot);
            let respawn_penalty = seats
                .seat_respawn_penalty
                .get(&seat.slot)
                .copied()
                .unwrap_or(0);

            // Keep `PlayerView::level` consistent with the hero entity's authoritative
            // `m_iCurrentLevel` (Source 2 `CDOTA_PlayerResource.m_iLevel` can lag by 1+ ticks).
            let level = unit_eid
                .and_then(|id| eid_to_u_idx.get(&id))
                .map(|&u_idx| units[u_idx].level)
                .or_else(|| seats.dead_hero_level.get(&seat.slot).copied())
                .unwrap_or(pr_level);
            let abandoned = self.abandoned_slots.contains(&seat.slot);

            players.push(PlayerView {
                slot: seat.slot,
                team: seat.team,
                hero: seat.hero,
                unit: unit_eid,
                level,
                kills,
                deaths,
                assists,
                respawn_left: Ticks::new(respawn_left),
                seen_at: Some(Tick::new(dotaoss_tick)),
                bought_back_at: bought_back_at.map(Tick::new),
                abandoned,
                connected: !abandoned,
                own: Some(OwnPlayerView {
                    xp,
                    gold,
                    reliable_gold: td_ent
                        .and_then(|td| read_i32(td, td_paths.reliable_gold[ts].as_ref()))
                        .unwrap_or(0)
                        .max(0),
                    net_worth: current_net_worth,
                    creep_score: CreepScore { last_hits, denies },
                    buyback: BuybackView {
                        ready_at: Tick::new(bb_ready_at),
                        respawn_penalty: Ticks::new(respawn_penalty),
                    },
                    backpack: backpack.unwrap_or_default(),
                    upgrades,
                    stash: Some(stash),
                    kit,
                    kit_mana: None,
                    courier_bag,
                    courier_respawn_left: courier_respawn_left.map(Ticks::new),
                    neutral_offers: neutral_offers.remove(&seat.slot).into_iter().collect(),
                }),
            });

            slot_stats.push(SlotStats {
                slot: seat.slot,
                kills,
                deaths,
                assists,
                last_hits,
                denies,
                net_worth: net_worth_earned,
                hero_damage,
                structure_damage,
                current_net_worth,
            });
        }
        players.sort_unstable_by_key(|p| p.slot);
        slot_stats.sort_unstable_by_key(|s| s.slot);
        self.last_slot_stats = slot_stats;
        (players, new_leaves)
    }

    #[cfg(feature = "viewer")]
    fn haste_class_of(
        &self,
        modifier: &LiveModifier,
        tables: &StringTables,
    ) -> source_events::HasteClass {
        const MAX_HASTE_CLASS_CACHE: usize = 4_096;
        if let Some(cls) = modifier
            .modifier_class
            .and_then(|c| usize::try_from(c).ok())
            && cls < MAX_HASTE_CLASS_CACHE
        {
            if let Some(&Some(cached)) = self
                .source_events
                .tick_memory
                .haste_class_cache
                .borrow()
                .get(cls)
            {
                return cached;
            }
            let Some(name) = self.modifiers.modifier_name(modifier, tables) else {
                return source_events::HasteClass::None;
            };
            let class = classify_haste_name(name);
            let mut cache = self
                .source_events
                .tick_memory
                .haste_class_cache
                .borrow_mut();
            if cache.len() <= cls {
                cache.resize(cls + 1, None);
            }
            cache[cls] = Some(class);
            return class;
        }
        self.modifiers
            .modifier_name(modifier, tables)
            .map_or(source_events::HasteClass::None, classify_haste_name)
    }

    #[cfg(feature = "viewer")]
    fn is_unit_hasted(
        &self,
        env: &SnapshotEnv<'_>,
        idx: u32,
        handle_raw: u32,
        unit_kind: UnitKind,
        state64: u64,
        mod_flags: UnitModifierFlags,
    ) -> bool {
        use source_events::HasteClass;
        if mod_flags.haste_rune {
            return true;
        }
        let now_secs = env.clock.now_secs;
        self.modifiers.for_entity(idx, handle_raw).any(|modifier| {
            let class = self.haste_class_of(modifier, env.tables);
            if class == HasteClass::None || !self.modifiers.takes_effect(modifier, now_secs) {
                return false;
            }
            let caster_learned = |key: &str| {
                let caster = modifier.caster_handle.unwrap_or(handle_raw);
                self.facts_of_caster(env.entities, caster)
                    .is_some_and(|c| dotaoss_core::has_talent_key_of(c.hero, c.talents, key))
            };
            match class {
                HasteClass::None => false,
                HasteClass::Always => true,
                HasteClass::ItemTimed(unslowable_ticks) => {
                    modifier_ticks(modifier.creation_time, modifier.duration, now_secs)
                        .is_some_and(|(left, total)| total.saturating_sub(left) < unslowable_ticks)
                }
                HasteClass::CourierOnly => unit_kind == UnitKind::Courier,
                HasteClass::CourierFountain => {
                    unit_kind == UnitKind::Courier
                        && rules::COURIER_FOUNTAIN_SPEED >= dotaoss_core::HASTE_RUNE_SPEED
                }
                HasteClass::Hightail => {
                    let rank = usize::from(modifier.ability_level.clamp(1, 4) as u8 - 1);
                    dotaoss_core::heroes::lycan::data::LYCAN_SUMMON_WOLVES_HIGHTAIL_V
                        .min_movespeed
                        .at(rank)
                        .int()
                        >= dotaoss_core::HASTE_RUNE_SPEED
                }
                HasteClass::BattleTrance => state64 & unit_state::NO_UNIT_COLLISION != 0,
                HasteClass::PrimalBeastTrample => {
                    let rank = usize::from(modifier.ability_level.clamp(1, 4) as u8 - 1);
                    dotaoss_core::heroes::primal_beast::data::PRIMAL_BEAST_TRAMPLE_V
                        .unslowable
                        .value
                        .talented(rank, caster_learned)
                        .int()
                        > 0
                }
                HasteClass::Exorcism => {
                    let rank = usize::from(modifier.ability_level.clamp(1, 3) as u8 - 1);
                    dotaoss_core::heroes::death_prophet::numbers::EXORCISM_UNSLOWABLE_VALUE
                        .talented(rank, caster_learned)
                        .int()
                        > 0
                }
                HasteClass::WispOvercharge => {
                    let rank = usize::from(modifier.ability_level.clamp(1, 4) as u8 - 1);
                    dotaoss_core::heroes::wisp::data::WISP_OVERCHARGE_V
                        .unslowable
                        .value
                        .talented(rank, caster_learned)
                        .int()
                        > 0
                }
            }
        })
    }

    #[cfg(feature = "viewer")]
    fn has_visual_flight_effect(
        &self,
        env: &SnapshotEnv<'_>,
        idx: u32,
        handle_raw: u32,
        effects: &[EffectView],
    ) -> bool {
        let mut has_escape_act = false;
        for effect in effects {
            if matches!(
                effect.id,
                EffectId::FIREFLY
                    | EffectId::ARCTIC_BURN_FLIGHT
                    | EffectId::DARK_ASCENSION
                    | EffectId::JETPACK
                    | EffectId::BLAST_OFF_LEAP
            ) || dotaoss_core::effect_def(effect.id).is_some_and(|def| {
                def.states
                    .always
                    .contains(dotaoss_core::State::FLYING_MOVEMENT)
            }) {
                return true;
            }
            if effect.id == EffectId::RINGMASTER_ESCAPE_ACT {
                has_escape_act = true;
            }
        }
        if !has_escape_act {
            return false;
        }
        self.modifiers.for_entity(idx, handle_raw).any(|modifier| {
            if self.modifiers.modifier_name(modifier, env.tables)
                != Some("modifier_ringmaster_the_box_buff")
                || !self.modifiers.takes_effect(modifier, env.clock.now_secs)
            {
                return false;
            }
            let rank = usize::from(modifier.ability_level.clamp(1, 4) as u8 - 1);
            let learned = |key: &str| {
                modifier
                    .caster_handle
                    .and_then(|c| self.facts_of_caster(env.entities, c))
                    .is_some_and(|c| dotaoss_core::has_talent_key_of(c.hero, c.talents, key))
            };
            dotaoss_core::heroes::ringmaster::data::RINGMASTER_THE_BOX_V
                .grant_flying
                .value
                .talented(rank, learned)
                .int()
                > 0
        })
    }
}

#[cfg(feature = "viewer")]
fn classify_haste_name(name: &str) -> source_events::HasteClass {
    use source_events::HasteClass;
    if let Some(&(always, unslowable_ticks)) = item_unslowable_table().get(name) {
        if always {
            return HasteClass::Always;
        }
        if unslowable_ticks > 0 {
            return HasteClass::ItemTimed(unslowable_ticks);
        }
    }
    match name {
        "modifier_rune_haste"
        | "modifier_centaur_stampede"
        | "modifier_dark_seer_surge"
        | "modifier_weaver_shukuchi"
        | "modifier_lycan_shapeshift"
        | "modifier_lycan_wolf_bite"
        | "modifier_lycan_shapeshift_speed"
        | "modifier_ringmaster_the_box_buff"
        | "modifier_pangolier_gyroshell"
        | "modifier_nyx_assassin_vendetta_fast" => HasteClass::Always,
        "modifier_courier_burst" => HasteClass::CourierOnly,
        "modifier_fountain_aura_buff" => HasteClass::CourierFountain,
        "modifier_lycan_summon_wolves_hightail" => HasteClass::Hightail,
        "modifier_troll_warlord_battle_trance" => HasteClass::BattleTrance,
        "modifier_primal_beast_trample" => HasteClass::PrimalBeastTrample,
        "modifier_death_prophet_exorcism" => HasteClass::Exorcism,
        "modifier_wisp_overcharge" => HasteClass::WispOvercharge,
        _ => HasteClass::None,
    }
}

#[cfg(feature = "viewer")]
fn item_unslowable_table() -> &'static FxHashMap<&'static str, (bool, u32)> {
    static TABLE: std::sync::OnceLock<FxHashMap<&'static str, (bool, u32)>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = FxHashMap::default();
        for item in &dotaoss_core::ITEMS {
            for template in item.modifiers {
                let always = template.flags.has(dotaoss_core::ModFlags::UNSLOWABLE);
                let ticks = template.unslowable_ticks;
                if (always || ticks > 0)
                    && let Some(def) = dotaoss_core::effect_def(template.effect)
                {
                    let entry = map.entry(def.key).or_insert((false, 0));
                    entry.0 |= always;
                    entry.1 = entry.1.max(ticks);
                }
            }
        }
        map
    })
}

fn read_hero_learned_talents(
    hero: &Entity,
    hero_id: HeroId,
    layout: &UnitClassLayout,
    env: &SnapshotEnv<'_>,
    kit_cache: &mut KitFieldCache,
) -> Option<Talents> {
    let keys = dotaoss_core::hero_talent_keys(hero_id)?;
    let mut learned = Talents::default();
    for path in layout.ability_places(hero).iter().flatten() {
        let Some(ab_handle) = hero.handle_at(path) else {
            continue;
        };
        let Some(ab_ent) = env.entities.by_handle(ab_handle) else {
            continue;
        };
        let paths = kit_cache.ability_paths(env.entities, ab_ent.class_id());
        if read_u32(ab_ent, paths.level.as_ref()).unwrap_or(0) > 0
            && let Some(key) = crate::kit::resolve_ability_key(ab_ent, paths, env.tables)
            && let Some(pos) = keys.iter().position(|&k| k == key)
            && let Some(slot) = u8::try_from(pos).ok().and_then(TalentSlot::new)
            && let Some(updated) = learned.with(slot)
        {
            learned = updated;
        }
    }
    Some(learned)
}

/// The kills of a team's players, as many as a score holds: a recording may be forged.
fn score_of(players: &[PlayerView], team: Team) -> u16 {
    let side = players.iter().filter(|player| player.team == team);
    side.fold(0, |score, player| score.saturating_add(player.kills))
}

fn combine_shared_magic_resist(base: Fixed, owner: Fixed, percent: i32) -> Fixed {
    let one = i128::from(Fixed::ONE.raw);
    let shared_num = i128::from(owner.raw) * i128::from(percent);
    let shared_raw = if shared_num < 0 {
        (shared_num - 50) / 100
    } else {
        (shared_num + 50) / 100
    };
    let base_through = (one - i128::from(base.raw)).max(0);
    let shared_through = (one - shared_raw).max(0);
    let combined_through = (base_through * shared_through + (one / 2)) / one;
    let least = i128::from(
        dotaoss_core::MagicResist::basis_points(rules::MIN_MAGIC_RESIST_BP)
            .shown()
            .raw,
    );
    Fixed {
        raw: (one - combined_through).max(least) as i32,
    }
}

fn point_seen_with_cones(
    pos: Vec2,
    tier: u8,
    pits: &[dotaoss_core::PitZone],
    vision_sources: &[Vec<(PointSight, Option<dotaoss_core::SightCone>)>; 2],
    sight_block: &SightBlock,
) -> SeenBy {
    let seen_team = |side: usize| -> bool {
        vision_sources[side].iter().any(|&(eye, cone)| {
            dotaoss_core::SightCone::permits(cone, eye.pos, pos)
                && eye.sees(pos, tier, pits, sight_block)
        })
    };
    SeenBy {
        radiant: seen_team(0),
        dire: seen_team(1),
    }
}

#[cfg(feature = "viewer")]
fn refresh_unit_activity(unit: &mut UnitView, deferred: DeferredActivity) {
    unit.activity = derive_unit_activity(
        unit.kind,
        unit.hero,
        unit.neutral_creep,
        unit.team,
        unit.pos,
        unit.move_speed,
        deferred.moving,
        deferred.hasted,
        deferred.flies,
        unit.action,
        unit.attack_speed,
        deferred.cast_speed,
    );
}

#[cfg(not(feature = "viewer"))]
fn refresh_unit_activity(_unit: &mut UnitView, _deferred: DeferredActivity) {}

/// Checks whether a non-illusion hero is actively channeling `ability_capture` (Outpost)
/// or `ability_lamp_use` (Watcher) on this tick.
fn active_objective_channel(
    ent: &Entity,
    layout: &UnitClassLayout,
    env: &SnapshotEnv<'_>,
    kit_cache: &mut KitFieldCache,
) -> Option<UnitKind> {
    let now_secs = env.clock.now_secs;
    for path in layout.ability_places(ent).iter().flatten() {
        let Some(ab_handle) = ent.handle_at(path) else {
            continue;
        };
        let Some(ab_ent) = env.entities.by_handle(ab_handle) else {
            continue;
        };
        let paths = kit_cache.ability_paths(env.entities, ab_ent.class_id());
        let Some(start) = read_f32(ab_ent, paths.channel_start.as_ref()) else {
            continue;
        };
        if start <= 0.0 || now_secs < start {
            continue;
        }
        let Some(key) = crate::kit::resolve_ability_key(ab_ent, paths, env.tables) else {
            continue;
        };
        let (ability_id, target_kind) = match key {
            "ability_capture" => (AbilityId::CAPTURE, UnitKind::Outpost),
            "ability_lamp_use" => (AbilityId::LAMP_USE, UnitKind::Watcher),
            _ => continue,
        };
        #[allow(
            clippy::float_arithmetic,
            reason = "computing elapsed objective channel ticks from Source 2 timestamps"
        )]
        let elapsed = secs_to_ticks(now_secs - start);
        let longest = dotaoss_core::max_channel_ticks(ability_id);
        if longest > 0 && elapsed <= longest.saturating_add(60) {
            return Some(target_kind);
        }
    }
    None
}

fn awaits_numbered_scepter_choice(
    abilities: &[AbilityView],
    hidden_abilities: &[AbilityView],
    scepter_option: u8,
) -> bool {
    scepter_option == 0
        && dotaoss_core::numbered_upgrade_options_among(
            abilities.iter().chain(hidden_abilities).map(|a| a.id),
        ) > 0
}

fn refresh_abilities_after_scepter_choice(
    hero_id: HeroId,
    learned_talents: Talents,
    mod_flags: UnitModifierFlags,
    abilities: &mut [AbilityView],
) {
    let upgrades = dotaoss_proto::HeroUpgrades {
        scepter_blessing: mod_flags.scepter_active,
        ..mod_flags.upgrades
    };
    let old_upgrades = dotaoss_proto::HeroUpgrades {
        scepter_blessing: false,
        scepter_option: 0,
        ..mod_flags.upgrades
    };
    for ability in abilities {
        let Some(def) = dotaoss_core::ability_def(ability.id) else {
            continue;
        };
        ability.aim = dotaoss_core::effective_targeting(def, upgrades, ability.on, |key| {
            dotaoss_core::has_talent_key_of(hero_id, learned_talents, key)
        })
        .aim;
        if matches!(def.cast_range, dotaoss_core::CastRange::Base) {
            let old_base = dotaoss_core::ability_range_for(ability.id, old_upgrades, false);
            let new_base = dotaoss_core::ability_range_for(ability.id, upgrades, false);
            if new_base != old_base {
                let bonus = ability.range().unwrap_or(0).saturating_sub(old_base).max(0);
                ability.set_range(Some(dotaoss_core::lengthened_reach(new_base, bonus)));
            }
        }
    }
}

fn tidehunter_fish_unit_view(id: EntityId, team: Team, pos: Vec2, seen_by: SeenBy) -> UnitView {
    let hull = Fixed::from_int(dotaoss_core::LEVIATHANS_CATCH_FISH.collision);
    UnitView {
        activity: dotaoss_proto::ActivityView::default(),
        objective_ready: None,
        barriers: Vec::new(),
        id,
        kind: UnitKind::Ward,
        team,
        pos,
        facing: Angle::default(),
        hp: 1,
        max_hp: 1,
        mana: 0,
        max_mana: 0,
        move_speed: Fixed::ZERO,
        attack_damage: 0,
        attack_damage_min: 0,
        attack_damage_max: 0,
        attack_range: Fixed::ZERO,
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(300),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        collision: hull,
        bound: hull,
        statuses: StatusFlags { bits: 0 },
        attributes: dotaoss_proto::Attributes::default(),
        primary: None,
        hero: None,
        owner: None,
        level: 0,
        abilities: Vec::new(),
        items: Vec::new(),
        effects: Vec::new(),
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        seen_by: Some(seen_by),
        hit_health: Some(Fixed::from_int(1)),
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        action: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        is_illusion: false,
        neutral: None,
        template: None,
        summoned_by: None,
        own: Some(OwnUnitView {
            vision_radius: Fixed::ZERO,
            true_sight_radius: Fixed::ZERO,
            queue: Vec::new(),
            hidden_abilities: Vec::new(),
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            deny: None,
            rates: CastRates::NOMINAL,
            panel: None,
            courier: None,
        }),
    }
}

/// The seat whose hero a body is: the one it copies, for an illusion belongs to whoever made it,
/// and by its player where nobody plays that hero.
fn seat_of_body(
    seats: &[SeatInfo],
    hero: Option<HeroId>,
    player: Option<SlotId>,
) -> Option<&SeatInfo> {
    let copied = seats.iter().find(|seat| Some(seat.hero) == hero);
    copied.or_else(|| seats.iter().find(|seat| Some(seat.slot) == player))
}

fn ground_item_charges(
    id: ItemId,
    def: Option<&dotaoss_core::ItemDef>,
    raw_charges: i32,
) -> Option<u8> {
    if let Some(def) = def {
        let has_charges = def.tracks_charges()
            || def.max_charges > 0
            || def.stack_limit > 0
            || id == ItemId::BOTTLE
            || id == ItemId::WARD_DISPENSER
            || raw_charges > 0;
        if !has_charges {
            return None;
        }
        let synthetic_single_charge = raw_charges == 0
            && def.charges > 0
            && def.max_charges == 0
            && def.stack_limit == 0
            && def.cast_charges == 0
            && def.death_charge.is_none()
            && id != ItemId::BOTTLE;
        let count = if synthetic_single_charge {
            def.charges
        } else {
            raw_charges.clamp(0, i32::from(u8::MAX)) as u8
        };
        Some(count)
    } else {
        (raw_charges > 0).then(|| raw_charges.min(i32::from(u8::MAX)) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_score_holds_no_more_kills_than_it_can() {
        let seats = [SlotId::of::<0>(), SlotId::of::<1>()];
        let players = seats.map(|slot| PlayerView {
            kills: u16::MAX,
            ..crate::convert::tests::test_player_view(slot, Team::Radiant)
        });
        assert_eq!(score_of(&players, Team::Radiant), u16::MAX);
        assert_eq!(score_of(&players, Team::Dire), 0);
    }

    #[test]
    fn a_copy_of_a_hero_knows_what_that_hero_does_whoever_made_it() {
        let seat = |slot, hero| SeatInfo {
            slot,
            player_id: 0,
            team: Team::Radiant,
            team_slot: 0,
            hero,
            hero_handle: None,
        };
        let [demon, troll] = [SlotId::of::<2>(), SlotId::of::<7>()];
        let seats = [
            seat(demon, HeroId::SHADOW_DEMON),
            seat(troll, HeroId::TROLL_WARLORD),
        ];
        let whose = |hero, player| seat_of_body(&seats, hero, player).map(|seat| seat.slot);
        assert_eq!(whose(Some(HeroId::TROLL_WARLORD), Some(demon)), Some(troll));
        assert_eq!(whose(Some(HeroId::AXE), Some(demon)), Some(demon));
        assert_eq!(whose(None, None), None);
    }

    #[test]
    fn a_hero_that_bought_back_stands_while_the_scoreboard_still_counts_down() {
        assert!(!hero_lies_dead(Some(0), 48));
        assert!(hero_lies_dead(Some(1), 0));
        assert!(hero_lies_dead(None, 48));
        assert!(!hero_lies_dead(None, 0));
    }

    #[test]
    fn siege_engines_march_in_the_tier_their_name_tells_like_the_creeps_beside_them() {
        for (name, tier) in [
            ("npc_dota_goodguys_siege", CreepTier::Normal),
            ("npc_dota_badguys_siege_upgraded", CreepTier::Super),
            ("npc_dota_goodguys_siege_upgraded_mega", CreepTier::Mega),
            ("npc_dota_creep_badguys_melee_upgraded", CreepTier::Super),
        ] {
            assert_eq!(wave_creep_tier(name), tier, "{name}");
        }
    }
}
