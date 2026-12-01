//! Thin name/identity adapters over shared observation and catalogue queries.
use super::{
    context::{ApiContext, register_named_units, register_tagged_units, register_units},
    globals::{boolean, clamped_radius_fixed, fixed_f64, push_unit_handles},
    *,
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_units(
        lua,
        context,
        &[
            ("DistanceFromSecretShop", secret_distance),
            ("GetActualIncomingDamage", incoming_damage),
            ("GetBaseDamageVariance", variance),
            ("GetAttackTarget", attack_target),
            ("GetExtrapolatedLocation", extrapolated),
        ],
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("GetNearbyLaneCreeps", bota_client_core::NearbyCreeps::Lane),
            (
                "GetNearbyNeutralCreeps",
                bota_client_core::NearbyCreeps::Neutral,
            ),
        ],
        creeps,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetAbilityPoints",
            "GetAttackProjectileSpeed",
            "GetStashValue",
        ],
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
    vm.charge_fuel(
        16 + snapshot.units.len() as u64
            + snapshot.players.len() as u64
            + snapshot.talents.len() as u64
            + 64,
    )?;
    let player = state.player(id);
    let known = state.known_unit(id);
    if known.is_none() && player.is_none() {
        if state.workshop_layout {
            let fallback = match name {
                "GetAbilityPoints" => 0.0,
                _ => -1.0,
            };
            return vm.results(&[Value::Number(fallback)]);
        }
        return Err(vm.error("unit is no longer known"));
    }
    let value = match name {
        "GetAbilityPoints" => points(&state, snapshot, id, known, player),
        "GetStashValue" => stash(&state, id),
        "GetAttackProjectileSpeed" => {
            if state.askable(id) {
                unit_data::base_definition(&state, id).map(|def| def.projectile_speed.unwrap_or(0))
            } else {
                Some(-1)
            }
        }
        _ => unreachable!(),
    };
    let value = value.map_or(Value::Nil, |value| Value::Number(f64::from(value)));
    vm.results(&[value])
}

/// The reference sums a teammate bot's stash and answers `-1` (with a logged error) for anyone
/// else. A stash the seat was never told has no value: that is nil, not `-1` or zero.
fn stash(state: &State, id: bota_proto::EntityId) -> Option<i32> {
    let Some(player) = state.teammate_bot(id) else {
        state.decline("GetStashValue_not_a_bot_teammate");
        return Some(-1);
    };
    let value = bota_client_core::stash_value(player.stash.as_deref());
    if value.is_none() {
        state.decline("GetStashValue_stash_not_received");
    }
    value
}

fn attack_target(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(8 + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
    if !state.askable(id) {
        state.decline("GetAttackTarget_target_not_seen");
    }
    // A body out of view has no current aggro; the server tells a seat only the target it carries.
    let target = state.visible_unit(id).and_then(|known| known.attack_target);
    drop(state);
    let value = context.unit_value(vm, target)?;
    vm.results(&[value])
}
fn extrapolated(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let delay = vector::number(vm, args, 1)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    let position = state.visible_unit(id).and_then(|known| {
        bota_client_core::project_observed_position(known.unit.pos, known.velocity, delay)
    });
    let value = match position {
        Some(position) => context.vectors.location(vm, position)?,
        None => Value::Nil,
    };
    vm.results(&[value])
}

/// The reference logs and answers an empty table unless the receiver is seen (`declined[0]`
/// otherwise) and a bot-controlled hero (`declined[1]` otherwise).
fn creeps(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    kind: bota_client_core::NearbyCreeps,
) -> Result<usize, LuaError> {
    let (enemies, declined) = match kind {
        bota_client_core::NearbyCreeps::Lane => (
            boolean(vm, args, 2)?,
            [
                "GetNearbyLaneCreeps_not_seen",
                "GetNearbyLaneCreeps_not_a_bot",
            ],
        ),
        bota_client_core::NearbyCreeps::Neutral => (
            false,
            [
                "GetNearbyNeutralCreeps_not_seen",
                "GetNearbyNeutralCreeps_not_a_bot",
            ],
        ),
    };
    let id = context.receiver(vm, args)?;
    let radius = clamped_radius_fixed(vm, args, 1)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    let n = snapshot.units.len() as u64;
    vm.charge_fuel(16 + snapshot.players.len() as u64 + n * (1 + u64::from(n.max(1).ilog2())) / 2)?;
    let bot = state.teammate_bot(id).is_some();
    let actor = state.known_unit(id);
    let refusal = match actor {
        Some(_) if !state.askable(id) => Some(declined[0]),
        None => Some(declined[0]),
        Some(_) if !bot => Some(declined[1]),
        Some(_) => None,
    };
    let (Some(actor), None) = (actor, refusal) else {
        state.decline(refusal.expect("a refusal when there is no actor"));
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    };
    let ids = bota_client_core::nearby_creeps(
        &actor.unit,
        snapshot
            .units
            .iter()
            .filter(|known| known.visible)
            .map(|known| &known.unit),
        radius,
        kind,
        enemies,
    );
    push_unit_handles(vm, &mut state, ids)
}

fn secret_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    vm.charge_fuel(
        snapshot
            .map
            .secret_shops
            .iter()
            .map(|shop| shop.corners.len() as u64)
            .sum(),
    )?;
    let distance = if let Some(known) = state.visible_unit(id) {
        bota_core::distance_from_secret_shop(snapshot.map, known.unit.pos, known.unit.bound)
    } else if let Some((player, pos)) = state.dead_ally_pos(id) {
        vm.charge_fuel(snapshot.players.len() as u64)?;
        let bound = player
            .statistics
            .map_or(bota_proto::Fixed::ZERO, |stats| stats.bound);
        bota_core::distance_from_secret_shop(snapshot.map, pos, bound)
    } else {
        None
    };
    vm.results(&[distance.map_or(Value::Nil, |value| Value::Number(f64::from(value)))])
}

