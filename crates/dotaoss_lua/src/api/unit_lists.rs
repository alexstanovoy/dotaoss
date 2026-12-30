//! Engine unit-list categories over the receiving side's visible observations.

use super::{
    context::{ApiContext, register_global},
    globals::{bounded_integer, push_unit_handles},
};
use crate::BindingError;
use crate::engine::{Args, Lua, LuaError, Vm};
use dotaoss_proto::{Team, UnitKind, UnitView};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetUnitList", unit_list)
}

fn matches(category: i32, unit: &UnitView, side: Team, workshop: bool) -> bool {
    let allied = unit.team == side;
    let enemy = unit.team == side.enemy();
    let definition = dotaoss_core::kind_def(unit.kind);
    let ward = matches!(
        unit.kind,
        UnitKind::Ward | UnitKind::WardSentry | UnitKind::WardCombat
    );
    match category {
        0 => true,
        1 => allied,
        2 => allied && unit.kind == UnitKind::Hero,
        3 => allied && definition.creep,
        4 => allied && ward,
        5 => allied && definition.structure,
        6 => {
            allied
                && !definition.creep
                && !definition.structure
                && unit.kind != UnitKind::Hero
                && !ward
        }
        7 => enemy,
        8 => enemy && unit.kind == UnitKind::Hero,
        9 => enemy && definition.creep,
        10 => enemy && ward,
        11 => enemy && definition.structure,
        12 => {
            enemy
                && !definition.creep
                && !definition.structure
                && unit.kind != UnitKind::Hero
                && !ward
        }
        13 => {
            unit.team == Team::Neutral
                && (definition.creep
                    || workshop
                        && matches!(
                            unit.kind,
                            UnitKind::Shrine | UnitKind::LotusPool | UnitKind::TwinGate
                        ))
        }
        _ => false,
    }
}

fn unit_list(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let category = bounded_integer(vm, args, 0, 0, 14)?;
    let mut state = context.state.borrow_mut();
    if state.workshop_layout && state.snapshot.is_none() {
        vm.charge_fuel(16)?;
        return push_unit_handles(vm, &mut state, std::iter::empty());
    }
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + 2 * snapshot.units.len() as u64)?;
    if category == 14 && state.workshop_layout {
        let count = snapshot.base_thinkers().count() as u32;
        vm.charge_fuel(u64::from(count) * 4)?;
        return push_unit_handles(
            vm,
            &mut state,
            (0..count).map(crate::state::State::base_thinker_id),
        );
    }
    let ids: Vec<_> = snapshot
        .units
        .iter()
        .filter(|known| {
            known.visible
                && known.unit.hp > 0
                && matches(category, &known.unit, state.team, state.workshop_layout)
        })
        .map(|known| known.unit.id)
        .collect();
    push_unit_handles(vm, &mut state, ids)
}
