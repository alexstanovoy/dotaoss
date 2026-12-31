//! Unit getters, bot state, control/combat predicates, and nearby-unit queries.

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_bot_sdk::{AbilityEvalContext, NearbyCreeps, carried_of};
use dotaoss_core::UnitDef;
use dotaoss_proto::{EffectId, EntityId, ItemView, StatusFlags, UnitKind, UnitView};

use super::{
    context::{
        ApiContext, register_global, register_named_units, register_tagged_units, register_unit,
        register_units,
    },
    geometry,
    globals::{
        boolean, clamped_radius_fixed, distance, exact_integer, fixed_f64, integer,
        optional_boolean, push_unit_handles, seconds,
    },
    team_number, unit_names,
};
use crate::{
    BindingError,
    state::{KnownUnit, Player, Snapshot, State},
    vector,
};

/// Abilities that make their caster invisible, by hand: the catalogue has no such property for
/// abilities, as it has for items ([`dotaoss_core::UseSpec::Invisibility`]).
const INVISIBILITY_ABILITIES: [dotaoss_proto::AbilityId; 16] = {
    use dotaoss_proto::AbilityId as A;
    [
        A::BLUR,
        A::GHOST_WALK,
        A::RAVENS_VEIL,
        A::BURROW,
        A::SILENT_AS_THE_GRAVE,
        A::SHADOW_WALK,
        A::SKELETON_WALK,
        A::SHUKUCHI,
        A::VENDETTA,
        A::MOONLIGHT_SHADOW,
        A::MELD,
        A::SAND_STORM,
        A::CLOAK_AND_DAGGER,
        A::NATURES_GUISE,
        A::LYCAN_WOLF_INVISIBILITY,
        A::SHADOW_DANCE,
    ]
};

/// Dota 7.42a `HasInvisibility` (127-hero sweep + item probes): only these six hero abilities
/// report `true` in Workshop mode (no items and no other hero invisibility spells).
const WORKSHOP_INVISIBILITY_ABILITIES: [dotaoss_proto::AbilityId; 6] = {
    use dotaoss_proto::AbilityId as A;
    [
        A::SHADOW_WALK,
        A::MOONLIGHT_SHADOW,
        A::SAND_STORM,
        A::SHADOW_DANCE,
        A::MELD,
        A::SHUKUCHI,
    ]
};

/// Melee heroes whose Dota 7.42a `npc_heroes.txt` explicitly overrides `ProjectileSpeed` to `0`
/// instead of inheriting `npc_dota_hero_base`'s `900`.
const ZERO_PROJECTILE_SPEED_MELEE_HEROES: &[&str] = &[
    "npc_dota_hero_antimage",
    "npc_dota_hero_beastmaster",
    "npc_dota_hero_earthshaker",
    "npc_dota_hero_juggernaut",
    "npc_dota_hero_largo",
    "npc_dota_hero_marci",
    "npc_dota_hero_pudge",
    "npc_dota_hero_skeleton_king",
    "npc_dota_hero_slardar",
    "npc_dota_hero_slark",
    "npc_dota_hero_sven",
];

/// The main inventory: what a unit can use now, unlike its backpack.
const INVENTORY_SLOTS: usize = 6;

#[derive(Clone, Copy)]
enum WorkshopUnitQuery {
    Difficulty,
    LastAttack,
    NetWorth,
    Hexed,
    Ancient,
}

pub(super) fn base_definition(state: &State, id: EntityId) -> Option<&'static UnitDef> {
    if let Some(hero) = state.hero(id).and_then(dotaoss_core::hero_def) {
        return Some(hero.unit);
    }
    dotaoss_client_sdk::unit_definition(state.snapshot.as_ref()?.map, state.unit(id)?)
}

