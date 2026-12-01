//! Stage 3 Workshop global, courier, inventory, and unit combat queries.

use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_global, register_unit},
    globals::{bounded_integer, string},
    *,
};
use bota_client_core::{
    IssuedOrder,
    bot_actions::{BotAction, BotActionMode, BotActionType},
    carried_of,
};
use bota_core::CampKind;
use bota_proto::{EffectId, StatusFlags, UnitKind};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    install_globals(lua, context)?;
    install_unit_queries(lua, context)?;
    install_unit_actions(lua, context)
}

fn install_globals(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    lua.set_global("ATTRIBUTE_ALL", Value::Number(3.0))?;
    lua.set_global("ATTRIBUTE_MAX", Value::Number(4.0))?;
    register_global(lua, context, "GetHeroAssists", super::players::hero_assists)?;
    register_global(lua, context, "IsCourierAvailable", courier_available)?;
    register_global(lua, context, "IsFlyingCourier", flying_courier)?;
    register_global(lua, context, "GetDroppedItemList", dropped_items)?;
    register_global(lua, context, "GetNeutralSpawners", neutral_spawners)?;
    register_global(lua, context, "GetRoshanKillTime", roshan_kill_time)?;
    register_global(lua, context, "GetLinearProjectiles", linear_projectiles)?;
    register_global(lua, context, "GetIncomingTeleports", empty_table_global)?;
    register_global(lua, context, "GetFarmLaneDesire", farm_lane_desire)?;
    register_global(lua, context, "GetRoamDesire", roam_desire)?;
    register_global(lua, context, "GetRoamTarget", roam_target)?;
    register_global(lua, context, "GetCMCaptain", minus_one_global)?;
    register_global(lua, context, "GetCMPhaseTimeRemaining", zero_global)?;
    register_global(lua, context, "IsCMPickedHero", cm_picked)?;
    register_global(lua, context, "DebugDrawCircle", noop_global)?;
    register_global(lua, context, "DebugDrawLine", noop_global)?;
    register_global(lua, context, "DebugDrawText", noop_global)
}

fn install_unit_queries(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(
        lua,
        context,
        "WasRecentlyDamagedByPlayer",
        super::damage_history::by_player,
    )?;
    register_unit(lua, context, "GetMostRecentPing", most_recent_ping)?;
    register_unit(lua, context, "GetNearbyFillers", nearby_fillers)?;
    let methods = context.state.borrow().unit_methods.expect("unit methods");
    for name in [
        "IsAttackImmune",
        "IsBlind",
        "IsDominated",
        "GetSpellAmp",
        "GetOffensivePower",
        "GetMagicResist",
        "GetCurrentVisionRange",
        "GetDayTimeVisionRange",
        "GetNightTimeVisionRange",
        "GetBaseMovementSpeed",
    ] {
        let context = context.clone();
        method(
            lua,
            methods,
            name,
            Rc::new(move |vm, args| unit_read(&context, vm, args, name)),
        )?;
    }
    Ok(())
}

fn install_unit_actions(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "ActionImmediate_SellItem", sell_item)?;
    register_unit(
        lua,
        context,
        "ActionImmediate_DisassembleItem",
        disassemble_item,
    )?;
    register_unit(lua, context, "Action_PickUpItem", pickup_replace)?;
    register_unit(lua, context, "ActionQueue_PickUpItem", pickup_queue)?;
    register_unit(lua, context, "Action_DropItem", drop_replace)?;
    register_unit(lua, context, "Action_MoveToUnit", move_unit_replace)?;
    register_unit(lua, context, "ActionQueue_Delay", delay)
}

fn courier_available(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let available = snapshot.units.iter().any(|known| {
        known.visible
            && known.unit.kind == UnitKind::Courier
            && known.unit.team == state.team
            && known.unit.hp > 0
    });
    vm.results(&[Value::Boolean(available)])
}

fn flying_courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Boolean(false)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let flying = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.id == id
                && known.unit.kind == UnitKind::Courier
                && known.unit.team == state.team
                && known.unit.hp > 0
        })
        .is_some_and(|known| {
            known.unit.level >= bota_core::rules::COURIER_FLYING_LEVEL
                || known
                    .unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId(63))
        });
    vm.results(&[Value::Boolean(flying)])
}

