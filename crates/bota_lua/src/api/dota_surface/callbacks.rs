//! Workshop callbacks for events disclosed to the bot team's client.

use std::sync::Arc;

use bota_client_core::ClientSession;
use bota_proto::{
    EntityId, EventKind, Inflictor, ItemSlot, SlotId, UnitActionPhase, UnitKind, Vec2,
};
use luagee::{Args, Lua, LuaError, TableId, Value, Vm};

use crate::{
    BindingError,
    api::{
        CALL_FUEL, abilities,
        context::{ApiContext, register_named_globals},
        globals::integer,
        players, team_number,
    },
    state::{Snapshot, State},
};

const PLAYERS: usize = 10;
const COURIER_DEATH: usize = 2 * PLAYERS;
const ROSHAN_DEATH: usize = COURIER_DEATH + 1;

pub(crate) struct Callbacks {
    table: TableId,
    pub dispatch: Value,
    seats: [Option<SlotId>; ROSHAN_DEATH + 1],
}

#[derive(Clone, Copy)]
pub(crate) struct Observed {
    tick: u32,
    event: Event,
}

#[derive(Clone, Copy)]
enum Event {
    Damage {
        unit: EntityId,
        attacker: Option<EntityId>,
        inflictor: Option<Inflictor>,
        amount: i32,
    },
    Cast {
        unit: EntityId,
        ability: Inflictor,
        target: Option<EntityId>,
        location: Option<Vec2>,
    },
    Death {
        unit: EntityId,
        killer: Option<EntityId>,
    },
    RoshanDeath {
        killer: Option<EntityId>,
    },
}

impl Event {
    fn key(self, state: &State) -> Option<usize> {
        match self {
            Self::Damage { unit, .. } | Self::Cast { unit, .. } => {
                // Dota registers casts and damage received by hero bodies, including illusions.
                // An owned non-hero can still be an attacker with its owner's player ID.
                if state.unit(unit)?.kind != UnitKind::Hero {
                    return None;
                }
                let key = player_key(i64::from(player_id(state, unit)?))?;
                Some(if matches!(self, Self::Cast { .. }) {
                    key + PLAYERS
                } else {
                    key
                })
            }
            Self::Death { unit, .. } => {
                (state.known_unit(unit)?.unit.kind == UnitKind::Courier).then_some(COURIER_DEATH)
            }
            Self::RoshanDeath { .. } => Some(ROSHAN_DEATH),
        }
    }
}

pub(crate) fn capture_public_roshan_death(snapshot: &mut Snapshot, previous: &Snapshot) {
    let falls = |snapshot: &Snapshot| snapshot.lairs.first().map_or(0, |lair| lair.falls);
    if falls(snapshot) <= falls(previous) {
        return;
    }
    let observed = snapshot.workshop_events.iter().any(|observed| {
        observed.tick > previous.tick && matches!(observed.event, Event::RoshanDeath { .. })
    });
    if !observed {
        snapshot.workshop_events.push(Observed {
            tick: snapshot.tick,
            event: Event::RoshanDeath { killer: None },
        });
    }
}

pub(crate) fn capture(session: &ClientSession) -> Vec<Observed> {
    session
        .recent_events()
        .iter()
        .filter_map(|observed| {
            let event = match &observed.kind {
                EventKind::Damaged {
                    target,
                    source,
                    inflictor,
                    amount,
                    removal: false,
                    ..
                } => Event::Damage {
                    unit: *target,
                    attacker: *source,
                    inflictor: *inflictor,
                    amount: *amount,
                },
                EventKind::AbilityCast {
                    caster,
                    ability,
                    point,
                    target,
                    ..
                } => Event::Cast {
                    unit: *caster,
                    ability: Inflictor::Ability(*ability),
                    target: target.as_deref().copied(),
                    location: *point,
                },
                EventKind::ItemUsed {
                    caster: Some(caster),
                    item,
                    target,
                    at,
                } => Event::Cast {
                    unit: *caster,
                    ability: Inflictor::Item(*item),
                    target: *target,
                    location: *at,
                },
                EventKind::Died { unit, killer, .. } => Event::Death {
                    unit: *unit,
                    killer: *killer,
                },
                EventKind::BossFell {
                    objective: bota_proto::ObjectiveKind::Roshan,
                    killer,
                    ..
                } => Event::RoshanDeath { killer: *killer },
                _ => return None,
            };
            Some(Observed {
                tick: observed.tick,
                event,
            })
        })
        .collect()
}

