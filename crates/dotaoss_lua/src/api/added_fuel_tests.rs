use super::*;
use crate::test_support as support;
use crate::{BotSeat, Limits, state::Snapshot};
use dotaoss_proto::{HeroId, SlotId};
fn call(name: &str, fuel: u64) -> Result<Vec<Value>, crate::engine::Error> {
    let full_history = name == "StabilityComplete";
    let name = if full_history {
        "GetMovementDirectionStability"
    } else {
        name
    };
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().unwrap().id;
    let state = Shared::new(State::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    ));
    let mut snapshot = Snapshot::capture(&sessions[0]).unwrap();
    if full_history {
        snapshot.tick = 32;
        let known = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .unwrap();
        for tick in 1..=32 {
            known.direction_history.observe(tick, known.unit.pos);
        }
    }
    state.borrow_mut().snapshot = Some(snapshot);
    let mut lua = crate::engine::open_fallback(
        Limits::DEFAULT.with_fuel_per_tick(fuel),
        support::DEFAULT_KEYS,
    )?;
    let vectors = vector::install(&mut lua).unwrap();
    install(&mut lua, state.clone(), vectors).unwrap();
    let receiver =
        crate::engine::with_vm(&mut lua, |vm| state.borrow_mut().handle(vm, Some(own))).unwrap();
    let key = lua.string(name.as_bytes())?;
    let function = lua
        .vm()
        .raw_get(state.borrow().unit_methods.unwrap(), key)
        .unwrap();
    let mut args = vec![receiver];
    match name {
        "WasRecentlyDamagedByCreep" => args.push(Value::Number(1.0)),
        "GetActualIncomingDamage" => args.extend([Value::Number(100.0), Value::Number(2.0)]),
        "ActionImmediate_SwapItems" => args.extend([Value::Number(0.0), Value::Number(6.0)]),
        _ => {}
    }
    lua.begin_tick();
    lua.call(function, &args)
}
#[test]
fn scalar_observation_queries_charge_their_nonempty_view_work_before_results() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let s = &sessions[0];
    let n = s.entities().len() as u64;
    let p = s.current().unwrap().players.len() as u64;
    let t = s.current().unwrap().talents.len() as u64;
    let receiver = crate::state::HANDLE_FUEL;
    let shared = receiver + 16 + n + p + t + 64;
    for (name, work) in [
        ("GetAbilityPoints", shared),
        ("GetAttackProjectileSpeed", shared),
        ("GetBaseDamageVariance", shared),
        ("GetStashValue", shared),
        ("GetLastHits", shared),
        ("GetDenies", shared),
        ("GetXPNeededToLevel", shared),
        ("GetAttackTarget", receiver + 8 + n + p),
        ("GetActualIncomingDamage", receiver + 16 + n + p),
        ("WasRecentlyDamagedByCreep", receiver + 16 + n + p),
        ("IsBot", receiver + 16 + n + p + 1),
        ("ActionImmediate_SwapItems", receiver + 10),
    ] {
        let minimum = support::bare_native_call_fuel() + work;
        assert!(
            call(name, minimum).is_ok(),
            "{name} minimum {minimum}: {:?}",
            call(name, minimum)
        );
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

mod pins {
    use super::*;
    use crate::api::fuel_tests::assert_exact;
    use crate::api::guard_tests::Rig;

    /// The fuel a call takes above the interpreter's own price for calling a native.
    fn spent(rig: &mut Rig, function: Value, args: &[Value]) -> u64 {
        rig.lua.begin_tick();
        let before = rig.lua.tick_fuel_left();
        rig.lua.call(function, args).expect("call");
        before - rig.lua.tick_fuel_left() - support::bare_native_call_fuel()
    }

    fn global(rig: &mut Rig, name: &str) -> Value {
        rig.lua.global(name).expect("global")
    }

    fn method(rig: &mut Rig, abilities: bool, name: &str) -> Value {
        let table = if abilities {
            rig.state.borrow().ability_methods
        } else {
            rig.state.borrow().unit_methods
        }
        .expect("methods");
        let key = rig.lua.string(name.as_bytes()).expect("name");
        rig.lua.vm().raw_get(table, key).expect("method")
    }

    #[test]
    fn item_cost_charges_bounded_lookup_fuel_for_hits_and_misses() {
        let mut rig = Rig::new(|_, _| {});
        let function = global(&mut rig, "GetItemCost");
        for key in [b"item_branches".as_slice(), b"item_missing", b"\xff"] {
            let arg = rig.lua.string(key).expect("item key");
            let work = crate::catalogue_keys::ITEM_LOOKUP_FUEL + 1;
            assert_exact(&mut rig, "GetItemCost", function, &[arg], work);
        }
    }

    #[test]
    fn ability_lookup_and_level_actions_pay_for_every_received_book_entry() {
        for name in [
            "GetAbilityByName",
            "ActionImmediate_LevelAbility",
            "Action_LevelAbility",
        ] {
            let measure = |extra: usize| {
                let mut rig = Rig::new(|snapshot, own| {
                    extend_ability_book(snapshot, own, extra);
                });
                rig.run("me = GetBot()").unwrap();
                let me = global(&mut rig, "me");
                let miss = rig.lua.string(b"no_such_ability").unwrap();
                let function = method(&mut rig, false, name);
                spent(&mut rig, function, &[me, miss])
            };
            assert_eq!(measure(8) - measure(0), 8, "{name}");
        }
    }

    #[test]
    fn linear_projectiles_pay_even_for_rows_the_filter_discards() {
        let measure = |count| {
            let mut rig = Rig::new(|snapshot, own| {
                snapshot.projectiles = vec![projectile(own, None); count];
            });
            let function = global(&mut rig, "GetLinearProjectiles");
            let work = spent(&mut rig, function, &[]);
            assert_exact(&mut rig, "GetLinearProjectiles", function, &[], work);
            work
        };
        assert_eq!(measure(13) - measure(0), 13);
    }

    #[test]
    fn tracking_projectile_ability_rows_pay_for_the_source_book() {
        let measure = |extra| {
            let mut rig = Rig::new(|snapshot, own| {
                let spell = extend_ability_book(snapshot, own, extra);
                snapshot.projectiles = vec![projectile(
                    own,
                    Some(dotaoss_proto::Inflictor::Ability(spell)),
                )];
            });
            rig.run("me = GetBot()").unwrap();
            let me = global(&mut rig, "me");
            let function = method(&mut rig, false, "GetIncomingTrackingProjectiles");
            spent(&mut rig, function, &[me])
        };
        assert_eq!(measure(8) - measure(0), 8);
    }

    fn extend_ability_book(
        snapshot: &mut Snapshot,
        own: dotaoss_proto::EntityId,
        extra: usize,
    ) -> dotaoss_proto::AbilityId {
        let body = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .unwrap();
        let book = &mut body.unit.abilities;
        let spell = book[0];
        book.extend(std::iter::repeat_n(spell, extra));
        spell.id
    }

    fn projectile(
        own: dotaoss_proto::EntityId,
        inflictor: Option<dotaoss_proto::Inflictor>,
    ) -> dotaoss_proto::ProjectileView {
        dotaoss_proto::ProjectileView {
            id: dotaoss_proto::EntityId::new(99999, 1),
            pos: dotaoss_proto::Vec2::ZERO,
            facing: dotaoss_proto::Angle::default(),
            team: Team::Radiant,
            source: Some(own),
            target: Some(own),
            inflictor,
            seen_by: None,
            model: None,
            disjointable: false,
            homing: true,
        }
    }

    #[test]
    fn item_special_and_damage_reads_pay_for_each_value_entry() {
        let mut rig = Rig::new(|_, _| {});
        let mut measure = |name, item: &dotaoss_core::ItemDef| {
            let id = dotaoss_proto::EntityId::new(99999, 1);
            let identity = abilities::Identity::GroundItem { id, item: item.id };
            let handle = crate::engine::with_vm(&mut rig.lua, |vm| {
                abilities::handle(vm, &mut rig.state.borrow_mut(), Some(identity))
            })
            .expect("item handle");
            let function = method(&mut rig, true, name);
            let key = rig.lua.string(b"not_a_value").unwrap();
            spent(&mut rig, function, &[handle, key])
        };
        let smallest = dotaoss_core::ITEMS
            .iter()
            .filter(|item| !item.retired)
            .min_by_key(|item| item.values.len())
            .unwrap();
        let largest = dotaoss_core::ITEMS
            .iter()
            .filter(|item| !item.retired)
            .max_by_key(|item| item.values.len())
            .unwrap();
        let difference = (largest.values.len() - smallest.values.len()) as u64;
        assert!(difference > 0);
        for name in ["GetSpecialValueInt", "GetAbilityDamage"] {
            assert_eq!(
                measure(name, largest) - measure(name, smallest),
                difference,
                "{name}"
            );
        }
    }

    #[test]
    fn a_controller_request_prices_one_roster_scan_and_two_bounded_queue_copies() {
        for (roster, expected_work) in [(1usize, 83u64), (60, 142)] {
            let mut rig = Rig::new(|snapshot, own| {
                snapshot.units.retain(|known| known.unit.id == own);
                for index in 1..roster {
                    crate::api::guard_tests::add_body(
                        snapshot,
                        own,
                        70000 + index as u32,
                        dotaoss_proto::UnitKind::Hero,
                        Team::Radiant,
                        100,
                    );
                }
                assert_eq!(snapshot.units.len(), roster);
            });
            rig.run("me=GetBot(); pt=Vector(0,0,0)").unwrap();
            let me = global(&mut rig, "me");
            let pt = global(&mut rig, "pt");
            let function = method(&mut rig, false, "Action_MoveDirectly");
            let work = spent(&mut rig, function, &[me, pt]);
            assert!(
                work >= roster as u64 + 64,
                "the scan and bounded copy must be paid: {work}"
            );
            assert!(
                work <= roster as u64 + 96,
                "one scan must not be multiplied by queue capacity: {work}"
            );
            assert_eq!(work, expected_work, "explicit roster {roster} fuel pin");
            assert_exact(
                &mut rig,
                "controller request",
                function,
                &[me, pt],
                expected_work,
            );
        }
    }

    #[test]
    fn declined_controller_requests_pay_for_the_roster_scan_before_the_ownership_error() {
        let mut rig = Rig::new(|snapshot, own| {
            snapshot.units.retain(|known| known.unit.id == own);
            for index in 1..60 {
                crate::api::guard_tests::add_body(
                    snapshot,
                    own,
                    70000 + index,
                    dotaoss_proto::UnitKind::Hero,
                    Team::Dire,
                    100,
                );
            }
            assert_eq!(snapshot.units.len(), 60);
        });
        rig.run("pt=Vector(0,0,0)").unwrap();
        let id = rig
            .state
            .borrow()
            .snapshot
            .as_ref()
            .unwrap()
            .units
            .iter()
            .find(|known| known.unit.id.index() == 70059)
            .unwrap()
            .unit
            .id;
        let foreign = crate::engine::with_vm(&mut rig.lua, |vm| {
            rig.state.borrow_mut().handle(vm, Some(id))
        })
        .unwrap();
        let pt = global(&mut rig, "pt");
        // Error conversion has its own VM cost, independent of the host's lookup price.
        let refusal = rig
            .lua
            .function(
                "ownership_refusal",
                Arc::new(|vm, _| {
                    Err(vm.error("action requires the active bot, its visible living courier or another unit it drives"))
                }),
            )
            .unwrap();
        rig.lua.begin_tick();
        let before = rig.lua.tick_fuel_left();
        assert!(matches!(
            rig.lua.call(refusal, &[]),
            Err(crate::engine::Error::Runtime { .. })
        ));
        let error_call = before - rig.lua.tick_fuel_left();
        for (name, arg, work) in [
            ("Action_MoveDirectly", pt, 142u64),
            ("State::clear_actions", Value::Boolean(false), 108),
        ] {
            // The public clear binding rejects non-hero receivers before it reaches this
            // shared controller operation. Exercise the operation itself for its scan price.
            let function = if name == "State::clear_actions" {
                let shared = rig.state.clone();
                rig.lua
                    .function(
                        "clear_controller",
                        Arc::new(move |vm, _| {
                            shared.borrow_mut().clear_actions(vm, id, false)?;
                            Ok(0)
                        }),
                    )
                    .unwrap()
            } else {
                method(&mut rig, false, name)
            };
            rig.lua.begin_tick();
            let before = rig.lua.tick_fuel_left();
            let result = rig.lua.call(function, &[foreign, arg]);
            assert!(
                matches!(&result,Err(crate::engine::Error::Runtime {message,..}) if message.contains("action requires the active bot, its visible living courier or another unit it drives")),
                "{name}: {result:?}"
            );
            let consumed = before - rig.lua.tick_fuel_left() - error_call;
            assert_eq!(
                consumed, work,
                "{name}: declined60-body lookup still pays its full price"
            );
            for (fuel, exhausts) in [
                (work + support::bare_native_call_fuel() - 1, true),
                (work + error_call, false),
            ] {
                rig.lua.begin_tick();
                let spend = rig.lua.tick_fuel_left() - fuel - support::bare_native_call_fuel();
                let drain = rig
                    .lua
                    .function(
                        "budget",
                        Arc::new(move |vm, _| {
                            vm.charge_fuel(spend)?;
                            Ok(0)
                        }),
                    )
                    .unwrap();
                rig.lua.call(drain, &[]).unwrap();
                let result = rig.lua.call(function, &[foreign, arg]);
                if exhausts {
                    assert!(
                        matches!(
                            result,
                            Err(crate::engine::Error::Limit(
                                crate::engine::Limit::FuelPerTick
                            ))
                        ),
                        "{name}: insufficient fuel must stop before ownership lookup: {result:?}"
                    );
                } else {
                    assert!(
                        matches!(result, Err(crate::engine::Error::Runtime { .. })),
                        "{name}: exact floor reaches the ownership refusal: {result:?}"
                    );
                }
            }
            assert!(rig.state.borrow().orders.is_empty());
            assert_eq!(rig.state.borrow().bots[0].actions[0].queued_len(), 0);
        }
    }

    #[test]
    fn every_other_new_call_charges_its_documented_work_exactly() {
        let mut rig = Rig::new(|_, _| {});
        rig.run("me = GetBot(); ab = me:GetAbilityByName('nevermore_shadowraze1'); pt = Vector(0, 0, 0); path = {pt, pt, pt}")
            .expect("setup");
        let (n, p, ability_lookup, stock, corners) = {
            let state = rig.state.borrow();
            let snapshot = state.snapshot.as_ref().unwrap();
            (
                snapshot.units.len() as u64,
                snapshot.players.len() as u64,
                crate::state::HANDLE_FUEL,
                snapshot.stock.len() as u64,
                snapshot
                    .map
                    .secret_shops
                    .iter()
                    .map(|shop| shop.corners.len() as u64)
                    .sum::<u64>(),
            )
        };
        let receiver = crate::state::HANDLE_FUEL;
        let me = global(&mut rig, "me");
        let ab = global(&mut rig, "ab");
        let pt = global(&mut rig, "pt");
        let path = global(&mut rig, "path");

        // The price of making a Vector, and of an empty result table, are the interpreter's.
        let vector = {
            let make = rig.vectors;
            let function = rig
                .lua
                .function(
                    "vector",
                    Arc::new(move |vm, _| {
                        make.location(vm, dotaoss_proto::Vec2::ZERO)?;
                        Ok(0)
                    }),
                )
                .unwrap();
            spent(&mut rig, function, &[])
        };
        let table = {
            let function = rig
                .lua
                .function(
                    "table",
                    Arc::new(|vm, _| {
                        vm.new_table()?;
                        Ok(0)
                    }),
                )
                .unwrap();
            spent(&mut rig, function, &[])
        };
        let key = rig.lua.string(b"item_branches").unwrap();
        let unit_lookup = 1 + u64::from(n.max(1).ilog2());
        let ability_work = 16 + ability_lookup + unit_lookup + p;
        let scan = 16 + n + p;
        let creeps = receiver + 16 + p + n * (1 + u64::from(n.max(1).ilog2())) / 2 + table;
        let seconds = Value::Number(5.0);
        let cases: Vec<(&str, Value, Vec<Value>, u64)> = vec![
            (
                "GetItemStockCount",
                global(&mut rig, "GetItemStockCount"),
                vec![key],
                8 + 13 + crate::catalogue_keys::ITEM_LOOKUP_FUEL + 1 + stock,
            ),
            (
                "GetChannelTime",
                method(&mut rig, true, "GetChannelTime"),
                vec![ab],
                ability_work,
            ),
            (
                "IsInAbilityPhase",
                method(&mut rig, true, "IsInAbilityPhase"),
                vec![ab],
                ability_work,
            ),
            (
                "GetPowerTreadsStat",
                method(&mut rig, true, "GetPowerTreadsStat"),
                vec![ab],
                ability_work,
            ),
            (
                "GetExtrapolatedLocation",
                method(&mut rig, false, "GetExtrapolatedLocation"),
                vec![me, Value::Number(1.0)],
                receiver + 16 + n + vector,
            ),
            (
                "WasRecentlyDamagedByHero",
                method(&mut rig, false, "WasRecentlyDamagedByHero"),
                vec![me, me, seconds],
                2 * receiver + scan,
            ),
            (
                "GetNearbyLaneCreeps",
                method(&mut rig, false, "GetNearbyLaneCreeps"),
                vec![me, Value::Number(500.0), Value::Boolean(true)],
                creeps,
            ),
            (
                "GetNearbyNeutralCreeps",
                method(&mut rig, false, "GetNearbyNeutralCreeps"),
                vec![me, Value::Number(500.0)],
                creeps,
            ),
            (
                "GetHeightLevel",
                global(&mut rig, "GetHeightLevel"),
                vec![pt],
                8,
            ),
            ("GetTimeOfDay", global(&mut rig, "GetTimeOfDay"), vec![], 8),
            (
                "GetItemSlotType",
                method(&mut rig, false, "GetItemSlotType"),
                vec![me, Value::Number(0.0)],
                8 + receiver + n,
            ),
            (
                "DistanceFromSecretShop",
                method(&mut rig, false, "DistanceFromSecretShop"),
                vec![me],
                receiver + 16 + n + corners,
            ),
            (
                "GetTreeLocation",
                global(&mut rig, "GetTreeLocation"),
                vec![Value::Number(0.0)],
                8 + vector,
            ),
            (
                "ActionQueue_MoveToLocation",
                method(&mut rig, false, "ActionQueue_MoveToLocation"),
                vec![me, pt],
                receiver + 8 + 16 + n + 2 * 32 + 1,
            ),
            (
                "Action_MovePath",
                method(&mut rig, false, "Action_MovePath"),
                vec![me, path],
                // Prepaid 8 per waypoint, plus the interpreter's own fuel for each of the
                // MAX + 1 slots it reads (the extra one finds a path that is too long).
                receiver
                    + 16
                    + 8 * dotaoss_core::rules::MAX_QUEUED_ORDERS as u64
                    + (dotaoss_core::rules::MAX_QUEUED_ORDERS as u64 + 1)
                    + 16
                    + n
                    + 2 * 32
                    + 3,
            ),
            (
                "Action_UseAbilityOnTree",
                method(&mut rig, false, "Action_UseAbilityOnTree"),
                vec![me, ab, Value::Number(0.0)],
                receiver + crate::state::HANDLE_FUEL + n + p + 16 + n + 2 * 32 + 1,
            ),
        ];
        for (label, function, args, work) in cases {
            assert_exact(&mut rig, label, function, &args, work);
            rig.state.borrow_mut().orders.clear();
        }

        // The sight ground is prepared outside script execution, as in LuaTeam. A visibility query then
        // costs a script the same whether its cell was asked about before or not.
        {
            let mut state = rig.state.borrow_mut();
            let snapshot = state.snapshot.take().unwrap();
            state.prepare_sight(&snapshot);
            state.snapshot = Some(snapshot);
        }
        let visible = global(&mut rig, "IsLocationVisible");
        let scan = 16;
        assert_exact(
            &mut rig,
            "IsLocationVisible (prepared)",
            visible,
            &[pt],
            scan,
        );
        assert_exact(&mut rig, "IsLocationVisible (cached)", visible, &[pt], scan);
        // Nor does it cost more when a sweep of the map has it lit at once.
        for cell in 1..=usize::from(crate::cell_sight::SINGLE_CELLS) + 1 {
            let at = dotaoss_core::CellGrid::cell_center((cell, 0));
            let at = crate::engine::with_vm(&mut rig.lua, |vm| rig.vectors.location(vm, at))
                .expect("a vector");
            assert_exact(&mut rig, "IsLocationVisible (sweep)", visible, &[at], scan);
        }
    }

    fn declined_rig() -> Rig {
        use crate::api::guard_tests::{LANE, add_body, treads_item};
        let mut rig = Rig::new(|snapshot, own| {
            add_body(snapshot, own, 70_001, LANE, Team::Dire, 100);
            add_body(snapshot, own, 70_021, LANE, Team::Radiant, 50);
            add_body(
                snapshot,
                own,
                70_002,
                dotaoss_proto::UnitKind::Hero,
                Team::Dire,
                200,
            );
            let enemy = snapshot
                .units
                .iter_mut()
                .find(|known| known.unit.id.index() == 70_002)
                .unwrap();
            enemy.unit.owner = Some(SlotId::of::<1>());
            enemy.unit.hero = Some(HeroId::SHADOW_FIEND);
            enemy.unit.items = vec![Some(treads_item(Some(dotaoss_proto::Attribute::Agility)))];
            let enemy_id = enemy.unit.id;
            snapshot
                .players
                .iter_mut()
                .find(|player| player.team == Team::Dire)
                .unwrap()
                .unit = Some(enemy_id);
            let me = snapshot
                .units
                .iter_mut()
                .find(|known| known.unit.id == own)
                .unwrap();
            me.unit.items = vec![Some(treads_item(None))];
            snapshot
                .players
                .iter_mut()
                .find(|player| player.unit == Some(own))
                .unwrap()
                .stash = None;
        });
        rig.run(
            "me = GetBot(); courier = GetCourier(0); foe = GetUnitList(UNIT_LIST_ENEMY_CREEPS)[1]; ally = GetUnitList(UNIT_LIST_ALLIED_CREEPS)[1]; enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]; own_treads = me:GetItemInSlot(0); their_treads = enemy:GetItemInSlot(0)",
        )
        .expect("setup");
        for index in [70_001, 70_002] {
            rig.hide(index);
        }
        rig
    }

    type DeclineCase = (&'static str, Value, Vec<Value>, u64);

    fn damage_and_item_declines(
        rig: &mut Rig,
        receiver: u64,
        n: u64,
        p: u64,
        ability_work: u64,
    ) -> [DeclineCase; 6] {
        let me = global(rig, "me");
        let foe = global(rig, "foe");
        let own_treads = global(rig, "own_treads");
        let their_treads = global(rig, "their_treads");
        let courier = global(rig, "courier");
        [
            (
                "ActionImmediate_Courier_action_unavailable",
                method(rig, false, "ActionImmediate_Courier"),
                vec![me, courier, Value::Number(8.0)],
                2 * receiver + 32 + 5 * (n + p),
            ),
            (
                "GetActualIncomingDamage_target_not_seen",
                method(rig, false, "GetActualIncomingDamage"),
                vec![foe, Value::Number(100.0), Value::Number(2.0)],
                receiver + 16 + n + p,
            ),
            (
                "GetAttackTarget_target_not_seen",
                method(rig, false, "GetAttackTarget"),
                vec![foe],
                receiver + 8 + n + p,
            ),
            (
                "GetPowerTreadsStat_item_not_seen",
                method(rig, true, "GetPowerTreadsStat"),
                vec![their_treads],
                ability_work,
            ),
            (
                "GetPowerTreadsStat_mode_not_received",
                method(rig, true, "GetPowerTreadsStat"),
                vec![own_treads],
                ability_work,
            ),
            (
                "GetEstimatedDamageToTarget_unit_not_seen",
                method(rig, false, "GetEstimatedDamageToTarget"),
                vec![
                    me,
                    Value::Boolean(false),
                    foe,
                    Value::Number(1.0),
                    Value::Number(1.0),
                ],
                2 * receiver + 4 * (n + p),
            ),
        ]
    }

    fn history_and_stash_declines(
        rig: &mut Rig,
        receiver: u64,
        scan: u64,
        shared: u64,
    ) -> [DeclineCase; 9] {
        let me = global(rig, "me");
        let foe = global(rig, "foe");
        let enemy = global(rig, "enemy");
        let five = Value::Number(5.0);
        [
            (
                "WasRecentlyDamagedByCreep_not_a_bot_teammate",
                method(rig, false, "WasRecentlyDamagedByCreep"),
                vec![foe, five],
                receiver + scan,
            ),
            (
                "WasRecentlyDamagedByAnyHero_not_a_bot_teammate",
                method(rig, false, "WasRecentlyDamagedByAnyHero"),
                vec![foe, five],
                receiver + scan,
            ),
            (
                "WasRecentlyDamagedByTower_not_a_bot_teammate",
                method(rig, false, "WasRecentlyDamagedByTower"),
                vec![foe, five],
                receiver + scan,
            ),
            (
                "WasRecentlyDamagedByHero_not_a_bot_teammate",
                method(rig, false, "WasRecentlyDamagedByHero"),
                vec![foe, me, five],
                2 * receiver + scan,
            ),
            (
                "GetStashValue_not_a_bot_teammate",
                method(rig, false, "GetStashValue"),
                vec![enemy],
                shared,
            ),
            (
                "GetStashValue_stash_not_received",
                method(rig, false, "GetStashValue"),
                vec![me],
                shared,
            ),
            (
                "GetLastHits_not_told",
                method(rig, false, "GetLastHits"),
                vec![enemy],
                shared,
            ),
            (
                "GetDenies_not_told",
                method(rig, false, "GetDenies"),
                vec![enemy],
                shared,
            ),
            (
                "GetXPNeededToLevel_not_told",
                method(rig, false, "GetXPNeededToLevel"),
                vec![enemy],
                shared,
            ),
        ]
    }

    fn nearby_creep_declines(rig: &mut Rig, creeps: u64) -> [DeclineCase; 4] {
        let foe = global(rig, "foe");
        let ally = global(rig, "ally");
        let radius = Value::Number(500.0);
        [
            (
                "GetNearbyLaneCreeps_not_seen",
                method(rig, false, "GetNearbyLaneCreeps"),
                vec![foe, radius, Value::Boolean(true)],
                creeps,
            ),
            (
                "GetNearbyLaneCreeps_not_a_bot",
                method(rig, false, "GetNearbyLaneCreeps"),
                vec![ally, radius, Value::Boolean(true)],
                creeps,
            ),
            (
                "GetNearbyNeutralCreeps_not_seen",
                method(rig, false, "GetNearbyNeutralCreeps"),
                vec![foe, radius],
                creeps,
            ),
            (
                "GetNearbyNeutralCreeps_not_a_bot",
                method(rig, false, "GetNearbyNeutralCreeps"),
                vec![ally, radius],
                creeps,
            ),
        ]
    }

    #[test]
    fn every_declined_branch_charges_the_price_of_the_answering_branch() {
        let mut rig = declined_rig();
        let (n, p, t, ability_lookup) = {
            let state = rig.state.borrow();
            let snapshot = state.snapshot.as_ref().unwrap();
            (
                snapshot.units.len() as u64,
                snapshot.players.len() as u64,
                snapshot.talents.len() as u64,
                crate::state::HANDLE_FUEL,
            )
        };
        let receiver = crate::state::HANDLE_FUEL;
        let table = {
            let function = rig
                .lua
                .function(
                    "table",
                    Arc::new(|vm, _| {
                        vm.new_table()?;
                        Ok(0)
                    }),
                )
                .unwrap();
            spent(&mut rig, function, &[])
        };
        let unit_lookup = 1 + u64::from(n.max(1).ilog2());
        let ability_work = 16 + ability_lookup + unit_lookup + p;
        let scan = 16 + n + p;
        let shared = receiver + scan + t + 64;
        let creeps = receiver + 16 + p + n * (1 + u64::from(n.max(1).ilog2())) / 2 + table;
        let mut cases = damage_and_item_declines(&mut rig, receiver, n, p, ability_work).to_vec();
        cases.extend(history_and_stash_declines(&mut rig, receiver, scan, shared));
        cases.extend(nearby_creep_declines(&mut rig, creeps));
        // Every key the host can count appears here once; a new key must be pinned too.
        let mut keys: Vec<_> = cases.iter().map(|case| case.0).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            crate::api::guard_tests::DECLINED_KEYS,
            "the keys pinned are the keys documented"
        );
        for (key, function, args, work) in cases {
            assert_exact(&mut rig, key, function, &args, work);
            assert!(
                rig.declined().iter().any(|(name, _)| name == key),
                "{key} was not counted: {:?}",
                rig.declined()
            );
        }
    }
}

#[test]
fn direction_history_queries_pay_for_the_full_window_before_answer_or_decline() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let units = sessions[0].entities().len() as u64;
    let host = crate::state::HANDLE_FUEL + 8 + units + 32 * 32;
    let minimum = support::bare_native_call_fuel() + host;
    for name in ["GetMovementDirectionStability", "StabilityComplete"] {
        let result = call(name, minimum);
        assert!(result.is_ok(), "{name} exact minimum {minimum}: {result:?}");
        assert_eq!(
            result.unwrap(),
            if name == "StabilityComplete" {
                vec![Value::Number(1.0)]
            } else {
                vec![Value::Number(0.0)]
            }
        );
        assert!(
            matches!(
                call(name, minimum - 1),
                Err(crate::engine::Error::Limit(
                    crate::engine::Limit::FuelPerTick
                ))
            ),
            "{name} must reject one fuel below its full window price"
        );
    }
}

