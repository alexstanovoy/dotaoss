//! Thin control-state adapters over the receiving client's unit sheet.
use super::{
    context::{ApiContext, register_named_units},
    *,
};
pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &["IsSilenced", "IsRooted", "IsDisarmed"],
        read,
    )
}
fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(8 + 2 * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    if !state.askable(id) {
        state.decline(match name {
            "IsSilenced" => "IsSilenced_cannot_be_seen",
            "IsRooted" => "IsRooted_cannot_be_seen",
            _ => "IsDisarmed_cannot_be_seen",
        });
        return vm.results(&[Value::Boolean(false)]);
    }
    let on = !state.is_dead_hero(id)
        && state.unit(id).is_some_and(|unit| match name {
            "IsSilenced" => bota_client_core::unit_state::is_silenced(unit),
            "IsRooted" => bota_client_core::unit_state::is_rooted(unit),
            "IsDisarmed" => bota_client_core::unit_state::is_disarmed(unit),
            _ => unreachable!(),
        });
    vm.results(&[Value::Boolean(on)])
}