/// The `ProjectileSpeed` of a unit's script, a summon's or a ward's too; 0 for one that throws
/// nothing, but for the melee heroes whose script gives them the base hero's.
fn attack_projectile_speed(state: &State, id: EntityId) -> i32 {
    let raised = || dotaoss_core::raised_unit_definition(state.unit(id)?.template?);
    if let Some(speed) = base_definition(state, id)
        .or_else(raised)
        .and_then(|definition| definition.projectile_speed)
    {
        return speed;
    }
    match state.hero(id).and_then(dotaoss_core::hero_def) {
        Some(hero)
            if state.workshop_layout && !ZERO_PROJECTILE_SPEED_MELEE_HEROES.contains(&hero.key) =>
        {
            900
        }
        _ => 0,
    }
}

pub(super) fn item_value(vm: &mut Vm, items: &[Option<ItemView>]) -> Result<i32, LuaError> {
    vm.charge_fuel(4 * items.len() as u64)?;
    Ok(items
        .iter()
        .flatten()
        .filter_map(|item| dotaoss_core::item_def(item.id))
        .map(|item| item.cost)
        .fold(0, i32::saturating_add))
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetBot", get_bot)?;
    register_units(
        lua,
        context,
        &[
            ("GetHealth", get_health),
            ("GetLocation", get_location),
            ("GetOrigin", get_location),
            ("GetActualIncomingDamage", incoming_damage),
            ("GetBaseDamageVariance", variance),
            ("GetAttackTarget", attack_target),
            ("GetExtrapolatedLocation", extrapolated),
            ("GetMovementDirectionStability", direction_stability),
            ("GetRawOffensivePower", raw_offensive_power),
        ],
    )?;
    register_named_units(
        lua,
        context,
        &[
            "IsNull",
            "IsAlive",
            "GetMaxHealth",
            "GetUnitName",
            "GetTeam",
            "CanBeSeen",
            "GetLevel",
            "IsInvulnerable",
            "GetStatusFlags",
            "IsMagicImmune",
            "IsChanneling",
            "IsUsingAbility",
            "HasScepter",
        ],
        unit_read,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetGold",
            "GetRespawnTime",
            "GetActiveMode",
            "GetActiveModeDesire",
            "SetTarget",
            "GetTarget",
            "SetNextItemPurchaseValue",
            "GetNextItemPurchaseValue",
            "IsHero",
        ],
        bot_state,
    )?;
    register_named_units(
        lua,
        context,
        &["IsSilenced", "IsRooted", "IsDisarmed"],
        control_state,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetNearbyHeroes",
            "GetNearbyCreeps",
            "GetNearbyTowers",
            "GetNearbyBarracks",
        ],
        nearby_units,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("GetNearbyLaneCreeps", NearbyCreeps::Lane),
            ("GetNearbyNeutralCreeps", NearbyCreeps::Neutral),
        ],
        nearby_creeps,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetAbilityPoints",
            "GetAttackProjectileSpeed",
            "GetStashValue",
            "GetLastHits",
            "GetDenies",
            "GetXPNeededToLevel",
        ],
        sheet_read,
    )?;
    register_named_units(
        lua,
        context,
        &[
            "IsMuted",
            "IsNightmared",
            "IsCourier",
            "IsMinion",
            "HasInvisibility",
            "IsBuilding",
        ],
        compat_predicate,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("GetDifficulty", WorkshopUnitQuery::Difficulty),
            ("GetLastAttackTime", WorkshopUnitQuery::LastAttack),
            ("GetNetWorth", WorkshopUnitQuery::NetWorth),
            ("IsHexed", WorkshopUnitQuery::Hexed),
            ("IsAncientCreep", WorkshopUnitQuery::Ancient),
        ],
        workshop_unit_query,
    )
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_unit(lua, context, "GetNearbyFillers", nearby_fillers)?;
    register_named_units(
        lua,
        context,
        &[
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
        ],
        stage3_unit_read,
    )
}

fn get_bot(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.state.borrow().own_id();
    let value = context.unit_value(vm, id)?;
    vm.results(&[value])
}

fn get_health(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    let health = {
        let state = context.state.borrow();
        if state.is_dead_hero(id) {
            0
        } else {
            state.unit(id).map_or(0, |unit| unit.hp)
        }
    };
    vm.results(&[Value::Number(f64::from(health))])
}

