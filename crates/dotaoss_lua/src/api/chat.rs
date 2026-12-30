//! Script chat uses the same checked transport lines as every other client.
use super::{
    context::{ApiContext, register_global, register_units},
    globals::{boolean, string},
};
use crate::BindingError;
use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::{Audience, Body, Line, Ping, PingAt, PingKind};
const CHAT_INTERVAL_TICKS: u32 = 30;
pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "InstallChatCallback", install_callback)?;
    register_units(
        lua,
        context,
        &[
            ("ActionImmediate_Chat", chat),
            ("Action_Chat", chat),
            ("ActionImmediate_Ping", ping),
        ],
    )
}
fn install_callback(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if !matches!(vm.arg(args, 0), Value::Function(_)) {
        return Err(vm.arg_error(args, 0, "function expected"));
    }
    let state = context.state.borrow();
    if let (Some(callbacks), Some(slot)) = (state.chat_callbacks, state.current_slot) {
        vm.raw_set(
            callbacks,
            Value::Number(f64::from(slot.index())),
            vm.arg(args, 0),
        )?;
    }
    Ok(0)
}

pub(crate) fn enable(lua: &mut Lua, state: super::Shared) -> Result<Value, BindingError> {
    let callbacks = lua.vm().new_table()?;
    lua.pin(Value::Table(callbacks))?;
    let arguments = lua.load(
        "chat_arguments",
        b"local f,id,text,team=...; f({player_id=id,string=text,team_only=team})",
    )?;
    lua.pin(arguments)?;
    state.borrow_mut().chat_callbacks = Some(callbacks);
    let dispatch = lua.function(
        "chat_dispatch",
        std::sync::Arc::new(move |vm, args| {
            let state = state.borrow();
            let Some(slot) = state.current_slot else {
                return Ok(0);
            };
            let callback = vm.raw_get(callbacks, Value::Number(f64::from(slot.index())))?;
            if callback == Value::Nil {
                return Ok(0);
            }
            let speaker = super::globals::bounded_integer(vm, args, 0, 0, 9)?;
            let team_only = vm.arg(args, 2) == Value::Boolean(true);
            vm.charge_fuel(40)?;
            let Some(speaker_slot) = dotaoss_proto::SlotId::new(speaker as u8) else {
                return Ok(0);
            };
            let Some(id) = super::players::chat_player(&state, speaker_slot, team_only) else {
                return Ok(0);
            };
            drop(state);
            vm.call(
                arguments,
                &[
                    callback,
                    Value::Number(f64::from(id)),
                    vm.arg(args, 1),
                    vm.arg(args, 2),
                ],
            )?;
            Ok(0)
        }),
    )?;
    lua.pin(dispatch)?;
    Ok(dispatch)
}

fn chat(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let raw = string(vm, args, 1)?;
    // Past the first `SANITIZED_INPUT_BYTES` a text is too long to say whatever follows.
    let raw = raw[..raw.len().min(SANITIZED_INPUT_BYTES)].to_vec();
    let workshop = context.state.borrow().workshop_layout;
    let text = if workshop {
        vm.charge_fuel(raw.len() as u64 * 2)?;
        sayable(&raw)
    } else {
        Some(strict_text(vm, &raw)?)
    };
    let all = boolean(vm, args, 2)?;
    // Dota's call has no failure for what is said: text the transport cannot carry is cut down to what it can, and
    // nothing is said when nothing is left.
    let Some(text) = text else {
        return Ok(0);
    };
    let text = text.as_str();
    let line = Line {
        to: if all { Audience::All } else { Audience::Team },
        body: Body::Text(text.to_owned()),
    };
    let mut state = context.state.borrow_mut();
    // Live Dota 7.42a: ActionImmediate_Chat called from a team-level hook (UpdateLaneAssignments,
    // TeamThink, hero_selection) where GetBot() == nil logs a warning and returns cleanly without
    // raising or crashing.
    if workshop && state.current_slot.is_none() {
        return Ok(0);
    }
    let allowed = state.own_id() == Some(id)
        || (workshop
            && state
                .player(id)
                .is_some_and(|player| player.team == state.team));
    if !allowed {
        return Err(vm.error("chat requires the active bot"));
    }
    let tick = state.snapshot(vm)?.tick;
    let Some(index) = state
        .player(id)
        .and_then(|player| state.seat_index(player.slot))
        .or_else(|| state.active_bot_index())
    else {
        return Ok(0);
    };
    if state.bots[index]
        .last_chat
        .is_some_and(|last| tick.saturating_sub(last) < CHAT_INTERVAL_TICKS)
    {
        return Ok(0);
    }
    if state
        .chat
        .iter()
        .any(|line| matches!(line.body, Body::Text(_)))
    {
        return Ok(0);
    }
    state.chat.push(line);
    state.bots[index].last_chat = Some(tick);
    Ok(0)
}

