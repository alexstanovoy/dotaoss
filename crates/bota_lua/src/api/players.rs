//! Player identities are team-relative engine ids, not protocol seat ids.

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{bounded_integer, seconds},
    *,
};
use crate::state::{Player, Snapshot};
use bota_proto::{HeroId, MapId, SlotId};

#[derive(Clone, Copy)]
struct SelectionPlayer {
    slot: SlotId,
    hero: Option<HeroId>,
}

pub(crate) struct SelectionLobby {
    pub map: MapId,
    pub rules: bota_proto::RulePreset,
    players: [Option<SelectionPlayer>; 10],
    heroes: Vec<HeroId>,
    same_heroes: bool,
}

impl SelectionLobby {
    pub fn new(
        map: MapId,
        rules: bota_proto::RulePreset,
        lobby: &bota_client_core::Lobby,
        state: &State,
    ) -> Result<Self, BindingError> {
        let invalid = BindingError::Configuration("invalid Lua selection lobby");
        if lobby.slots.len() > 10
            || lobby.heroes.is_empty()
            || lobby.heroes.len() > bota_core::HERO_COUNT
            || lobby
                .heroes
                .iter()
                .any(|&hero| bota_core::hero_def(hero).is_none())
        {
            return Err(invalid);
        }
        let mut slots: Vec<_> = lobby.slots.iter().collect();
        slots.sort_unstable_by_key(|row| row.slot.0);
        let mut seen = [false; 10];
        let mut players = [None; 10];
        let mut counts = [0; 2];
        for row in slots {
            let side = match row.team {
                Team::Radiant => 0,
                Team::Dire => 1,
                _ => return Err(invalid),
            };
            let seen = seen
                .get_mut(usize::from(row.slot.0))
                .ok_or(BindingError::Configuration("invalid Lua selection lobby"))?;
            if *seen || counts[side] >= 5 {
                return Err(invalid);
            }
            *seen = true;
            players[5 * side + counts[side]] = Some(SelectionPlayer {
                slot: row.slot,
                hero: row.hero,
            });
            counts[side] += 1;
        }
        let side = if state.team == Team::Radiant { 0 } else { 5 };
        if state.seats.iter().any(|seat| {
            !players[side..side + 5]
                .iter()
                .flatten()
                .any(|row| row.slot == seat.slot)
        }) {
            return Err(invalid);
        }
        Ok(Self {
            map,
            rules,
            players,
            heroes: lobby.heroes.clone(),
            same_heroes: lobby.same_heroes,
        })
    }