fn get_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    if let Some((pos, height)) = state.base_thinker(id) {
        let value = context
            .vectors
            .location_with_height(vm, pos, fixed_f64(height))?;
        return vm.results(&[value]);
    }
    let position = state.or_stale_unit(vm, state.askable_position(id), vector::origin())?;
    drop(state);
    let value = context.vectors.location(vm, position)?;
    vm.results(&[value])
}

/// A unit's health pool. A dead hero keeps its own, as its seat last knew it, so its health
/// over its pool is zero.
fn max_health(state: &State, id: EntityId, unit: Option<&UnitView>) -> i32 {
    unit.map(|unit| unit.max_hp)
        .or_else(|| state.player(id)?.statistics.map(|known| known.max_hp))
        .unwrap_or(0)
}

fn unit_read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let unit = state.unit(id);
    let dead = state.is_dead_hero(id);
    let value = match name {
        "IsAlive" | "IsInvulnerable" | "CanBeSeen" if state.base_thinker(id).is_some() => {
            Value::Boolean(true)
        }
        "GetTeam" if state.base_thinker(id).is_some() => Value::Number(team_number(state.team)),
        "GetStatusFlags" => state.visible_unit(id).map_or(Value::Nil, |known| {
            Value::Number(f64::from(known.unit.statuses.bits))
        }),
        "HasScepter" => Value::Boolean(
            state
                .player(id)
                .and_then(|player| player.scepter_active)
                .unwrap_or_else(|| {
                    unit.is_some_and(|unit| AbilityEvalContext::from_unit(unit).scepter)
                }),
        ),
        "IsInvulnerable" | "IsMagicImmune" | "IsChanneling" => {
            let flag = match name {
                "IsInvulnerable" => StatusFlags::INVULNERABLE,
                "IsMagicImmune" => StatusFlags::MAGIC_IMMUNE,
                _ => StatusFlags::CHANNELLING,
            };
            Value::Boolean(unit.is_some_and(|unit| unit.statuses.bits & flag != 0))
        }
        "IsUsingAbility" => Value::Boolean(unit.is_some_and(|unit| {
            unit.action
                .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint)
        })),
        "IsNull" => Value::Boolean(if state.workshop_layout {
            !state.askable(id)
        } else {
            unit.is_none() && state.player(id).is_none()
        }),
        "IsAlive" => Value::Boolean(if state.workshop_layout {
            !dead
                && state
                    .visible_unit(id)
                    .is_some_and(|known| known.unit.hp > 0)
        } else {
            !dead && unit.is_some_and(|unit| unit.hp > 0)
        }),
        "GetMaxHealth" => Value::Number(f64::from(max_health(&state, id, unit))),
        "GetLevel" => Value::Number(state.player(id).map_or_else(
            || unit.map_or(0.0, |unit| f64::from(unit.level)),
            |player| f64::from(player.level),
        )),
        "GetTeam" => Value::Number(state.player(id).map_or_else(
            || unit.map_or(4.0, |unit| team_number(unit.team)),
            |player| team_number(player.team),
        )),
        "CanBeSeen" => Value::Boolean(
            state.visible_unit(id).is_some()
                || state.is_dead_ally(id)
                || state.ally_courier_last_seen(id).is_some(),
        ),
        "GetUnitName" => {
            vm.charge_fuel(32)?;
            let key = unit_names::key(&state, id).unwrap_or_default();
            vm.new_string(key.as_bytes())?
        }
        _ => unreachable!("registered unit read"),
    };
    vm.results(&[value])
}

