//! Catalogue metadata and current ability toggle observations.
use super::{
    abilities::{self, Identity},
    context::ApiContext,
    *,
};
use bota_core::Behavior;
use bota_proto::Aim;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let methods = context
        .state
        .borrow()
        .ability_methods
        .expect("ability methods");
    for name in [
        "GetCastPoint",
        "GetBehavior",
        "GetToggleState",
        "IsToggle",
        "GetMaxLevel",
        "IsPassive",
        "IsHidden",
        "GetAutoCastState",
        "IsChanneling",
        "GetSpecialValueFloat",
        "GetDamageType",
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

fn read(context: &ApiContext, vm: &mut Vm, args: Args, name: &str) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(
        64 + crate::state::HANDLE_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64,
    )?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let seen = match identity {
        Identity::GroundItem { .. } => true,
        _ => state.askable(identity.owner()),
    };
    if !abilities::valid(&state, identity) || !seen {
        return vm.results(&[
            if matches!(
                name,
                "GetCastPoint"
                    | "GetBehavior"
                    | "GetMaxLevel"
                    | "GetSpecialValueFloat"
                    | "GetDamageType"
            ) {
                Value::Number(0.0)
            } else {
                Value::Boolean(false)
            },
        ]);
    }
    let active = active_entry(&state, identity);
    let level = active.map_or_else(
        || abilities::view(&state, identity).map_or(1, |view| view.level.max(1)),
        |ability| ability.level,
    );
    let value = read_value(&state, vm, args, name, identity, active, level)?;
    vm.results(&[value])
}

fn active_entry(state: &State, identity: Identity) -> Option<&bota_proto::AbilityView> {
    match identity {
        Identity::Ability { unit, slot, id } => state.ability_book(unit).and_then(|book| {
            book.get(usize::from(slot.0))
                .filter(|entry| entry.id == id)
                .or_else(|| book.iter().find(|entry| entry.id == id))
        }),
        Identity::SubAbility { unit, id } => state
            .ability_book(unit)
            .and_then(|book| book.iter().find(|entry| entry.id == id)),
        _ => None,
    }
}

fn read_value(
    state: &State,
    vm: &mut Vm,
    args: Args,
    name: &str,
    identity: Identity,
    active: Option<&bota_proto::AbilityView>,
    level: u8,
) -> Result<Value, LuaError> {
    let active_linked_sub = active.is_some()
        && matches!(
            identity,
            Identity::Ability { id, .. } | Identity::SubAbility { id, .. }
                if bota_core::is_linked_sub_ability(id)
                    && bota_core::ability_def(id).is_some_and(|def| !def.hidden)
        );
    Ok(match name {
        "GetSpecialValueFloat" => Value::Number(decimal(abilities::special(
            identity,
            level,
            super::globals::string(vm, args, 1)?,
            &abilities::owner_context(state, identity.owner()),
        ))),
        "GetDamageType" => Value::Number(damage_type(identity)),
        "GetToggleState" => Value::Boolean(active.is_some_and(|ability| ability.on)),
        "IsToggle" => Value::Boolean(behavior(identity) & 512 != 0),
        "GetAutoCastState" => Value::Boolean(active.is_some_and(|ability| {
            ability.on && bota_core::ability_def(ability.id).is_some_and(|def| def.alt_cast)
        })),
        "GetMaxLevel" => Value::Number(f64::from(active.map_or(1, |ability| ability.max_level))),
        "IsPassive" => Value::Boolean(
            active.map_or_else(|| behavior(identity) & 2 != 0, |ability| ability.passive),
        ),
        "IsHidden" => Value::Boolean(
            abilities::view(state, identity).is_some_and(|view| view.hidden)
                || (!active_linked_sub && behavior(identity) & 1 != 0),
        ),
        "IsChanneling" => Value::Boolean(is_channeling(state, identity)),
        "GetCastPoint" => Value::Number(cast_point(identity, level)),
        "GetBehavior" => {
            let mut bits = behavior(identity);
            if active_linked_sub {
                bits &= !1;
            }
            Value::Number(f64::from(bits))
        }
        _ => unreachable!(),
    })
}

fn is_channeling(state: &State, identity: Identity) -> bool {
    state.unit(identity.owner()).is_some_and(|unit| {
        unit.statuses.bits & bota_proto::StatusFlags::CHANNELLING != 0
            && match identity {
                Identity::Ability { id, .. }
                | Identity::SubAbility { id, .. }
                | Identity::Innate { id, .. } => {
                    unit.channel.is_some_and(|channel| channel.ability == id)
                }
                _ => false,
            }
    })
}

