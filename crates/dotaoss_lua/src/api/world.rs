//! World geometry, visibility, clock, catalogue, match metadata, glyph, camps, and ground loot.

use dotaoss_core::{CampKind, StorageClass};
use dotaoss_proto::Vec2;
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_globals, register_units},
    globals::{bounded_integer, exact_integer, seconds, string},
    players,
};
use crate::{
    BindingError,
    state::{Snapshot, State},
    vector,
};

pub(crate) use dotaoss_bot_sdk::draft::SELECTION_TICKS;

/// Points of a circle's rim tested besides its centre in `IsRadiusVisible`.
const RIM_POINTS: usize = 8;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetShopLocation", shop_location),
            ("GetGameState", game_state),
            ("IsItemPurchasedFromSideShop", side_item),
            ("IsItemPurchasedFromSecretShop", secret_item),
            ("GetWorldBounds", bounds),
            ("IsRadiusVisible", radius_visible),
            ("IsLocationPassable", passable),
            ("IsLocationVisible", visible),
            ("GetHeightLevel", height),
            ("GetTimeOfDay", time_of_day),
            ("GetItemComponents", components),
            ("GetItemStockCount", stock),
            ("GetGlyphCooldown", glyph_cooldown),
            ("GetGameMode", game_mode),
            ("GetHeroPickState", hero_pick_state),
        ],
    )?;
    register_units(
        lua,
        context,
        &[
            ("GetItemSlotType", slot_type),
            ("ActionImmediate_Glyph", activate_glyph),
            ("GetAssignedLane", assigned_lane),
        ],
    )
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetDroppedItemList", dropped_items),
            ("GetNeutralSpawners", neutral_spawners),
            ("GetRoshanKillTime", roshan_kill_time),
        ],
    )
}

fn selection_map(state: &State) -> Option<&'static dotaoss_core::MapDef> {
    (state.workshop_layout && state.snapshot.is_none()).then(|| {
        let id = state
            .selection_lobby
            .as_ref()
            .map_or(dotaoss_core::DOTA_ID, |lobby| lobby.map);
        dotaoss_core::map_of(id)
    })
}

fn shop_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let team = bounded_integer(vm, args, 0, 2, 3)?;
    let shop = bounded_integer(vm, args, 1, 0, 5)?;
    let state = context.state.borrow();
    let map = match selection_map(&state) {
        Some(map) => map,
        None => state.snapshot(vm)?.map,
    };
    let position = match shop {
        0 => Some(map.fountains[usize::from(team == 3)]),
        // Live Dota 7.42a: SHOP_SECRET (2) is the East/Dire secret shop (+4886, -1208) and
        // SHOP_SECRET2 (5) is the West/Radiant secret shop (-5080, +1948), while map_data stores
        // Radiant-side at index 0 and Dire-side at index 1.
        2 => map
            .secret_shops
            .get(1)
            .or_else(|| map.secret_shops.first())
            .map(|shop| shop.pos),
        5 => map.secret_shops.first().map(|shop| shop.pos),
        _ => None,
    };
    let value = if let Some(position) = position {
        context.vectors.location(vm, position)?
    } else {
        context.vectors.value(vm, [0.0; 3])?
    };
    vm.results(&[value])
}

fn game_state(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let value = if let Some(snapshot) = &state.snapshot {
        match snapshot.ended {
            Some(dotaoss_client::SessionEnd::Completed) => 6,
            Some(dotaoss_client::SessionEnd::Aborted) => 7,
            None => {
                if snapshot.game_tick < snapshot.horn {
                    4
                } else {
                    5
                }
            }
        }
    } else if state.selecting {
        2
    } else if state.selection_finished {
        3
    } else {
        0
    };
    vm.results(&[Value::Number(f64::from(value))])
}

fn side_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if context.state.borrow().workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return vm.results(&[Value::Boolean(false)]);
    }
    let _key = string(vm, args, 0)?;
    vm.results(&[Value::Boolean(false)])
}