fn bot_state(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    let index = state.owner_slot(id).and_then(|slot| state.seat_index(slot));
    let value = match name {
        "GetGold" | "GetRespawnTime" => Value::Number(state.player(id).map_or(0.0, |player| {
            if name == "GetGold" {
                f64::from(
                    state
                        .purchases
                        .as_ref()
                        .and_then(|projection| projection.gold(player.slot))
                        .or(player.gold)
                        .unwrap_or(0),
                )
            } else if state.workshop_layout {
                // Dota 7.42a: `GetRespawnTime()` returns the hero's full respawn duration for its
                // current level both while alive and throughout death (never counting down to 0).
                let idx = usize::from(player.level.max(1) - 1)
                    .min(dotaoss_core::rules::RESPAWN_SECONDS.len() - 1);
                let base = f64::from(dotaoss_core::rules::RESPAWN_SECONDS[idx]);
                base.max(seconds(player.respawn_left))
            } else {
                seconds(player.respawn_left)
            }
        })),
        "GetActiveMode" => Value::Number(index.map_or(0.0, |index| {
            f64::from(crate::team::engine_mode(state.bots[index].mode))
        })),
        "GetActiveModeDesire" => Value::Number(index.map_or(0.0, |index| state.bots[index].desire)),
        "GetNextItemPurchaseValue" => {
            Value::Number(index.map_or(0.0, |index| f64::from(state.bots[index].next_purchase)))
        }
        "GetTarget" => {
            let target = index.and_then(|index| state.bots[index].target);
            state.handle(vm, target)?
        }
        "SetTarget" => {
            if Some(id) != state.own_id() {
                return Err(vm.error("mutation requires the active bot"));
            }
            let active = state.bot_index();
            let target = vm.arg(args, 1);
            state.bots[active].target = if target == Value::Nil {
                None
            } else {
                Some(
                    state
                        .id(target)
                        .ok_or_else(|| vm.error("unit handle expected"))?,
                )
            };
            state.bots[active].default_target = false;
            return Ok(0);
        }
        "SetNextItemPurchaseValue" => {
            if Some(id) != state.own_id() {
                return Err(vm.error("mutation requires the active bot"));
            }
            let active = state.bot_index();
            let value = integer(vm, args, 1)?;
            state.bots[active].next_purchase = i32::try_from(value)
                .map_err(|_| vm.error("purchase value is outside integer range"))?;
            return Ok(0);
        }
        "IsHero" => Value::Boolean(
            state.player(id).is_some()
                || state
                    .unit(id)
                    .is_some_and(|unit| unit.kind == UnitKind::Hero),
        ),
        _ => unreachable!("registered bot state"),
    };
    vm.results(&[value])
}