    fn player(&self, id: i32) -> Option<SelectionPlayer> {
        self.players.get(id as usize).copied().flatten()
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    fn slot(&self, slot: SlotId) -> Option<SelectionPlayer> {
        self.players
            .iter()
            .flatten()
            .find(|row| row.slot == slot)
            .copied()
    }

    fn picked(&self, state: &State, row: SelectionPlayer) -> Option<HeroId> {
        seat_index(state, row.slot)
            .and_then(|index| state.picks[index])
            .or(row.hero)
    }

    fn available(&self, state: &State, index: usize, hero: HeroId) -> bool {
        self.heroes.contains(&hero)
            && (self.same_heroes
                || !self.players.iter().flatten().any(|&row| {
                    row.slot != state.seats[index].slot && self.picked(state, row) == Some(hero)
                }))
    }
}

fn seat_index(state: &State, slot: SlotId) -> Option<usize> {
    state.seats.iter().position(|seat| seat.slot == slot)
}

pub(super) fn select_hero(state: &mut State, id: i32, hero: Option<HeroId>) {
    if !state.selecting {
        return;
    }
    if let Some(index) = eligible_selection_index(state, id) {
        if let Some(lobby) = &state.selection_lobby {
            state.picks[index] = hero.filter(|&hero| lobby.available(state, index, hero));
        } else {
            state.picks[index] = Some(hero.unwrap_or(state.seats[index].hero));
        }
    }
}

fn eligible_selection_index(state: &State, id: i32) -> Option<usize> {
    let index = selection_index(state, id)?;
    (state.picks[index].is_none()
        && state
            .selection_lobby
            .as_ref()
            .and_then(|lobby| lobby.player(id)?.hero)
            .is_none())
    .then_some(index)
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub(crate) fn complete_selection(state: &mut State) -> Result<(), BindingError> {
    for index in 0..state.seats.len() {
        let seat = state.seats[index];
        let mut picked = state.picks[index]
            .or_else(|| state.selection_lobby.as_ref()?.slot(seat.slot)?.hero)
            .unwrap_or(seat.hero);
        if let Some(lobby) = &state.selection_lobby
            && !lobby.available(state, index, picked)
        {
            picked = lobby
                .heroes
                .iter()
                .copied()
                .find(|&hero| lobby.available(state, index, hero))
                .ok_or(BindingError::Configuration(
                    "no legal fallback hero for Lua seat",
                ))?;
        }
        state.picks[index] = Some(picked);
        state.seats[index].hero = picked;
    }
    Ok(())
}

pub(crate) fn validate_team_size(count: usize) -> Result<(), BindingError> {
    if count > 5 {
        return Err(BindingError::Configuration(
            "bot API supports at most five players per side",
        ));
    }
    Ok(())
}

pub(crate) fn bot_declarations(slots: &[SlotId]) -> Result<[bool; 10], BindingError> {
    if slots.len() > 10 {
        return Err(BindingError::Configuration(
            "at most ten bot declarations are permitted",
        ));
    }
    let mut declared = [false; 10];
    for slot in slots {
        let value = declared
            .get_mut(usize::from(slot.0))
            .ok_or(BindingError::Configuration(
                "declared bot slot is outside 0..10",
            ))?;
        if *value {
            return Err(BindingError::Configuration(
                "declared bot slots must be distinct",
            ));
        }
        *value = true;
    }
    Ok(declared)
}

pub(super) fn engine_id(snapshot: &Snapshot, slot: SlotId) -> Option<i32> {
    let player = snapshot.players.iter().find(|player| player.slot == slot)?;
    let base = match player.team {
        Team::Radiant => 0,
        Team::Dire => 5,
        _ => return None,
    };
    let rank = snapshot
        .players
        .iter()
        .filter(|other| other.team == player.team && other.slot.0 < slot.0)
        .count();
    (rank < 5).then_some(base + rank as i32)
}

pub(super) fn chat_player(state: &State, slot: SlotId, team_only: bool) -> Option<i32> {
    let allowed = |team| !team_only || team == state.team;
    if let Some(snapshot) = &state.snapshot {
        let player = snapshot
            .players
            .iter()
            .find(|player| player.slot == slot && allowed(player.team))?;
        return engine_id(snapshot, player.slot);
    }
    let lobby = state.selection_lobby.as_ref()?;
    let index = lobby
        .players
        .iter()
        .position(|entry| entry.is_some_and(|row| row.slot == slot))?;
    let team = if index < 5 { Team::Radiant } else { Team::Dire };
    allowed(team).then_some(index as i32)
}

fn player(snapshot: &Snapshot, id: i32) -> Option<&Player> {
    snapshot
        .players
        .iter()
        .find(|player| engine_id(snapshot, player.slot) == Some(id))
}

pub(super) fn selected_hero(state: &State, id: i32) -> Option<HeroId> {
    if let Some(snapshot) = &state.snapshot {
        return player(snapshot, id).map(|player| player.hero);
    }
    if let Some(lobby) = &state.selection_lobby {
        return lobby.picked(state, lobby.player(id)?);
    }
    let index = selection_index(state, id)?;
    Some(state.picks[index].unwrap_or(state.seats[index].hero))
}

pub(super) fn selection_index(state: &State, id: i32) -> Option<usize> {
    if let Some(snapshot) = &state.snapshot {
        let slot = player(snapshot, id)?.slot;
        return seat_index(state, slot);
    }
    if let Some(lobby) = &state.selection_lobby {
        return seat_index(state, lobby.player(id)?.slot);
    }
    let base = match state.team {
        Team::Radiant => 0,
        Team::Dire => 5,
        _ => return None,
    };
    let rank = usize::try_from(id.checked_sub(base)?).ok()?;
    if rank >= 5 {
        return None;
    }
    // Without a roster, only a contiguous prefix from wire slot zero proves a rank.
    // A missing lower slot could belong to another player on this same side.
    for lower in 0..=rank {
        if !state
            .seats
            .iter()
            .any(|seat| usize::from(seat.slot.0) == lower)
        {
            return None;
        }
    }
    let index = state
        .seats
        .iter()
        .position(|seat| usize::from(seat.slot.0) == rank)?;
    Some(index)
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetTeamPlayers", team_players)?;
    register_global(lua, context, "IsTeamPlayer", is_team_player)?;
    register_global(
        lua,
        context,
        "IsPlayerInHeroSelectionControl",
        selection_control,
    )?;
    register_global(lua, context, "GetOpposingTeam", opposing_team)?;
    register_global(lua, context, "GetHeroLastSeenInfo", last_seen)?;
    register_unit(lua, context, "GetPlayerID", player_id)?;
    register_unit(lua, context, "IsBot", unit_is_bot)?;
    for name in [
        "GetTeamForPlayer",
        "IsPlayerBot",
        "GetHeroLevel",
        "GetHeroDeaths",
        "GetHeroKills",
        "IsHeroAlive",
    ] {
        let context = context.clone();
        global(
            lua,
            name,
            Rc::new(move |vm, args| player_read(&context, vm, args, name)),
        )?;
    }
    Ok(())
}

pub(super) fn hero_assists(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
) -> Result<usize, LuaError> {
    player_read(context, vm, args, "GetHeroAssists")
}

fn roster<'a>(state: &'a State, vm: &mut Vm) -> Result<&'a Snapshot, LuaError> {
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(16 + 3 * (snapshot.players.len() * snapshot.players.len()) as u64)?;
    Ok(snapshot)
}