fn incoming_damage(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let amount =
        vector::number(vm, args, 1)?.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    let damage_type = super::globals::exact_integer(vm, args, 2)?;
    let kind = match damage_type {
        0 | 7 | 8 => None,
        1 => Some(bota_proto::DamageKind::Physical),
        2 => Some(bota_proto::DamageKind::Magical),
        4 => Some(bota_proto::DamageKind::Pure),
        _ => return Err(vm.arg_error(args, 2, "physical, magical or pure damage type expected")),
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
    let body = state.known_unit(id).filter(|_| state.askable(id));
    let value = match body {
        Some(known) => match kind {
            Some(kind) => bota_client_core::observed_incoming_damage(&known.unit, amount, kind)
                .ok_or_else(|| vm.error("received damage statistics exceed projection range"))?,
            None if damage_type == 0 => 0,
            None => amount.max(0),
        },
        None => {
            state.decline("GetActualIncomingDamage_target_not_seen");
            -1
        }
    };
    vm.results(&[Value::Number(f64::from(value))])
}

fn variance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        16 + snapshot.units.len() as u64
            + snapshot.players.len() as u64
            + snapshot.talents.len() as u64
            + 64,
    )?;
    if !state.tracked(id) {
        if state.workshop_layout {
            return vm.results(&[Value::Number(-1.0)]);
        }
        return Err(vm.error("unit is no longer known"));
    }
    let value = if state.askable(id) {
        unit_data::base_definition(&state, id)
            .map(bota_core::base_damage_variance)
            .map_or(Value::Number(-1.0), |value| Value::Number(fixed_f64(value)))
    } else {
        Value::Number(-1.0)
    };
    vm.results(&[value])
}

fn points(
    state: &State,
    snapshot: &crate::state::Snapshot,
    id: bota_proto::EntityId,
    known: Option<&crate::state::KnownUnit>,
    player: Option<&crate::state::Player>,
) -> Option<i32> {
    if known.is_some_and(|known| known.unit.team != state.team)
        || player.is_some_and(|player| player.team != state.team)
    {
        return Some(-1);
    }
    let Some(player) = player else {
        return Some(0);
    };
    let talent = snapshot
        .talents
        .iter()
        .find(|talent| talent.slot == player.slot);
    // A retained body that is out of view (a dead hero's) is frozen; the player record is live.
    if let Some(known) = known.filter(|known| known.visible) {
        return bota_client_core::ability_points(&known.unit, talent, state.team).map(i32::from);
    }
    state
        .ability_book(id)
        .zip(talent)
        .map(|(abilities, talent)| {
            i32::from(bota_client_core::unspent_points(
                player.level,
                abilities,
                talent.attribute_bonus,
            ))
        })
}