fn control_state(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(8 + 2 * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    if !state.askable(id) {
        state.decline(match name {
            "IsSilenced" => "IsSilenced_cannot_be_seen",
            "IsRooted" => "IsRooted_cannot_be_seen",
            _ => "IsDisarmed_cannot_be_seen",
        });
        return vm.results(&[Value::Boolean(false)]);
    }
    let on = !state.is_dead_hero(id)
        && state.unit(id).is_some_and(|unit| match name {
            "IsSilenced" => dotaoss_client_sdk::unit_state::is_silenced(unit),
            "IsRooted" => dotaoss_client_sdk::unit_state::is_rooted(unit),
            "IsDisarmed" => dotaoss_client_sdk::unit_state::is_disarmed(unit),
            _ => unreachable!(),
        });
    vm.results(&[Value::Boolean(on)])
}

fn direction_stability(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let rate = snapshot.statics.metadata().tick_rate;
    let window = dotaoss_bot_sdk::DirectionHistory::window_positions(rate)
        .unwrap_or(dotaoss_bot_sdk::DIRECTION_HISTORY_CAPACITY);
    vm.charge_fuel(8 + snapshot.units.len() as u64 + window as u64 * 32)?;
    let value = state
        .visible_unit(id)
        .and_then(|known| known.direction_history.stability(rate));
    if value.is_none() {
        state.decline("GetMovementDirectionStability_unobserved_window");
    }
    vm.results(&[Value::Number(value.map_or(0.0, f64::from))])
}

fn nearby_units(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let own = context.receiver(vm, args)?;
    let radius = vector::number(vm, args, 1)?.clamp(0.0, 1600.0);
    let enemies = boolean(vm, args, 2)?;
    let mode = if name == "GetNearbyHeroes" {
        integer(vm, args, 3)?
    } else {
        0
    };
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    let length = snapshot.units.len() as u64;
    vm.charge_fuel(1 + length * (1 + u64::from(length.max(1).ilog2())) / 4)?;
    let Some(unit) = state.unit(own) else {
        state.or_stale_unit(vm, state.is_dead_ally(own).then_some(()), ())?;
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    };
    let mut found: Vec<_> = snapshot
        .units
        .iter()
        .filter(|known| {
            let other = &known.unit;
            let kind = match name {
                "GetNearbyHeroes" => other.kind == UnitKind::Hero,
                "GetNearbyCreeps" => dotaoss_core::UNIT_KINDS[other.kind as usize].creep,
                "GetNearbyBarracks" => other.kind == UnitKind::Barracks,
                _ => other.kind == UnitKind::Tower,
            };
            let matches_mode = enemies
                || mode == 0
                || other
                    .owner
                    .and_then(|slot| state.seat_index(slot))
                    .is_some_and(|index| {
                        i64::from(crate::team::engine_mode(state.bots[index].mode)) == mode
                    });
            // A hero is among the allied heroes it asks for (Dota 7.42a), a unit of any other kind is not among its own.
            known.visible
                && (other.id != own || other.kind == UnitKind::Hero)
                && other.hp > 0
                && kind
                && matches_mode
                && (other.team != unit.team) == enemies
                && distance(other.pos, unit.pos) <= radius
        })
        .map(|known| (known.unit.pos.distance_squared(unit.pos), known.unit.id))
        .collect();
    found.sort_unstable();
    push_unit_handles(vm, &mut state, found.into_iter().map(|(_, id)| id))
}

/// The reference logs and answers an empty table unless the receiver is seen (`declined[0]`
/// otherwise) and a bot-controlled hero (`declined[1]` otherwise).
fn nearby_creeps(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    kind: NearbyCreeps,
) -> Result<usize, LuaError> {
    let (enemies, declined) = match kind {
        NearbyCreeps::Lane => (
            boolean(vm, args, 2)?,
            [
                "GetNearbyLaneCreeps_not_seen",
                "GetNearbyLaneCreeps_not_a_bot",
            ],
        ),
        NearbyCreeps::Neutral => (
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
    let ids = dotaoss_bot_sdk::nearby_creeps(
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

fn nearby_fillers(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let fixed_r = clamped_radius_fixed(vm, args, 1)?;
    let enemies = boolean(vm, args, 2)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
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
                && dotaoss_core::kind_def(known.unit.kind).structure
                && !matches!(
                    known.unit.kind,
                    UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient
                )
                && (known.unit.team != receiver_team) == enemies
                && pos.within(known.unit.pos, fixed_r)
        })
        .map(|known| known.unit.id)
        .collect();
    push_unit_handles(vm, &mut state, ids)
}

fn sheet_read(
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
    if !state.or_stale_unit(
        vm,
        (known.is_some() || player.is_some()).then_some(true),
        false,
    )? {
        let fallback = if name == "GetAbilityPoints" {
            0.0
        } else {
            -1.0
        };
        return vm.results(&[Value::Number(fallback)]);
    }
    let value = match name {
        "GetAbilityPoints" => ability_points(&state, snapshot, id, known, player).map(f64::from),
        "GetStashValue" => stash_value(&state, id).map(f64::from),
        "GetAttackProjectileSpeed" => Some(if state.askable(id) {
            f64::from(attack_projectile_speed(&state, id))
        } else {
            -1.0
        }),
        "GetBaseDamageVariance" => Some(
            state
                .askable(id)
                .then(|| base_definition(&state, id))
                .flatten()
                .map_or(-1.0, |def| {
                    fixed_f64(dotaoss_core::base_damage_variance(def))
                }),
        ),
        "GetLastHits" => Some(f64::from(creep_count(
            &state,
            known,
            player,
            name,
            |score| score.last_hits,
        ))),
        "GetDenies" => Some(f64::from(creep_count(
            &state,
            known,
            player,
            name,
            |score| score.denies,
        ))),
        "GetXPNeededToLevel" => Some(f64::from(xp_needed_to_level(&state, player))),
        _ => unreachable!(),
    };
    vm.results(&[value.map_or(Value::Nil, Value::Number)])
}

/// The reference sums a teammate bot's stash and answers `-1` (with a logged error) for anyone
/// else. A stash the seat was never told has no value: that is nil, not `-1` or zero.
fn stash_value(state: &State, id: EntityId) -> Option<i32> {
    let Some(player) = state.teammate_bot(id) else {
        state.decline("GetStashValue_not_a_bot_teammate");
        return Some(-1);
    };
    let value = dotaoss_bot_sdk::stash_value(player.stash.as_deref());
    if value.is_none() {
        state.decline("GetStashValue_stash_not_received");
    }
    value
}

/// A hero of the seat's own team: the only ones whose experience and creep score the views tell. Dota answers `-1` for
/// a unit that is no hero; the opposing team's heroes are counted as declined (`<call>_not_told`).
fn teammate_hero<'a>(
    state: &State,
    player: Option<&'a Player>,
    declined: &'static str,
) -> Option<&'a Player> {
    let hero = player.filter(|player| player.team == state.team);
    if hero.is_none() && player.is_some() {
        state.decline(declined);
    }
    hero
}

/// The last hits or denies of a hero of the seat's own team; `-1` where it is not told. A unit of the seat's own team
/// that is no hero (a tower, a creep, a courier) has no score to tell, and Dota 7.42a answers `0` for it.
fn creep_count(
    state: &State,
    known: Option<&KnownUnit>,
    player: Option<&Player>,
    name: &'static str,
    count: impl FnOnce(dotaoss_proto::CreepScore) -> u16,
) -> i32 {
    let declined = if name == "GetLastHits" {
        "GetLastHits_not_told"
    } else {
        "GetDenies_not_told"
    };
    if known.is_some_and(|known| known.unit.team == state.team && known.unit.kind != UnitKind::Hero)
    {
        return 0;
    }
    teammate_hero(state, player, declined)
        .and_then(|hero| hero.creep_score)
        .map_or(-1, |score| i32::from(count(score)))
}

/// Experience a hero of the seat's own team still needs for its next level (`0` at the last level, which has none);
/// `-1` where it is not told, and for a unit that is no hero.
fn xp_needed_to_level(state: &State, player: Option<&Player>) -> i32 {
    let Some(hero) = teammate_hero(state, player, "GetXPNeededToLevel_not_told") else {
        return -1;
    };
    dotaoss_core::rules::XP_THRESHOLDS
        .get(usize::from(hero.level))
        .map_or(0, |next| next.saturating_sub(hero.xp).max(0))
}

fn ability_points(
    state: &State,
    snapshot: &Snapshot,
    id: EntityId,
    known: Option<&KnownUnit>,
    player: Option<&Player>,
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
        return dotaoss_client_sdk::ability_points(&known.unit, talent, state.team).map(i32::from);
    }
    state
        .ability_book(id)
        .zip(talent)
        .map(|(abilities, talent)| {
            i32::from(dotaoss_client_sdk::unspent_points(
                player.level,
                abilities,
                talent.attribute_bonus,
                talent.learned.bits.count_ones() as u8,
            ))
        })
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
    let delay = vector::float(vm, args, 1)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    let value = match state.visible_unit(id) {
        Some(known) => geometry::extrapolated_vector(
            context.vectors,
            vm,
            known.unit.pos,
            known.velocity,
            delay,
        )?,
        None if state.workshop_layout => {
            if let Some((_, pos)) = state.dead_ally_pos(id) {
                context.vectors.location(vm, pos)?
            } else if let Some((pos, _)) = state.ally_courier_last_seen(id) {
                context.vectors.location(vm, pos)?
            } else {
                Value::Nil
            }
        }
        None => Value::Nil,
    };
    vm.results(&[value])
}