#[expect(
    clippy::float_arithmetic,
    reason = "catalogue decimals are stored in thousandths"
)]
fn decimal(value: i32) -> f64 {
    f64::from(value) / 1000.0
}

fn damage_type(identity: Identity) -> f64 {
    let damage = match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_core::ability_def(id).and_then(|def| {
            def.damage
                .or_else(|| bota_core::ability_data(def.key).and_then(|data| data.damage))
        }),
        _ => None,
    };
    match damage {
        Some(bota_proto::DamageKind::Physical) => 1.0,
        Some(bota_proto::DamageKind::Magical) => 2.0,
        Some(bota_proto::DamageKind::Pure) => 4.0,
        _ => 0.0,
    }
}

#[expect(
    clippy::float_arithmetic,
    reason = "catalogue milliseconds are returned as Lua seconds"
)]
fn cast_point(identity: Identity, level: u8) -> f64 {
    let milliseconds = match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_core::ability_def(id).map_or(0, |def| {
            bota_core::ability_data(def.key)
                .and_then(|data| {
                    data.cast_point
                        .get(usize::from(level.saturating_sub(1)))
                        .or(data.cast_point.last())
                })
                .map_or(def.point, |time| time.0)
        }),
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            bota_core::item_def(id).map_or(0, |def| def.point)
        }
        Identity::Talent { .. } => 0,
    };
    f64::from(milliseconds) / 1000.0
}

pub(super) fn behavior(identity: Identity) -> u32 {
    match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => bota_core::ability_def(id).map_or(0, |def| {
            let imported =
                bota_core::ability_data(def.key).map_or(Behavior::NONE, |data| data.behavior);
            let aim = if def.passive {
                Behavior::PASSIVE
            } else {
                aim_flags(def.aim)
            };
            let mut flags = imported.and(aim);
            for (enabled, flag) in [
                (def.toggle, Behavior::TOGGLE),
                (def.immediate, Behavior::IMMEDIATE),
                (def.hidden, Behavior::HIDDEN),
                (def.point_or_unit, Behavior::UNIT_TARGET),
                (def.root_disables, Behavior::ROOT_DISABLES),
            ] {
                if enabled {
                    flags = flags.and(flag);
                }
            }
            workshop_bits(flags)
        }),
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            bota_core::item_def(id).map_or(0, |def| {
                let aim = def.aim.map_or(Behavior::PASSIVE, aim_flags);
                256 | workshop_bits(def.behavior.and(aim))
            })
        }
        Identity::Talent { .. } => 2,
    }
}

fn aim_flags(aim: Aim) -> Behavior {
    match aim {
        Aim::Own => Behavior::NO_TARGET,
        Aim::Point => Behavior::POINT,
        Aim::Unit | Aim::Tree | Aim::Building => Behavior::UNIT_TARGET,
        Aim::Vector => Behavior::POINT.and(Behavior::VECTOR_TARGETING),
    }
}

fn workshop_bits(flags: Behavior) -> u32 {
    [
        (Behavior::HIDDEN, 1),
        (Behavior::PASSIVE, 2),
        (Behavior::NO_TARGET, 4),
        (Behavior::UNIT_TARGET, 8),
        (Behavior::POINT, 16),
        (Behavior::AOE, 32),
        (Behavior::NOT_LEARNABLE, 64),
        (Behavior::CHANNELLED, 128),
        (Behavior::TOGGLE, 512),
        (Behavior::DIRECTIONAL, 1024),
        (Behavior::IMMEDIATE, 2048),
        (Behavior::AUTOCAST, 4096),
        (Behavior::OPTIONAL_UNIT_TARGET, 8192),
        (Behavior::AURA, 65536),
        (Behavior::ATTACK, 131072),
        (Behavior::DONT_RESUME_MOVEMENT, 262144),
        (Behavior::ROOT_DISABLES, 524288),
        (Behavior::UNRESTRICTED, 1048576),
        (Behavior::IGNORE_PSEUDO_QUEUE, 2097152),
        (Behavior::IGNORE_CHANNEL, 4194304),
        (Behavior::DONT_CANCEL_MOVEMENT, 8388608),
        (Behavior::DONT_ALERT_TARGET, 16777216),
        (Behavior::DONT_RESUME_ATTACK, 33554432),
        (Behavior::NORMAL_WHEN_STOLEN, 67108864),
        (Behavior::IGNORE_BACKSWING, 134217728),
        (Behavior::RUNE_TARGET, 268435456),
        (Behavior::DONT_CANCEL_CHANNEL, 536870912),
        (Behavior::VECTOR_TARGETING, 1073741824),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.has(*flag))
    .fold(0, |mask, (_, bit)| mask | bit)
}