fn secret_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, <[u8]>::len);
    vm.charge_fuel(super::CALL_FUEL + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let state = context.state.borrow();
    if state.workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return vm.results(&[Value::Boolean(false)]);
    }
    let item = crate::catalogue_keys::item_by_key(string(vm, args, 0)?);
    let universal_shop = if state.workshop_layout && state.snapshot.is_none() {
        false
    } else {
        state.snapshot(vm)?.rules().universal_shop
    };
    let value = !universal_shop
        && item
            .and_then(dotaoss_core::item_def)
            .is_some_and(|item| item.secret_shop);
    vm.results(&[Value::Boolean(value)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "the world bounds use the Lua map coordinate origin"
)]
fn bounds(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(32)?;
    let state = context.state.borrow();
    let bounds = if state.workshop_layout
        && state
            .snapshot
            .as_ref()
            .is_none_or(|snapshot| snapshot.map.id == dotaoss_core::DOTA_ID)
    {
        // Limits returned by the Dota 7.42a Workshop API in engine coordinates.
        [-10208.0, -10720.0, 10208.0, 10208.0]
    } else {
        let terrain_cells = state.snapshot(vm)?.statics.metadata().terrain_cells;
        let extent = dotaoss_client::map_maximum_raw(terrain_cells);
        let maximum = extent as f64 / 65536.0 - 9216.0;
        [-9216.0, -9216.0, maximum, maximum]
    };
    let table = vm.new_table()?;
    for (index, value) in bounds.into_iter().enumerate() {
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Number(value),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

/// Whether the seat sees a whole circle: its centre and [`RIM_POINTS`] evenly spaced points of
/// its rim, each as `IsLocationVisible` sees it. A sampling of the disc, not an exact cover.
#[expect(
    clippy::float_arithmetic,
    reason = "the rim points are placed in Lua map coordinates"
)]
fn radius_visible(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let [x, y, _] = vector::read(vm, vm.arg(args, 0))?;
    let radius = vector::number(vm, args, 1)?.max(0.0);
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let mut seen = true;
    for point in 0..=RIM_POINTS {
        let (dx, dy) = if point == 0 {
            (0.0, 0.0)
        } else {
            let angle = std::f64::consts::TAU * point as f64 / RIM_POINTS as f64;
            let (sine, cosine) = crate::math::sin_cos(angle);
            (radius * cosine, radius * sine)
        };
        // A point the protocol cannot name is off the map and seen by no one, as `IsLocationVisible` answers.
        let Some(at) = vector::snapped([x + dx, y + dy]) else {
            seen = false;
            break;
        };
        if !location_visible(vm, &state, snapshot, at)? {
            seen = false;
            break;
        }
    }
    vm.results(&[Value::Boolean(seen)])
}

fn passable(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let plane = vector::plane(vm, vm.arg(args, 0))?;
    vm.charge_fuel(super::CALL_FUEL)?;
    // Dota 7.42a (round-5 run p6loc): no point off the map is passable, however far.
    let Some(at) = vector::snapped(plane) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let statics = &snapshot.statics;
    let Some(cell) = statics.cell_of(at) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let walkable_terrain = statics
        .terrain()
        .get(cell.1 * statics.metadata().terrain_cells as usize + cell.0)
        .is_some_and(|&terrain_cell| dotaoss_core::cell_is_walkable(terrain_cell));
    if !walkable_terrain {
        return vm.results(&[Value::Boolean(false)]);
    }
    let originals = statics.trees();
    let search = dotaoss_client::TreeQuery::search_work(originals.len());
    vm.charge_fuel(search)?;
    let reach = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::GRID_CELL_SIZE * 3);
    let query = statics.tree_query(at, reach);
    let blockers = dotaoss_core::active_base_blockers(snapshot.map, &snapshot.rules());
    vm.charge_fuel(
        query.work(snapshot.felled_trees.len()) - search
            + snapshot.planted_trees.len() as u64
            + blockers.len() as u64 * 4
            + snapshot.units.len() as u64,
    )?;
    if query.ids(&snapshot.felled_trees).into_iter().any(|id| {
        originals
            .get(id as usize)
            .is_some_and(|&tree| dotaoss_core::tree_cells(tree).any(|occupied| occupied == cell))
    }) {
        return vm.results(&[Value::Boolean(false)]);
    }
    if snapshot
        .planted_trees
        .iter()
        .any(|&tree| statics.cell_of(tree) == Some(cell))
    {
        return vm.results(&[Value::Boolean(false)]);
    }
    if blockers.iter().any(|blocker| {
        blocker.team != snapshot.team
            && blocker
                .bodies()
                .any(|(center, radius)| at.within(center, radius))
    }) {
        return vm.results(&[Value::Boolean(false)]);
    }
    let blocked_by_structure = snapshot.units.iter().any(|known| {
        let kind = dotaoss_core::kind_def(known.unit.kind);
        known.visible
            && known.unit.hp > 0
            && kind.structure
            && !kind.walkable
            && known.unit.collision > dotaoss_proto::Fixed::ZERO
            && at.within(known.unit.pos, known.unit.collision)
    });
    vm.results(&[Value::Boolean(!blocked_by_structure)])
}

