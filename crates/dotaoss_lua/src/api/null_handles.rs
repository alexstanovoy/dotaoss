//! Arguments Dota reads as a null handle. In a Workshop pack nil where a unit or ability belongs means "nothing",
//! not a type error; anything else must still be the handle kind the function names, so a table, a Vector or a
//! number as a unit is the error Dota raises too. The legacy embedding keeps its strict argument checks.

use crate::engine::{Args, LuaError, Value, Vm};
use dotaoss_proto::EntityId;

use super::context::ApiContext;
use crate::state::State;

/// Whether argument `index` is nil or a retired invalid unit handle in a Workshop pack.
pub(super) fn is_null(context: &ApiContext, vm: &Vm, args: Args, index: usize) -> bool {
    let value = vm.arg(args, index);
    let state = context.state.borrow();
    state.workshop_layout && (value == Value::Nil || state.is_invalid_handle(value))
}

/// The unit named by argument `index`, or `None` for the null handle.
pub(super) fn unit_or_null(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    index: usize,
) -> Result<Option<EntityId>, LuaError> {
    if is_null(context, vm, args, index) {
        vm.charge_fuel(crate::state::HANDLE_FUEL)?;
        return Ok(None);
    }
    context.unit_id(vm, args, index).map(Some)
}

/// Whether the target of an order names no unit: nil, a retired invalid handle, or as Dota reads it
/// a plain table that is not a handle (a Vector, text or a number is still the error it is for any
/// unit argument). Distance and estimate calls do not take the table.
pub(super) fn names_no_unit(state: &State, value: Value) -> bool {
    state.workshop_layout
        && (value == Value::Nil
            || state.is_invalid_handle(value)
            || (matches!(value, Value::Table(_)) && state.id(value).is_none()))
}
