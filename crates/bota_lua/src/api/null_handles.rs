//! Arguments Dota reads as a null handle. In a Workshop pack nil where a unit or ability belongs means "nothing",
//! not a type error; anything else must still be the handle kind the function names, so a table, a Vector or a
//! number as a unit is the error Dota raises too. The legacy embedding keeps its strict argument checks.

use bota_proto::EntityId;
use luagee::{Args, LuaError, Value, Vm};

use super::context::ApiContext;
use crate::state::State;

/// Whether argument `index` is nil in a Workshop pack, where nil is the null handle.
pub(super) fn is_null(context: &ApiContext, vm: &Vm, args: Args, index: usize) -> bool {
    vm.arg(args, index) == Value::Nil && context.state.borrow().workshop_layout
}

/// The unit named by argument `index`, or `None` for the null handle.
pub(super) fn unit_or_null(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    index: usize,
) -> Result<Option<EntityId>, LuaError> {
    if is_null(context, vm, args, index) {
        vm.charge_fuel(1)?;
        return Ok(None);
    }
    context.unit_id(vm, args, index).map(Some)
}

/// Whether the target of an order names no unit: nil, or as Dota reads it a plain table that is not a handle (a
/// Vector, text or a number is still the error it is for any unit argument). Distance and estimate calls do not take
/// the table.
pub(super) fn names_no_unit(state: &State, value: Value) -> bool {
    state.workshop_layout
        && (value == Value::Nil || (matches!(value, Value::Table(_)) && state.id(value).is_none()))
}