/// Checks whether `at` is known walkable and clear of trees and structures using only client
/// snapshot facts (matching `stands_clear_known` on the server).
fn is_drop_spot_clear(snapshot: &Snapshot, at: dotaoss_proto::Vec2) -> bool {
    let statics = &snapshot.statics;
    let Some(cell) = statics.cell_of(at) else {
        return false;
    };
    let walkable_terrain = statics
        .terrain()
        .get(cell.1 * statics.metadata().terrain_cells as usize + cell.0)
        .is_some_and(|&terrain_cell| dotaoss_core::cell_is_walkable(terrain_cell));
    if !walkable_terrain {
        return false;
    }
    let tree_radius = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::TREE_RADIUS);
    let originals = statics.trees();
    let reach = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::GRID_CELL_SIZE * 3);
    if statics
        .tree_query(at, reach)
        .ids(&snapshot.felled_trees)
        .into_iter()
        .any(|id| {
            originals.get(id as usize).is_some_and(|&tree| {
                at.within(tree, tree_radius)
                    || dotaoss_core::tree_cells(tree).any(|occupied| occupied == cell)
            })
        })
    {
        return false;
    }
    if snapshot
        .planted_trees
        .iter()
        .any(|&tree| at.within(tree, tree_radius) || statics.cell_of(tree) == Some(cell))
    {
        return false;
    }
    !snapshot.units.iter().any(|known| {
        let kind = dotaoss_core::kind_def(known.unit.kind);
        known.visible
            && known.unit.hp > 0
            && kind.structure
            && !kind.walkable
            && known.unit.collision > dotaoss_proto::Fixed::ZERO
            && at.within(known.unit.pos, known.unit.collision)
    })
}

/// Resolves a Workshop `Action*_DropItem` target onto clear ground when the requested point lies on
/// a cliff, tree, or structure, matching Dota 7.42a's nearest-open-ground drop placement.
pub(crate) fn nearest_open_drop_spot(
    snapshot: &Snapshot,
    requested: dotaoss_proto::Vec2,
    fallback: dotaoss_proto::Vec2,
) -> dotaoss_proto::Vec2 {
    let clamped = dotaoss_core::clamp_to_map(requested);
    if is_drop_spot_clear(snapshot, clamped) {
        return clamped;
    }
    let step = dotaoss_core::rules::GRID_CELL_SIZE;
    for ring in 1..=8i32 {
        let mut best: Option<(i64, dotaoss_proto::Vec2)> = None;
        for dy in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dy.abs() != ring {
                    continue;
                }
                let candidate = dotaoss_core::clamp_to_map(
                    clamped + dotaoss_proto::Vec2::from_ints(dx * step, dy * step),
                );
                if !is_drop_spot_clear(snapshot, candidate) {
                    continue;
                }
                let dist2 = clamped.distance_squared(candidate);
                if best.is_none_or(|(best_d2, _)| dist2 < best_d2) {
                    best = Some((dist2, candidate));
                }
            }
        }
        if let Some((_, spot)) = best {
            return spot;
        }
    }
    fallback
}

fn visible(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let plane = vector::plane(vm, vm.arg(args, 0))?;
    // Dota 7.42a (round-5 run p6loc): no one sees a point off the map, however far.
    let Some(at) = vector::snapped(plane) else {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Boolean(false)]);
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let result = location_visible(vm, &state, snapshot, at)?;
    vm.results(&[Value::Boolean(result)])
}

pub(super) fn location_visible(
    vm: &mut Vm,
    state: &State,
    snapshot: &Snapshot,
    at: Vec2,
) -> Result<bool, LuaError> {
    if state.sight_prepared && state.sight.is_some() {
        vm.charge_fuel(16)?;
        if let Some(seen) = state.sight_bit_at(snapshot, at) {
            return Ok(seen);
        }
    }
    let grid = dotaoss_core::rules::GRID_CELLS as u64;
    let blockers = dotaoss_core::active_base_blockers(snapshot.map, &snapshot.rules()).len();
    vm.charge_fuel(
        16 + snapshot.felled_trees.len() as u64
            + snapshot.planted_trees.len() as u64
            + (snapshot.units.len() + blockers) as u64 * (grid + 1),
    )?;
    Ok(state
        .sight
        .as_ref()
        .ok_or_else(|| vm.error("visibility grid is unavailable"))?
        .sees_units(
            snapshot
                .units
                .iter()
                .filter(|known| known.visible)
                .map(|known| &known.unit),
            state.team,
            at,
        ))
}

