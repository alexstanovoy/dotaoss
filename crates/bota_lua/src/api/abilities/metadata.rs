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

fn raw_script_value(key: &str, level: u8, name: &str) -> Option<i32> {
    let idx = usize::from(level.saturating_sub(1));
    bota_core::ability_data(key)?
        .values
        .iter()
        .find(|v| v.name == name)
        .and_then(|v| v.levels.get(idx).or(v.levels.last()))
        .map(|dec| dec.0)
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
        if state.workshop_layout {
            if level == 0 {
                return Value::Number(0.0);
            }
            if let Some(def) = bota_core::ability_def(id) {
                match def.key {
                    "drow_ranger_multishot"
                    | "lich_sinister_gaze"
                    | "naga_siren_reel_in"
                    | "shadow_shaman_shackles"
                    | "tinker_keen_teleport" => return Value::Number(0.0),
                    "pugna_life_drain" => {
                        let raw = raw_script_value(def.key, level, "AbilityDuration").unwrap_or(0);
                        return Value::Number(millis_f64(raw));
                    }
                    "oracle_fortunes_end" | "primal_beast_pulverize" => {
                        let raw = raw_script_value(def.key, level, "channel_time").unwrap_or(0);
                        return Value::Number(millis_f64(raw));
                    }
                    _ => {}
                }
            }
        }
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
    let last_slot = if state.workshop_layout {
        crate::state::NEUTRAL_ENCHANTMENT_SLOT
    } else {
        ItemSlot::NEUTRAL
    };
    let slots = u64::from(last_slot.0) + 1;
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
    let found = (0..=last_slot.0).find(|&slot| {
        State::item_on(player, unit, ItemSlot(slot), state.workshop_layout)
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
    let unlearned_workshop =
        state.workshop_layout && raw_level == 0 && identity.item_id().is_none();
    let behavior_bits = behavior(
        identity,
        targeting.as_ref(),
        scripted,
        active,
        raw_level,
        state.workshop_layout,
    );
    let value = match name {
        "GetSpecialValueFloat" => {
            if unlearned_workshop {
                let _ = string(vm, args, 1)?;
                Value::Number(0.0)
            } else {
                let key = string(vm, args, 1)?;
                let context = super::owner_context(&state, identity.owner());
                let raw = if state.workshop_layout {
                    super::special_exact(identity, metadata_level, key, &context)
                } else {
                    super::special(identity, metadata_level, key, &context)
                };
                Value::Number(millis_f64(raw))
            }
        }
        "GetDamageType" => Value::Number(damage_type(identity)),
        "GetToggleState" => Value::Boolean(if identity.item_id().is_some() {
            item_toggle_state(&state, identity)
        } else {
            active.is_some_and(|ability| ability.on)
        }),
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
        "GetCastPoint" => Value::Number(if unlearned_workshop {
            0.0
        } else {
            cast_point(identity, metadata_level)
        }),
        // Dota 7.42a: GetBehavior() matches the script flags (including static HIDDEN on grants
        // and Attribute Bonus) plus live Scepter/Shard passive-to-active flips, never mutating
        // bit 0 dynamically from IsHidden().
        "GetBehavior" => Value::Number(f64::from(behavior_bits)),
        "GetAOERadius" => Value::Number(f64::from(if state.workshop_layout {
            workshop_aoe_radius(&state, identity, raw_level)
        } else {
            aoe_radius(&state, identity, clamped_level)
        })),
        "GetCooldown" => Value::Number(if state.workshop_layout {
            workshop_cooldown_seconds(&state, identity, raw_level)
        } else {
            cooldown_seconds(identity, clamped_level)
        }),
        "GetDuration" => Value::Number(if state.workshop_layout {
            if unlearned_workshop {
                0.0
            } else {
                workshop_duration_seconds(&state, identity, clamped_level)
            }
        } else {
            duration_seconds(identity, clamped_level)
        }),
        "GetHeroLevelRequiredToUpgrade" => Value::Number(f64::from(required_hero_level(
            &state, snapshot, identity, raw_level, scripted,
        ))),
        "GetTargetTeam" => Value::Number(f64::from(target_team(
            targeting.as_ref().and_then(|def| def.target_team),
        ))),
        "GetTargetType" => Value::Number(f64::from(
            if state.workshop_layout
                && raw_level == 0
                && identity.ability_id() == Some(bota_proto::AbilityId::FORCE_OF_NATURE)
            {
                64
            } else {
                target_type(
                    targeting
                        .as_ref()
                        .map_or(UnitTargets::NONE, |def| def.target_types),
                )
            },
        )),
        "GetTargetFlags" => Value::Number(f64::from(
            if state.workshop_layout
                && identity
                    .ability_id()
                    .and_then(bota_core::ability_def)
                    .is_some_and(|def| {
                        matches!(def.key, "earth_spirit_boulder_smash" | "kez_grappling_claw")
                    })
            {
                0
            } else {
                target_flags(
                    targeting
                        .as_ref()
                        .map_or(TargetFlags::NONE, |def| def.target_flags),
                )
            },
        )),
        "IsActivated" => Value::Boolean(is_activated(&state, identity, active, raw_level)),
        "IsItem" => Value::Boolean(identity.item_id().is_some()),
        _ => unreachable!(),
    };
    vm.results(&[value])
}

fn item_toggle_state(state: &State, identity: Identity) -> bool {
    let Identity::Item { unit, slot, id } = identity else {
        return false;
    };
    let Some(def) = bota_core::item_def(id) else {
        return false;
    };
    let working =
        usize::from(slot.0) < bota_core::rules::INVENTORY_SLOTS || slot == ItemSlot::NEUTRAL;
    if !working {
        return false;
    }
    let Some(item) = state.item(unit, slot).filter(|item| item.id == id) else {
        return false;
    };
    if item.mute_left > 0 {
        return false;
    }
    match def.effect {
        bota_core::UseSpec::UnholyToggle => state.unit(unit).is_some_and(|u| {
            u.effects.iter().any(|e| {
                e.id == bota_proto::EffectId::UNHOLY_STRENGTH
                    && e.inflictor
                        .is_none_or(|inf| inf == bota_proto::Inflictor::Item(id))
            })
        }),
        bota_core::UseSpec::RapierToggle => item.level >= 2,
        bota_core::UseSpec::Dispense => item.dispenser.is_some_and(|ward| !ward.sentry_active),
        _ => false,
    }
}

fn is_channeling(state: &State, identity: Identity) -> bool {
    let Some(unit) = state.unit(identity.owner()) else {
        return false;
    };
    if unit.statuses.bits & bota_proto::StatusFlags::CHANNELLING == 0 {
        return false;
    }
    if let Some(id) = identity.ability_id() {
        unit.channel.is_some_and(|channel| channel.ability == id)
    } else if let Identity::Item { slot, .. } = identity {
        unit.active_item == Some(slot)
    } else {
        false
    }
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
            let idx = usize::from(level.saturating_sub(1));
            bota_core::ability_data(def.key)
                .and_then(|data| {
                    data.cast_point
                        .get(idx)
                        .or(data.cast_point.last())
                        .map(|time| time.0)
                        .filter(|&ms| ms > 0)
                        .or_else(|| {
                            data.values
                                .iter()
                                .find(|v| v.name == "AbilityCastPoint")
                                .and_then(|v| v.levels.get(idx).or(v.levels.last()))
                                .and_then(|dec| u32::try_from(dec.0).ok())
                        })
                })
                .unwrap_or(def.point)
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
    raw_level: u8,
    workshop: bool,
) -> u32 {
    if workshop {
        return workshop_behavior(identity, def, scripted, active, raw_level);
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
        workshop_bits(def.behavior.and(aim))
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
    raw_level: u8,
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
        let key = bota_core::ability_def(id).map_or("", |d| d.key);
        flags = match key {
            "night_stalker_midnight_feast" => Behavior::UNIT_TARGET,
            "furion_force_of_nature" => {
                if raw_level > 0 {
                    Behavior::POINT.and(Behavior::AOE)
                } else {
                    Behavior::UNIT_TARGET
                }
            }
            "grimstroke_dark_artistry"
            | "gyrocopter_call_down"
            | "bane_nightmare"
            | "puck_illusory_orb" => flags.and(Behavior::VECTOR_TARGETING),
            "pugna_life_drain" => flags.and(Behavior::DONT_CANCEL_CHANNEL),
            "riki_tricks_of_the_trade" => flags.and(Behavior::ROOT_DISABLES),
            "storm_spirit_static_remnant" => Behavior::POINT,
            "troll_warlord_battle_trance" => Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
            "tinker_keen_teleport" if raw_level == 0 => {
                flags.and(Behavior::NO_TARGET).and(Behavior::UNIT_TARGET)
            }
            "dragon_knight_dragon_tail" | "warlock_shadow_word" if raw_level > 0 => {
                flags.and(Behavior::AOE)
            }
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
    raw_level: u8,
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
    if bota_core::ability_def(id).is_some_and(|def| def.key == "visage_stone_form_self_cast") {
        if raw_level == 0 {
            return true;
        }
        let owner_slot = state.owner_slot(identity.owner());
        let has_familiar = owner_slot.is_some_and(|slot| {
            state.snapshot.as_ref().is_some_and(|snap| {
                snap.units.iter().any(|known| {
                    known.unit.owner == Some(slot)
                        && known.unit.hp > 0
                        && super::super::unit_names::key(state, known.unit.id)
                            .is_some_and(|name| name.starts_with("npc_dota_visage_familiar"))
                })
            })
        });
        return has_familiar && active.is_some_and(|ability| ability.enabled == Some(true));
    }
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

fn wyrms_wrath_bonus_aoe(
    state: &State,
    owner: bota_proto::EntityId,
    context: &AbilityEvalContext<'_>,
) -> i32 {
    let Some((id, level)) = state.ability_book(owner).and_then(|book| {
        book.iter().find_map(|ab| {
            bota_core::ability_def(ab.id)
                .filter(|def| def.key == "dragon_knight_wyrms_wrath")
                .and_then(|_| ab.level.filter(|&lvl| lvl > 0).map(|lvl| (ab.id, lvl)))
        })
    }) else {
        return 0;
    };
    bota_client_core::ability_exact_value_with(id, level, "bonus_aoe", context)
        .map_or(0, |dec| dec.0 / 1000)
}

fn workshop_aoe_zero(key: &str) -> bool {
    // Dota 7.42a C++ ability classes that do not override GetAOERadius() (127-hero sweep).
    matches!(
        key,
        "abaddon_aphotic_shield"
            | "abyssal_underlord_atrophy_aura"
            | "alchemist_unstable_concoction"
            | "ancient_apparition_ice_blast"
            | "arc_warden_flux"
            | "axe_culling_blade"
            | "bane_nightmare"
            | "batrider_firefly"
            | "beastmaster_inner_beast"
            | "beastmaster_primal_roar"
            | "beastmaster_summon_raptor"
            | "beastmaster_wild_axes"
            | "bounty_hunter_shuriken_toss"
            | "bounty_hunter_track"
            | "broodmother_insatiable_hunger"
            | "centaur_return"
            | "centaur_stampede"
            | "chaos_knight_armageddon"
            | "chen_divine_favor"
            | "clinkz_strafe"
            | "dark_seer_ion_shell"
            | "dark_seer_wall_of_replica"
            | "dark_willow_bedlam"
            | "dark_willow_cursed_crown"
            | "dawnbreaker_fire_wreath"
            | "dazzle_poison_touch"
            | "dazzle_shadow_wave"
            | "death_prophet_carrion_swarm"
            | "death_prophet_witchcraft"
            | "disruptor_thunder_strike"
            | "doom_bringer_lvl_pain"
            | "doom_bringer_scorched_earth"
            | "dragon_knight_breathe_fire"
            | "drow_ranger_wave_of_silence"
            | "earth_spirit_boulder_smash"
            | "earth_spirit_geomagnetic_grip"
            | "earth_spirit_magnetize"
            | "earthshaker_fissure"
            | "elder_titan_ancestral_spirit"
            | "elder_titan_earth_splitter"
            | "elder_titan_echo_stomp"
            | "ember_spirit_activate_fire_remnant"
            | "ember_spirit_fire_remnant"
            | "ember_spirit_flame_guard"
            | "ember_spirit_immolation"
            | "furion_sprout"
            | "grimstroke_ink_creature"
            | "grimstroke_spirit_walk"
            | "hoodwink_acorn_shot"
            | "hoodwink_sharpshooter"
            | "huskar_inner_fire"
            | "invoker_chaos_meteor"
            | "invoker_deafening_blast"
            | "invoker_ice_wall"
            | "invoker_tornado"
            | "jakiro_dual_breath"
            | "jakiro_ice_path"
            | "jakiro_macropyre"
            | "juggernaut_omni_slash"
            | "keeper_of_the_light_illuminate"
            | "kez_ravens_veil"
            | "kunkka_ghostship"
            | "kunkka_tidebringer"
            | "leshrac_lightning_storm"
            | "lich_chain_frost"
            | "lich_frost_shield"
            | "life_stealer_infest"
            | "life_stealer_open_wounds"
            | "lina_dragon_slave"
            | "lion_impale"
            | "luna_lunar_blessing"
            | "luna_lunar_orbit"
            | "luna_moon_glaive"
            | "magnataur_empower"
            | "magnataur_reverse_polarity"
            | "magnataur_shockwave"
            | "marci_grapple"
            | "marci_unleash"
            | "mars_bulwark"
            | "mars_gods_rebuke"
            | "medusa_mystic_snake"
            | "medusa_stone_gaze"
            | "meepo_geomancy"
            | "monkey_king_boundless_strike"
            | "monkey_king_mischief"
            | "morphling_waveform"
            | "muerta_dead_shot"
            | "naga_siren_song_of_the_siren"
            | "nevermore_dark_lord"
            | "nevermore_requiem"
            | "nevermore_shadowraze1"
            | "nevermore_shadowraze2"
            | "nevermore_shadowraze3"
            | "nyx_assassin_impale"
            | "ogre_magi_bloodlust"
            | "ogre_magi_ignite"
            | "oracle_false_promise"
            | "oracle_fortunes_end"
            | "pangolier_gyroshell"
            | "pangolier_swashbuckle"
            | "phoenix_fire_spirits"
            | "phoenix_sun_ray"
            | "phoenix_supernova"
            | "primal_beast_uproar"
            | "pugna_nether_ward"
            | "queenofpain_sonic_wave"
            | "rattletrap_hookshot"
            | "razor_storm_surge"
            | "ringmaster_summon_unicycle"
            | "ringmaster_the_box"
            | "ringmaster_whoopee_cushion"
            | "rubick_curiosity"
            | "rubick_fade_bolt"
            | "rubick_telekinesis"
            | "sandking_burrowstrike"
            | "sandking_caustic_finale"
            | "shadow_demon_shadow_poison"
            | "shadow_shaman_ether_shock"
            | "shredder_timber_chain"
            | "skywrath_mage_arcane_bolt"
            | "skywrath_mage_concussive_shot"
            | "slardar_amplify_damage"
            | "slark_essence_shift"
            | "snapfire_firesnap_cookie"
            | "snapfire_scatterblast"
            | "spectre_spectral_dagger"
            | "spirit_breaker_charge_of_darkness"
            | "storm_spirit_ball_lightning"
            | "storm_spirit_overload"
            | "sven_great_cleave"
            | "techies_reactive_tazer"
            | "templar_assassin_psi_blades"
            | "templar_assassin_psionic_trap"
            | "terrorblade_metamorphosis"
            | "tinker_march_of_the_machines"
            | "tiny_tree_grab"
            | "treant_leech_seed"
            | "treant_natures_grasp"
            | "troll_warlord_battle_trance"
            | "troll_warlord_whirling_axes_ranged"
            | "tusk_ice_shards"
            | "tusk_snowball"
            | "tusk_tag_team"
            | "undying_soul_rip"
            | "undying_tombstone"
            | "vengefulspirit_command_aura"
            | "vengefulspirit_wave_of_terror"
            | "venomancer_noxious_plague"
            | "venomancer_venomous_gale"
            | "visage_grave_chill"
            | "visage_gravekeepers_cloak"
            | "visage_soul_assumption"
            | "visage_summon_familiars"
            | "void_spirit_dissimilate"
            | "warlock_eldritch_summoning"
            | "warlock_fatal_bonds"
            | "weaver_the_swarm"
            | "windrunner_powershot"
            | "winter_wyvern_arctic_burn"
            | "wisp_spirits"
            | "wisp_tether"
            | "witch_doctor_paralyzing_cask"
            | "zuus_arc_lightning"
            | "zuus_heavenly_jump"
            | "zuus_lightning_bolt"
            | "zuus_thundergods_wrath"
    )
}

fn workshop_aoe_radius(state: &State, identity: Identity, raw_level: u8) -> i32 {
    if identity.item_id().is_some() {
        return aoe_radius(state, identity, raw_level.max(1));
    }
    let Some(id) = identity.ability_id() else {
        return 0;
    };
    let Some(def) = bota_core::ability_def(id) else {
        return 0;
    };
    let context = super::owner_context(state, identity.owner());
    let sp = |key: &[u8], lvl: u8| super::special_exact(identity, lvl, key, &context) / 1000;
    let attack_range = state
        .unit(identity.owner())
        .map(|u| u.attack_range.to_int())
        .or_else(|| {
            state
                .hero(identity.owner())
                .and_then(bota_core::hero_def)
                .map(|hero| hero.unit.attack_range)
        })
        .unwrap_or(0);
    match def.key {
        "bristleback_hairball" => return sp(b"radius", raw_level.max(1)),
        "visage_summon_familiars_stone_form" => return sp(b"stun_radius", raw_level.max(1)),
        "muerta_gunslinger" => {
            let bonus = if raw_level > 0 {
                sp(b"target_search_bonus_range", raw_level)
            } else {
                0
            };
            return attack_range + bonus;
        }
        "tidehunter_anchor_smash" => {
            let bonus = if raw_level > 0 {
                sp(b"additional_range", raw_level)
            } else {
                0
            };
            return attack_range + bonus;
        }
        _ => {}
    }
    if raw_level == 0 || workshop_aoe_zero(def.key) {
        return 0;
    }
    match def.key {
        "axe_one_man_army"
        | "gyrocopter_rocket_barrage"
        | "phantom_assassin_blur"
        | "rattletrap_battery_assault"
        | "shredder_chakram"
        | "techies_sticky_bomb"
        | "void_spirit_aether_remnant" => sp(b"radius", raw_level),
        "crystal_maiden_freezing_field" => sp(b"explosion_max_dist", raw_level),
        "dark_willow_bramble_maze" => sp(b"placement_range", raw_level),
        "dawnbreaker_celestial_hammer" | "magnataur_skewer" => sp(b"range", raw_level),
        "dragon_knight_dragon_tail" => {
            sp(b"aoe", raw_level) + wyrms_wrath_bonus_aoe(state, identity.owner(), &context)
        }
        "drow_ranger_multishot" => {
            let mult = sp(b"arrow_range_multiplier", raw_level).max(1);
            attack_range * mult + sp(b"arrow_range_base", raw_level) + sp(b"arrow_width", raw_level)
        }
        "earthshaker_enchant_totem" => bota_client_core::ability_exact_value_with(
            bota_proto::AbilityId::AFTERSHOCK,
            1,
            "aftershock_range",
            &context,
        )
        .map_or(350, |dec| dec.0 / 1000),
        "faceless_void_distortion_field" => sp(b"friendly_hero_distance", raw_level),
        "grimstroke_dark_artistry" => sp(b"start_radius", raw_level),
        "kez_echo_slash" => sp(b"katana_distance", raw_level) + sp(b"katana_radius", raw_level),
        "marci_companion_run" => sp(b"max_jump_distance", raw_level),
        "mars_spear" => sp(b"spear_range", raw_level),
        "mirana_leap" => sp(b"leap_distance", raw_level),
        "muerta_the_calling" => {
            sp(b"dead_zone_distance", raw_level) + 2 * sp(b"hit_radius", raw_level)
        }
        "night_stalker_void" => bota_core::ability_cast_range(id, raw_level),
        "phantom_lancer_doppelwalk" => sp(b"target_aoe", raw_level),
        "phoenix_icarus_dive" => sp(b"dash_length", raw_level),
        "primal_beast_onslaught" | "puck_illusory_orb" => sp(b"max_distance", raw_level),
        "sandking_epicenter" => {
            sp(b"epicenter_radius_base", raw_level)
                + sp(b"epicenter_pulses", raw_level) * sp(b"epicenter_radius_increment", raw_level)
        }
        "slark_pounce" => sp(b"pounce_distance", raw_level),
        "storm_spirit_static_remnant" => sp(b"static_remnant_radius", raw_level),
        "techies_land_mines" => sp(b"placement_radius", raw_level),
        "void_spirit_astral_step" => sp(b"max_travel_distance", raw_level),
        _ => bota_client_core::ability_area_radius(id, raw_level, &context),
    }
}

fn workshop_cooldown_seconds(state: &State, identity: Identity, raw_level: u8) -> f64 {
    if identity.item_id().is_some() {
        return cooldown_seconds(identity, raw_level.max(1));
    }
    let Some(id) = identity.ability_id() else {
        return 0.0;
    };
    let Some(def) = bota_core::ability_def(id) else {
        return 0.0;
    };
    if raw_level == 0 {
        // Bounty Hunter's Shard sub-ability inherits Shadow Walk's learned cooldown in Dota 7.42a.
        if def.key == "bounty_hunter_wind_walk_ally"
            && let Some(ww) = state.ability_book(identity.owner()).and_then(|book| {
                book.iter().find(|ab| {
                    ab.id == bota_proto::AbilityId::SHADOW_WALK
                        && ab.level.is_some_and(|lvl| lvl > 0)
                })
            })
        {
            return seconds(bota_core::ability_cooldown(ww.id, ww.level.unwrap_or(1)));
        }
        return 0.0;
    }
    let context = super::owner_context(state, identity.owner());
    let mut base_ms =
        bota_client_core::ability_exact_value_with(id, raw_level, "AbilityCooldown", &context)
            .filter(|dec| dec.0 > 0)
            .map(|dec| dec.0);
    if def.key == "invoker_invoke" {
        let orbs: i32 = state
            .ability_book(identity.owner())
            .into_iter()
            .flatten()
            .filter(|ab| {
                bota_core::ability_def(ab.id).is_some_and(|d| {
                    matches!(d.key, "invoker_quas" | "invoker_wex" | "invoker_exort")
                })
            })
            .map(|ab| i32::from(ab.level.unwrap_or(0)))
            .sum();
        let ms = base_ms.unwrap_or_else(|| {
            let ticks = bota_core::ability_cooldown(id, raw_level);
            i32::try_from(u64::from(ticks) * 1000 / u64::from(bota_core::rules::TICKS_PER_SECOND))
                .unwrap_or(0)
        });
        base_ms = Some(ms.saturating_sub(300 * orbs).max(0));
    }
    base_ms.map_or_else(|| cooldown_seconds(identity, raw_level), millis_f64)
}

fn workshop_duration_seconds(state: &State, identity: Identity, level: u8) -> f64 {
    let context = super::owner_context(state, identity.owner());
    if let Some(id) = identity.ability_id() {
        return bota_client_core::ability_exact_value_with(id, level, "AbilityDuration", &context)
            .filter(|dec| dec.0 > 0)
            .map_or(0.0, |dec| millis_f64(dec.0));
    }
    duration_seconds(identity, level)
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
        Some(TargetTeam::Both) => 3,
        Some(TargetTeam::Custom) => 4,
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
            (UnitTargets::CUSTOM, 128),
            (UnitTargets::SELF, 256),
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
            behavior(identity, Some(def), None, None, 1, false) & expected,
            expected
        );
    }
}
