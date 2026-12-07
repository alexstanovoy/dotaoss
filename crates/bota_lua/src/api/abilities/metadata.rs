//! Catalogue metadata, bitmasks, toggle/phase observations, autocast, and named item slot lookup.

use bota_client_core::{AbilityEvalContext, IssuedOrder};
use bota_core::{Behavior, TargetFlags, TargetTeam, UnitTargets};
use bota_proto::{Attribute, ItemId, ItemSlot, Order};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::Identity;
use crate::{
    BindingError,
    api::{
        context::{ApiContext, register_abilities, register_named_abilities, register_unit},
        globals::{millis_f64, seconds, string},
    },
    state::{Snapshot, State},
};

/// What Dota 7.42a's `GetMaxLevel()` answers for a talent.
const TALENT_MAX_LEVEL: u8 = 4;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_abilities(
        lua,
        context,
        &["GetChannelTime", "IsInAbilityPhase", "GetPowerTreadsStat"],
        read_extra,
    )?;
    register_named_abilities(
        lua,
        context,
        &[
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
        ],
        read_metadata,
    )?;
    register_unit(lua, context, "FindItemSlot", find_item_slot)
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_abilities(lua, context, &[("ToggleAutoCast", toggle_autocast)])?;
    register_named_abilities(
        lua,
        context,
        &[
            "GetAOERadius",
            "GetCooldown",
            "GetDuration",
            "GetHeroLevelRequiredToUpgrade",
            "GetTargetTeam",
            "GetTargetType",
            "GetTargetFlags",
            "IsActivated",
            "IsItem",
        ],
        read_metadata,
    )
}

fn read_extra(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL + unit_lookup + snapshot.players.len() as u64)?;
    let identity = super::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let value = match name {
        "GetChannelTime" => channel(&state, identity),
        "IsInAbilityPhase" => phase(&state, identity),
        "GetPowerTreadsStat" => treads(&state, identity),
        _ => unreachable!(),
    };
    vm.results(&[value])
}

fn channel(state: &State, identity: Identity) -> Value {
    let time = if let Some(id) = identity.ability_id() {
        let level = match identity {
            Identity::Innate { .. } => 1,
            _ => identity
                .active_entry(state)
                .and_then(|a| a.level)
                .unwrap_or(0),
        };
        bota_core::ability_channel_time(id, level)
    } else if let Some(id) = identity.item_id() {
        bota_core::item_channel_time(id)
    } else {
        Some(bota_core::Ms(0))
    };
    time.map_or(Value::Nil, |time| Value::Number(millis_f64(time.0)))
}

fn phase(state: &State, identity: Identity) -> Value {
    if matches!(identity, Identity::GroundItem { .. }) || state.is_dead_hero(identity.owner()) {
        return Value::Boolean(false);
    }
    let phase = state.visible_unit(identity.owner()).and_then(|known| {
        if let Some(id) = identity.ability_id() {
            Some(bota_client_core::spell_in_cast_point(&known.unit, id))
        } else if matches!(identity, Identity::Item { .. }) {
            bota_client_core::item_in_cast_point(&known.unit)
        } else {
            Some(false)
        }
    });
    phase.map_or(Value::Nil, Value::Boolean)
}

fn treads(state: &State, identity: Identity) -> Value {
    let Identity::Item { unit, slot, id } = identity else {
        return Value::Number(-1.0);
    };
    if id != ItemId::POWER_TREADS {
        return Value::Number(-1.0);
    }
    if !state.askable(unit) {
        state.decline("GetPowerTreadsStat_item_not_seen");
        return Value::Number(-1.0);
    }
    let mode = state
        .item(unit, slot)
        .filter(|item| item.id == id)
        .and_then(|item| item.mode);
    let Some(mode) = mode else {
        state.decline("GetPowerTreadsStat_mode_not_received");
        return Value::Nil;
    };
    Value::Number(f64::from(match mode {
        Attribute::Strength => 0,
        Attribute::Intelligence => 1,
        Attribute::Agility => 2,
    }))
}

