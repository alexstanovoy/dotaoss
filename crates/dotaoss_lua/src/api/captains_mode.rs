//! Dota 7.42a Captains Mode Lua API globals.
//!
//! All 9 functions match the live Dota 7.42a global bot-script API:
//! - `IsCMBannedHero(hero_name)`
//! - `IsCMPickedHero(team, hero_name)`
//! - `GetCMCaptain()`
//! - `SetCMCaptain(player_id)`
//! - `GetCMPhaseTimeRemaining()`
//! - `IsInCMBanPhase()`
//! - `IsInCMPickPhase()`
//! - `CMBanHero(hero_name)`
//! - `CMPickHero(hero_name)`

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::{CaptainsModePhase, Team};

use super::{
    context::{ApiContext, register_globals},
    globals::{bounded_integer, string},
    players::SelectionLobby,
};
use crate::{
    BindingError,
    state::{CmAction, MAX_CM_ACTIONS_PER_FRAME},
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("IsCMBannedHero", is_cm_banned_hero),
            ("IsCMPickedHero", is_cm_picked_hero),
            ("GetCMCaptain", get_cm_captain),
            ("SetCMCaptain", set_cm_captain),
            ("GetCMPhaseTimeRemaining", get_cm_phase_time_remaining),
            ("IsInCMBanPhase", is_in_cm_ban_phase),
            ("IsInCMPickPhase", is_in_cm_pick_phase),
            ("CMBanHero", cm_ban_hero),
            ("CMPickHero", cm_pick_hero),
        ],
    )
}

fn is_cm_banned_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    if state.workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return vm.results(&[Value::Boolean(false)]);
    }
    let name = string(vm, args, 0)?;
    let hero = std::str::from_utf8(name)
        .ok()
        .and_then(dotaoss_core::hero_by_key);
    let banned = hero.is_some_and(|hero| {
        state
            .selection_lobby
            .as_ref()
            .and_then(|lobby| lobby.cm.as_ref())
            .is_some_and(|cm| cm.bans.contains(&hero))
    });
    vm.results(&[Value::Boolean(banned)])
}

fn is_cm_picked_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let team_num = if state.workshop_layout {
        bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?
    } else {
        bounded_integer(vm, args, 0, 2, 3)?
    };
    if state.workshop_layout
        && (!(2..=3).contains(&team_num) || !matches!(vm.arg(args, 1), Value::String(_)))
    {
        return vm.results(&[Value::Boolean(false)]);
    }
    let name = string(vm, args, 1)?;
    let hero = std::str::from_utf8(name)
        .ok()
        .and_then(dotaoss_core::hero_by_key);
    let team = if team_num == 2 {
        Team::Radiant
    } else {
        Team::Dire
    };
    let picked = hero.is_some_and(|hero| {
        state
            .selection_lobby
            .as_ref()
            .and_then(|lobby| lobby.cm_team_picks(team))
            .is_some_and(|picks| picks.contains(&hero))
    });
    vm.results(&[Value::Boolean(picked)])
}

fn get_cm_captain(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let captain_id = state
        .selection_lobby
        .as_ref()
        .and_then(|lobby| {
            let slot = lobby.cm_captain(state.team)?;
            lobby.engine_id_for_slot(slot)
        })
        .unwrap_or(-1);
    vm.results(&[Value::Number(f64::from(captain_id))])
}

fn set_cm_captain(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let mut state = context.state.borrow_mut();
    let id = if state.workshop_layout {
        let id = bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?;
        if !(0..10).contains(&id) {
            return Ok(0);
        }
        id
    } else {
        bounded_integer(vm, args, 0, 0, 9)?
    };
    if !state.selecting || state.cm_actions.len() >= MAX_CM_ACTIONS_PER_FRAME {
        return Ok(0);
    }
    if state
        .cm_actions
        .iter()
        .any(|action| matches!(action, CmAction::SetCaptain { .. }))
    {
        return Ok(0);
    }
    let slot = {
        let Some(lobby) = state.selection_lobby.as_ref() else {
            return Ok(0);
        };
        if !lobby.cm_active {
            return Ok(0);
        }
        let Some(cm) = lobby.cm.as_ref() else {
            return Ok(0);
        };
        if cm.phase != CaptainsModePhase::CaptainPick {
            return Ok(0);
        }
        if lobby.cm_captain(state.team).is_some() {
            return Ok(0);
        }
        if SelectionLobby::team_of_engine_id(id) != Some(state.team) {
            return Ok(0);
        }
        lobby.slot_for_engine_id(id)
    };
    if let Some(slot) = slot {
        state.cm_actions.push(CmAction::SetCaptain { slot });
    }
    Ok(0)
}