fn dropped_items(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let loot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?
        .loot
        .clone();
    vm.charge_fuel(16 + 8 * loot.len() as u64)?;
    let table = vm.new_table()?;
    let item_key = vm.new_string(b"item")?;
    let loc_key = vm.new_string(b"location")?;
    for (index, drop) in loot.iter().enumerate() {
        let entry = vm.new_table()?;
        let item_val = abilities::handle(
            vm,
            &mut state,
            Some(Identity::GroundItem {
                id: drop.id,
                item: drop.item,
            }),
        )?;
        let loc_val = context.vectors.location(vm, drop.pos)?;
        vm.raw_set(entry, item_key, item_val)?;
        vm.raw_set(entry, loc_key, loc_val)?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn neutral_spawners(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let camps = snapshot.map.camps;
    let fountains = snapshot.map.fountains;
    drop(state);
    vm.charge_fuel(16 + 8 * camps.len() as u64)?;
    let table = vm.new_table()?;
    let loc_key = vm.new_string(b"location")?;
    let type_key = vm.new_string(b"type")?;
    let team_key = vm.new_string(b"team")?;
    for (index, camp) in camps.iter().enumerate() {
        let entry = vm.new_table()?;
        let loc_val = context.vectors.location(vm, camp.pos)?;
        let kind = match camp.kind {
            CampKind::Small => &b"small"[..],
            CampKind::Medium => b"medium",
            CampKind::Large => b"large",
            CampKind::Ancient => b"ancient",
        };
        let kind_val = vm.new_string(kind)?;
        let side =
            if camp.pos.distance_squared(fountains[0]) <= camp.pos.distance_squared(fountains[1]) {
                2.0
            } else {
                3.0
            };
        vm.raw_set(entry, loc_key, loc_val)?;
        vm.raw_set(entry, type_key, kind_val)?;
        vm.raw_set(entry, team_key, Value::Number(side))?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "public lair death ticks are converted to DotaTime seconds"
)]
fn roshan_kill_time(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let kill_time = snapshot
        .lairs
        .first()
        .and_then(|lair| lair.fell_at)
        .map_or(-1000.0, |tick| {
            (f64::from(tick) - f64::from(snapshot.horn)) / 30.0
        });
    vm.results(&[Value::Number(kill_time)])
}

fn linear_projectiles(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(16 + snapshot.projectiles.len() as u64)?;
    let rows: Vec<_> = snapshot
        .projectiles
        .iter()
        .filter(|proj| proj.target.is_none())
        .copied()
        .collect();
    drop(state);
    vm.charge_fuel(8 * rows.len() as u64)?;
    let table = vm.new_table()?;
    let loc_key = vm.new_string(b"location")?;
    let vel_key = vm.new_string(b"velocity")?;
    let rad_key = vm.new_string(b"radius")?;
    let pid_key = vm.new_string(b"playerid")?;
    for (index, proj) in rows.iter().enumerate() {
        let entry = vm.new_table()?;
        let loc = context.vectors.location(vm, proj.pos)?;
        let vel = context.vectors.value(vm, [0.0; 3])?;
        vm.raw_set(entry, loc_key, loc)?;
        vm.raw_set(entry, vel_key, vel)?;
        vm.raw_set(entry, rad_key, Value::Number(100.0))?;
        vm.raw_set(entry, pid_key, Value::Number(-1.0))?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn farm_lane_desire(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let engine = bounded_integer(vm, args, 0, 0, 4)?;
    let value = crate::state::Lane::from_engine(engine)
        .and_then(|lane| {
            let desires = context.state.borrow().team_desires;
            desires
                .farm
                .or(desires.baseline_farm)
                .map(|desires| desires.get(lane))
        })
        .unwrap_or(0.0);
    vm.results(&[Value::Number(value)])
}

fn roam_desire(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(context.state.borrow().team_desires.roam)])
}

fn roam_target(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let target = state
        .team_desires
        .roam_target
        .filter(|&id| state.askable(id));
    let value = state.handle(vm, target)?;
    vm.results(&[value])
}

fn zero_global(_: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(0.0)])
}

fn minus_one_global(_: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(-1.0)])
}

fn noop_global(_: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    Ok(0)
}

fn empty_table_global(_: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(16)?;
    let table = vm.new_table()?;
    vm.results(&[Value::Table(table)])
}

fn cm_picked(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = bounded_integer(vm, args, 0, 2, 3)?;
    let _ = string(vm, args, 1)?;
    vm.results(&[Value::Boolean(false)])
}

