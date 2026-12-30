use super::guard_tests::Rig;
use super::*;
use crate::{
    Keys, Limits,
    state::{HANDLE_FUEL, Snapshot},
};
use dotaoss_proto::{EffectId, EffectView, HeroId, SlotId};

use crate::test_support as support;

fn run(name: &str, fuel: u64) -> Result<Vec<Value>, crate::engine::Error> {
    let (name, active, unrelated, populated) = match name {
        "IncomingUnrelated" => ("GetIncomingTrackingProjectiles", false, true, false),
        "IncomingPopulated" => ("GetIncomingTrackingProjectiles", false, false, true),
        "GetCurrentActiveAbilityCasting" => ("GetCurrentActiveAbility", true, false, false),
        name => (name, false, false, false),
    };
    let (snapshot, own, position, skill) = query_snapshot(active, unrelated, populated);
    let metadata = matches!(name, "IsTrained" | "IsTalent" | "IsUltimate");
    let limits = Limits::DEFAULT.with_fuel_per_tick(if metadata || active {
        Limits::DEFAULT.fuel_per_call
    } else {
        fuel
    });
    let mut lua = crate::engine::open_fallback(limits, support::DEFAULT_KEYS)?;
    let state = Shared::new(State::new(
        Team::Radiant,
        &[crate::BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    ));
    state.borrow_mut().activity_profiles =
        std::sync::Arc::new(std::collections::BTreeMap::from([(
            "npc_dota_hero_nevermore".to_owned(),
            dotaoss_bot_sdk::ActivityProfile {
                idle_ms: Some(1000),
                ..Default::default()
            },
        )]));
    state.borrow_mut().snapshot = Some(snapshot);
    let vectors = vector::install(&mut lua).expect("vectors");
    install(&mut lua, state.clone(), vectors).expect("API");
    if name == "GetMostRecentPing" {
        install_workshop_extensions(&mut lua, state.clone()).expect("Workshop API");
    }
    lua.collect().expect("setup collection");
    let (function, args) = query_call(
        &mut lua,
        &state,
        vectors,
        name,
        (own, position, skill),
        metadata,
        active,
    )?;
    lua.begin_tick();
    if metadata || active {
        // Handle creation is trusted setup. Drain the tick to the requested test budget
        // without reading a callback's charges or changing interpreter limits in flight.
        let spend = lua
            .tick_fuel_left()
            .checked_sub(fuel + support::bare_native_call_fuel())
            .expect("setup budget");
        let drain = lua.function(
            "test_budget",
            Arc::new(move |vm, _| {
                vm.charge_fuel(spend)?;
                Ok(0)
            }),
        )?;
        lua.call(drain, &[])?;
        assert_eq!(lua.tick_fuel_left(), fuel);
    }
    lua.call(function, &args)
}

fn query_snapshot(
    active: bool,
    unrelated: bool,
    populated: bool,
) -> (
    Snapshot,
    dotaoss_proto::EntityId,
    dotaoss_proto::Vec2,
    &'static str,
) {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut snapshot = Snapshot::capture(&sessions[0]).expect("snapshot");
    let own = sessions[0].own_hero().expect("hero").id;
    snapshot.units.retain(|known| {
        known.unit.id == own
            || known.unit.kind == dotaoss_proto::UnitKind::Ancient
                && known.unit.team == Team::Radiant
    });
    let body = &mut snapshot
        .units
        .iter_mut()
        .find(|known| known.unit.id == own)
        .expect("hero")
        .unit;
    body.effects = query_effects();
    if active {
        assert_eq!(body.abilities.len(), 6, "six received Shadow Fiend slots");
        body.action = Some(dotaoss_proto::UnitActionView {
            began: dotaoss_proto::Tick::new(0),
            phase: dotaoss_proto::ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::ZERO,
            inflictor: Some(dotaoss_proto::Inflictor::Ability(body.abilities[0].id)),
        });
    }
    let position = body.pos;
    if unrelated || populated {
        snapshot.projectiles = vec![dotaoss_proto::ProjectileView {
            id: dotaoss_proto::EntityId::new(99999, 1),
            pos: position,
            facing: dotaoss_proto::Angle::default(),
            team: Team::Dire,
            source: None,
            target: populated.then_some(own),
            inflictor: None,
            seen_by: None,
            model: Some(dotaoss_proto::ProjectileModel::Hero(HeroId::SHADOW_FIEND)),
            disjointable: false,
            homing: true,
        }];
    }

    let skill = dotaoss_core::ability_def(body.abilities[0].id)
        .expect("skill")
        .key;
    (snapshot, own, position, skill)
}

fn query_effects() -> Vec<EffectView> {
    vec![
        EffectView {
            effective_controls: 0,
            id: EffectId::STUNNED,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: dotaoss_proto::Ticks::new(75),
                total: dotaoss_proto::Ticks::new(75),
            }),
            stacks: Some(7),
            caster: None,
            inflictor: None,
        },
        EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            key: 0,
            time: None,
            stacks: None,
            caster: None,
            inflictor: None,
        },
    ]
}