fn team_players(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let side = bounded_integer(vm, args, 0, 2, 3)?;
    let state = context.state.borrow();
    let base = if side == 2 { 0 } else { 5 };
    let mut found = [false; 5];
    if let Some(lobby) = state
        .selection_lobby
        .as_ref()
        .filter(|_| state.snapshot.is_none())
    {
        vm.charge_fuel(16)?;
        for (rank, occupied) in found.iter_mut().enumerate() {
            *occupied = lobby.player(base + rank as i32).is_some();
        }
    } else {
        let snapshot = roster(&state, vm)?;
        for row in &snapshot.players {
            if team_number(row.team) == f64::from(side)
                && let Some(id) = engine_id(snapshot, row.slot)
            {
                found[(id - base) as usize] = true;
            }
        }
    }
    let table = vm.new_table()?;
    for (index, rank) in (0..5).filter(|&rank| found[rank]).enumerate() {
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Number(f64::from(base + rank as i32)),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn is_team_player(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?;
    if !(0..10).contains(&id) {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Boolean(false)]);
    }
    let state = context.state.borrow();
    let exists = if let Some(lobby) = state
        .selection_lobby
        .as_ref()
        .filter(|_| state.snapshot.is_none())
    {
        vm.charge_fuel(16)?;
        lobby.player(id).is_some()
    } else {
        player(roster(&state, vm)?, id).is_some()
    };
    vm.results(&[Value::Boolean(exists)])
}

fn selection_control(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = bounded_integer(vm, args, 0, 0, 9)?;
    vm.charge_fuel(384)?;
    let state = context.state.borrow();
    let eligible = state.selecting && eligible_selection_index(&state, id).is_some();
    vm.results(&[Value::Boolean(eligible)])
}

fn opposing_team(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let team = context.state.borrow().team;
    let other = match team {
        Team::Radiant => Team::Dire,
        Team::Dire => Team::Radiant,
        _ => return Err(vm.error("a playing team is required")),
    };
    vm.results(&[Value::Number(team_number(other))])
}

