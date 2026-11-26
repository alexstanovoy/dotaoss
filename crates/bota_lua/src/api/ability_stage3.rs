//! Stage 3 Workshop ability and item queries and autocast toggling.

use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_method},
    *,
};
use bota_client_core::{AbilityEvalContext, IssuedOrder};
use bota_core::{TargetFlags, TargetTeam, UnitTargets};
use bota_proto::{AbilityId, AbilitySlot};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let methods = context
        .state
        .borrow()
        .ability_methods
        .expect("ability methods");
    register_method(lua, context, methods, "ToggleAutoCast", toggle_autocast)?;
    for name in [
        "GetAOERadius",
        "GetCooldown",
        "GetDuration",
        "GetHeroLevelRequiredToUpgrade",
        "GetTargetTeam",
        "GetTargetType",
        "GetTargetFlags",
        "IsActivated",
        "IsItem",
    ] {
        let context = context.clone();
        method(
            lua,
            methods,
            name,
            Rc::new(move |vm, args| read(&context, vm, args, name)),
        )?;
    }
    Ok(())
}

fn toggle_autocast(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let scans = state
        .snapshot
        .as_ref()
        .map_or(0, |snapshot| snapshot.units.len() + snapshot.players.len());
    vm.charge_fuel(16 + state.abilities.len() as u64 / 8 + scans as u64)?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability handle expected"))?;
    if !abilities::valid(&state, identity) {
        return Err(vm.error("stale ability handle"));
    }
    if matches!(identity, Identity::GroundItem { .. }) || Some(identity.owner()) != state.own_id() {
        return Err(vm.error("action requires the active bot"));
    }
    let slot = match identity {
        Identity::Ability { unit, slot, id } => state.ability_book(unit).and_then(|book| {
            if book.get(usize::from(slot.0)).is_some_and(|a| a.id == id) {
                Some(slot)
            } else {
                book.iter()
                    .position(|a| a.id == id)
                    .and_then(|pos| u8::try_from(pos).ok())
                    .map(AbilitySlot)
            }
        }),
        Identity::SubAbility { unit, id } => state
            .ability_book(unit)
            .and_then(|book| book.iter().position(|a| a.id == id))
            .and_then(|pos| u8::try_from(pos).ok())
            .map(AbilitySlot),
        _ => None,
    };
    if let Some(slot) = slot {
        state.order(vm, IssuedOrder::hero(Order::ToggleAuto { slot }))?;
    }
    Ok(0)
}

fn read(context: &ApiContext, vm: &mut Vm, args: Args, name: &str) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(
        64 + (state.abilities.len() + snapshot.units.len() + snapshot.players.len()) as u64,
    )?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let is_boolean = matches!(name, "IsActivated" | "IsItem");
    let seen = matches!(identity, Identity::GroundItem { .. }) || state.askable(identity.owner());
    if !abilities::valid(&state, identity) || !seen {
        return vm.results(&[if is_boolean {
            Value::Boolean(false)
        } else {
            Value::Number(0.0)
        }]);
    }
    let view = abilities::view(&state, identity);
    let raw_level = view.as_ref().map_or(0, |view| view.level);
    let level = raw_level.max(1);
    let value = match name {
        "GetAOERadius" => Value::Number(f64::from(aoe_radius(&state, snapshot, identity, level))),
        "GetCooldown" => Value::Number(cooldown_seconds(identity, level)),
        "GetDuration" => Value::Number(duration_seconds(identity, level)),
        "GetHeroLevelRequiredToUpgrade" => Value::Number(f64::from(required_hero_level(
            &state, snapshot, identity, raw_level,
        ))),
        "GetTargetTeam" => Value::Number(f64::from(target_team(identity))),
        "GetTargetType" => Value::Number(f64::from(target_type(identity))),
        "GetTargetFlags" => Value::Number(f64::from(target_flags(identity))),
        "IsActivated" => Value::Boolean(view.is_some_and(|v| !v.hidden)),
        "IsItem" => Value::Boolean(matches!(
            identity,
            Identity::Item { .. } | Identity::GroundItem { .. }
        )),
        _ => unreachable!(),
    };
    vm.results(&[value])
}

fn required_hero_level(
    state: &State,
    snapshot: &crate::state::Snapshot,
    identity: Identity,
    raw_level: u8,
) -> u8 {
    match identity {
        Identity::Ability { unit, id, .. } | Identity::SubAbility { unit, id } => {
            let group = bota_core::learn_group(id);
            let Some(def) = bota_core::ability_def(group) else {
                return 200;
            };
            let current = state
                .ability_book(unit)
                .and_then(|book| book.iter().find(|entry| entry.id == group))
                .map_or(raw_level, |entry| entry.level);
            if current >= def.max_level {
                200
            } else {
                bota_core::level_floor(def, current).min(200)
            }
        }
        Identity::Talent { unit, slot } => {
            let learned = state
                .player(unit)
                .and_then(|player| snapshot.talents.iter().find(|row| row.slot == player.slot))
                .map_or_else(bota_proto::Talents::default, |row| row.learned);
            bota_core::talent_floor(slot, learned)
        }
        Identity::Innate { .. } | Identity::Item { .. } | Identity::GroundItem { .. } => 200,
    }
}