fn find_item_slot(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    if !matches!(vm.arg(args, 1), Value::String(_)) {
        return Err(vm.arg_error(args, 1, "item name expected"));
    }
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let slots = u64::from(ItemSlot::NEUTRAL.0) + 1;
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(16 + unit_lookup + snapshot.players.len() as u64 + slots)?;
    let unit = state.unit(id);
    let player = state.player(id);
    let observed = unit.is_some()
        || player.is_some_and(|player| {
            player.team == state.team && (player.kit.is_some() || player.stash.is_some())
        });
    if !observed {
        if state.workshop_layout {
            return vm.results(&[Value::Number(-1.0)]);
        }
        return Err(vm.error("unit inventory is not observed"));
    }
    let key = string(vm, args, 1)?;
    let found = (0..=ItemSlot::NEUTRAL.0).find(|&slot| {
        State::item_on(player, unit, ItemSlot(slot))
            .and_then(|item| bota_core::item_def(item.id))
            .is_some_and(|definition| definition.key.as_bytes() == key)
    });
    vm.results(&[Value::Number(found.map_or(-1.0, f64::from))])
}

fn toggle_autocast(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let scans = state
        .snapshot
        .as_ref()
        .map_or(0, |snapshot| snapshot.units.len() + snapshot.players.len());
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL + scans as u64)?;
    let Some(identity) = super::resolve_owned_handle(
        &state,
        vm,
        vm.arg(args, 0),
        |vm| vm.arg_error(args, 0, "ability handle expected"),
        |id| !matches!(id, Identity::GroundItem { .. }) && Some(id.owner()) == state.own_id(),
        "action requires the active bot",
    )?
    else {
        return Ok(0);
    };
    if let Some(slot) = identity.active_slot(&state)
        && let Some(ability) = identity.active_entry(&state)
        && ability.level.is_some_and(|level| level > 0)
        && bota_core::ability_def(ability.id).is_some_and(|def| def.alt_cast())
    {
        state.order(vm, IssuedOrder::hero(Order::ToggleAuto { slot }))?;
    }
    Ok(0)
}

