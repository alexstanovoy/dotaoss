//! Engine unit-list categories over the receiving side's visible observations.

use super::{
    context::{ApiContext, register_global},
    globals::{bounded_integer, push_unit_handles},
};
use crate::BindingError;
use bota_proto::{Team, UnitKind, UnitView};
use luagee::{Args, Lua, LuaError, Vm};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetUnitList", unit_list)
}

fn matches(category: i32, unit: &UnitView, side: Team) -> bool {
    let allied = unit.team == side;
    let enemy = unit.team == side.enemy();
    let definition = bota_core::kind_def(unit.kind);
    match category {
        0 => true,
        1 => allied,
        2 => allied && unit.kind == UnitKind::Hero,
        3 => allied && definition.creep,
        4 => allied && unit.kind == UnitKind::Ward,
        5 => allied && definition.structure,
        6 => {
            allied
                && !definition.creep
                && !definition.structure
                && !matches!(unit.kind, UnitKind::Hero | UnitKind::Ward)
        }
        7 => enemy,
        8 => enemy && unit.kind == UnitKind::Hero,
        9 => enemy && definition.creep,
        10 => enemy && unit.kind == UnitKind::Ward,
        11 => enemy && definition.structure,
        12 => {
            enemy
                && !definition.creep
                && !definition.structure
                && !matches!(unit.kind, UnitKind::Hero | UnitKind::Ward)
        }
        13 => unit.team == Team::Neutral && definition.creep,
        _ => false,
    }
}

fn unit_list(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let category = bounded_integer(vm, args, 0, 0, 14)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + 2 * snapshot.units.len() as u64)?;
    let ids: Vec<_> = snapshot
        .units
        .iter()
        .filter(|known| {
            known.visible && known.unit.hp > 0 && matches(category, &known.unit, state.team)
        })
        .map(|known| known.unit.id)
        .collect();
    push_unit_handles(vm, &mut state, ids)
}