fn ability_id(identity: Identity) -> Option<AbilityId> {
    match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => Some(id),
        Identity::Talent { .. } | Identity::Item { .. } | Identity::GroundItem { .. } => None,
    }
}

fn aoe_radius(
    state: &State,
    snapshot: &crate::state::Snapshot,
    identity: Identity,
    level: u8,
) -> i32 {
    if let Some(id) = ability_id(identity) {
        let mut ctx = state
            .unit(identity.owner())
            .map_or_else(AbilityEvalContext::default, AbilityEvalContext::from_unit);
        if let Some(player) = state
            .player(identity.owner())
            .filter(|player| player.team == state.team)
        {
            ctx.hero_level = player.level;
            ctx.scepter |= player.scepter_active.unwrap_or(false);
            ctx.shard |= player.upgrades.is_some_and(|upgrades| upgrades.shard);
            if let Some(talent) = snapshot.talents.iter().find(|row| row.slot == player.slot) {
                ctx.learned_talents = talent.learned;
            }
        }
        return bota_client_core::ability_area_radius(id, level, &ctx);
    }
    for key in [&b"radius"[..], b"area_of_effect", b"aoe_radius"] {
        let value = abilities::special(identity, level, key) / 1000;
        if value > 0 {
            return value;
        }
    }
    0
}

#[expect(
    clippy::float_arithmetic,
    reason = "catalogue ticks are converted to Lua seconds"
)]
fn cooldown_seconds(identity: Identity, level: u8) -> f64 {
    let ticks = match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_core::ability_cooldown(id, level),
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            bota_core::item_def(id).map_or(0, |def| def.cooldown)
        }
        Identity::Talent { .. } => 0,
    };
    f64::from(ticks) / 30.0
}

#[expect(
    clippy::float_arithmetic,
    reason = "catalogue durations in thousandths are converted to Lua seconds"
)]
fn duration_seconds(identity: Identity, level: u8) -> f64 {
    for key in [
        &b"duration"[..],
        b"AbilityDuration",
        b"stun_duration",
        b"buff_duration",
        b"debuff_duration",
        b"slow_duration",
    ] {
        let raw = abilities::special(identity, level, key);
        if raw > 0 {
            return f64::from(raw) / 1000.0;
        }
    }
    0.0
}

fn target_team(identity: Identity) -> u32 {
    let Some(data) = ability_id(identity)
        .and_then(bota_core::ability_def)
        .and_then(|def| bota_core::ability_data(def.key))
    else {
        return 0;
    };
    match data.target_team {
        Some(TargetTeam::Friendly) => 1,
        Some(TargetTeam::Enemy) => 2,
        Some(TargetTeam::Both | TargetTeam::Custom) => 3,
        None => 0,
    }
}

fn target_type(identity: Identity) -> u32 {
    let Some(data) = ability_id(identity)
        .and_then(bota_core::ability_def)
        .and_then(|def| bota_core::ability_data(def.key))
    else {
        return 0;
    };
    let flags = data.target_types;
    [
        (UnitTargets::HERO, 1),
        (UnitTargets::CREEP, 2),
        (UnitTargets::BUILDING, 4),
        (UnitTargets::COURIER, 16),
        (UnitTargets::OTHER, 32),
        (UnitTargets::TREE, 64),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.has(*flag))
    .fold(0, |mask, (_, bit)| mask | bit)
}

fn target_flags(identity: Identity) -> u32 {
    let Some(data) = ability_id(identity)
        .and_then(bota_core::ability_def)
        .and_then(|def| bota_core::ability_data(def.key))
    else {
        return 0;
    };
    let flags = data.target_flags;
    [
        (TargetFlags::DEAD, 8),
        (TargetFlags::MAGIC_IMMUNE_ENEMIES, 16),
        (TargetFlags::NOT_MAGIC_IMMUNE_ALLIES, 32),
        (TargetFlags::INVULNERABLE, 64),
        (TargetFlags::FOW_VISIBLE, 128),
        (TargetFlags::NO_INVIS, 256),
        (TargetFlags::NOT_ANCIENTS, 512),
        (TargetFlags::NOT_ILLUSIONS, 8192),
        (TargetFlags::NOT_ATTACK_IMMUNE, 16384),
        (TargetFlags::CHECK_DISABLE_HELP, 65536),
        (TargetFlags::NOT_CREEP_HERO, 131072),
        (TargetFlags::OUT_OF_WORLD, 262144),
        (TargetFlags::NOT_SUMMONED, 4096),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.has(*flag))
    .fold(0, |mask, (_, bit)| mask | bit)
}