fn read_metadata(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        64 + crate::state::HANDLE_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64,
    )?;
    let identity = super::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let seen = matches!(identity, Identity::GroundItem { .. }) || state.askable(identity.owner());
    let Some(view) = seen.then(|| super::view(&state, identity)).flatten() else {
        let is_boolean = matches!(
            name,
            "GetToggleState"
                | "IsToggle"
                | "IsPassive"
                | "IsHidden"
                | "GetAutoCastState"
                | "IsChanneling"
                | "IsActivated"
                | "IsItem"
        );
        return vm.results(&[if is_boolean {
            Value::Boolean(false)
        } else {
            Value::Number(0.0)
        }]);
    };
    let active = identity.active_entry(&state);
    let targeting = identity
        .ability_id()
        .and_then(bota_core::ability_def)
        .map(|def| {
            super::owner_context(&state, identity.owner())
                .targeting(def, active.is_some_and(|slot| slot.on))
        });
    let scripted = if state.workshop_layout {
        scripted_row(&state, identity)
    } else {
        None
    };
    let raw_level = view.level;
    let clamped_level = raw_level.max(1);
    let metadata_level = if active.is_some() {
        raw_level
    } else {
        clamped_level
    };
    let behavior_bits = behavior(
        identity,
        targeting.as_ref(),
        scripted,
        active,
        state.workshop_layout,
    );
    let value = match name {
        "GetSpecialValueFloat" => Value::Number(millis_f64(super::special(
            identity,
            metadata_level,
            string(vm, args, 1)?,
            &super::owner_context(&state, identity.owner()),
        ))),
        "GetDamageType" => Value::Number(damage_type(identity)),
        "GetToggleState" => Value::Boolean(active.is_some_and(|ability| ability.on)),
        "IsToggle" => Value::Boolean(behavior_bits & 512 != 0),
        "GetAutoCastState" => Value::Boolean(active.is_some_and(|ability| {
            ability.on && bota_core::ability_def(ability.id).is_some_and(|def| def.alt_cast())
        })),
        "GetMaxLevel" => Value::Number(f64::from(match identity {
            // Dota 7.42a (run probe5): the Attribute Bonus has seven levels.
            Identity::AttributeBonus { .. } => bota_core::rules::ATTRIBUTE_BONUS_MAX_LEVEL,
            // Dota 7.42a (run probe8): every talent answers 4 although its one point levels it once.
            Identity::Talent { .. } => TALENT_MAX_LEVEL,
            // Dota 7.42a (round-6 127-hero sweep): Night Stalker's innate answers MaxLevel == 0.
            _ if state.workshop_layout
                && identity.ability_id() == Some(bota_proto::AbilityId::HUNTER_IN_THE_NIGHT) =>
            {
                0
            }
            // Dota 7.42a (round-5 run probes 8 and 14, twenty heroes): every other ability answers the MaxLevel its script gives it
            // (4 where it gives none), whether or not the hero has learned it or the host keeps it in its book.
            _ if state.workshop_layout => scripted.map_or_else(
                || active.map_or(1, |ability| ability.max_level),
                |row| row.max_level,
            ),
            _ => active.map_or(1, |ability| ability.max_level),
        })),
        "IsPassive" => Value::Boolean(if state.workshop_layout {
            behavior_bits & 2 != 0
        } else {
            active.map_or_else(|| behavior_bits & 2 != 0, |ability| ability.passive)
        }),
        "IsHidden" => Value::Boolean(view.hidden),
        "IsChanneling" => Value::Boolean(is_channeling(&state, identity)),
        "GetCastPoint" => Value::Number(cast_point(identity, metadata_level)),
        // Dota 7.42a: GetBehavior() matches the script flags (including static HIDDEN on grants
        // and Attribute Bonus) plus live Scepter/Shard passive-to-active flips, never mutating
        // bit 0 dynamically from IsHidden().
        "GetBehavior" => Value::Number(f64::from(behavior_bits)),
        "GetAOERadius" => Value::Number(f64::from(aoe_radius(&state, identity, clamped_level))),
        "GetCooldown" => Value::Number(cooldown_seconds(identity, clamped_level)),
        "GetDuration" => Value::Number(duration_seconds(identity, clamped_level)),
        "GetHeroLevelRequiredToUpgrade" => Value::Number(f64::from(required_hero_level(
            &state, snapshot, identity, raw_level, scripted,
        ))),
        "GetTargetTeam" => Value::Number(f64::from(target_team(
            targeting.as_ref().and_then(|def| def.target_team),
        ))),
        "GetTargetType" => Value::Number(f64::from(target_type(
            targeting
                .as_ref()
                .map_or(UnitTargets::NONE, |def| def.target_types),
        ))),
        "GetTargetFlags" => Value::Number(f64::from(target_flags(
            targeting
                .as_ref()
                .map_or(TargetFlags::NONE, |def| def.target_flags),
        ))),
        "IsActivated" => Value::Boolean(is_activated(&state, identity, active)),
        "IsItem" => Value::Boolean(identity.item_id().is_some()),
        _ => unreachable!(),
    };
    vm.results(&[value])
}

fn is_channeling(state: &State, identity: Identity) -> bool {
    identity.ability_id().is_some_and(|id| {
        state.unit(identity.owner()).is_some_and(|unit| {
            unit.statuses.bits & bota_proto::StatusFlags::CHANNELLING != 0
                && unit.channel.is_some_and(|channel| channel.ability == id)
        })
    })
}

fn damage_type(identity: Identity) -> f64 {
    let damage = identity
        .ability_id()
        .and_then(bota_core::ability_def)
        .and_then(|def| {
            def.damage
                .or_else(|| bota_core::ability_data(def.key).and_then(|data| data.damage))
        });
    match damage {
        Some(bota_proto::DamageKind::Physical) => 1.0,
        Some(bota_proto::DamageKind::Magical) => 2.0,
        Some(bota_proto::DamageKind::Pure) => 4.0,
        _ => 0.0,
    }
}

fn cast_point(identity: Identity, level: u8) -> f64 {
    let milliseconds = if let Some(id) = identity.ability_id() {
        bota_core::ability_def(id).map_or(0, |def| {
            bota_core::ability_data(def.key)
                .and_then(|data| {
                    data.cast_point
                        .get(usize::from(level.saturating_sub(1)))
                        .or(data.cast_point.last())
                })
                .map_or(def.point, |time| time.0)
        })
    } else if let Some(id) = identity.item_id() {
        bota_core::item_def(id).map_or(0, |def| def.point)
    } else {
        0
    };
    millis_f64(milliseconds)
}