#[test]
fn solo_mid_side_lane_front_does_not_pay_mid_lane_fuel() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let snapshot = Snapshot::capture(&sessions[0]).unwrap();
    let units = snapshot.units.len() as u64;
    for (lua_lane, core_lane) in [
        (1.0_f64, dotaoss_core::rules::LANE_TOP),
        (3.0_f64, dotaoss_core::rules::LANE_BOT),
    ] {
        let state = Shared::new(State::new(
            Team::Radiant,
            &[BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        ));
        state.borrow_mut().snapshot = Some(Snapshot::capture(&sessions[0]).unwrap());
        let mut lua = crate::engine::open_fallback(Limits::DEFAULT, support::DEFAULT_KEYS).unwrap();
        let vectors = vector::install(&mut lua).unwrap();
        install(&mut lua, state, vectors).unwrap();
        let key = lua.string(b"GetLaneFrontAmount").unwrap();
        let globals = lua.globals();
        let function = lua.vm().raw_get(globals, key).unwrap();
        let before = lua.tick_fuel_left();
        let args = [
            Value::Number(2.0),
            Value::Number(lua_lane),
            Value::Boolean(true),
        ];
        lua.call(function, &args).unwrap();
        let spent = before - lua.tick_fuel_left() - support::bare_native_call_fuel();
        let segments = dotaoss_core::lane_polyline(snapshot.map, core_lane)
            .len()
            .saturating_sub(1) as u64;
        let expected_single_lane = 128 + 32 + 2 * units + 4 * segments;
        assert_eq!(
            spent, expected_single_lane,
            "Solo Mid lane {core_lane} must not pay mid-lane other_lanes fuel"
        );
    }
}
