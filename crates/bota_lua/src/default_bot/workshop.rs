//! Minimal full-map lane execution for packs that delegate their laning Think hook.
use bota_client_core::IssuedOrder;
use bota_proto::{Fixed, Order, StatusFlags, Target, Team, UnitKind, UnitView, Vec2};
use luagee::{LuaError, Value, Vm};

use crate::state::{Snapshot, State};

const BLOCKED: u16 =
    StatusFlags::STUNNED | StatusFlags::FEARED | StatusFlags::CASTING | StatusFlags::CHANNELLING;

pub(super) fn lane(
    vm: &mut Vm,
    state: &mut State,
    mode: &str,
    thinking: bool,
) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    if mode != "laning" {
        return vm.results(&[Value::Number(0.0)]);
    }
    if !thinking {
        return vm.results(&[Value::Number(0.35)]);
    }
    let Some(snapshot) = &state.snapshot else {
        return Ok(0);
    };
    vm.charge_fuel(128 + 3 * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let Some(own) = state
        .own_id()
        .and_then(|id| state.unit(id))
        .filter(|unit| unit.hp > 0)
    else {
        return Ok(0);
    };
    if !state.orders.is_empty() || !own.queue.is_empty() || own.statuses.bits & BLOCKED != 0 {
        return Ok(0);
    }
    let Some(rank) = snapshot
        .players
        .iter()
        .filter(|player| player.team == state.team)
        .position(|player| player.slot == state.current_slot)
    else {
        return Ok(0);
    };
    let Some(&assigned) = state.assigned_lanes.get(rank) else {
        return Ok(0);
    };
    let lane = lane_id(assigned, rank, state.team);
    if snapshot.game_tick >= snapshot.horn
        && let Some(target) = enemy_in_reach(snapshot, own)
    {
        state.order(
            vm,
            IssuedOrder::hero(Order::Attack {
                target: Target::Unit(target),
            }),
        )?;
        return Ok(0);
    }
    let at = destination(snapshot, lane, own.team);
    let previous = state.bots[state.bot_index()].native_laning;
    let action = super::laning::movement(previous, own.id, own.pos, at, snapshot.tick);
    super::laning::publish(vm, state, action)
}

fn lane_id(assigned: u8, rank: usize, team: Team) -> u8 {
    use bota_core::rules::{LANE_BOT, LANE_MID, LANE_TOP};
    match assigned {
        1 => LANE_TOP,
        2 => LANE_MID,
        3 => LANE_BOT,
        _ if team == Team::Dire => [LANE_TOP, LANE_MID, LANE_BOT, LANE_BOT, LANE_TOP][rank],
        _ => [LANE_BOT, LANE_MID, LANE_TOP, LANE_TOP, LANE_BOT][rank],
    }
}

fn destination(snapshot: &Snapshot, lane: u8, team: Team) -> Vec2 {
    let line = bota_core::lane_polyline(snapshot.map, lane);
    if snapshot.game_tick >= snapshot.horn {
        return line
            .get(line.len() / 2)
            .copied()
            .unwrap_or(snapshot.map.creep_spawns[0][usize::from(lane)]);
    }
    let towers = if team == Team::Dire {
        snapshot.map.dire_towers
    } else {
        snapshot.map.radiant_towers
    };
    towers
        .iter()
        .find(|&&(at, tier, _)| at == lane && tier == 1)
        .map_or(
            snapshot.map.creep_spawns[usize::from(team == Team::Dire)][usize::from(lane)],
            |&(_, _, at)| at,
        )
}

fn enemy_in_reach(snapshot: &Snapshot, own: &UnitView) -> Option<bota_proto::EntityId> {
    let reach = own.attack_range.max(Fixed::from_int(450));
    snapshot
        .units
        .iter()
        .filter(|known| {
            let unit = &known.unit;
            known.visible
                && unit.team != own.team
                && unit.team != Team::Neutral
                && unit.hp > 0
                && (unit.kind == UnitKind::Hero || bota_core::kind_def(unit.kind).lane_creep)
                && unit.statuses.bits & StatusFlags::INVULNERABLE == 0
                && own.pos.within(unit.pos, reach)
        })
        .min_by_key(|known| (known.unit.hp, known.unit.id))
        .map(|known| known.unit.id)
}
