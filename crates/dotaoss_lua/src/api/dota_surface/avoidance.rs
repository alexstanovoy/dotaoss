//! Avoidance zones and path requests: the names Dota's bot API gives, answered as it answered the audit.
//!
//! A zone is a number: the lowest one not in use, counting from `0` (Dota issued `0` again once zone `0` was removed).
//! Script-registered zones are not returned by `GetAvoidanceZones()`, which lists active visible enemy ground
//! hazard zones from the current snapshot (`location`, `radius`, `ability`, `caster`, `playerid`). Path requests
//! complete on a later bot turn. The completion reports an unavailable route while the host lacks Workshop navigation.

use std::sync::Arc;

use crate::engine::{Args, Lua, LuaError, TableId, Value, Vm};
use dotaoss_proto::SlotId;

use crate::{
    BindingError,
    api::{CALL_FUEL, abilities, context::ApiContext, globals::integer, players},
    vector,
};

/// Zones a script may hold at once.
const ZONE_LIMIT: u32 = 256;
const PATH_LIMIT: u32 = crate::state::MAX_ORDERS as u32;
const _: () = assert!(PATH_LIMIT <= u64::BITS);

pub(crate) struct PathCallbacks {
    pub dispatch: Value,
    pub pending: Vec<PathRequest>,
    occupied: u64,
}

pub(crate) struct PathRequest {
    pub seat: SlotId,
    pub id: u32,
    pub callback: Value,
}

impl PathCallbacks {
    pub fn release(&mut self, id: u32) {
        self.occupied &= !(1 << id);
    }
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let table = lua.vm().new_table()?;
    lua.pin(Value::Table(table))?;
    let dispatch = lua.function(
        "workshop_path",
        Arc::new(|vm, args| {
            let id = vm.arg(args, 0);
            let callback = vm.arg(args, 1);
            vm.charge_fuel(CALL_FUEL)?;
            let path = Value::Table(vm.new_table()?);
            vm.call(callback, &[Value::Number(0.0), id, path])?;
            Ok(0)
        }),
    )?;
    lua.pin(dispatch)?;
    context.state.borrow_mut().workshop_paths = Some(PathCallbacks {
        dispatch,
        pending: Vec::new(),
        occupied: 0,
    });
    for (name, call) in [
        ("AddAvoidanceZone", Call::Zone),
        ("AddConditionalAvoidanceZone", Call::ConditionalZone),
        ("RemoveAvoidanceZone", Call::Remove),
        ("GetAvoidanceZones", Call::List),
        ("GeneratePath", Call::Path),
    ] {
        let context = context.clone();
        let function = lua.function(
            name,
            Arc::new(move |vm: &mut Vm, args: Args| run(&context, vm, args, table, call)),
        )?;
        lua.set_global(name, function)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Call {
    Zone,
    ConditionalZone,
    Remove,
    List,
    Path,
}

fn run(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    table: TableId,
    call: Call,
) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    match call {
        Call::Zone => {
            location_and_radius(vm, args, 0)?;
            let _ = vector::number(vm, args, 1)?;
            issue_zone(vm, table)
        }
        Call::ConditionalZone => {
            location_and_radius(vm, args, 0)?;
            if !matches!(vm.arg(args, 1), Value::Function(_)) {
                return Err(vm.arg_error(args, 1, "function expected"));
            }
            issue_zone(vm, table)
        }
        Call::Remove => {
            let zone = integer(vm, args, 0)?;
            if let Ok(zone) = u32::try_from(zone) {
                vm.raw_set(table, Value::Number(f64::from(zone)), Value::Nil)?;
            }
            Ok(0)
        }
        Call::List => list_zones(context, vm),
        Call::Path => {
            vector::read(vm, vm.arg(args, 0))?;
            vector::read(vm, vm.arg(args, 1))?;
            if !matches!(vm.arg(args, 2), Value::Table(_) | Value::Nil) {
                return Err(vm.arg_error(args, 2, "table of avoidance zones expected"));
            }
            if !matches!(vm.arg(args, 3), Value::Function(_)) {
                return Err(vm.arg_error(args, 3, "function expected"));
            }
            issue_path(context, vm, args)
        }
    }
}

fn list_zones(context: &ApiContext, vm: &mut Vm) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let Some(snapshot) = state.snapshot.as_ref() else {
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    };
    let zones: Vec<_> = snapshot
        .ground_zones
        .iter()
        .filter(|zone| zone.team != state.team)
        .copied()
        .collect();
    let scan = (snapshot.units.len() + snapshot.players.len()) as u64;
    vm.charge_fuel(16 + zones.len() as u64 * (24 + 2 * scan))?;
    let table = vm.new_table()?;
    for (index, zone) in zones.into_iter().enumerate() {
        let row = vm.new_table()?;
        let location = context.vectors.location(vm, zone.at)?;
        vm.raw_set_field(row, b"location", location)?;
        let radius = match zone.shape {
            dotaoss_proto::ZoneShape::Circle { radius } => radius,
            dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
            dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
        };
        vm.raw_set_field(row, b"radius", Value::Number(f64::from(radius)))?;
        let ability = match zone.inflictor {
            dotaoss_proto::Inflictor::Ability(id) => Some(id),
            _ => None,
        };
        let caster_id = ability.and_then(|ability| {
            state.snapshot.as_ref().and_then(|snapshot| {
                snapshot.units.iter().find_map(|known| {
                    (known.visible
                        && known.unit.team == zone.team
                        && known.unit.abilities.iter().any(|ab| ab.id == ability))
                    .then_some(known.unit.id)
                })
            })
        });
        let caster = state.handle(vm, caster_id)?;
        vm.raw_set_field(row, b"caster", caster)?;
        let player_id = caster_id
            .and_then(|id| state.owner_slot(id))
            .and_then(|slot| {
                state
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| players::engine_id(snapshot, slot))
            })
            .unwrap_or(-1);
        vm.raw_set_field(row, b"playerid", Value::Number(f64::from(player_id)))?;
        let identity = match (caster_id, ability.and_then(dotaoss_core::ability_def)) {
            (Some(source), Some(def)) => abilities::lookup_ability(
                vm,
                &state,
                source,
                abilities::AbilityKey::Bytes(def.dota_key().as_bytes()),
            )?,
            _ => None,
        };
        let ability = abilities::handle(vm, &mut state, identity)?;
        vm.raw_set_field(row, b"ability", ability)?;
        vm.raw_set(table, Value::Number((index + 1) as f64), Value::Table(row))?;
    }
    vm.results(&[Value::Table(table)])
}