/// The script's row of an ability or placeholder, for what bota's own definition does not carry.
fn scripted_row(state: &State, identity: Identity) -> Option<&'static bota_core::AbilityData> {
    match identity {
        Identity::Placeholder { unit, at } => super::placeholder_row(state, unit, at),
        _ => identity
            .ability_id()
            .and_then(bota_core::ability_def)
            .and_then(|def| bota_core::ability_data(def.key)),
    }
}

fn behavior(
    identity: Identity,
    def: Option<&bota_core::AbilityDef>,
    scripted: Option<&bota_core::AbilityData>,
    active: Option<&bota_proto::AbilityView>,
    workshop: bool,
) -> u32 {
    if workshop {
        return workshop_behavior(identity, def, scripted, active);
    }
    if let Some(def) = def {
        let point_anchor = def.behavior.has(Behavior::VECTOR_TARGETING) && !def.unit_targeted();
        workshop_bits(def.behavior.and(Behavior::POINT.when(point_anchor)))
    } else if let Some(id) = identity.item_id() {
        item_behavior(id)
    } else {
        2
    }
}

fn item_behavior(id: ItemId) -> u32 {
    bota_core::item_def(id).map_or(0, |def| {
        let aim = def.aim.map_or(Behavior::PASSIVE, Behavior::from_aim);
        256 | workshop_bits(def.behavior.and(aim))
    })
}

/// Workshop `GetBehavior()` bitmask matching Dota 7.42a (build 6997): driven from Dota script
/// `AbilityData.behavior`, preserving `HIDDEN` on `special_bonus_attributes` and Shard/Scepter
/// grants, plus runtime behavior overrides and live Scepter/Shard passive-to-active flips.
fn workshop_behavior(
    identity: Identity,
    def: Option<&bota_core::AbilityDef>,
    scripted: Option<&bota_core::AbilityData>,
    active: Option<&bota_proto::AbilityView>,
) -> u32 {
    use bota_proto::AbilityId;
    match identity {
        Identity::AttributeBonus { .. } => return 3,
        Identity::Talent { .. } => return 2,
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            return item_behavior(id);
        }
        _ => {}
    }
    let mut flags = if let Some(row) = scripted {
        let mut raw = row.behavior;
        if row.granted_by_scepter || row.granted_by_shard {
            raw = raw.and(Behavior::HIDDEN);
        }
        raw
    } else if let Some(def) = def {
        let point_anchor = def.behavior.has(Behavior::VECTOR_TARGETING) && !def.unit_targeted();
        def.behavior.and(Behavior::POINT.when(point_anchor))
    } else {
        Behavior::PASSIVE
    };
    if let Some(id) = identity.ability_id() {
        flags = match id {
            AbilityId::MIDNIGHT_FEAST | AbilityId::FORCE_OF_NATURE => Behavior::UNIT_TARGET,
            AbilityId::STROKE_OF_FATE | AbilityId::CALL_DOWN => {
                flags.and(Behavior::VECTOR_TARGETING)
            }
            AbilityId::LIFE_DRAIN => flags.and(Behavior::DONT_CANCEL_CHANNEL),
            AbilityId::TRICKS_OF_THE_TRADE => flags.and(Behavior::ROOT_DISABLES),
            _ => flags,
        };
        if flags.has(Behavior::PASSIVE)
            && bota_core::ability_passive(id, bota_proto::HeroUpgrades::default())
            && active.is_some_and(|ability| !ability.passive)
        {
            flags = if id == AbilityId::BRISTLEBACK {
                Behavior::POINT
                    .and(Behavior::IMMEDIATE)
                    .and(Behavior::DONT_CANCEL_MOVEMENT)
            } else if let Some(def) = def {
                def.behavior.without(Behavior::PASSIVE)
            } else {
                flags.without(Behavior::PASSIVE)
            };
        }
    }
    workshop_bits(flags)
}