#[expect(
    clippy::float_arithmetic,
    reason = "Dota bot API exposes Captains Mode phase timers in fractional seconds"
)]
fn get_cm_phase_time_remaining(
    context: &ApiContext,
    vm: &mut Vm,
    _: Args,
) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let remaining = if state.selecting {
        state
            .selection_lobby
            .as_ref()
            .filter(|lobby| lobby.cm_active)
            .and_then(|lobby| lobby.cm.as_ref())
            .map_or(0.0, |cm| f64::from(cm.phase_left.millis()) / 1000.0)
    } else {
        0.0
    };
    vm.results(&[Value::Number(remaining)])
}

fn is_in_cm_ban_phase(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let in_ban = state.selecting
        && state
            .selection_lobby
            .as_ref()
            .filter(|lobby| lobby.cm_active)
            .and_then(|lobby| lobby.cm.as_ref())
            .is_some_and(|cm| matches!(cm.phase, CaptainsModePhase::Ban { .. }));
    vm.results(&[Value::Boolean(in_ban)])
}

fn is_in_cm_pick_phase(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let in_pick = state.selecting
        && state
            .selection_lobby
            .as_ref()
            .filter(|lobby| lobby.cm_active)
            .and_then(|lobby| lobby.cm.as_ref())
            .is_some_and(|cm| matches!(cm.phase, CaptainsModePhase::Pick { .. }));
    vm.results(&[Value::Boolean(in_pick)])
}

fn cm_ban_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL + 2 * dotaoss_core::HERO_COUNT as u64)?;
    let mut state = context.state.borrow_mut();
    if state.workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return Ok(0);
    }
    let name = string(vm, args, 0)?;
    let Some(hero) = std::str::from_utf8(name)
        .ok()
        .and_then(dotaoss_core::hero_by_key)
    else {
        return Ok(0);
    };
    if !state.selecting || state.cm_actions.len() >= MAX_CM_ACTIONS_PER_FRAME {
        return Ok(0);
    }
    if state
        .cm_actions
        .iter()
        .any(|action| matches!(action, CmAction::Ban { .. }))
    {
        return Ok(0);
    }
    let allowed = state
        .selection_lobby
        .as_ref()
        .filter(|lobby| lobby.cm_active)
        .is_some_and(|lobby| {
            let Some(cm) = lobby.cm.as_ref() else {
                return false;
            };
            matches!(cm.phase, CaptainsModePhase::Ban { team, .. } if team == state.team)
                && lobby
                    .cm_captain(state.team)
                    .is_some_and(|captain| state.seat_index(captain).is_some())
                && lobby.cm_hero_available(hero)
        });
    if allowed {
        state.cm_actions.push(CmAction::Ban { hero });
    }
    Ok(0)
}

fn cm_pick_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL + 2 * dotaoss_core::HERO_COUNT as u64)?;
    let mut state = context.state.borrow_mut();
    if state.workshop_layout && !matches!(vm.arg(args, 0), Value::String(_)) {
        return Ok(0);
    }
    let name = string(vm, args, 0)?;
    let Some(hero) = std::str::from_utf8(name)
        .ok()
        .and_then(dotaoss_core::hero_by_key)
    else {
        return Ok(0);
    };
    if !state.selecting || state.cm_actions.len() >= MAX_CM_ACTIONS_PER_FRAME {
        return Ok(0);
    }
    if state
        .cm_actions
        .iter()
        .any(|action| matches!(action, CmAction::Pick { .. }))
    {
        return Ok(0);
    }
    let allowed = state
        .selection_lobby
        .as_ref()
        .filter(|lobby| lobby.cm_active)
        .is_some_and(|lobby| {
            let Some(cm) = lobby.cm.as_ref() else {
                return false;
            };
            matches!(cm.phase, CaptainsModePhase::Pick { team, .. } if team == state.team)
                && lobby
                    .cm_captain(state.team)
                    .is_some_and(|captain| state.seat_index(captain).is_some())
                && lobby.cm_hero_available(hero)
        });
    if allowed {
        state.cm_actions.push(CmAction::Pick { hero });
    }
    Ok(0)
}