fn incoming_damage(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let amount = if context.state.borrow().workshop_layout {
        vector::float(vm, args, 1)?
    } else {
        vector::number(vm, args, 1)?
    };
    let amount = if amount.is_finite() { amount as i32 } else { 0 };
    let damage_type = exact_integer(vm, args, 2)?;
    let kind = match damage_type {
        0 | 7 | 8 => None,
        1 => Some(dotaoss_proto::DamageKind::Physical),
        2 => Some(dotaoss_proto::DamageKind::Magical),
        4 => Some(dotaoss_proto::DamageKind::Pure),
        _ => return Err(vm.arg_error(args, 2, "physical, magical or pure damage type expected")),
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
    let body = state.known_unit(id).filter(|_| state.askable(id));
    let value = match body {
        Some(known) => match kind {
            Some(kind) => dotaoss_bot_sdk::observed_incoming_damage(&known.unit, amount, kind)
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
    sheet_read(context, vm, args, "GetBaseDamageVariance")
}

fn compat_predicate(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let check_cooldown = if name == "HasInvisibility" {
        optional_boolean(vm, args, 1)?
    } else {
        false
    };
    let state = context.state.borrow();
    let _ = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + crate::state::HANDLE_FUEL)?;
    let known = state.visible_unit(id);
    vm.charge_fuel(known.map_or(0, |known| known.unit.effects.len()) as u64)?;
    let answer = known.is_some_and(|known| {
        let unit = &known.unit;
        match name {
            // Controls kept by [`dotaoss_core::projected_order_controls`] (Hex, Doom, Duel, Cyclone).
            "IsMuted" => unit.statuses.bits & StatusFlags::MUTED != 0,
            "IsNightmared" => unit
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::BANE_NIGHTMARE),
            "IsCourier" => unit.kind == UnitKind::Courier,
            // Owned illusions, summons, dominated creeps, and owned wards (live Dota 7.42a).
            "IsMinion" => {
                let illusion = unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::ILLUSION);
                unit.owner.is_some()
                    && unit.kind != UnitKind::Courier
                    && !dotaoss_core::kind_def(unit.kind).structure
                    && (unit.kind != UnitKind::Hero || illusion)
            }
            "HasInvisibility" => {
                let abilities: &[dotaoss_proto::AbilityId] = if state.workshop_layout {
                    &WORKSHOP_INVISIBILITY_ABILITIES
                } else {
                    &INVISIBILITY_ABILITIES
                };
                let ability = unit.abilities.iter().any(|ability| {
                    ability.level.is_some_and(|level| level > 0)
                        && abilities.contains(&ability.id)
                        && (!check_cooldown
                            || (ability.cooldown_left().is_zero()
                                && ability.mana_cost().is_none_or(|cost| unit.mana >= cost)))
                });
                let item = !state.workshop_layout
                    && unit
                        .items
                        .iter()
                        .take(INVENTORY_SLOTS)
                        .flatten()
                        .any(|item| {
                            dotaoss_core::item_def(item.id).is_some_and(|def| {
                                matches!(def.effect, dotaoss_core::UseSpec::Invisibility(_))
                            }) && (!check_cooldown
                                || (item.cooldown_left().is_zero()
                                    && item.mute_left().is_zero()
                                    && unit.mana >= item.mana_cost()))
                        });
                ability || item
            }
            "IsBuilding" => dotaoss_core::kind_def(unit.kind).structure,
            _ => unreachable!("registered compat predicate"),
        }
    });
    vm.results(&[Value::Boolean(answer)])
}