fn map_bits<F: Copy>(pairs: &[(F, u32)], has: impl Fn(F) -> bool) -> u32 {
    pairs
        .iter()
        .filter(|&&(flag, _)| has(flag))
        .fold(0, |mask, &(_, bit)| mask | bit)
}

fn workshop_bits(flags: Behavior) -> u32 {
    map_bits(
        &[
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
        ],
        |flag| flags.has(flag),
    )
}

/// Dota 7.42a `IsActivated()` (round-6 127-hero sweep & dynamic probes): independent of
/// `IsHidden()`; defaults to `true` for 1,930/1,940 slots (including hidden grants, innates,
/// placeholders, and Attribute Bonus) and is `false` only for the ten trigger-gated abilities
/// while their trigger state is inactive.
fn is_activated(
    state: &State,
    identity: Identity,
    active: Option<&bota_proto::AbilityView>,
) -> bool {
    use bota_proto::{AbilityId, EffectId};
    let Some(id) = identity.ability_id() else {
        return true;
    };
    let has_effect = |effect| {
        state
            .unit(identity.owner())
            .is_some_and(|unit| unit.effects.iter().any(|e| e.id == effect))
    };
    match id {
        AbilityId::ARMAGEDDON | AbilityId::ZEALOT | AbilityId::ETHEREAL_JAUNT => {
            active.is_some_and(|ability| ability.enabled == Some(true))
        }
        AbilityId::SUN_RAY_TOGGLE_MOVE => active
            .and_then(|ability| ability.enabled)
            .unwrap_or_else(|| has_effect(EffectId::SUN_RAY)),
        AbilityId::THROUGH_THE_REALM => has_effect(EffectId::NOTHL_PROJECTION_SOUL),
        AbilityId::PRIMAL_SPRING => has_effect(EffectId::TREE_DANCE_PERCH),
        AbilityId::PRIMAL_SPRING_EARLY | AbilityId::TRANSFIGURATION => {
            active.is_some_and(|ability| ability.enabled.unwrap_or(true))
        }
        AbilityId::SPIT_CREEP => has_effect(EffectId::SNAPFIRE_GOBBLE_UP_BELLY),
        AbilityId::GOBBLE_UP => !has_effect(EffectId::SNAPFIRE_GOBBLE_UP_BELLY),
        AbilityId::LAUNCH_SNOWBALL => active.is_some_and(|ability| ability.enabled == Some(true)),
        _ => true,
    }
}

fn required_hero_level(
    state: &State,
    snapshot: &Snapshot,
    identity: Identity,
    raw_level: u8,
    scripted: Option<&'static bota_core::AbilityData>,
) -> i32 {
    match identity {
        Identity::Ability { unit, id, .. }
        | Identity::SubAbility { unit, id }
        | Identity::Innate { unit, id } => {
            if state.workshop_layout {
                let Some(def) = bota_core::ability_def(id) else {
                    return i32::MAX;
                };
                let max_level = if id == bota_proto::AbilityId::HUNTER_IN_THE_NIGHT {
                    0
                } else {
                    scripted.map_or(def.max_level, |row| row.max_level)
                };
                return super::ability_required_hero_level(id, def, scripted, raw_level, max_level);
            }
            if matches!(identity, Identity::Innate { .. }) {
                return i32::MAX;
            }
            let group = bota_core::learn_group(id);
            let Some(def) = bota_core::ability_def(group) else {
                return i32::MAX;
            };
            let current = state
                .ability_book(unit)
                .and_then(|book| book.iter().find(|entry| entry.id == group))
                .and_then(|entry| entry.level)
                .unwrap_or(raw_level);
            if current >= def.max_level {
                i32::MAX
            } else {
                let floor = bota_core::level_floor(def, current);
                if floor == u8::MAX {
                    i32::MAX
                } else {
                    i32::from(floor)
                }
            }
        }
        Identity::Talent { unit, slot } => {
            let learned = state
                .player(unit)
                .and_then(|player| snapshot.talents.iter().find(|row| row.slot == player.slot))
                .map_or_else(bota_proto::Talents::default, |row| row.learned);
            let floor = bota_core::talent_floor(slot, learned);
            if floor == u8::MAX {
                i32::MAX
            } else {
                i32::from(floor)
            }
        }
        Identity::AttributeBonus { unit } => {
            let level = state
                .player(unit)
                .and_then(|player| snapshot.talents.iter().find(|row| row.slot == player.slot))
                .map_or(0, |row| row.attribute_bonus);
            if level >= bota_core::rules::ATTRIBUTE_BONUS_MAX_LEVEL {
                i32::MAX
            } else {
                i32::from(bota_core::attribute_bonus_floor(level))
            }
        }
        Identity::Placeholder { .. } | Identity::Item { .. } | Identity::GroundItem { .. } => {
            i32::MAX
        }
    }
}