fn query_call(
    lua: &mut Lua,
    state: &Shared,
    vectors: Vectors,
    name: &str,
    (own, position, skill): (dotaoss_proto::EntityId, dotaoss_proto::Vec2, &'static str),
    metadata: bool,
    active: bool,
) -> Result<(Value, Vec<Value>), crate::engine::Error> {
    let mut args = Vec::new();
    let function = if matches!(
        name,
        "GetUnitToLocationDistance" | "GetUnitToLocationDistanceSqr" | "GetUnitToUnitDistanceSqr"
    ) {
        let receiver = crate::engine::with_vm(lua, |vm| state.borrow_mut().handle(vm, Some(own)))
            .expect("receiver");
        args.push(receiver);
        if name == "GetUnitToUnitDistanceSqr" {
            args.push(receiver);
        } else {
            args.push(
                crate::engine::with_vm(lua, |vm| vectors.location(vm, position)).expect("point"),
            );
        }
        lua.global(name)?
    } else if name == "GetUnitList" {
        args.push(Value::Number(0.0));
        lua.global(name)?
    } else if matches!(
        name,
        "GetGameMode"
            | "GetOpposingTeam"
            | "Min"
            | "Max"
            | "DotaTime"
            | "GameTime"
            | "RealTime"
            | "GetScriptDirectory"
            | "GetGlyphCooldown"
    ) {
        if name == "Min" || name == "Max" {
            args.extend([Value::Number(1.0), Value::Number(2.0)]);
        }
        lua.global(name)?
    } else {
        query_method(lua, state, name, own, skill, (metadata, active), &mut args)?
    };
    Ok((function, args))
}

fn query_method(
    lua: &mut Lua,
    state: &Shared,
    name: &str,
    own: dotaoss_proto::EntityId,
    skill: &str,
    (metadata, active): (bool, bool),
    args: &mut Vec<Value>,
) -> Result<Value, crate::engine::Error> {
    let receiver = crate::engine::with_vm(lua, |vm| state.borrow_mut().handle(vm, Some(own)))
        .expect("receiver");
    if metadata || active {
        let methods = state.borrow().unit_methods.expect("unit methods");
        let key = lua.string(b"GetAbilityByName")?;
        let getter = lua.vm().raw_get(methods, key).expect("getter");
        let key = lua.string(skill.as_bytes())?;
        let values = lua.call(getter, &[receiver, key])?;
        args.push(if metadata { values[0] } else { receiver });
    } else {
        args.push(receiver);
    }
    if name == "HasModifier" || name == "GetModifierByName" {
        args.push(lua.string(b"modifier_stunned")?);
    } else if name == "FindItemSlot" {
        args.push(lua.string(b"item_branches")?);
    } else if name.starts_with("GetModifier") {
        args.push(Value::Number(0.0));
    }
    let methods = if metadata {
        state.borrow().ability_methods
    } else {
        state.borrow().unit_methods
    }
    .expect("methods");
    let key = lua.string(name.as_bytes())?;
    Ok(lua.vm().raw_get(methods, key).expect("method"))
}

#[test]
fn unit_list_fuel_has_a_fixed_minimum_for_two_received_units() {
    // 86 is a property of the collector's schedule and canonical table pricing, not of GetUnitList's own work:
    // the value is deterministic, so a change of it points at the schedule or interpreter, not at this query.
    assert_budget("GetUnitList", 86);
}

/// `host_work` is the fuel the callback charges above the bare call of a native.
fn assert_budget(name: &str, host_work: u64) {
    let minimum = support::bare_native_call_fuel() + host_work;
    let success = run(name, minimum);
    assert!(success.is_ok(), "{name} at {minimum}: {success:?}");
    assert!(
        matches!(
            run(name, minimum - 1),
            Err(crate::engine::Error::Limit(
                crate::engine::Limit::FuelPerTick
            ))
        ),
        "{name} must refuse a budget of {}",
        minimum - 1
    );
}

#[test]
fn modifier_readers_charge_their_fixed_minimum_with_two_received_effects() {
    for (name, host_work) in [
        ("NumModifiers", 33),
        ("HasModifier", 35),
        ("GetModifierByName", 35),
        ("GetModifierName", 38),
        ("GetModifierRemainingDuration", 33),
        ("GetModifierStackCount", 23),
    ] {
        assert_budget(name, host_work);
    }
}

#[test]
fn constant_work_queries_charge_a_fixed_minimum_for_their_host_work() {
    for (name, host_work) in [
        ("GetGameMode", 8),
        ("GetOpposingTeam", 8),
        ("Min", 8),
        ("Max", 8),
        ("GetLocation", 13),
        ("GetOrigin", 13),
    ] {
        assert_budget(name, host_work);
    }
}

#[test]
fn most_recent_ping_pays_for_each_roster_seat_it_scans() {
    // 16 and one for each of the two seats of the match, plus the canonical table/field charges; no
    // ping is kept here.
    assert_budget("GetMostRecentPing", 47);
}

#[test]
fn clock_and_script_directory_queries_charge_their_explicit_minimum() {
    for (name, host_work) in [
        ("DotaTime", 8),
        ("GameTime", 8),
        ("RealTime", 8),
        ("GetScriptDirectory", 12),
    ] {
        assert_budget(name, host_work);
    }
}

#[test]
fn ability_metadata_queries_charge_their_explicit_minimum() {
    for name in ["IsTrained", "IsTalent", "IsUltimate"] {
        assert_budget(name, 9);
    }
}

#[test]
fn named_item_slot_search_pays_for_its_bounded_storage_scan() {
    assert_budget("FindItemSlot", 39);
}

#[test]
fn distance_queries_pay_for_each_observed_position_lookup() {
    for (name, host_work) in [
        ("GetUnitToLocationDistance", 13),
        ("GetUnitToLocationDistanceSqr", 13),
        ("GetUnitToUnitDistanceSqr", 18),
    ] {
        assert_budget(name, host_work);
    }
}

#[test]
fn glyph_cooldown_and_request_pay_their_explicit_minimum() {
    assert_budget("GetGlyphCooldown", 8);
    assert_budget("ActionImmediate_Glyph", 11);
}

#[test]
fn idle_active_ability_query_charges_its_explicit_minimum() {
    assert_budget("GetCurrentActiveAbility", 9);
}

#[test]
fn active_ability_query_charges_its_six_slot_scan_and_cached_handle() {
    assert_budget("GetCurrentActiveAbilityCasting", 17);
}

#[test]
fn buyback_calls_pay_a_fixed_minimum_for_two_received_seats() {
    for name in [
        "GetBuybackCooldown",
        "GetBuybackCost",
        "HasBuyback",
        "ActionImmediate_Buyback",
    ] {
        assert_budget(name, 11);
    }
}

#[test]
fn activity_queries_charge_their_explicit_work_and_received_unit_searches() {
    // Two retained bodies and two public roster rows: 8 work + 1 handle + 8 searches.
    assert_budget("GetAnimActivity", 17);
    assert_budget("GetAnimCycle", 17);
}

#[test]
fn empty_incoming_projectile_query_charges_scan_and_result_table() {
    // 16 work + 1 handle + 8 body/roster scan + 4 result allocation.
    assert_budget("GetIncomingTrackingProjectiles", 29);
}

#[test]
fn nonempty_projectile_scans_pay_for_every_received_record() {
    assert_budget("IncomingUnrelated", 31);
}
#[test]
fn populated_projectile_results_pay_their_exact_scan_row_and_allocation_budget() {
    // Canonical luagee 1.0.1 allocation prices plus the documented host row charge.
    assert_budget("IncomingPopulated", 102);
}

#[test]
fn environment_queries_pay_exact_native_and_host_prices() {
    fn call(name: &str, fuel: u64) -> Result<Vec<Value>, crate::engine::Error> {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let snapshot = Snapshot::capture(&sessions[0]).unwrap();
        let own = sessions[0].own_hero().unwrap().id;
        let state = Shared::new(State::new(
            Team::Radiant,
            &[crate::BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        ));
        state.borrow_mut().snapshot = Some(snapshot);
        let mut lua = crate::engine::open_fallback(
            Limits::DEFAULT.with_fuel_per_tick(fuel),
            Keys {
                hash: [1, 2],
                random: 3,
            },
        )?;
        let vectors = vector::install(&mut lua).unwrap();
        install(&mut lua, state.clone(), vectors).unwrap();
        if name == "GetCourier" {
            let id = state
                .borrow()
                .snapshot
                .as_ref()
                .unwrap()
                .units
                .iter()
                .find(|known| {
                    known.unit.kind == dotaoss_proto::UnitKind::Courier
                        && known.unit.team == Team::Radiant
                })
                .unwrap()
                .unit
                .id;
            crate::engine::with_vm(&mut lua, |vm| state.borrow_mut().handle(vm, Some(id))).unwrap();
        }
        let (function, args) = if matches!(
            name,
            "DistanceFromSideShop"
                | "ActionImmediate_Chat"
                | "Action_Chat"
                | "GetNearbyTrees"
                | "NumQueuedActions"
        ) {
            let receiver =
                crate::engine::with_vm(&mut lua, |vm| state.borrow_mut().handle(vm, Some(own)))
                    .unwrap();
            let key = lua.string(name.as_bytes())?;
            {
                let mut args = vec![receiver];
                if name == "GetNearbyTrees" {
                    args.push(Value::Number(0.0));
                } else if !matches!(name, "DistanceFromSideShop" | "NumQueuedActions") {
                    args.push(lua.string(b"hi")?);
                    args.push(Value::Boolean(false));
                }
                (
                    lua.vm()
                        .raw_get(state.borrow().unit_methods.unwrap(), key)
                        .unwrap(),
                    args,
                )
            }
        } else {
            let args = match name {
                "GetLaneFrontAmount" => {
                    vec![Value::Number(2.0), Value::Number(2.0), Value::Boolean(true)]
                }
                "GetShopLocation" => vec![Value::Number(2.0), Value::Number(1.0)],
                "GetCourier" => vec![Value::Number(0.0)],
                "IsItemPurchasedFromSideShop" => vec![lua.string(b"item_boots")?],
                _ => vec![],
            };
            (lua.global(name)?, args)
        };
        lua.begin_tick();
        lua.call(function, &args)
    }
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let units = sessions[0].entities().len() as u64;
    let statics = sessions[0].statics();
    let position = sessions[0].own_hero().unwrap().pos;
    let candidates = statics
        .trees()
        .iter()
        .filter(|tree| tree.x == position.x)
        .count() as u64;
    let felled = sessions[0].current().unwrap().felled_trees.len();
    let tree_work = 2 * (1 + u64::from(statics.trees().len().max(1).ilog2()))
        + dotaoss_proto::limits::MAX_STATIC_TREES.div_ceil(64) as u64
        + candidates * (4 + u64::from(felled.max(1).ilog2()));
    let segments =
        dotaoss_core::lane_polyline(sessions[0].map(), dotaoss_core::rules::LANE_MID).len() - 1;
    let front_price = 128 + 32 + 2 * units + 4 * segments as u64;
    for (name, work) in [
        ("GetShopLocation", 12),
        ("GetGameState", 8),
        ("IsItemPurchasedFromSideShop", 9),
        ("GetNumCouriers", 8 + units),
        ("GetCourier", 9 + units),
        ("DistanceFromSideShop", 8 + HANDLE_FUEL),
        ("ActionImmediate_Chat", 13 + HANDLE_FUEL),
        ("Action_Chat", 13 + HANDLE_FUEL),
        ("GetNearbyTrees", 12 + HANDLE_FUEL + units + tree_work),
        ("NumQueuedActions", 8 + HANDLE_FUEL + units),
        ("GetLaneFrontAmount", front_price),
    ] {
        let minimum = support::bare_native_call_fuel() + work;
        assert!(call(name, minimum).is_ok(), "{name} minimum {minimum}");
        assert!(
            matches!(
                call(name, minimum - 1),
                Err(crate::engine::Error::Limit(
                    crate::engine::Limit::FuelPerTick
                ))
            ),
            "{name} minimum-1"
        );
    }
}

#[test]
fn nonempty_tree_rows_pay_fuel_above_the_interpreters_table_storage_work() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, Fixed};
    fn fixture() -> Snapshot {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        let tree = sessions[0].statics().trees()[0];
        let command = crate::test_support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::Teleport { at: tree }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[command], &[]]).unwrap())
        {
            support::fold(session, stream);
        }
        Snapshot::capture(&sessions[0]).unwrap()
    }
    fn storage(rows: usize) -> u64 {
        let limits = Limits::DEFAULT;
        let mut lua = crate::engine::open_fallback(
            limits,
            Keys {
                hash: [1, 2],
                random: 3,
            },
        )
        .unwrap();
        let function = lua
            .function(
                "result_table_baseline",
                Arc::new(move |vm, _| {
                    let table = vm.new_table()?;
                    for index in 0..rows {
                        vm.raw_set(
                            table,
                            Value::Number((index + 1) as f64),
                            Value::Number(index as f64),
                        )?;
                    }
                    vm.results(&[Value::Table(table)])
                }),
            )
            .unwrap();
        lua.begin_tick();
        lua.call(function, &[]).unwrap();
        limits.fuel_per_tick - lua.tick_fuel_left() - support::bare_native_call_fuel()
    }
    fn call(budget: u64) -> Result<Vec<Value>, crate::engine::Error> {
        let snapshot = fixture();
        let own = snapshot.players[0].unit.unwrap();
        let state = Shared::new(State::new(
            Team::Radiant,
            &[crate::BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        ));
        state.borrow_mut().snapshot = Some(snapshot);
        let mut lua = crate::engine::open_fallback(
            Limits::DEFAULT.with_fuel_per_tick(budget),
            Keys {
                hash: [1, 2],
                random: 3,
            },
        )?;
        let vectors = vector::install(&mut lua).unwrap();
        install(&mut lua, state.clone(), vectors).unwrap();
        let receiver =
            crate::engine::with_vm(&mut lua, |vm| state.borrow_mut().handle(vm, Some(own)))
                .unwrap();
        let key = lua.string(b"GetNearbyTrees")?;
        let function = lua
            .vm()
            .raw_get(state.borrow().unit_methods.unwrap(), key)
            .unwrap();
        lua.begin_tick();
        lua.call(function, &[receiver, Value::Number(256.0)])
    }
    let snapshot = fixture();
    let own = snapshot.players[0].unit.unwrap();
    let position = snapshot
        .units
        .iter()
        .find(|known| known.unit.id == own)
        .unwrap()
        .unit
        .pos;
    let rows = snapshot
        .statics
        .trees()
        .iter()
        .enumerate()
        .filter(|(index, tree)| {
            snapshot
                .felled_trees
                .binary_search(&(*index as u32))
                .is_err()
                && position.within(**tree, Fixed::from_int(256))
        })
        .count();
    assert!(rows > 0, "real forest fixture must return tree rows");
    let units = snapshot.units.len() as u64;
    let candidates = snapshot
        .statics
        .trees()
        .iter()
        .filter(|tree| {
            (i64::from(tree.x.raw) - i64::from(position.x.raw)).abs()
                <= i64::from(Fixed::from_int(256).raw)
        })
        .count() as u64;
    let search = 2 * (1 + u64::from(snapshot.statics.trees().len().max(1).ilog2()));
    let index_work = search
        + dotaoss_proto::limits::MAX_STATIC_TREES.div_ceil(64) as u64
        + candidates * (4 + u64::from(snapshot.felled_trees.len().max(1).ilog2()));
    let host =
        HANDLE_FUEL + 8 + units + index_work + snapshot.planted_trees.len() as u64 + rows as u64;
    let minimum = support::bare_native_call_fuel() + storage(rows) + host;
    assert!(call(minimum).is_ok(), "exact populated minimum {minimum}");
    assert!(matches!(
        call(minimum - 1),
        Err(crate::engine::Error::Limit(
            crate::engine::Limit::FuelPerTick
        ))
    ));
}