fn workshop_unit_query(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    query: WorkshopUnitQuery,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let known = state.visible_unit(id);
    let player = state.player(id).filter(|player| player.team == state.team);
    let value = match query {
        WorkshopUnitQuery::Difficulty => Value::Number(4.0),
        // Dota answers 0 for a unit that has not attacked yet; -1 is a unit the seat cannot see.
        WorkshopUnitQuery::LastAttack => {
            Value::Number(known.map_or(-1.0, |known| known.last_attack_at.map_or(0.0, seconds)))
        }
        WorkshopUnitQuery::NetWorth => {
            let observed = player.and_then(|player| player.net_worth);
            let value = match (observed, known) {
                (Some(worth), _) => worth,
                (None, Some(known)) if known.unit.team == state.team.enemy() => -1,
                (None, None)
                    if state
                        .player(id)
                        .is_some_and(|player| player.team != state.team) =>
                {
                    -1
                }
                (None, Some(known)) if known.unit.kind == UnitKind::Hero => {
                    item_value(vm, &known.unit.items)?
                }
                _ => 0,
            };
            Value::Number(f64::from(value))
        }
        WorkshopUnitQuery::Hexed => Value::Boolean(
            known.is_some_and(|known| known.unit.statuses.bits & StatusFlags::HEXED != 0),
        ),
        WorkshopUnitQuery::Ancient => Value::Boolean(known.is_some_and(|known| {
            known
                .unit
                .neutral_creep
                .and_then(dotaoss_core::NeutralKind::of)
                .is_some_and(|kind| kind.def().ancient)
        })),
    };
    vm.results(&[value])
}