fn aoe_radius(state: &State, identity: Identity, level: u8) -> i32 {
    let context = super::owner_context(state, identity.owner());
    if let Some(id) = identity.ability_id() {
        return bota_client_core::ability_area_radius(id, level, &context);
    }
    for key in [&b"radius"[..], b"area_of_effect", b"aoe_radius"] {
        let value = super::special(identity, level, key, &context) / 1000;
        if value > 0 {
            return value;
        }
    }
    0
}

fn cooldown_seconds(identity: Identity, level: u8) -> f64 {
    let ticks = if let Some(id) = identity.ability_id() {
        bota_core::ability_cooldown(id, level)
    } else if let Some(id) = identity.item_id() {
        bota_core::item_def(id).map_or(0, |def| def.cooldown)
    } else {
        0
    };
    seconds(ticks)
}

fn duration_seconds(identity: Identity, level: u8) -> f64 {
    for key in [
        &b"duration"[..],
        b"AbilityDuration",
        b"stun_duration",
        b"buff_duration",
        b"debuff_duration",
        b"slow_duration",
    ] {
        let raw = super::special(identity, level, key, &AbilityEvalContext::default());
        if raw > 0 {
            return millis_f64(raw);
        }
    }
    0.0
}

fn target_team(team: Option<TargetTeam>) -> u32 {
    match team {
        Some(TargetTeam::Friendly) => 1,
        Some(TargetTeam::Enemy) => 2,
        Some(TargetTeam::Both | TargetTeam::Custom) => 3,
        None => 0,
    }
}

fn target_type(flags: UnitTargets) -> u32 {
    map_bits(
        &[
            (UnitTargets::HERO, 1),
            (UnitTargets::CREEP, 2),
            (UnitTargets::BUILDING, 4),
            (UnitTargets::COURIER, 16),
            (UnitTargets::OTHER, 32),
            (UnitTargets::TREE, 64),
        ],
        |flag| flags.has(flag),
    )
}

fn target_flags(flags: TargetFlags) -> u32 {
    map_bits(
        &[
            (TargetFlags::DEAD, 8),
            (TargetFlags::MAGIC_IMMUNE_ENEMIES, 16),
            (TargetFlags::NOT_MAGIC_IMMUNE_ALLIES, 32),
            (TargetFlags::INVULNERABLE, 64),
            (TargetFlags::FOW_VISIBLE, 128),
            (TargetFlags::NO_INVIS, 256),
            (TargetFlags::NOT_ANCIENTS, 512),
            (TargetFlags::NOT_SUMMONED, 4096),
            (TargetFlags::NOT_ILLUSIONS, 8192),
            (TargetFlags::NOT_ATTACK_IMMUNE, 16384),
            (TargetFlags::CHECK_DISABLE_HELP, 65536),
            (TargetFlags::NOT_CREEP_HERO, 131072),
            (TargetFlags::OUT_OF_WORLD, 262144),
        ],
        |flag| flags.has(flag),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{AbilityId, AbilitySlot, EntityId};

    #[test]
    fn workshop_behavior_keeps_point_anchor_for_vector_casts() {
        let id = AbilityId::GALE_FORCE;
        let def = bota_core::ability_def(id).unwrap();
        let identity = Identity::Ability {
            unit: EntityId {
                idx: 1,
                generation: 1,
            },
            slot: AbilitySlot(0),
            id,
        };

        let anchors = Behavior::POINT.and(Behavior::VECTOR_TARGETING);
        let expected = workshop_bits(anchors);
        assert_eq!(
            behavior(identity, Some(def), None, None, false) & expected,
            expected
        );
    }
}