fn height(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let plane = vector::plane(vm, vm.arg(args, 0))?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    // Dota's answer beyond the map follows a height field the host has no data for (round-5 run p6height: 5 east and
    // west of the map, 1 north and south); a place the protocol cannot name reads as any other place off the map.
    let tier = vector::snapped(plane).map_or(0, |position| {
        let tier = snapshot.statics.ground_tier(position);
        if state.workshop_layout && snapshot.statics.cell_of(position).is_some() {
            4_u8.saturating_sub(tier).max(1)
        } else {
            tier
        }
    });
    vm.results(&[Value::Number(f64::from(tier))])
}

#[expect(
    clippy::float_arithmetic,
    reason = "the API's clock is a normalized fraction"
)]
fn time_of_day(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    if let Some(override_) = snapshot.time_of_day_override {
        let phase = match override_ {
            dotaoss_proto::TimeOfDayOverride::Day => 0.5,
            dotaoss_proto::TimeOfDayOverride::Night => 0.0,
        };
        return vm.results(&[Value::Number(phase)]);
    }
    let (phase, cycle) = dotaoss_core::day_phase(
        snapshot.day_tick,
        dotaoss_core::rules::Schedule::of(snapshot.horn),
    );
    vm.results(&[Value::Number(f64::from((phase as f32) / (cycle as f32)))])
}

fn components(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, <[u8]>::len);
    vm.charge_fuel(8 + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let key = string(vm, args, 0)?;
    let catalogue = context
        .state
        .borrow()
        .snapshot
        .as_ref()
        .map_or(dotaoss_core::Catalogue::FULL, |snapshot| snapshot.catalogue);
    let item = crate::catalogue_keys::item_by_key(key).and_then(|id| catalogue.item(id));
    let result = vm.new_table()?;
    let mut index = 0;
    for recipe in item.into_iter().flat_map(dotaoss_core::ItemDef::recipes) {
        vm.charge_fuel(16 + 8 * recipe.parts.len() as u64)?;
        if !recipe
            .parts
            .iter()
            .all(|&part| catalogue.item(part).is_some())
        {
            continue;
        }
        let parts = vm.new_table()?;
        for (part_index, &part) in recipe.parts.iter().enumerate() {
            let name = catalogue.item(part).expect("catalogue component").key;
            let value = vm.new_string(name.as_bytes())?;
            vm.raw_set(parts, Value::Number((part_index + 1) as f64), value)?;
        }
        index += 1;
        vm.raw_set(result, Value::Number(f64::from(index)), Value::Table(parts))?;
    }
    vm.results(&[Value::Table(result)])
}

fn stock(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, <[u8]>::len);
    vm.charge_fuel(8 + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let state = context.state.borrow();
    if state.workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return vm.results(&[Value::Number(0.0)]);
    }
    let key = string(vm, args, 0)?;
    let item = crate::catalogue_keys::item_by_key(key);
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(snapshot.stock.len() as u64)?;
    let count = item.and_then(|item| dotaoss_client::item_stock(&snapshot.stock, state.team, item));
    let value = match count {
        // Dota 7.42a counts the stock of an item it keeps none of (boots, dust, components) as 0, not as unlimited.
        Some(dotaoss_client::UNLIMITED_STOCK) if state.workshop_layout => Value::Number(0.0),
        Some(count) => Value::Number(f64::from(count)),
        None if state.workshop_layout => Value::Number(0.0),
        None => Value::Nil,
    };
    vm.results(&[value])
}

fn slot_type(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    vm.charge_fuel(
        state
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len()) as u64,
    )?;
    let inventory =
        state.unit(id).is_some_and(|unit| !unit.items.is_empty()) || state.player(id).is_some();
    let slot = exact_integer(vm, args, 1)?;
    let value = i32::try_from(slot)
        .ok()
        .and_then(dotaoss_core::storage_class)
        .map_or(-1, |class| match class {
            StorageClass::Inventory => 0,
            StorageClass::Backpack => 1,
            StorageClass::Stash => 2,
            StorageClass::Dedicated => -1,
        });
    vm.results(&[Value::Number(f64::from(if inventory { value } else { -1 }))])
}

fn glyph_cooldown(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let ticks = state
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.glyph_cooldown)
        .ok_or_else(|| vm.error("glyph cooldown is not observed"))?;
    vm.results(&[Value::Number(seconds(ticks))])
}

fn activate_glyph(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    context.issue_seat(vm, id, dotaoss_proto::SeatOrder::Glyph)?;
    Ok(0)
}