fn most_recent_ping(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let _ = context.receiver(vm, args)?;
    vm.charge_fuel(16)?;
    let table = vm.new_table()?;
    let loc = context.vectors.value(vm, [0.0; 3])?;
    for (name, val) in [
        (&b"location"[..], loc),
        (b"time", Value::Number(-1.0)),
        (b"player_id", Value::Number(-1.0)),
        (b"normal_ping", Value::Boolean(false)),
    ] {
        let key = vm.new_string(name)?;
        vm.raw_set(table, key, val)?;
    }
    vm.results(&[Value::Table(table)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "finite API radius rounded down to fixed planar range"
)]
fn nearby_fillers(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let radius = vector::number(vm, args, 1)?.clamp(0.0, 1600.0);
    let enemies = match vm.arg(args, 2) {
        Value::Boolean(value) => value,
        _ => return Err(vm.arg_error(args, 2, "boolean expected")),
    };
    let fixed_r = bota_proto::Fixed {
        raw: (radius * 65536.0).floor() as i32,
    };
    let mut state = context.state.borrow_mut();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(16 + 2 * snapshot.units.len() as u64)?;
    let Some(pos) = state.position(id) else {
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    };
    let receiver_team = state.unit(id).map_or(state.team, |u| u.team);
    let ids: Vec<_> = snapshot
        .units
        .iter()
        .filter(|known| {
            known.visible
                && known.unit.id != id
                && known.unit.hp > 0
                && bota_core::kind_def(known.unit.kind).structure
                && !matches!(
                    known.unit.kind,
                    UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient
                )
                && (known.unit.team != receiver_team) == enemies
                && pos.within(known.unit.pos, fixed_r)
        })
        .map(|known| known.unit.id)
        .collect();
    let table = vm.new_table()?;
    for (index, fid) in ids.into_iter().enumerate() {
        let handle = state.handle(vm, Some(fid))?;
        vm.raw_set(table, Value::Number((index + 1) as f64), handle)?;
    }
    vm.results(&[Value::Table(table)])
}

fn unit_read(context: &ApiContext, vm: &mut Vm, args: Args, name: &str) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(16 + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let known = state.known_unit(id).filter(|_| state.askable(id));
    let value = match name {
        "IsAttackImmune" => Value::Boolean(known.is_some_and(|k| attack_immune(&k.unit))),
        "IsBlind" => Value::Boolean(known.is_some_and(|k| {
            k.unit.effects.iter().any(|e| {
                matches!(
                    e.id,
                    EffectId::WHIRLING_AXES_BLIND
                        | EffectId::RIKI_SMOKE_SCREEN
                        | EffectId::SAND_STORM_SLOW
                )
            })
        })),
        "IsDominated" => Value::Boolean(known.is_some_and(|k| {
            k.unit
                .effects
                .iter()
                .any(|e| matches!(e.id, EffectId::DOMINATED | EffectId::ENCHANT_DOMINATE))
        })),
        "GetDayTimeVisionRange" => Value::Number(
            known
                .and_then(|_| super::unit_data::base_definition(&state, id))
                .map_or(0.0, |def| f64::from(def.day_vision)),
        ),
        "GetNightTimeVisionRange" => Value::Number(
            known
                .and_then(|_| super::unit_data::base_definition(&state, id))
                .map_or(0.0, |def| f64::from(def.night_vision)),
        ),
        "GetBaseMovementSpeed" => Value::Number(
            known
                .and_then(|_| super::unit_data::base_definition(&state, id))
                .map_or(0.0, |def| f64::from(def.move_speed)),
        ),
        _ => Value::Number(numeric_unit_read(known.map(|k| &k.unit), name)),
    };
    vm.results(&[value])
}

fn attack_immune(unit: &bota_proto::UnitView) -> bool {
    if unit.statuses.bits & StatusFlags::INVULNERABLE != 0 {
        return true;
    }
    let ethereal = unit.effects.iter().any(|effect| {
        matches!(
            effect.id,
            EffectId::GHOST_FORM
                | EffectId::NECROPHOS_GHOST_SHROUD
                | EffectId::PUGNA_DECREPIFY
                | EffectId::PUGNA_DECREPIFY_ALLY
        )
    });
    if !ethereal || unit.statuses.bits & StatusFlags::MAGIC_IMMUNE != 0 {
        return false;
    }
    !unit.effects.iter().any(|effect| {
        matches!(
            effect.id,
            EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
        )
    })
}

#[expect(
    clippy::float_arithmetic,
    reason = "unit combat and stat queries convert fixed-point observations to Lua numbers"
)]
fn numeric_unit_read(unit: Option<&bota_proto::UnitView>, name: &str) -> f64 {
    match name {
        "GetSpellAmp" => unit.map_or(0.0, |u| f64::from(carried_of(u).spell_amp_pct) / 100.0),
        "GetOffensivePower" => unit.map_or(0.0, offensive_power),
        "GetMagicResist" => unit.map_or(0.25, |u| f64::from(u.magic_resist.raw) / 65536.0),
        "GetCurrentVisionRange" => unit.map_or(0.0, |u| f64::from(u.vision_radius.to_int())),
        _ => 0.0,
    }
}