fn stage3_unit_read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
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
        "GetOffensivePower" if state.workshop_layout => {
            Value::Number(known.map_or(0.0, |known| known.offensive_power))
        }
        "GetDayTimeVisionRange" | "GetNightTimeVisionRange" | "GetBaseMovementSpeed" => {
            Value::Number(
                known
                    .and_then(|_| base_definition(&state, id))
                    .map_or(0.0, |def| match name {
                        "GetDayTimeVisionRange" => f64::from(def.day_vision),
                        "GetNightTimeVisionRange" => f64::from(def.night_vision),
                        _ => f64::from(def.move_speed),
                    }),
            )
        }
        _ => Value::Number(numeric_stage3_read(known.map(|k| &k.unit), name)),
    };
    vm.results(&[value])
}

fn attack_immune(unit: &UnitView) -> bool {
    if unit.statuses.bits & (StatusFlags::INVULNERABLE | StatusFlags::ETHEREAL) != 0 {
        return true;
    }
    let ethereal = unit.effects.iter().any(|effect| {
        matches!(
            effect.id,
            EffectId::GHOST_FORM
                | EffectId::ETHEREAL_BLADE_ETHEREAL
                | EffectId::NECROPHOS_GHOST_SHROUD
                | EffectId::PUGNA_DECREPIFY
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
fn numeric_stage3_read(unit: Option<&UnitView>, name: &str) -> f64 {
    match name {
        "GetSpellAmp" => unit.map_or(0.0, |u| f64::from(carried_of(u).spell_amp_pct) / 100.0),
        "GetOffensivePower" => unit.map_or(0.0, offensive_power),
        "GetMagicResist" => unit.map_or(0.25, |u| fixed_f64(u.magic_resist)),
        "GetCurrentVisionRange" => unit.map_or(0.0, |u| {
            f64::from(u.vision_radius().unwrap_or_default().to_int())
        }),
        _ => 0.0,
    }
}

#[expect(
    clippy::float_arithmetic,
    reason = "estimated attack power is returned in damage per second"
)]
fn raw_offensive_power(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let _ = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + crate::state::HANDLE_FUEL)?;
    let rate = state.visible_unit(id).map_or(0.0, |known| {
        if state.workshop_layout {
            return known.offensive_power;
        }
        1000.0 * f64::from(known.unit.attack_damage)
            / f64::from(known.unit.attack_time.millis().max(1))
    });
    vm.results(&[Value::Number(rate)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "estimated offensive power combines DPS and ready spell damage"
)]
fn offensive_power(unit: &UnitView) -> f64 {
    if unit.hp <= 0 || unit.statuses.bits & (StatusFlags::STUNNED | StatusFlags::FEARED) != 0 {
        return 0.0;
    }
    let attack = if unit.statuses.bits & StatusFlags::DISARMED != 0 {
        0.0
    } else {
        1000.0 * f64::from(unit.attack_damage.max(0)) / f64::from(unit.attack_time.millis().max(1))
    };
    let spells: f64 = if unit.statuses.bits & StatusFlags::SILENCED != 0 {
        0.0
    } else {
        unit.abilities
            .iter()
            .filter(|ab| {
                ab.level.is_some_and(|level| level > 0)
                    && ab.cooldown_left().is_zero()
                    && ab.mana_cost().is_some_and(|cost| cost <= unit.mana)
            })
            .map(|ab| {
                f64::from(dotaoss_bot_sdk::ability_base_damage(ab.id, ab.level.unwrap_or(0)).max(0))
            })
            .sum()
    };
    attack + spells
}