fn game_mode(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let (map, preset) = state
        .snapshot
        .as_ref()
        .map(|snapshot| (snapshot.map.id, snapshot.rules().preset))
        .or_else(|| {
            state
                .selection_lobby
                .as_ref()
                .map(|lobby| (lobby.map, lobby.rules))
        })
        .ok_or_else(|| vm.error("a current view is required"))?;
    let mode = match (map, preset) {
        (dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::Default) => 1.0,
        (dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::CaptainsMode) => 2.0,
        (_, dotaoss_proto::RulePreset::SoloMid) => 21.0,
        _ => {
            return Err(vm.error("the configured map has no engine game-mode mapping"));
        }
    };
    vm.results(&[Value::Number(mode)])
}

fn hero_pick_state(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let pick_state = if state.selecting {
        match state.selection_lobby.as_ref() {
            Some(lobby) if lobby.map == dotaoss_core::DOTA_ID => match lobby.rules {
                dotaoss_proto::RulePreset::Default => 1,
                dotaoss_proto::RulePreset::CaptainsMode if lobby.cm_active => lobby
                    .cm
                    .as_ref()
                    .map_or(0, |cm| dotaoss_core::cm_heropick_state(cm.phase)),
                _ => 0,
            },
            _ => 0,
        }
    } else {
        0
    };
    vm.results(&[Value::Number(f64::from(pick_state))])
}

fn assigned_lane(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        super::CALL_FUEL + 2 * snapshot.players.len() as u64 + snapshot.units.len() as u64,
    )?;
    let player = state.player(id);
    if !state.or_stale_unit(
        vm,
        (player.is_some() || state.unit(id).is_some()).then_some(true),
        false,
    )? {
        return vm.results(&[Value::Number(0.0)]);
    }
    let lane = player.map_or(0, |player| {
        if snapshot.rules().preset == dotaoss_proto::RulePreset::SoloMid {
            return 2;
        }
        if player.team != state.team || snapshot.map.id != dotaoss_core::DOTA_ID {
            return 0;
        }
        players::engine_id(snapshot, player.slot)
            .map_or(0, |id| state.assigned_lanes[id as usize % 5])
    });
    vm.results(&[Value::Number(f64::from(lane))])
}

fn dropped_items(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let loot = state.snapshot(vm)?.loot.clone();
    vm.charge_fuel(16 + 8 * loot.len() as u64)?;
    let table = vm.new_table()?;
    let item_key = vm.new_string(b"item")?;
    let loc_key = vm.new_string(b"location")?;
    for (index, drop) in loot.iter().enumerate() {
        let entry = vm.new_table()?;
        let item_val = abilities::handle(
            vm,
            &mut state,
            Some(Identity::GroundItem {
                id: drop.id,
                item: drop.item,
            }),
        )?;
        let loc_val = context.vectors.location(vm, drop.pos)?;
        vm.raw_set(entry, item_key, item_val)?;
        vm.raw_set(entry, loc_key, loc_val)?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn neutral_spawners(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let map = match selection_map(&state) {
        Some(map) => map,
        None => state.snapshot(vm)?.map,
    };
    let camps = map.camps;
    let fountains = map.fountains;
    drop(state);
    vm.charge_fuel(16 + 8 * camps.len() as u64)?;
    let table = vm.new_table()?;
    let loc_key = vm.new_string(b"location")?;
    let type_key = vm.new_string(b"type")?;
    let team_key = vm.new_string(b"team")?;
    for (index, camp) in camps.iter().enumerate() {
        let entry = vm.new_table()?;
        let loc_val = context.vectors.location(vm, camp.pos)?;
        let kind = match camp.kind {
            CampKind::Small => &b"small"[..],
            CampKind::Medium => b"medium",
            CampKind::Large => b"large",
            CampKind::Ancient => b"ancient",
        };
        let kind_val = vm.new_string(kind)?;
        let side =
            if camp.pos.distance_squared(fountains[0]) <= camp.pos.distance_squared(fountains[1]) {
                2.0
            } else {
                3.0
            };
        vm.raw_set(entry, loc_key, loc_val)?;
        vm.raw_set(entry, type_key, kind_val)?;
        vm.raw_set(entry, team_key, Value::Number(side))?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn roshan_kill_time(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let kill_time = snapshot
        .lairs
        .first()
        .and_then(|lair| lair.fell_at)
        .map_or(0.0, |tick| seconds(tick.index()));
    vm.results(&[Value::Number(kill_time)])
}
