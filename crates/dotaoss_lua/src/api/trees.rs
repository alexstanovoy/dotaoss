//! Tree identities refer only to the forest the receiving client has been told about.
use super::context::{ApiContext, register_global, register_unit};
use crate::BindingError;
use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::Fixed;

/// The farthest `GetNearbyTrees` looks, as for every other nearby query: Dota 7.42a answers the same trees for any
/// radius from 1600 up.
const NEARBY_RADIUS_LIMIT: f64 = 1600.0;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "GetNearbyTrees", nearby)?;
    register_global(lua, context, "GetTreeLocation", location)
}
fn nearby(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let radius = crate::vector::number(vm, args, 1)?.clamp(0.0, NEARBY_RADIUS_LIMIT) as i32;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    let originals = snapshot.statics.trees();
    vm.charge_fuel(8 + snapshot.units.len() as u64)?;
    if state.tracked(id) && !state.askable(id) {
        return vm.results(&[Value::Nil]);
    }
    if state.workshop_layout && state.is_dead_ally(id) {
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    }
    let Some(position) = state.or_stale_unit(vm, state.position(id).map(Some), None)? else {
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    };
    let radius = Fixed::from_int(radius);
    let search = dotaoss_client_sdk::TreeQuery::search_work(originals.len());
    vm.charge_fuel(search)?;
    let query = snapshot.statics.tree_query(position, radius);
    vm.charge_fuel(
        query.work(snapshot.felled_trees.len()) - search + snapshot.planted_trees.len() as u64,
    )?;
    let mut ids = query.ids(&snapshot.felled_trees);
    let base = originals.len() as u32;
    let planted = snapshot
        .planted_trees
        .iter()
        .map(|tree| tree.pos)
        .filter(|&tree| position.within(tree, radius))
        .collect::<Vec<_>>();
    for tree in planted {
        let id = planted_id(vm, &mut state, tree)?;
        ids.push(
            base.checked_add(id)
                .ok_or_else(|| vm.error("tree identity limit exceeded"))?,
        );
    }
    vm.charge_fuel(ids.len() as u64)?;
    let table = vm.new_table()?;
    for (at, id) in ids.into_iter().enumerate() {
        vm.raw_set(
            table,
            Value::Number((at + 1) as f64),
            Value::Number(f64::from(id)),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn planted_id(
    vm: &mut Vm,
    state: &mut crate::state::State,
    tree: dotaoss_proto::Vec2,
) -> Result<u32, LuaError> {
    vm.charge_fuel(1 + state.planted_tree_ids.len() as u64)?;
    if let Some((&id, _)) = state
        .planted_tree_ids
        .iter()
        .find(|&(_, &known)| known == tree)
    {
        return Ok(id);
    }
    let id = state.next_planted_tree_id;
    state.next_planted_tree_id = id
        .checked_add(1)
        .ok_or_else(|| vm.error("planted tree identity limit exceeded"))?;
    state.planted_tree_ids.insert(id, tree);
    Ok(id)
}

/// Retires identities that the latest view no longer carries.
pub(crate) fn prune(state: &mut crate::state::State, snapshot: &crate::state::Snapshot) {
    if state.planted_tree_ids.is_empty()
        || state
            .snapshot
            .as_ref()
            .is_some_and(|previous| previous.planted_trees == snapshot.planted_trees)
    {
        return;
    }
    let mut standing: Vec<_> = snapshot.planted_trees.iter().map(|tree| tree.pos).collect();
    standing.sort_unstable();
    state
        .planted_tree_ids
        .retain(|_, position| standing.binary_search(position).is_ok());
}

pub(super) fn position(state: &crate::state::State, id: usize) -> Option<dotaoss_proto::Vec2> {
    let originals = state.snapshot.as_ref()?.statics.trees();
    if id < originals.len() {
        originals.get(id).copied()
    } else {
        state
            .planted_tree_ids
            .get(&u32::try_from(id - originals.len()).ok()?)
            .copied()
    }
}
fn location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = super::globals::exact_integer(vm, args, 0)?;
    vm.charge_fuel(8)?;
    let state = context.state.borrow();
    let point = usize::try_from(id).ok().and_then(|id| position(&state, id));
    let value = match point {
        Some(point) => context.vectors.location(vm, point)?,
        None => context.vectors.value(vm, [0.0; 3])?,
    };
    vm.results(&[value])
}