/// The text as the legacy API takes it: any fault in it is an error.
fn strict_text(vm: &mut Vm, raw: &[u8]) -> Result<String, LuaError> {
    if raw.len() > dotaoss_proto::MAX_CHAT_BYTES {
        return Err(vm.error("chat text exceeds the byte limit"));
    }
    vm.charge_fuel(raw.len() as u64 * 2)?;
    let Ok(text) = std::str::from_utf8(raw) else {
        return Err(vm.error("chat text must be UTF-8"));
    };
    // Normalize printable padding only; the shared policy rejects control padding too.
    let text = text.trim_matches(|ch: char| ch.is_whitespace() && !ch.is_control());
    if dotaoss_core::chat_text_fault(text).is_some() {
        return Err(vm.error("chat text does not meet transport limits"));
    }
    Ok(text.to_owned())
}

/// Bytes of a script's text that are looked at: the transport carries far fewer, and reading all of a large string
/// would charge a loop's work for nothing.
const SANITIZED_INPUT_BYTES: usize = 4 * dotaoss_proto::MAX_CHAT_BYTES;
/// Rounds of removing what the policy faults; each removes at least one kind of character or ends the loop.
const SANITIZE_ROUNDS: usize = 64;

/// What of a script's text the transport can carry, as Dota treats it: a C string ends at the first NUL, bytes that
/// are not UTF-8 become the replacement character, characters the policy forbids are dropped, a stack of combining
/// marks or a text longer than the limits is cut where it passes them, and padding is trimmed. `None` when nothing
/// is left to say.
fn sayable(raw: &[u8]) -> Option<String> {
    use dotaoss_core::TextFault;
    let raw = &raw[..raw.len().min(SANITIZED_INPUT_BYTES)];
    let raw = raw.split(|&byte| byte == 0).next().unwrap_or_default();
    let mut text = String::from_utf8_lossy(raw).into_owned();
    for _ in 0..SANITIZE_ROUNDS {
        text = text.trim().to_owned();
        let Some(fault) = dotaoss_core::chat_text_fault(&text) else {
            return Some(text);
        };
        match fault {
            TextFault::Empty => return None,
            TextFault::Untrimmed => {}
            TextFault::Forbidden(character) => text.retain(|other| other != character),
            TextFault::TooLong => {
                let end = text.floor_char_boundary(dotaoss_proto::MAX_CHAT_BYTES);
                text.truncate(end);
            }
            fault @ (TextFault::TooManyGraphemes | TextFault::Stacked) => {
                text = longest_prefix_without(&text, fault);
            }
        }
    }
    None
}

/// The longest prefix of `text`, by characters, that does not have `fault`; a prefix of a text has the faults of
/// its own, so the search is a bisection.
fn longest_prefix_without(text: &str, fault: dotaoss_core::TextFault) -> String {
    let boundaries: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let (mut sound, mut faulty) = (0, boundaries.len());
    while faulty - sound > 1 {
        let middle = sound + (faulty - sound) / 2;
        if dotaoss_core::chat_text_fault(text[..boundaries[middle]].trim()) == Some(fault) {
            faulty = middle;
        } else {
            sound = middle;
        }
    }
    text[..boundaries.get(sound).copied().unwrap_or(0)].to_owned()
}

fn ping(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let workshop = context.state.borrow().workshop_layout;
    let (spot, kind) = if workshop {
        let x = crate::vector::float(vm, args, 1)?;
        let y = crate::vector::float(vm, args, 2)?;
        let kind = if boolean(vm, args, 3)? {
            PingKind::Regular
        } else {
            PingKind::Danger
        };
        let Some(spot) = crate::vector::action_coords([x, y]) else {
            return Ok(0);
        };
        let max = dotaoss_proto::Fixed::from_int(dotaoss_core::rules::MAP_SIZE - 1).raw;
        let spot = dotaoss_proto::Vec2 {
            x: dotaoss_proto::Fixed {
                raw: spot.x.raw.clamp(0, max),
            },
            y: dotaoss_proto::Fixed {
                raw: spot.y.raw.clamp(0, max),
            },
        };
        (spot, kind)
    } else {
        let x = crate::vector::number(vm, args, 1)?;
        let y = crate::vector::number(vm, args, 2)?;
        let spot = crate::vector::world_position(vm, x, y)?;
        let kind = if boolean(vm, args, 3)? {
            PingKind::Regular
        } else {
            PingKind::Danger
        };
        (spot, kind)
    };
    let ping = Ping {
        kind,
        at: PingAt::Spot(spot),
    };
    if dotaoss_core::ping_fault(ping) {
        return Err(vm.error("ping is outside the map"));
    }
    let mut state = context.state.borrow_mut();
    if state.own_id() != Some(id) {
        return Err(vm.error("ping requires the active bot"));
    }
    if state
        .chat
        .iter()
        .filter(|line| matches!(line.body, Body::Ping(_)))
        .count()
        < 3
    {
        state.chat.push(Line {
            to: Audience::Team,
            body: Body::Ping(ping),
        });
    }
    Ok(0)
}
