//! Building identities resolved from public map positions and received sight.

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::{EntityId, Team, UnitKind, Vec2};

use super::{
    context::{ApiContext, register_global, register_tagged_globals},
    globals::{bounded_integer, integer},
    lane_queries::lane_id,
};
use crate::{BindingError, state::Snapshot};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetTower", get_tower)?;
    register_tagged_globals(
        lua,
        context,
        &[("GetBarracks", true), ("GetAncient", false)],
        building,
    )
}

pub(super) fn living_structure(
    snapshot: &Snapshot,
    kind: UnitKind,
    team: Team,
    position: Option<Vec2>,
) -> Option<EntityId> {
    let position = position?;
    snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.kind == kind
                && known.unit.team == team
                && known.unit.pos == position
                && known.unit.hp > 0
        })
        .map(|known| known.unit.id)
}

fn get_tower(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let team = match integer(vm, args, 0)? {
        2 => Team::Radiant,
        3 => Team::Dire,
        _ => return vm.results(&[Value::Nil]),
    };
    let tower = integer(vm, args, 1)?;
    let mut state = context.state.borrow_mut();
    if state.workshop_layout && state.snapshot.is_none() {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Nil]);
    }
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(1 + snapshot.units.len() as u64 / 8)?;
    let towers = if team == Team::Radiant {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    };
    let id = living_structure(
        snapshot,
        UnitKind::Tower,
        team,
        tower_position(towers, tower),
    );
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

pub(super) fn tower_position(towers: &[(u8, u8, Vec2)], tower: i64) -> Option<Vec2> {
    match tower {
        0..=8 => {
            let lane = lane_id(tower / 3 + 1)?;
            let tier = u8::try_from(tower % 3 + 1).ok()?;
            towers
                .iter()
                .find(|&&(l, t, _)| l == lane && t == tier)
                .map(|&(_, _, position)| position)
        }
        9..=10 => towers
            .iter()
            .filter(|&&(_, tier, _)| tier == 4)
            .nth(usize::try_from(tower - 9).ok()?)
            .map(|&(_, _, position)| position),
        _ => None,
    }
}

fn building(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    is_barracks: bool,
) -> Result<usize, LuaError> {
    use dotaoss_core::rules::{LANE_BOT, LANE_MID, LANE_TOP};
    let side = bounded_integer(vm, args, 0, 2, 3)?;
    let barracks = if is_barracks {
        Some(bounded_integer(vm, args, 1, 0, i32::MAX)?)
    } else {
        None
    };
    let mut state = context.state.borrow_mut();
    if state.workshop_layout && state.snapshot.is_none() {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Nil]);
    }
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        8 + snapshot.units.len() as u64
            + snapshot.map.barracks[0].len() as u64
            + snapshot.map.barracks[1].len() as u64,
    )?;
    let (team, at) = if side == 2 {
        (Team::Radiant, 0)
    } else {
        (Team::Dire, 1)
    };
    let (kind, position) = match barracks {
        None => (UnitKind::Ancient, snapshot.map.ancients[at]),
        Some(index) => {
            let lane = match index {
                0 | 1 => Some(LANE_TOP),
                2 | 3 => Some(LANE_MID),
                4 | 5 => Some(LANE_BOT),
                _ => None,
            };
            let position = lane.and_then(|lane| {
                snapshot.map.barracks[at]
                    .iter()
                    .find(|&&(l, ranged, _)| l == lane && ranged == (index % 2 == 1))
                    .map(|&(_, _, pos)| pos)
            });
            (UnitKind::Barracks, position)
        }
    };
    let id = living_structure(snapshot, kind, team, position);
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}
