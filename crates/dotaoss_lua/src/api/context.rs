//! The binding extension contract: checked engine identities, filtered state and ordinary orders.

use std::sync::Arc;

use super::Shared;
use crate::engine::{Args, Lua, LuaError, TableId, Value, Vm};
use crate::{BindingError, statistics::SharedStatistics, vector::Vectors};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{EntityId, Order};

#[derive(Clone)]
pub(crate) struct ApiContext {
    pub state: Shared,
    pub vectors: Vectors,
    pub statistics: Option<SharedStatistics>,
}
pub(crate) type ApiCallback = fn(&ApiContext, &mut Vm, Args) -> Result<usize, LuaError>;
pub(crate) type NamedCallback =
    fn(&ApiContext, &mut Vm, Args, &'static str) -> Result<usize, LuaError>;
pub(crate) type TaggedCallback<T> = fn(&ApiContext, &mut Vm, Args, T) -> Result<usize, LuaError>;

impl ApiContext {
    pub fn new(state: Shared, vectors: Vectors) -> Self {
        let statistics = state.borrow().statistics.clone();
        Self {
            state,
            vectors,
            statistics,
        }
    }

    fn unit_methods(&self) -> Result<TableId, BindingError> {
        self.state
            .borrow()
            .unit_methods
            .ok_or(BindingError::Configuration(
                "unit methods are not initialized",
            ))
    }

    fn ability_methods(&self) -> Result<TableId, BindingError> {
        self.state
            .borrow()
            .ability_methods
            .ok_or(BindingError::Configuration(
                "ability methods are not initialized",
            ))
    }

    pub fn receiver(&self, vm: &mut Vm, args: Args) -> Result<EntityId, LuaError> {
        self.unit_id(vm, args, 0)
    }

    /// Resolve a table by its host-maintained identity, never by script fields or a copied metatable.
    pub fn unit_id(&self, vm: &mut Vm, args: Args, index: usize) -> Result<EntityId, LuaError> {
        let state = self.state.borrow();
        vm.charge_fuel(crate::state::HANDLE_FUEL)?;
        state
            .id(vm.arg(args, index))
            .ok_or_else(|| vm.arg_error(args, index, "unit handle expected"))
    }

    /// Dota's refusal of any method but `IsNull` on a Workshop handle whose unit has left the script's world.
    fn refuse_invalid_receiver(
        &self,
        vm: &mut Vm,
        args: Args,
        method: &'static str,
    ) -> Result<(), LuaError> {
        if !self.state.borrow().is_invalid_handle(vm.arg(args, 0)) {
            return Ok(());
        }
        vm.charge_fuel(crate::state::HANDLE_FUEL)?;
        Err(vm.error(format!("Invalid object passed to {method}.")))
    }

    /// Stable per-entity table, pinned and accounted by the host; absent identity becomes Lua nil.
    pub fn unit_value(&self, vm: &mut Vm, id: Option<EntityId>) -> Result<Value, LuaError> {
        self.state.borrow_mut().handle(vm, id)
    }

    /// A validated intent survives later callback errors. The native publisher still drops late turns.
    pub fn issue_hero(
        &self,
        vm: &mut Vm,
        receiver: EntityId,
        order: Order,
    ) -> Result<(), LuaError> {
        vm.charge_fuel(2)?;
        let mut state = self.state.borrow_mut();
        state.require_own(vm, receiver)?;
        state.order(vm, IssuedOrder::hero(order))
    }

    pub fn issue_seat(
        &self,
        vm: &mut Vm,
        receiver: EntityId,
        order: dotaoss_proto::SeatOrder,
    ) -> Result<(), LuaError> {
        vm.charge_fuel(2)?;
        let mut state = self.state.borrow_mut();
        state.require_own(vm, receiver)?;
        state.order(vm, IssuedOrder::seat(order))
    }
}

fn install_fn<F>(
    lua: &mut Lua,
    context: &ApiContext,
    table: Option<TableId>,
    name: &'static str,
    call: F,
) -> Result<(), BindingError>
where
    F: Fn(&ApiContext, &mut Vm, Args) -> Result<usize, LuaError> + Send + Sync + 'static,
{
    let owned = context.clone();
    let on_units = table.is_some() && table == context.state.borrow().unit_methods;
    let call = move |context: &ApiContext, vm: &mut Vm, args: Args| {
        if on_units && name != "IsNull" {
            context.refuse_invalid_receiver(vm, args, name)?;
        }
        call(context, vm, args)
    };
    let host: crate::engine::HostFunction = if let Some(stats) = &context.statistics {
        let index = crate::statistics::api_slot_for(stats, name);
        Arc::new(move |vm, args| {
            let stats = owned.statistics.as_ref().expect("measured context");
            crate::statistics::measure(stats, index, || call(&owned, vm, args))
        })
    } else {
        Arc::new(move |vm, args| call(&owned, vm, args))
    };
    let function = lua.function(name, host)?;
    match table {
        None => lua.set_global(name, function)?,
        Some(table) => lua.vm().raw_set_field(table, name.as_bytes(), function)?,
    }
    Ok(())
}

fn install_many(
    lua: &mut Lua,
    context: &ApiContext,
    table: Option<TableId>,
    entries: &[(&'static str, ApiCallback)],
) -> Result<(), BindingError> {
    for &(name, callback) in entries {
        install_fn(lua, context, table, name, callback)?;
    }
    Ok(())
}

fn install_named(
    lua: &mut Lua,
    context: &ApiContext,
    table: Option<TableId>,
    names: &[&'static str],
    callback: NamedCallback,
) -> Result<(), BindingError> {
    let entries = names.iter().map(|&name| (name, name));
    install_tagged(lua, context, table, entries, callback)
}

fn install_tagged<T: Copy + Send + Sync + 'static>(
    lua: &mut Lua,
    context: &ApiContext,
    table: Option<TableId>,
    entries: impl IntoIterator<Item = (&'static str, T)>,
    callback: TaggedCallback<T>,
) -> Result<(), BindingError> {
    for (name, tag) in entries {
        install_fn(lua, context, table, name, move |ctx, vm, args| {
            callback(ctx, vm, args, tag)
        })?;
    }
    Ok(())
}

pub(crate) fn register_global(
    lua: &mut Lua,
    context: &ApiContext,
    name: &'static str,
    callback: ApiCallback,
) -> Result<(), BindingError> {
    install_fn(lua, context, None, name, callback)
}

pub(crate) fn register_globals(
    lua: &mut Lua,
    context: &ApiContext,
    entries: &[(&'static str, ApiCallback)],
) -> Result<(), BindingError> {
    install_many(lua, context, None, entries)
}

pub(crate) fn register_named_globals(
    lua: &mut Lua,
    context: &ApiContext,
    names: &[&'static str],
    callback: NamedCallback,
) -> Result<(), BindingError> {
    install_named(lua, context, None, names, callback)
}

pub(crate) fn register_tagged_globals<T: Copy + Send + Sync + 'static>(
    lua: &mut Lua,
    context: &ApiContext,
    entries: &[(&'static str, T)],
    callback: TaggedCallback<T>,
) -> Result<(), BindingError> {
    install_tagged(lua, context, None, entries.iter().copied(), callback)
}

pub(crate) fn register_unit(
    lua: &mut Lua,
    context: &ApiContext,
    name: &'static str,
    callback: ApiCallback,
) -> Result<(), BindingError> {
    install_fn(lua, context, Some(context.unit_methods()?), name, callback)
}

pub(crate) fn register_units(
    lua: &mut Lua,
    context: &ApiContext,
    entries: &[(&'static str, ApiCallback)],
) -> Result<(), BindingError> {
    install_many(lua, context, Some(context.unit_methods()?), entries)
}

pub(crate) fn register_named_units(
    lua: &mut Lua,
    context: &ApiContext,
    names: &[&'static str],
    callback: NamedCallback,
) -> Result<(), BindingError> {
    install_named(lua, context, Some(context.unit_methods()?), names, callback)
}

pub(crate) fn register_tagged_units<T: Copy + Send + Sync + 'static>(
    lua: &mut Lua,
    context: &ApiContext,
    entries: &[(&'static str, T)],
    callback: TaggedCallback<T>,
) -> Result<(), BindingError> {
    install_tagged(
        lua,
        context,
        Some(context.unit_methods()?),
        entries.iter().copied(),
        callback,
    )
}

pub(crate) fn register_abilities(
    lua: &mut Lua,
    context: &ApiContext,
    entries: &[(&'static str, ApiCallback)],
) -> Result<(), BindingError> {
    install_many(lua, context, Some(context.ability_methods()?), entries)
}

pub(crate) fn register_named_abilities(
    lua: &mut Lua,
    context: &ApiContext,
    names: &[&'static str],
    callback: NamedCallback,
) -> Result<(), BindingError> {
    install_named(
        lua,
        context,
        Some(context.ability_methods()?),
        names,
        callback,
    )
}