#[test]
fn forgotten_tree_receivers_raise_the_unknown_unit_error() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().unwrap().id;
    let state = Shared::new(State::new(
        Team::Radiant,
        &[crate::BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    ));
    state.borrow_mut().snapshot = Some(Snapshot::capture(&sessions[0]).unwrap());
    let mut lua = crate::engine::open_fallback(
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .unwrap();
    let vectors = vector::install(&mut lua).unwrap();
    install(&mut lua, state.clone(), vectors).unwrap();
    let receiver =
        crate::engine::with_vm(&mut lua, |vm| state.borrow_mut().handle(vm, Some(own))).unwrap();
    let key = lua.string(b"GetNearbyTrees").unwrap();
    let function = lua
        .vm()
        .raw_get(state.borrow().unit_methods.unwrap(), key)
        .unwrap();
    {
        let mut state = state.borrow_mut();
        let snapshot = state.snapshot.as_mut().unwrap();
        snapshot.units.clear();
        snapshot.players.clear();
    }
    lua.begin_tick();
    let error = lua
        .call(function, &[receiver, Value::Number(256.0)])
        .unwrap_err();
    assert!(error.to_string().contains("unit is no longer known"));
}

#[test]
fn courier_count_pins_scan_fuel_in_a_populated_server_world() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let position = sessions[0].own_hero().unwrap().pos;
    let command = crate::test_support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::cheat(dotaoss_proto::Cheat::CreateCreeps {
            enemy: false,
            at: position,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[command], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    let snapshot = Snapshot::capture(&sessions[0]).unwrap();
    let count = snapshot.units.len() as u64;
    assert!(count > 2);
    for fuel in [
        support::bare_native_call_fuel() + 8 + count,
        support::bare_native_call_fuel() + 7 + count,
    ] {
        let state = Shared::new(State::new(
            Team::Radiant,
            &[crate::BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        ));
        state.borrow_mut().snapshot = Some(Snapshot::capture(&sessions[0]).unwrap());
        let mut lua = crate::engine::open_fallback(
            Limits::DEFAULT.with_fuel_per_tick(fuel),
            Keys {
                hash: [1, 2],
                random: 3,
            },
        )
        .unwrap();
        let vectors = vector::install(&mut lua).unwrap();
        install(&mut lua, state, vectors).unwrap();
        let function = lua.global("GetNumCouriers").unwrap();
        lua.begin_tick();
        let result = lua.call(function, &[]);
        if fuel == support::bare_native_call_fuel() + 8 + count {
            assert_eq!(result.unwrap(), vec![Value::Number(1.0)]);
        } else {
            assert!(matches!(
                result,
                Err(crate::engine::Error::Limit(
                    crate::engine::Limit::FuelPerTick
                ))
            ));
        }
    }
}
#[test]
fn game_state_reports_init_selection_strategy_and_abort_from_host_facts() {
    let state = Shared::new(State::new(
        Team::Radiant,
        &[crate::BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    ));
    let mut lua = crate::engine::open_fallback(
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .unwrap();
    let vectors = vector::install(&mut lua).unwrap();
    install(&mut lua, state.clone(), vectors).unwrap();
    let function = lua.global("GetGameState").unwrap();
    let query = |lua: &mut Lua| {
        lua.begin_tick();
        lua.call(function, &[]).unwrap()
    };
    assert_eq!(query(&mut lua), vec![Value::Number(0.0)]);
    state.borrow_mut().selecting = true;
    assert_eq!(query(&mut lua), vec![Value::Number(2.0)]);
    state.borrow_mut().selecting = false;
    state.borrow_mut().selection_finished = true;
    assert_eq!(query(&mut lua), vec![Value::Number(3.0)]);
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    sessions[0]
        .ingest(
            dotaoss_proto::ServerMsg::MatchAborted {
                reason: dotaoss_proto::AbortReason::Stopped,
                stats: None,
            },
            &mut (),
        )
        .unwrap();
    state.borrow_mut().snapshot = Some(Snapshot::capture(&sessions[0]).unwrap());
    assert_eq!(query(&mut lua), vec![Value::Number(7.0)]);
}

fn missing_lookup_fixture(
    measured: bool,
) -> (Lua, Value, Option<crate::statistics::SharedStatistics>) {
    let limits = Limits::DEFAULT.with_fuel_per_call(Limits::DEFAULT.fuel_per_tick);
    let mut lua = crate::engine::open_fallback(limits, support::DEFAULT_KEYS).unwrap();
    let program=lua.load("lookup",b"local n=0; for i=1,100 do if BOT_OBSERVER_MISSING == nil then n=n+1 end end; return n").unwrap();
    lua.pin(program).unwrap();
    let environment = lua.vm().new_table().unwrap();
    lua.pin(Value::Table(environment)).unwrap();
    let meta = lua.vm().new_table().unwrap();
    let key = lua.string(b"__index").unwrap();
    let globals = lua.globals();
    lua.vm().raw_set(meta, key, Value::Table(globals)).unwrap();
    lua.vm().set_metatable(environment, Some(meta)).unwrap();
    let setter = lua.global("setfenv").unwrap();
    lua.call(setter, &[program, Value::Table(environment)])
        .unwrap();
    let state = Shared::new(State::new(
        Team::Radiant,
        &[crate::BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    ));
    let stats = measured.then(crate::statistics::collector);
    state.borrow_mut().statistics = stats.clone();
    undefined_reads::install(&mut lua, state).unwrap();
    (lua, program, stats)
}
#[test]
fn undefined_api_lookup_charges_the_same_bounded_work_with_or_without_collection() {
    // Canonical AST-segment fuel for this fixed namespace fixture in luagee 1.0.1.
    // Keep it independent of the growing API catalogue's startup/interner work.
    const LEGACY_MINIMUM: u64 = 604;
    for measured in [false, true] {
        for budget in [LEGACY_MINIMUM, LEGACY_MINIMUM - 1] {
            let (mut lua, program, stats) = missing_lookup_fixture(measured);
            lua.begin_tick();
            let spend = lua.tick_fuel_left() - budget - support::bare_native_call_fuel();
            let drain = lua
                .function(
                    "budget",
                    Arc::new(move |vm, _| {
                        vm.charge_fuel(spend)?;
                        Ok(0)
                    }),
                )
                .unwrap();
            lua.call(drain, &[]).unwrap();
            assert_eq!(lua.tick_fuel_left(), budget);
            let result = lua.call(program, &[]);
            if budget == LEGACY_MINIMUM {
                assert!(
                    result.is_ok(),
                    "legacy floor, measured={measured}: {result:?}"
                );
                assert_eq!(result.unwrap(), vec![Value::Number(100.0)]);
                assert_eq!(lua.tick_fuel_left(), 0);
                if let Some(stats) = stats {
                    assert_eq!(stats.borrow().undefined_api_reads.names[0].reads, 100);
                }
            } else {
                assert!(matches!(
                    result,
                    Err(crate::engine::Error::Limit(
                        crate::engine::Limit::FuelPerTick
                    ))
                ));
            }
        }
    }
}

/// Fuel a call needs: the exact minimum passes and one less fails with the per-tick limit.
pub(super) fn assert_exact(rig: &mut Rig, label: &str, function: Value, args: &[Value], work: u64) {
    let minimum = support::bare_native_call_fuel() + work;
    for (fuel, passes) in [(minimum - 1, false), (minimum, true)] {
        rig.lua.begin_tick();
        let spend = rig
            .lua
            .tick_fuel_left()
            .checked_sub(fuel + support::bare_native_call_fuel())
            .expect("tick budget");
        let drain = rig
            .lua
            .function(
                "budget",
                Arc::new(move |vm, _| {
                    vm.charge_fuel(spend)?;
                    Ok(0)
                }),
            )
            .expect("drain");
        rig.lua.call(drain, &[]).expect("drain call");
        assert_eq!(rig.lua.tick_fuel_left(), fuel);
        let result = rig.lua.call(function, args);
        if passes {
            assert!(result.is_ok(), "{label} needs {work}: {result:?}");
        } else {
            assert!(
                matches!(
                    result,
                    Err(crate::engine::Error::Limit(
                        crate::engine::Limit::FuelPerTick
                    ))
                ),
                "{label} must fail with {fuel}: {result:?}"
            );
        }
    }
}

fn pin_workshop_calls(rig: &mut Rig, methods: bool, cases: &[(&str, &[Value], u64)]) {
    for &(name, args, work) in cases {
        let function = if methods {
            let key = rig.lua.string(name.as_bytes()).unwrap();
            rig.lua
                .vm()
                .raw_get(rig.state.borrow().unit_methods.unwrap(), key)
                .unwrap()
        } else {
            rig.lua.global(name).unwrap()
        };
        assert_exact(rig, name, function, args, work);
        rig.state.borrow_mut().orders.clear();
    }
}

#[test]
fn workshop_global_queries_and_random_draws_pay_their_full_price() {
    let mut rig = Rig::new(|_, _| {});
    let (units, players, segments, towers, towers_seen) = {
        let state = rig.state.borrow();
        let view = state.snapshot.as_ref().unwrap();
        let towers_seen = view
            .units
            .iter()
            .filter(|known| {
                known.visible
                    && known.unit.hp > 0
                    && known.unit.team == Team::Radiant
                    && known.unit.kind == dotaoss_proto::UnitKind::Tower
            })
            .count() as u64;
        (
            view.units.len() as u64,
            view.players.len() as u64,
            dotaoss_core::lane_polyline(view.map, dotaoss_core::rules::LANE_MID).len() as u64 - 1,
            view.map.radiant_towers.len() as u64,
            towers_seen,
        )
    };
    let key = rig.lua.string(b"item_branches").unwrap();
    let zero = Value::Number(0.0);
    let two = Value::Number(2.0);
    let front = 128 + 32 + 2 * units + 4 * segments + towers_seen * (4 + 2 * segments + towers);
    let item = 8 + 13 + crate::catalogue_keys::ITEM_LOOKUP_FUEL + 1 + 4;
    // Vm::call charges the nested call and one dispatch unit.
    let nested = support::bare_native_call_fuel() + 1;
    pin_workshop_calls(
        &mut rig,
        false,
        &[
            ("GetHeroPickState", &[], 8),
            ("IsTeamPlayer", &[zero], 16 + 3 * players * players),
            ("IsPlayerInHeroSelectionControl", &[zero], 384),
            ("GetItemComponents", &[key], item),
            ("GetLaneFrontLocation", &[two, two, zero], front + 4),
            ("RandomInt", &[zero, two], 8 + nested),
            ("RandomVector", &[two], 8 + nested + 4),
        ],
    );
}

#[test]
fn workshop_unit_queries_and_the_courier_command_pay_before_access() {
    let mut rig = Rig::new(|_, _| {});
    rig.run("bot = GetBot(); courier = GetCourier(0); position = bot:GetLocation()")
        .unwrap();
    let bot = rig.lua.global("bot").unwrap();
    let courier = rig.lua.global("courier").unwrap();
    let position = rig.lua.global("position").unwrap();
    let (units, players) = {
        let state = rig.state.borrow();
        let view = state.snapshot.as_ref().unwrap();
        (view.units.len() as u64, view.players.len() as u64)
    };
    let receiver = HANDLE_FUEL;
    let two = Value::Number(2.0);
    pin_workshop_calls(
        &mut rig,
        true,
        &[
            (
                "GetAbilityInSlot",
                &[bot, Value::Number(-1.0)],
                receiver + 8 + players + units,
            ),
            (
                "WasRecentlyDamagedByAnyHero",
                &[bot, two],
                receiver + 16 + units + players,
            ),
            (
                "WasRecentlyDamagedByTower",
                &[bot, two],
                receiver + 16 + units + players,
            ),
            (
                "IsFacingLocation",
                &[bot, position, two],
                receiver + 16 + 1 + u64::from(units.max(1).ilog2()),
            ),
            (
                "ActionImmediate_Courier",
                &[bot, courier, Value::Number(0.0), Value::Nil],
                2 * receiver + 33 + 5 * (units + players),
            ),
        ],
    );
}