pub(crate) fn deliveries(state: &State, after: u32) -> Vec<usize> {
    let (Some(callbacks), Some(snapshot), Some(seat)) = (
        &state.workshop_callbacks,
        &state.snapshot,
        state.current_slot,
    ) else {
        return Vec::new();
    };
    if !callbacks.seats.contains(&Some(seat)) {
        return Vec::new();
    }
    snapshot
        .workshop_events
        .iter()
        .enumerate()
        .filter_map(|(index, observed)| {
            if observed.tick <= after || callbacks.seats[observed.event.key(state)?] != Some(seat) {
                return None;
            }
            Some(index)
        })
        .collect()
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let table = lua.vm().new_table()?;
    lua.pin(Value::Table(table))?;
    let dispatch_context = context.clone();
    let dispatch = lua.function(
        "workshop_event",
        Arc::new(move |vm, args| dispatch_event(&dispatch_context, vm, args)),
    )?;
    lua.pin(dispatch)?;
    context.state.borrow_mut().workshop_callbacks = Some(Callbacks {
        table,
        dispatch,
        seats: [None; ROSHAN_DEATH + 1],
    });
    register_named_globals(
        lua,
        context,
        &[
            "InstallDamageCallback",
            "InstallCastCallback",
            "InstallCourierDeathCallback",
            "InstallRoshanDeathCallback",
        ],
        install_callback,
    )
}

fn player_key(id: i64) -> Option<usize> {
    usize::try_from(id).ok().filter(|&id| id < PLAYERS)
}

fn player_id(state: &State, unit: EntityId) -> Option<i32> {
    players::engine_id(state.snapshot.as_ref()?, state.owner_slot(unit)?)
}

fn install_callback(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    let per_player = matches!(name, "InstallDamageCallback" | "InstallCastCallback");
    let key = match name {
        "InstallDamageCallback" => player_key(integer(vm, args, 0)?),
        "InstallCastCallback" => player_key(integer(vm, args, 0)?).map(|key| key + PLAYERS),
        "InstallCourierDeathCallback" => Some(COURIER_DEATH),
        "InstallRoshanDeathCallback" => Some(ROSHAN_DEATH),
        _ => unreachable!(),
    };
    let function = vm.arg(args, usize::from(per_player));
    if !matches!(function, Value::Function(_) | Value::Nil) {
        return Err(vm.arg_error(args, usize::from(per_player), "function expected"));
    }
    let mut state = context.state.borrow_mut();
    let seat = state.current_slot.unwrap_or(state.seats[0].slot);
    if let (Some(key), Some(callbacks)) = (key, &mut state.workshop_callbacks) {
        vm.raw_set(callbacks.table, Value::Number(key as f64), function)?;
        callbacks.seats[key] = (function != Value::Nil).then_some(seat);
    }
    Ok(0)
}