fn location_and_radius(vm: &mut Vm, args: Args, index: usize) -> Result<(), LuaError> {
    vector::read(vm, vm.arg(args, index)).map(|_| ())
}

/// The lowest zone number not in use.
fn issue_zone(vm: &mut Vm, table: TableId) -> Result<usize, LuaError> {
    vm.charge_fuel(u64::from(ZONE_LIMIT) / 8)?;
    for zone in 0..ZONE_LIMIT {
        let key = Value::Number(f64::from(zone));
        if vm.raw_get(table, key)? == Value::Nil {
            vm.raw_set(table, key, Value::Boolean(true))?;
            return vm.results(&[key]);
        }
    }
    Err(vm.error("too many avoidance zones"))
}

/// The lowest request number still free. Completion makes it available again.
fn issue_path(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(u64::from(PATH_LIMIT) / 8)?;
    let mut state = context.state.borrow_mut();
    let seat = state.current_slot.unwrap_or(state.seats[0].slot);
    let callbacks = state
        .workshop_paths
        .as_mut()
        .expect("installed path callbacks");
    let id = callbacks.occupied.trailing_ones();
    if id >= PATH_LIMIT {
        return Err(vm.error("too many pending path requests"));
    }
    let callback = vm.arg(args, 3);
    vm.pin(callback)?;
    callbacks.occupied |= 1 << id;
    callbacks.pending.push(PathRequest { seat, id, callback });
    vm.results(&[Value::Number(f64::from(id))])
}