fn player_read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &str,
) -> Result<usize, LuaError> {
    let id = bounded_integer(vm, args, 0, 0, 9)?;
    let state = context.state.borrow();
    if let Some(lobby) = state
        .selection_lobby
        .as_ref()
        .filter(|_| state.snapshot.is_none())
        && matches!(name, "IsPlayerBot" | "GetTeamForPlayer")
    {
        vm.charge_fuel(16)?;
        let row = lobby
            .player(id)
            .ok_or_else(|| vm.error("player is not in the received roster"))?;
        let value = if name == "IsPlayerBot" {
            Value::Boolean(declared_bot(&state, row.slot))
        } else {
            Value::Number(if id < 5 { 2.0 } else { 3.0 })
        };
        return vm.results(&[value]);
    }
    let snapshot = roster(&state, vm)?;
    let player =
        player(snapshot, id).ok_or_else(|| vm.error("player is not in the received roster"))?;
    let value = match name {
        "GetTeamForPlayer" => Value::Number(team_number(player.team)),
        "GetHeroLevel" => Value::Number(f64::from(player.level)),
        "GetHeroDeaths" => Value::Number(f64::from(player.deaths)),
        "GetHeroKills" => Value::Number(f64::from(player.kills)),
        "GetHeroAssists" => Value::Number(f64::from(player.assists)),
        "IsHeroAlive" => Value::Boolean(player.respawn_left == 0),
        "IsPlayerBot" => Value::Boolean(declared_bot(&state, player.slot)),
        _ => return Err(vm.error("unknown player query")),
    };
    vm.results(&[value])
}

fn player_id(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = roster(&state, vm)?;
    let slot = state
        .player(id)
        .map(|player| player.slot)
        .or_else(|| state.unit(id).and_then(|unit| unit.owner));
    if slot.is_none() && state.unit(id).is_none() {
        if state.workshop_layout {
            return vm.results(&[Value::Number(-1.0)]);
        }
        return Err(vm.error("unit is no longer known"));
    }
    let result = slot
        .and_then(|slot| engine_id(snapshot, slot))
        .unwrap_or(-1);
    vm.results(&[Value::Number(f64::from(result))])
}

fn last_seen(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = bounded_integer(vm, args, 0, 0, 9)?;
    let state = context.state.borrow();
    let snapshot = roster(&state, vm)?;
    let player =
        player(snapshot, id).ok_or_else(|| vm.error("player is not in the received roster"))?;
    vm.charge_fuel(16 + 2 * snapshot.units.len() as u64)?;
    let known = if player.unit.is_some() {
        player.last_seen.into_iter().collect::<Vec<_>>()
    } else {
        snapshot
            .units
            .iter()
            .filter(|known| {
                known.unit.kind == bota_proto::UnitKind::Hero
                    && known.unit.owner == Some(player.slot)
            })
            .map(|known| known.last_visible)
            .collect()
    };
    let table = vm.new_table()?;
    for (index, (tick, position)) in known.into_iter().enumerate() {
        let entry = vm.new_table()?;
        let location = context.vectors.location(vm, position)?;
        let key = vm.new_string(b"location")?;
        vm.raw_set(entry, key, location)?;
        let key = vm.new_string(b"time_since_seen")?;
        vm.raw_set(
            entry,
            key,
            Value::Number(seconds(snapshot.tick.saturating_sub(tick))),
        )?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn unit_is_bot(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    vm.charge_fuel(
        16 + state
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len() + snapshot.players.len())
            as u64
            + state.seats.len() as u64,
    )?;
    let slot = state
        .player(id)
        .map(|player| player.slot)
        .or_else(|| state.unit(id).and_then(|unit| unit.owner));
    let bot = slot.is_some_and(|slot| declared_bot(&state, slot));
    vm.results(&[Value::Boolean(bot)])
}

pub(super) fn declared_bot(state: &State, slot: SlotId) -> bool {
    state.seats.iter().any(|seat| seat.slot == slot)
        || state
            .declared_bots
            .get(usize::from(slot.0))
            .copied()
            .unwrap_or(false)
}