fn dispatch_event(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let index = integer(vm, args, 0)? as usize;
    let mut state = context.state.borrow_mut();
    let observed = state.snapshot(vm)?.workshop_events[index];
    let Some(key) = observed.event.key(&state) else {
        return Ok(0);
    };
    let callbacks = state
        .workshop_callbacks
        .as_ref()
        .expect("registered callbacks");
    if callbacks.seats[key] != state.current_slot {
        return Ok(0);
    }
    let function = vm.raw_get(callbacks.table, Value::Number(key as f64))?;
    vm.charge_fuel(64)?;
    let data = vm.new_table()?;
    match observed.event {
        Event::Damage {
            unit,
            attacker,
            inflictor,
            amount,
        } => {
            let victim_player = player_id(&state, unit).unwrap_or(-1);
            let attacker_player = attacker.and_then(|id| player_id(&state, id)).unwrap_or(-1);
            let ability = match attacker.zip(inflictor) {
                Some((caster, inflictor)) => cast_ability(vm, &state, caster, inflictor)?.0,
                None => None,
            };
            let victim = state.handle(vm, Some(unit))?;
            let attacker = state.handle(vm, attacker)?;
            let ability = abilities::handle(vm, &mut state, ability)?;
            vm.raw_set_field(data, b"unit", victim)?;
            vm.raw_set_field(data, b"player_id", Value::Number(f64::from(victim_player)))?;
            vm.raw_set_field(data, b"attacking_unit", attacker)?;
            vm.raw_set_field(
                data,
                b"attacking_player_id",
                Value::Number(f64::from(attacker_player)),
            )?;
            vm.raw_set_field(data, b"damage", Value::Number(f64::from(amount)))?;
            vm.raw_set_field(data, b"ability", ability)?;
        }
        Event::Cast {
            unit,
            ability,
            target,
            location,
        } => {
            let caster_player = player_id(&state, unit).unwrap_or(-1);
            let caster = state.handle(vm, Some(unit))?;
            let target = state.handle(vm, target)?;
            let (identity, channel_start) = cast_ability(vm, &state, unit, ability)?;
            let ability = abilities::handle(vm, &mut state, identity)?;
            vm.raw_set_field(data, b"unit", caster)?;
            vm.raw_set_field(data, b"player_id", Value::Number(f64::from(caster_player)))?;
            vm.raw_set_field(data, b"ability", ability)?;
            vm.raw_set_field(data, b"channel_start", Value::Boolean(channel_start))?;
            vm.raw_set_field(data, b"target", target)?;
            if let Some(location) = location {
                let tier = state.snapshot(vm)?.statics.ground_tier(location);
                let height = f64::from(i32::from(tier) * 128);
                let position = context.vectors.location_with_height(vm, location, height)?;
                vm.raw_set_field(data, b"location", position)?;
            }
        }
        Event::Death { unit, killer } => {
            let killer = state.handle(vm, killer)?;
            vm.raw_set_field(data, b"killer", killer)?;
            let team = state.known_unit(unit).expect("observed courier").unit.team;
            let unit = state.handle(vm, Some(unit))?;
            vm.raw_set_field(data, b"unit", unit)?;
            vm.raw_set_field(data, b"team", Value::Number(team_number(team)))?;
        }
        Event::RoshanDeath { killer } => {
            let killer = killer.filter(|&id| state.askable(id));
            let killer = state.handle(vm, killer)?;
            vm.raw_set_field(data, b"killer", killer)?;
        }
    }
    drop(state);
    vm.call(function, &[Value::Table(data)])?;
    Ok(0)
}

fn cast_ability(
    vm: &mut Vm,
    state: &State,
    caster: EntityId,
    ability: Inflictor,
) -> Result<(Option<abilities::Identity>, bool), LuaError> {
    let body = state.unit(caster);
    match ability {
        Inflictor::Ability(id) => {
            let Some(definition) = bota_core::ability_def(id) else {
                return Ok((None, false));
            };
            let identity =
                abilities::lookup_ability(vm, state, caster, |_| definition.dota_key().as_bytes())?;
            let channel_start = body
                .and_then(|body| body.channel)
                .is_some_and(|channel| channel.ability == id);
            Ok((identity, channel_start))
        }
        Inflictor::Item(id) => {
            let slot = (0..bota_core::rules::INVENTORY_SLOTS as u8)
                .map(ItemSlot)
                .chain([ItemSlot::TOWN_PORTAL, ItemSlot::NEUTRAL])
                .find(|&slot| state.item(caster, slot).is_some_and(|item| item.id == id));
            let identity = slot.map(|slot| abilities::Identity::Item {
                unit: caster,
                slot,
                id,
            });
            let channel_start = slot.is_some()
                && body.is_some_and(|body| {
                    body.active_item == slot
                        && body
                            .action_phase
                            .is_some_and(|phase| phase.phase == UnitActionPhase::Channel)
                });
            Ok((identity, channel_start))
        }
        _ => Ok((None, false)),
    }
}