#[expect(
    clippy::float_arithmetic,
    reason = "estimated offensive power combines DPS and ready spell damage"
)]
fn offensive_power(unit: &bota_proto::UnitView) -> f64 {
    if unit.hp <= 0 || unit.statuses.bits & (StatusFlags::STUNNED | StatusFlags::FEARED) != 0 {
        return 0.0;
    }
    let attack = if unit.statuses.bits & StatusFlags::DISARMED != 0 {
        0.0
    } else {
        1000.0 * f64::from(unit.attack_damage.max(0)) / f64::from(unit.attack_time.max(1))
    };
    let spells: f64 = if unit.statuses.bits & StatusFlags::SILENCED != 0 {
        0.0
    } else {
        unit.abilities
            .iter()
            .filter(|ab| ab.level > 0 && ab.cooldown_left == 0 && ab.mana_cost <= unit.mana)
            .map(|ab| f64::from(bota_client_core::ability_base_damage(ab.id, ab.level).max(0)))
            .sum()
    };
    attack + spells
}

fn sell_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    if let Some(slot) = owned_item_slot(context, vm, args, id, 1)? {
        context.issue_hero(vm, id, Order::Sell { slot })?;
    }
    Ok(0)
}

fn disassemble_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    if let Some(slot) = owned_item_slot(context, vm, args, id, 1)? {
        context.issue_hero(vm, id, Order::Disassemble { slot })?;
    }
    Ok(0)
}

fn owned_item_slot(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    hero: bota_proto::EntityId,
    index: usize,
) -> Result<Option<bota_proto::ItemSlot>, LuaError> {
    let state = context.state.borrow();
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
    let identity = abilities::identity(&state, vm.arg(args, index))
        .ok_or_else(|| vm.arg_error(args, index, "item handle expected"))?;
    if !abilities::valid(&state, identity) {
        if state.workshop_layout && matches!(identity, Identity::Item { unit, .. } if unit == hero)
        {
            return Ok(None);
        }
        return Err(vm.error("stale ability handle"));
    }
    match identity {
        Identity::Item { unit, slot, .. } if unit == hero => Ok(Some(slot)),
        _ => Err(vm.error("item belongs to another unit")),
    }
}

fn pickup_replace(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    pickup_item(context, vm, args, false)
}

fn pickup_queue(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    pickup_item(context, vm, args, true)
}

fn pickup_item(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    queue: bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
    if Some(id) != state.own_id() {
        return Err(vm.error("action requires the active bot"));
    }
    let Some(identity @ Identity::GroundItem { id: loot_id, .. }) =
        abilities::identity(&state, vm.arg(args, 1))
    else {
        return Ok(0);
    };
    if !abilities::valid(&state, identity) {
        return Ok(0);
    }
    state.order(
        vm,
        IssuedOrder {
            unit: None,
            order: Order::Take {
                target: Target::Unit(loot_id),
            },
            queue,
        },
    )?;
    Ok(0)
}

fn drop_replace(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let slot = owned_item_slot(context, vm, args, id, 1)?;
    let pos = vector::position(vm, vm.arg(args, 2))?;
    let mut state = context.state.borrow_mut();
    if Some(id) != state.own_id() {
        return Err(vm.error("action requires the active bot"));
    }
    let Some(slot) = slot else {
        return Ok(0);
    };
    state.order(
        vm,
        IssuedOrder {
            unit: None,
            order: Order::Put {
                slot,
                target: Target::Pos(pos),
            },
            queue: false,
        },
    )?;
    Ok(0)
}

fn move_unit_replace(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let target = context.unit_id(vm, args, 1)?;
    context.state.borrow_mut().request_action(
        vm,
        id,
        BotAction {
            kind: BotActionType::MoveTo,
            order: Order::Move {
                target: Target::Unit(target),
            },
            once: false,
            effect: None,
        },
        BotActionMode::Replace,
    )?;
    Ok(0)
}

fn delay(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let _ = vector::number(vm, args, 1)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    if state.controller_body(id).is_none() {
        return Err(vm.error("action requires the active bot"));
    }
    Ok(0)
}
