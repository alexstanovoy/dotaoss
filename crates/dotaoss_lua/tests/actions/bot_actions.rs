use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, EventKind, Fixed, HeroId, Order, SlotId, Team, Vec2};

fn seen_unit(session: &dotaoss_bot_sdk::BotSession, slot: u8) -> dotaoss_proto::EntityId {
    session
        .current()
        .unwrap()
        .player(SlotId::new(slot).expect("slot"))
        .unwrap()
        .unit
        .unwrap()
}

fn host(source: &[u8]) -> LuaTeam {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "controller",
        source,
    )
    .unwrap();
    lua
}
fn step(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [dotaoss_bot_sdk::BotSession],
    orders: &[IssuedOrder],
) -> Vec<Vec<dotaoss_proto::ServerMsg>> {
    let outgoing: Vec<_> = orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    let streams = local.step(&[&outgoing, &[]]).unwrap();
    for (session, stream) in sessions.iter_mut().zip(&streams) {
        support::fold(session, stream.clone());
    }
    streams
}
#[test]
fn a_direct_move_is_the_controllers_current_action_while_the_unit_walks() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua=host(b"local issued=false function Think() local b=GetBot() if not issued then b:Action_MoveDirectly(b:GetLocation()+Vector(256,0,0));issued=true end assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO_DIRECTLY) end");
    for _ in 0..3 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        step(&mut local, &mut sessions, &turn.bots[0].orders);
    }
}
#[test]
fn queued_attack_once_launches_one_attack_then_the_queued_move_reaches_its_target() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let at = support::OPEN_MID;
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Teleport { at }),
            IssuedOrder::cheat(Cheat::CreateCreeps {
                enemy: true,
                at: at + Vec2::from_ints(224, 0),
            }),
        ],
    );
    let own = sessions[0].own_hero().unwrap().id;
    let destination = at + Vec2::from_ints(0, -512);
    let mut lua=host(b"local issued=false function Think() if not issued then local b=GetBot();local c=b:GetNearbyCreeps(800,true);assert(#c>0);b:ActionQueue_AttackUnit(c[1],true);b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(0,-512,0));issued=true end end");
    let mut launches = 0;
    let mut arrived = false;
    let mut launch_tick = None;
    let mut damage_tick = None;
    let mut queued_move_tick = None;
    for _ in 0..180 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        if turn.bots[0].orders.iter().any(|issued| {
            issued.unit_order()
                == Some(&Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(destination),
                })
        }) {
            queued_move_tick = Some(sessions[0].current().unwrap().tick);
        }
        let streams = step(&mut local, &mut sessions, &turn.bots[0].orders);
        for message in &streams[0] {
            if let dotaoss_proto::ServerMsg::Tick(rec) = message {
                let count = rec
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(event, EventKind::AttackLaunched { attacker, .. } if *attacker == own)
                    })
                    .count();
                launches += count;
                if count > 0 {
                    launch_tick.get_or_insert(rec.tick);
                }
                if rec.events.iter().any(|event| {
                    matches!(event, EventKind::Damaged { source: Some(source), .. } if *source == own)
                }) {
                    damage_tick.get_or_insert(rec.tick);
                }
            }
        }
        arrived |= sessions[0]
            .own_hero()
            .unwrap()
            .pos
            .within(destination, Fixed::from_int(16));
    }
    assert_eq!(launches, 1, "exactly one attack before the queued move");
    assert!(
        damage_tick > launch_tick,
        "the ranged projectile has a real flight before damage"
    );
    assert_eq!(
        queued_move_tick, damage_tick,
        "the queued move begins after observed damage, not launch"
    );
    assert!(
        arrived,
        "client action queue must advance from the shot to the move"
    );
}

#[test]
fn an_attack_the_host_did_not_send_is_given_again_once_forgotten() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let at = support::OPEN_MID;
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Teleport { at }),
            IssuedOrder::cheat(Cheat::CreateCreeps {
                enemy: true,
                at: at + Vec2::from_ints(224, 0),
            }),
        ],
    );
    let mut lua = host(b"function Think() local b=GetBot();b:Action_AttackUnit(b:GetNearbyCreeps(800,true)[1],false) end");
    let mut given = |lua: &mut LuaTeam| {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        step(&mut local, &mut sessions, &[]);
        turn.bots[0].orders.len()
    };
    assert_eq!([given(&mut lua), given(&mut lua)], [1, 0]);
    lua.forget_hero_actions();
    assert_eq!(given(&mut lua), 1);
}

#[test]
fn clearing_without_stop_keeps_the_unit_order_but_not_the_controller_queue() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();if frame==1 then assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_IDLE);b:Action_MoveDirectly(b:GetLocation()+Vector(256,0,0));assert(b:NumQueuedActions()==1);assert(b:GetQueuedActionType(0)==BOT_ACTION_TYPE_MOVE_TO_DIRECTLY) elseif frame==2 then assert(b:NumQueuedActions()==0);assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO_DIRECTLY);b:Action_ClearActions(false);assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_IDLE) elseif frame==3 then b:Action_ClearActions(true) end end"#);
    let first = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&first);
    step(&mut local, &mut sessions, &first.bots[0].orders);
    let before = sessions[0].own_hero().unwrap().pos;
    let second = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&second);
    assert!(second.bots[0].orders.is_empty());
    step(&mut local, &mut sessions, &second.bots[0].orders);
    assert_ne!(
        sessions[0].own_hero().unwrap().pos,
        before,
        "false did not send Stop to the still moving unit"
    );
    let third = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&third);
    assert_eq!(
        third.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::None
        })]
    );
}
#[test]
fn another_bodys_pending_action_reserves_its_outbox_slot_before_a_stop() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua=host(br#"function Think() local b=GetBot();for i=1,63 do b:ActionImmediate_SwapItems(0,1) end local courier=GetCourier(0);assert(courier);courier:Action_MoveDirectly(courier:GetLocation()+Vector(128,0,0));local ok,why=pcall(b.Action_ClearActions,b,true);assert(not ok and string.find(tostring(why),'order limit exceeded',1,true)) end"#);
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 64);
    assert_eq!(
        turn.bots[0]
            .orders
            .iter()
            .filter(|order| order.unit_selector().is_some()
                && matches!(order.unit_order().cloned(), Some(Order::Move { .. })))
            .count(),
        1
    );
    assert_eq!(
        turn.bots[0]
            .orders
            .iter()
            .filter(|order| matches!(order.unit_order().cloned(), Some(Order::Swap { .. })))
            .count(),
        63
    );
}

#[test]
fn a_dead_target_releases_the_next_client_action() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let at = support::OPEN_MID;
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Teleport { at }),
            IssuedOrder::cheat(Cheat::CreateCreeps {
                enemy: true,
                at: at + Vec2::from_ints(224, 0),
            }),
        ],
    );
    let mut lua=host(b"local started=false function Think() local b=GetBot();if not started then b:ActionQueue_AttackUnit(b:GetNearbyCreeps(800,true)[1],false);b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(0,512,0));started=true else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO);assert(b:NumQueuedActions()==0) end end");
    let first = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&first);
    step(&mut local, &mut sessions, &first.bots[0].orders);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::KillCreeps {
            which: dotaoss_proto::CreepSide::Dire,
        })],
    );
    let second = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&second);
    assert_eq!(
        second.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(at + Vec2::from_ints(0, 512))
        })]
    );
}
#[test]
fn an_ability_action_remains_current_during_cast_and_finishes_when_it_ends() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::MaxAbilities)],
    );
    let mut lua=host(b"local started=false function Think() local b=GetBot();local a=b:GetAbilityByName('nevermore_shadowraze1');if not started then b:Action_UseAbility(a);assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_USE_ABILITY);started=true elseif a:GetCooldownTimeRemaining()>0 then assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_IDLE) else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_USE_ABILITY) end end");
    let mut casting = false;
    let mut cast = false;
    for _ in 0..60 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        step(&mut local, &mut sessions, &turn.bots[0].orders);
        casting |= sessions[0]
            .own_hero()
            .unwrap()
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint);
        cast |= sessions[0]
            .recent_events()
            .iter()
            .any(|event| matches!(event.kind, EventKind::AbilityCast { .. }));
    }
    assert!(
        casting && cast,
        "the fixture must traverse a real cast and effect"
    );
}

#[test]
fn a_queued_allied_attack_releases_tower_aggro_through_the_real_order_path() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let tower_at = sessions[0]
        .map()
        .dire_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 1)
        .unwrap()
        .2;
    let at = tower_at - Vec2::from_ints(400, 0);
    let ally_at = tower_at - Vec2::from_ints(300, 0);
    let ours: Vec<_> = [
        Cheat::Teleport { at },
        Cheat::CreateCreeps {
            enemy: false,
            at: ally_at,
        },
    ]
    .into_iter()
    .map(|cheat| crate::support::issue(&mut sessions[0], IssuedOrder::cheat(cheat)))
    .collect();
    let theirs = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::cheat(Cheat::Teleport {
            at: tower_at - Vec2::from_ints(450, 0),
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&ours, &[theirs]]).unwrap())
    {
        support::fold(session, stream);
    }
    let hero = sessions[0].own_hero().unwrap().id;
    let enemy = seen_unit(&sessions[0], 1);
    let tower = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| {
            unit.team == Team::Dire
                && unit.kind == dotaoss_proto::UnitKind::Tower
                && unit.pos == tower_at
        })
        .unwrap()
        .id;
    let ally = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|unit| unit.team == Team::Radiant && dotaoss_core::kind_def(unit.kind).creep)
        .min_by_key(|unit| (unit.pos.distance_squared(at), unit.id))
        .unwrap()
        .id;
    let amount =
        u16::try_from(sessions[0].current().unwrap().unit(ally).unwrap().hp * 2 / 3).unwrap();
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(enemy),
            }),
            IssuedOrder::cheat(Cheat::Damage {
                target: dotaoss_proto::Target::Unit(ally),
                amount: dotaoss_proto::CheatDamage::new(amount).expect("damage within bounds"),
                kind: dotaoss_proto::DamageKind::Pure,
            }),
        ],
    );
    let mark = sessions[0].current().unwrap().unit(ally).unwrap();
    assert!(
        mark.hp < mark.max_hp / 2,
        "a deniable ally: {} / {}",
        mark.hp,
        mark.max_hp
    );
    assert_eq!(
        sessions[0]
            .current()
            .unwrap()
            .aggro
            .iter()
            .find(|aggro| aggro.unit == tower)
            .and_then(|aggro| aggro.target),
        Some(hero),
        "the attack on an enemy hero must first draw the tower"
    );
    let mut lua=host(b"local issued=false function Think() if not issued then local b=GetBot();local target=nil;for _,c in ipairs(b:GetNearbyCreeps(800,false)) do if c:GetHealth()<c:GetMaxHealth()/2 then target=c;break end end assert(target,'a damaged allied creep is required');b:ActionQueue_AttackUnit(target,true);b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(0,256,0));issued=true end end");
    let first = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&first);
    step(&mut local, &mut sessions, &first.bots[0].orders);
    let after = sessions[0]
        .current()
        .unwrap()
        .aggro
        .iter()
        .find(|aggro| aggro.unit == tower)
        .and_then(|aggro| aggro.target);
    assert!(
        after.is_some() && after != Some(hero),
        "the allied attack intent must release the hero to another tower target: {after:?}"
    );
    let mut moved = false;
    for _ in 0..90 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        moved |= turn.bots[0].orders.iter().any(|issued| {
            matches!(
                issued.unit_order().cloned(),
                Some(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(_)
                })
            )
        });
        step(&mut local, &mut sessions, &turn.bots[0].orders);
    }
    assert!(moved, "the observed deny hit must release the queued move");
}

#[test]
fn a_death_and_respawn_between_thinks_cannot_keep_the_old_controller_tail() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mut lua=host(b"local issued=false function Think() local b=GetBot();if not issued then b:Action_MoveToLocation(Vector(0,0,0));b:ActionQueue_MoveToLocation(Vector(256,0,0));issued=true else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_IDLE);assert(b:NumQueuedActions()==0) end end");
    let first = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&first);
    step(&mut local, &mut sessions, &first.bots[0].orders);
    let before = sessions[0].own_hero().unwrap().id;
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Suicide),
            IssuedOrder::cheat(Cheat::Respawn),
        ],
    );
    assert_eq!(
        sessions[0].own_hero().unwrap().id,
        before,
        "the stream reuses this hero body across respawn"
    );
    let next = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&next);
    assert!(next.bots[0].orders.is_empty());
}

#[test]
fn the_thirty_third_waiting_entry_is_rejected_without_changing_the_first_thirty_two() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();if frame==1 then for i=1,32 do b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256+i,0,0)) end local ok,why=pcall(b.ActionQueue_MoveToLocation,b,Vector(0,0,0));assert(not ok and string.find(tostring(why),'bot action queue limit exceeded',1,true));assert(b:NumQueuedActions()==32);assert(b:GetQueuedActionType(31)==BOT_ACTION_TYPE_MOVE_TO);assert(b:GetQueuedActionType(32)==-1) else assert(b:NumQueuedActions()==31) end end"#);
    for _ in 0..2 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        step(&mut local, &mut sessions, &turn.bots[0].orders);
    }
}
#[test]
fn a_couriers_waiting_move_is_independent_of_the_heros_queue() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let courier = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| {
            unit.kind == dotaoss_proto::UnitKind::Courier && unit.owner == Some(SlotId::of::<0>())
        })
        .unwrap()
        .id;
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();local c=GetCourier(0);if frame==1 then c:Action_MoveDirectly(c:GetLocation()+Vector(512,0,0));c:ActionQueue_MoveToLocation(c:GetLocation()+Vector(512,256,0));b:Action_MoveDirectly(b:GetLocation()+Vector(256,0,0));assert(c:NumQueuedActions()==2);assert(b:NumQueuedActions()==1) else assert(c:NumQueuedActions()==1);assert(b:NumQueuedActions()==0);assert(c:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO_DIRECTLY) end end"#);
    for frame in 0..2 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        if frame == 0 {
            assert_eq!(turn.bots[0].orders.len(), 2);
            assert!(
                turn.bots[0]
                    .orders
                    .iter()
                    .any(|order| order.unit_selector() == Some(courier))
            );
            assert!(
                turn.bots[0]
                    .orders
                    .iter()
                    .any(|order| order.unit_selector().is_none())
            );
        }
        step(&mut local, &mut sessions, &turn.bots[0].orders);
    }
}
#[test]
fn a_hero_that_stays_dead_has_no_current_or_waiting_action_on_later_ticks() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();if frame==1 then b:Action_MoveDirectly(b:GetLocation()+Vector(512,0,0));b:ActionQueue_MoveToLocation(Vector(0,256,0)) else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_IDLE);assert(b:NumQueuedActions()==0) end end"#);
    let turn = lua.think(&sessions[0]).unwrap();
    assert!(turn.failures.is_empty());
    step(&mut local, &mut sessions, &turn.bots[0].orders);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::Suicide)],
    );
    for _ in 0..5 {
        assert!(
            !sessions[0].current().unwrap().players[0]
                .respawn_left
                .is_zero()
        );
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        assert!(turn.bots[0].orders.is_empty());
        step(&mut local, &mut sessions, &[]);
    }
}
#[test]
fn arriving_at_an_attack_move_releases_the_waiting_move() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();if frame==1 then b:Action_AttackMove(b:GetLocation());b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0)) else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO);assert(b:NumQueuedActions()==0) end end"#);
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    step(&mut local, &mut sessions, &first.bots[0].orders);
    let next = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&next);
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal)
        })]
    );
}
#[test]
fn an_unidentified_effect_releases_the_waiting_move_at_its_five_second_bound() {
    use dotaoss_bot_sdk::bot_actions::{BotAction, BotActionMode, BotActionType, BotActions};
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let hero = sessions[0].own_hero().unwrap();
    let goal = hero.pos + Vec2::from_ints(128, 0);
    let mut controller = BotActions::default();
    controller.bind(Some(hero.id));
    assert_eq!(dotaoss_proto::AbilitySlot::new(255), None);
    controller
        .request(
            BotAction {
                kind: BotActionType::UseAbility,
                order: Order::Cast {
                    slot: dotaoss_proto::AbilitySlot::of::<7>(),
                    target: dotaoss_proto::Target::None,
                },
                effect: None,
                once: false,
            },
            BotActionMode::Queue,
        )
        .unwrap();
    controller
        .request(
            BotAction {
                kind: BotActionType::MoveTo,
                order: Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(goal),
                },
                effect: None,
                once: false,
            },
            BotActionMode::Queue,
        )
        .unwrap();
    let started = sessions[0].current().unwrap().tick;
    let first = controller.start_ready(&sessions[0]).unwrap();
    step(&mut local, &mut sessions, &[IssuedOrder::hero(first)]);
    let bound = 5 * dotaoss_core::rules::TICKS_PER_SECOND;
    for elapsed in 1..=bound {
        assert_eq!(
            sessions[0].current().unwrap().tick.index() - started.index(),
            elapsed
        );
        let order = controller.update(&sessions[0]);
        if elapsed < bound {
            assert!(order.is_none());
            step(&mut local, &mut sessions, &[]);
        } else {
            assert_eq!(
                order,
                Some(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(goal)
                })
            );
            step(
                &mut local,
                &mut sessions,
                &[IssuedOrder::hero(order.unwrap())],
            );
        }
    }
}

#[test]
fn an_instant_item_application_releases_its_tail_only_for_its_own_caster() {
    use dotaoss_proto::{ItemId, ItemSlot, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let at = sessions[0].own_hero().unwrap().pos;
    let setup: Vec<Vec<_>> = (0..2)
        .map(|index| {
            let mut cheats = vec![
                Cheat::Item {
                    item: ItemId::MANGO,
                },
                Cheat::SetPools {
                    health: dotaoss_proto::CheatHealthPct::of::<100>(),
                    mana: dotaoss_proto::CheatManaPct::of::<10>(),
                },
            ];
            if index == 1 {
                cheats.push(Cheat::Teleport {
                    at: at + Vec2::from_ints(224, 0),
                });
            }
            cheats
                .into_iter()
                .map(|cheat| crate::support::issue(&mut sessions[index], IssuedOrder::cheat(cheat)))
                .collect()
        })
        .collect();
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&setup[0], &setup[1]]).unwrap())
    {
        support::fold(session, stream);
    }
    let own = sessions[0].own_hero().unwrap().id;
    let enemy = seen_unit(&sessions[0], 1);
    assert!(sessions[0].current().unwrap().unit(enemy).is_some());
    let mut lua=host(br#"local frame=0 function Think() frame=frame+1;local b=GetBot();if frame==1 then b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0)) elseif frame==2 then assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_USE_ABILITY,'another caster must not finish our action');assert(b:NumQueuedActions()==1) else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO,'our instant item effect must release the queued move');assert(b:NumQueuedActions()==0) end end"#);
    let first = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&first);
    assert_eq!(first.bots[0].orders.len(), 1);
    let enemy_use = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[], &[enemy_use]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert!(sessions[0].recent_events().iter().any(|event|matches!(event.kind,EventKind::ItemUsed {caster:Some(id),item:ItemId::MANGO,..} if id==enemy)));
    let other = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&other);
    assert!(other.bots[0].orders.is_empty());
    step(&mut local, &mut sessions, &first.bots[0].orders);
    assert!(sessions[0].recent_events().iter().any(|event|matches!(event.kind,EventKind::ItemUsed {caster:Some(id),item:ItemId::MANGO,..} if id==own)));
    assert!(
        !sessions[0]
            .recent_events()
            .iter()
            .any(|event| matches!(event.kind,EventKind::Damaged {source:Some(id),..} if id==own)),
        "the item's completion is not damage evidence"
    );
    let next = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&next);
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(at + Vec2::from_ints(256, 0))
        })]
    );
    let before = sessions[0].own_hero().unwrap().pos;
    step(&mut local, &mut sessions, &next.bots[0].orders);
    assert_ne!(sessions[0].own_hero().unwrap().pos, before);
}

fn rejected_item_case(case: &str, expected: dotaoss_proto::RejectReason) {
    use dotaoss_proto::{ItemId, ItemSlot, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let item = match case {
        "mana" => dotaoss_core::item_by_key("item_shivas_guard").unwrap(),
        "cooldown" => dotaoss_core::item_by_key("item_phase_boots").unwrap(),
        "charges" => dotaoss_core::item_by_key("item_magic_stick").unwrap(),
        "target_dies" | "wrong_target" => ItemId::HEALING_SALVE,
        _ => ItemId::MANGO,
    };
    let mut setup = vec![
        IssuedOrder::cheat(Cheat::Item { item }),
        IssuedOrder::cheat(Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<50>(),
            mana: dotaoss_proto::CheatManaPct::of::<0>(),
        }),
    ];
    if case == "swapped" {
        setup.push(IssuedOrder::cheat(Cheat::Item {
            item: ItemId::IRON_BRANCH,
        }));
    }
    if case == "target_dies" {
        setup.push(IssuedOrder::cheat(Cheat::CreateCreeps {
            enemy: false,
            at: sessions[0].own_hero().unwrap().pos + Vec2::from_ints(128, 0),
        }));
    }
    if case == "not_ready" {
        setup.push(IssuedOrder::cheat(Cheat::Teleport {
            at: Vec2::from_ints(9216, 9216),
        }));
    }
    step(&mut local, &mut sessions, &setup);
    if case == "cooldown" {
        step(
            &mut local,
            &mut sessions,
            &[IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            })],
        );
        assert!(
            !sessions[0].own_hero().unwrap().items[0]
                .unwrap()
                .cooldown_left()
                .is_zero()
        );
    }
    if case == "not_ready" {
        step(
            &mut local,
            &mut sessions,
            &[IssuedOrder::hero(Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<6>(),
            })],
        );
        for _ in 0..=dotaoss_core::rules::BACKPACK_GRACE_TICKS {
            step(&mut local, &mut sessions, &[]);
        }
        step(
            &mut local,
            &mut sessions,
            &[
                IssuedOrder::hero(Order::Swap {
                    from: ItemSlot::of::<6>(),
                    to: ItemSlot::of::<0>(),
                }),
                IssuedOrder::cheat(Cheat::SetPools {
                    health: dotaoss_proto::CheatHealthPct::of::<50>(),
                    mana: dotaoss_proto::CheatManaPct::of::<0>(),
                }),
            ],
        );
        assert!(
            !sessions[0].own_hero().unwrap().items[0]
                .unwrap()
                .mute_left()
                .is_zero()
        );
    }
    let use_call = match case {
        "target_dies" => {
            "local c=b:GetNearbyCreeps(800,false);assert(#c>0);b:Action_UseAbilityOnEntity(item,c[1])"
        }
        _ => "b:Action_UseAbility(item)",
    };
    let source = format!(
        "local started=false function Think() local b=GetBot();if not started then local item=b:GetItemInSlot(0);assert(item);{use_call};b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));started=true end end"
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua = host(source.as_bytes());
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty(), "{case}: {:?}", first.failures);
    assert_eq!(first.bots[0].orders.len(), 1);
    assert!(matches!(
        first.bots[0].orders[0].unit_order().cloned(),
        Some(Order::Use { .. })
    ));
    let mut before: Vec<IssuedOrder> = Vec::new();
    match case {
        "empty" => before.push(IssuedOrder::hero(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<6>(),
        })),
        "sold" => before.push(IssuedOrder::hero(Order::Sell {
            slot: ItemSlot::of::<0>(),
        })),
        "swapped" => before.push(IssuedOrder::hero(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<1>(),
        })),
        "target_dies" => before.push(IssuedOrder::cheat(Cheat::KillCreeps {
            which: dotaoss_proto::CreepSide::All,
        })),
        "muted" => before.push(IssuedOrder::cheat(Cheat::Control {
            target: Target::None,
            control: dotaoss_proto::ControlKind::Mute,
            ticks: dotaoss_proto::ModifierTicks::of::<60>(),
        })),
        _ => {}
    }
    let mut orders = before;
    orders.extend_from_slice(&first.bots[0].orders);
    let streams = step(&mut local, &mut sessions, &orders);
    let refusals: Vec<_> = streams[0]
        .iter()
        .filter_map(|msg| {
            if let dotaoss_proto::ServerMsg::OrderRejected { reason, .. } = msg {
                Some(*reason)
            } else {
                None
            }
        })
        .collect();
    assert!(refusals.contains(&expected), "{case}: {refusals:?}");
    assert!(
        !streams[0].iter().any(|msg| matches!(
            msg,
            dotaoss_proto::ServerMsg::Tick(rec)
                if rec.events.iter().any(|event| matches!(event, EventKind::ItemUsed { .. }))
        )),
        "{case}: refused uses must not claim application"
    );
    let next = lua.think(&sessions[0]).unwrap();
    assert!(next.failures.is_empty(), "{case}: {:?}", next.failures);
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal)
        })],
        "{case}: a refused item must release its tail"
    );
}
#[test]
fn item_controller_cooldown_refusal_releases_the_tail() {
    rejected_item_case("cooldown", dotaoss_proto::RejectReason::OnCooldown);
}
#[test]
fn item_controller_muted_refusal_releases_the_tail() {
    rejected_item_case("muted", dotaoss_proto::RejectReason::Disabled);
}
#[test]
fn item_controller_mana_refusal_releases_the_tail() {
    rejected_item_case("mana", dotaoss_proto::RejectReason::NotEnoughMana);
}
#[test]
fn item_controller_empty_slot_refusal_releases_the_tail() {
    rejected_item_case("empty", dotaoss_proto::RejectReason::EmptySlot);
}
#[test]
fn item_controller_sold_item_refusal_releases_the_tail() {
    rejected_item_case("sold", dotaoss_proto::RejectReason::EmptySlot);
}
#[test]
fn item_controller_swapped_item_refusal_releases_the_tail() {
    rejected_item_case("swapped", dotaoss_proto::RejectReason::WrongTargetKind);
}
#[test]
fn item_controller_dead_target_refusal_releases_the_tail() {
    rejected_item_case("target_dies", dotaoss_proto::RejectReason::UnknownTarget);
}
#[test]
fn item_controller_empty_charges_refusal_releases_the_tail() {
    rejected_item_case("charges", dotaoss_proto::RejectReason::NoCharges);
}
#[test]
fn item_controller_backpack_wait_refusal_releases_the_tail() {
    rejected_item_case("not_ready", dotaoss_proto::RejectReason::NotReady);
}
#[test]
fn item_controller_wrong_target_refusal_releases_the_tail() {
    rejected_item_case("wrong_target", dotaoss_proto::RejectReason::WrongTargetKind);
}

#[test]
fn item_controller_a_use_requested_in_a_stun_goes_off_once_it_ends_and_then_releases_the_tail() {
    // Dota 7.42a: a stunned hero takes the order and carries it out when the stun ends.
    use dotaoss_proto::{ItemId, ServerMsg, StatusFlags, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::cheat(Cheat::Stun {
                target: Target::None,
                ticks: dotaoss_proto::ModifierTicks::of::<60>(),
            }),
        ],
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
    let mut sent = Vec::new();
    let mut uses = 0;
    for _ in 0..120 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        let orders = &turn.bots[0].orders;
        sent.extend(orders.iter().map(|order| (uses, order.clone())));
        for message in step(&mut local, &mut sessions, orders).swap_remove(0) {
            let ServerMsg::Tick(record) = message else {
                assert!(!matches!(message, ServerMsg::OrderRejected { .. }));
                continue;
            };
            uses += record
                .events
                .iter()
                .filter(|event| matches!(event, EventKind::ItemUsed { .. }))
                .count();
        }
        let hero = sessions[0].own_hero().unwrap();
        assert!(uses == 0 || hero.statuses.bits & StatusFlags::STUNNED == 0);
    }
    assert_eq!(uses, 1, "the stun held the use back and did not lose it");
    let [(0, first), (1, tail)] = sent.as_slice() else {
        panic!("the use, then its tail once it went off: {sent:?}");
    };
    assert!(matches!(first.unit_order(), Some(Order::Use { .. })));
    let walk = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(goal),
    };
    assert_eq!(*tail, IssuedOrder::hero(walk));
}

#[test]
fn item_controller_success_survives_recent_event_eviction() {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::cheat(Cheat::SetPools {
                health: dotaoss_proto::CheatHealthPct::of::<50>(),
                mana: dotaoss_proto::CheatManaPct::of::<0>(),
            }),
        ],
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    step(&mut local, &mut sessions, &first.bots[0].orders);
    assert!(sessions[0].recent_events().iter().any(|event| matches!(
        event.kind,
        EventKind::ItemUsed {
            item: ItemId::MANGO,
            ..
        }
    )));
    let mut view = sessions[0].current().unwrap().clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    view.skipped_ticks.clear();
    support::ingest_tick(
        &mut sessions[0],
        view,
        vec![EventKind::TreeGrew { at: goal }; dotaoss_client_sdk::MAX_RECENT_EVENTS + 1],
    );
    assert!(
        !sessions[0]
            .recent_events()
            .iter()
            .any(|event| matches!(event.kind, EventKind::ItemUsed { .. }))
    );
    let next = lua.think(&sessions[0]).unwrap();
    assert!(next.failures.is_empty());
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal)
        })],
        "an applied item must remain complete after unrelated events evict its report"
    );
}

#[test]
fn item_controller_an_unanswered_identified_use_expires_at_five_seconds() {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::Item {
            item: ItemId::MANGO,
        })],
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    assert_eq!(first.bots[0].orders.len(), 1);
    for elapsed in 1..=5 * dotaoss_core::rules::TICKS_PER_SECOND {
        step(&mut local, &mut sessions, &[]);
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty());
        if elapsed < 5 * dotaoss_core::rules::TICKS_PER_SECOND {
            assert!(turn.bots[0].orders.is_empty(), "not before bound");
        } else {
            assert_eq!(
                turn.bots[0].orders,
                vec![IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(goal)
                })],
                "missing outcomes must not block the queue forever"
            );
        }
    }
}

#[test]
fn item_controller_two_queued_uses_require_two_applications() {
    use dotaoss_proto::{ItemId, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::cheat(Cheat::SetPools {
                health: dotaoss_proto::CheatHealthPct::of::<50>(),
                mana: dotaoss_proto::CheatManaPct::of::<0>(),
            }),
        ],
    );
    assert!(
        sessions[0].own_hero().unwrap().items[0]
            .unwrap()
            .charges
            .unwrap()
            >= 2
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    use dotaoss_bot_sdk::bot_actions::{BotAction, BotActionMode, BotActions};
    let own = sessions[0].own_hero().unwrap();
    let mut controller = BotActions::default();
    controller.bind(Some(own.id));
    let use_item = BotAction::ordinary(
        Order::Use {
            slot: dotaoss_proto::ItemSlot::of::<0>(),
            target: Target::None,
        },
        own,
    )
    .unwrap();
    controller
        .request(use_item.clone(), BotActionMode::Queue)
        .unwrap();
    controller.request(use_item, BotActionMode::Queue).unwrap();
    controller
        .request(
            BotAction::ordinary(
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(goal),
                },
                own,
            )
            .unwrap(),
            BotActionMode::Queue,
        )
        .unwrap();
    for frame in 0..3 {
        let order = controller
            .update(&sessions[0])
            .expect("one new controller head");
        if frame < 2 {
            assert!(matches!(order, Order::Use { .. }));
        } else {
            assert_eq!(
                order,
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(goal)
                }
            );
        }
        let streams = step(&mut local, &mut sessions, &[IssuedOrder::hero(order)]);
        let count = streams[0]
            .iter()
            .filter_map(|msg| {
                if let dotaoss_proto::ServerMsg::Tick(rec) = msg {
                    Some(&rec.events)
                } else {
                    None
                }
            })
            .flatten()
            .filter(|event| {
                matches!(
                    event,
                    EventKind::ItemUsed {
                        item: ItemId::MANGO,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(count, usize::from(frame < 2));
    }
}

#[test]
fn item_controller_observed_sale_and_swap_fail_even_without_a_refusal_reply() {
    use dotaoss_proto::{ItemId, ItemSlot};
    for case in ["sale", "swap"] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        step(
            &mut local,
            &mut sessions,
            &[
                IssuedOrder::cheat(Cheat::Item {
                    item: ItemId::MANGO,
                }),
                IssuedOrder::cheat(Cheat::Item {
                    item: ItemId::IRON_BRANCH,
                }),
            ],
        );
        let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
        let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
        let pending = lua.think(&sessions[0]).unwrap();
        assert!(pending.failures.is_empty());
        assert!(matches!(
            pending.bots[0].orders[0].unit_order().cloned(),
            Some(Order::Use { .. })
        ));
        // The item request is deliberately held while another ordinary operation changes its prerequisites.
        let mutation = match case {
            "sale" => IssuedOrder::hero(Order::Sell {
                slot: ItemSlot::of::<0>(),
            }),
            _ => IssuedOrder::hero(Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<1>(),
            }),
        };
        let streams = step(&mut local, &mut sessions, &[mutation]);
        assert!(
            !streams[0]
                .iter()
                .any(|msg| matches!(msg, dotaoss_proto::ServerMsg::OrderRejected { .. })),
            "{case}: the intervening operation succeeds"
        );
        let next = lua.think(&sessions[0]).unwrap();
        assert!(next.failures.is_empty());
        assert_eq!(
            next.bots[0].orders,
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(goal)
            })],
            "{case}: observation alone ends invalid work"
        );
    }
}

#[test]
fn item_controller_an_unanswered_use_without_a_tail_expires_and_sends_stop() {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::Item {
            item: ItemId::MANGO,
        })],
    );
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));done=true end end");
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    assert_eq!(first.bots[0].orders.len(), 1);
    for elapsed in 1..=5 * dotaoss_core::rules::TICKS_PER_SECOND {
        step(&mut local, &mut sessions, &[]);
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty());
        let expected = if elapsed == 5 * dotaoss_core::rules::TICKS_PER_SECOND {
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::None,
            })]
        } else {
            vec![]
        };
        assert_eq!(turn.bots[0].orders, expected);
    }
}

#[test]
fn item_controller_damage_from_an_earlier_use_does_not_apply_a_new_item_request() {
    use dotaoss_proto::{Inflictor, ItemId, ItemSlot, Target};
    let (mut local, mut sessions, target) =
        support::stationary_creep_encounter(HeroId::SHADOW_FIEND);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::BLOOD_GRENADE,
            }),
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::BLOOD_GRENADE,
            }),
        ],
    );
    let own = sessions[0].own_hero().unwrap().id;
    let at = sessions[0].current().unwrap().unit(target).unwrap().pos;
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(at),
        })],
    );
    let damage = |session: &dotaoss_bot_sdk::BotSession, after: dotaoss_proto::Tick| {
        session.recent_events().iter().any(|event| {
            event.tick > after
                && matches!(event.kind, EventKind::Damaged { source: Some(source), inflictor: Some(Inflictor::Item(ItemId::BLOOD_GRENADE)), .. } if source == own)
        })
    };
    let thrown = sessions[0].current().unwrap().tick;
    for _ in 0..60 {
        if damage(&sessions[0], thrown) {
            break;
        }
        step(&mut local, &mut sessions, &[]);
    }
    assert!(
        damage(&sessions[0], thrown),
        "the first grenade really hits"
    );
    let mut lua=host(b"local done=false function Think() local b=GetBot();if not done then b:Action_UseAbilityOnLocation(b:GetItemInSlot(0),b:GetLocation());b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true else assert(b:GetCurrentActionType()==BOT_ACTION_TYPE_USE_ABILITY);assert(b:NumQueuedActions()==1) end end");
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    assert!(matches!(
        first.bots[0].orders[0].unit_order().cloned(),
        Some(Order::Use { .. })
    ));
    let started = sessions[0].current().unwrap().tick;
    let mut later_damage = false;
    for _ in 0..60 {
        // Hold the new request: only the first grenade's ongoing damage reaches this stream.
        step(&mut local, &mut sessions, &[]);
        later_damage |= damage(&sessions[0], started);
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        assert!(turn.bots[0].orders.is_empty());
    }
    assert!(
        later_damage,
        "ongoing damage cannot be mistaken for applying the new request"
    );
}

#[test]
fn item_controller_a_slot_restored_after_refusal_does_not_revive_the_failed_request() {
    use dotaoss_proto::{ItemId, ItemSlot};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::IRON_BRANCH,
            }),
        ],
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
    let pending = lua.think(&sessions[0]).unwrap();
    assert!(pending.failures.is_empty());
    let swap = IssuedOrder::hero(Order::Swap {
        from: ItemSlot::of::<0>(),
        to: ItemSlot::of::<1>(),
    });
    step(&mut local, &mut sessions, std::slice::from_ref(&swap));
    let refused = step(&mut local, &mut sessions, &pending.bots[0].orders);
    assert!(refused[0].iter().any(|msg| matches!(
        msg,
        dotaoss_proto::ServerMsg::OrderRejected {
            reason: dotaoss_proto::RejectReason::WrongTargetKind,
            ..
        }
    )));
    step(&mut local, &mut sessions, &[swap]);
    assert_eq!(
        sessions[0].own_hero().unwrap().items[0].unwrap().id,
        ItemId::MANGO
    );
    let next = lua.think(&sessions[0]).unwrap();
    assert!(next.failures.is_empty());
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal)
        })],
        "a real refusal remains terminal after the original slot contents return"
    );
}

#[test]
fn item_controller_received_applications_complete_without_locally_numbering_the_order() {
    use dotaoss_proto::{ItemSlot, Target};
    let item = dotaoss_core::item_by_key("item_phase_boots").unwrap();
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::cheat(Cheat::Item { item })],
    );
    let goal = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(256, 0);
    let mut lua=host(b"local done=false function Think() if not done then local b=GetBot();b:Action_UseAbility(b:GetItemInSlot(0));b:ActionQueue_MoveToLocation(b:GetLocation()+Vector(256,0,0));done=true end end");
    let first = lua.think(&sessions[0]).unwrap();
    assert!(first.failures.is_empty());
    assert_eq!(
        first.bots[0].orders[0]
            .unit_order()
            .cloned()
            .expect("unit order"),
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None
        }
    );
    let mut sender = sessions[0].clone();
    let outgoing = crate::support::issue(&mut sender, first.bots[0].orders[0].clone());
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[outgoing], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert!(
        sessions[0]
            .recent_events()
            .iter()
            .any(|event| matches!(event.kind,EventKind::ItemUsed {item:used,..} if used==item))
    );
    let next = lua.think(&sessions[0]).unwrap();
    assert!(next.failures.is_empty());
    assert_eq!(
        next.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal)
        })],
        "observation-only embeddings retain successful applications too"
    );
}

#[test]
fn item_controller_an_unrelated_spell_ending_does_not_fail_a_pending_item_request() {
    use dotaoss_proto::{AbilitySlot, ItemId, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANGO,
            }),
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<0>(),
            }),
        ],
    );
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        })],
    );
    assert!(
        sessions[0]
            .own_hero()
            .unwrap()
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint),
        "a real earlier spell is still winding up"
    );
    let mut lua=host(b"local done=false function Think() if not done then local bot=GetBot();bot:Action_UseAbility(bot:GetItemInSlot(0));bot:ActionQueue_MoveToLocation(bot:GetLocation()+Vector(256,0,0));done=true end end");
    let pending = lua.think(&sessions[0]).unwrap();
    assert!(pending.failures.is_empty());
    assert!(matches!(
        pending.bots[0].orders[0].unit_order().cloned(),
        Some(Order::Use { .. })
    ));
    for _ in 0..30 {
        // Hold the item request while the earlier spell completes normally.
        step(&mut local, &mut sessions, &[]);
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty());
        assert!(
            turn.bots[0].orders.is_empty(),
            "an unrelated cast ending is not a failed item request"
        );
    }
    assert!(
        !sessions[0]
            .own_hero()
            .unwrap()
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint)
    );
}

/// Gives seat 0 a Town Portal Scroll and a Lua controller that reads it to its own tier-1 mid tower, then plays `ticks`
/// ticks of the controller's orders. Returns the turns, by tick, that carried any order.
fn play_scroll_script(
    source: &[u8],
    ticks: u32,
) -> (Vec<(u32, Vec<IssuedOrder>)>, dotaoss_bot_sdk::BotSession) {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::TOWN_PORTAL_SCROLL,
            }),
            IssuedOrder::cheat(Cheat::Refresh),
        ],
    );
    let mut lua = host(source);
    let mut turns = Vec::new();
    for _ in 0..ticks {
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        let orders = turn.bots[0].orders.clone();
        if !orders.is_empty() {
            turns.push((sessions[0].current().unwrap().tick.index(), orders.clone()));
        }
        step(&mut local, &mut sessions, &orders);
    }
    (turns, sessions.swap_remove(0))
}

#[test]
fn a_move_queued_behind_a_town_portal_channel_is_handed_to_the_unit_queued_and_walked_after_the_landing()
 {
    use dotaoss_proto::StatusFlags;
    let (turns, session) = play_scroll_script(
        b"local done = false
        function Think()
            local bot = GetBot()
            if done then return end
            done = true
            local tower = GetTower(GetTeam(), TOWER_MID_1):GetLocation()
            bot:ActionQueue_UseAbilityOnLocation(bot:GetItemInSlot(15), tower)
            bot:ActionQueue_MoveToLocation(tower + Vector(300, 0, 0))
        end",
        240,
    );
    let moves: Vec<_> = turns
        .iter()
        .flat_map(|(_, orders)| orders)
        .filter(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. })))
        .collect();
    assert_eq!(moves.len(), 1, "one move is handed over: {turns:?}");
    assert_eq!(
        moves[0].queue_mode(),
        dotaoss_proto::QueueMode::Append,
        "the unit takes the move up when its channel ends: {turns:?}"
    );
    let hero = session.own_hero().unwrap();
    assert_eq!(
        hero.statuses.bits & StatusFlags::CHANNELLING,
        0,
        "the 3 s channel has run its course within 240 ticks"
    );
    let Some(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(goal),
    }) = moves[0].unit_order().cloned()
    else {
        panic!("a move to a point");
    };
    assert!(
        hero.pos.within(goal, Fixed::from_int(25)),
        "walked the queued move after landing: {:?}",
        hero.pos
    );
}

/// The orders of `turns` that move the hero.
fn moves_of(turns: &[(u32, Vec<IssuedOrder>)]) -> Vec<(u32, IssuedOrder)> {
    turns
        .iter()
        .flat_map(|(tick, orders)| orders.iter().map(move |order| (*tick, order.clone())))
        .filter(|(_, order)| matches!(order.unit_order().cloned(), Some(Order::Move { .. })))
        .collect()
}

#[test]
fn a_move_given_during_a_town_portal_read_is_sent_to_wait_for_the_landing() {
    // Dota 7.42a (round-5 runs probe8 to probe10): the move does not break the read; the hero lands, then walks it.
    // The server breaks every channel an ordinary order meets, so the client sends the move to wait for the landing,
    // as it does for a player who has "Teleports Require Hold/Stop to Cancel" on.
    use dotaoss_proto::StatusFlags;
    let (turns, session) = play_scroll_script(
        b"local issued, moved = false, false
        function Think()
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_MID_1):GetLocation()
            if not issued then
                issued = true
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower)
            elseif bot:IsChanneling() and not moved then
                moved = true
                bot:Action_MoveToLocation(tower + Vector(300, 0, 0))
            end
        end",
        240,
    );
    let read_began = turns[0].0;
    let moves = moves_of(&turns);
    assert_eq!(moves.len(), 1, "one move is sent: {turns:?}");
    let (sent_at, sent) = &moves[0];
    let sent_at = *sent_at;
    assert!(
        sent_at < read_began + 90,
        "the move is sent within the 3 s read: read at tick {read_began}, move sent at tick {sent_at}"
    );
    assert_eq!(
        sent.queue_mode(),
        dotaoss_proto::QueueMode::ReplaceQueued,
        "the unit keeps the move until it lands"
    );
    let hero = session.own_hero().unwrap();
    assert_eq!(hero.statuses.bits & StatusFlags::CHANNELLING, 0);
    let Some(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(goal),
    }) = sent.unit_order().cloned()
    else {
        panic!("a move to a point");
    };
    assert!(
        hero.pos.within(goal, Fixed::from_int(25)),
        "the hero landed, then walked the move: {:?}",
        hero.pos
    );
}

#[test]
fn moves_given_every_frame_of_a_town_portal_read_leave_the_last_one_for_the_landing() {
    // A pack's mode issues a move each frame. Dota keeps the read and the last order given stands once it is over; each
    // move takes the place of the one that waits, so they do not fill the server's queue.
    let (turns, session) = play_scroll_script(
        b"local issued, frames = false, 0
        function Think()
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_MID_1):GetLocation()
            if not issued then
                issued = true
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower)
            elseif bot:IsChanneling() then
                frames = frames + 1
                local side = frames % 2 == 0 and 300 or -300
                bot:Action_MoveToLocation(tower + Vector(side, 0, 0))
            end
        end",
        240,
    );
    let moves = moves_of(&turns);
    assert!(moves.len() > dotaoss_proto::limits::MAX_QUEUED_ORDERS);
    for (_, sent) in &moves {
        assert_eq!(sent.queue_mode(), dotaoss_proto::QueueMode::ReplaceQueued);
    }
    let Some(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(goal),
    }) = moves
        .last()
        .and_then(|(_, sent)| sent.unit_order().cloned())
    else {
        panic!("a move to a point");
    };
    let hero = session.own_hero().unwrap();
    assert!(
        hero.pos.within(goal, Fixed::from_int(25)),
        "the hero walked the last move given: {:?} to {goal:?}",
        hero.pos
    );
}

/// A human client reads its opening scroll to the Radiant tower nearest the middle of the map through the ordinary order
/// path, no bot action layer in between, gives a move to a point 300 from the tower 30 ticks into the read (`queue`
/// is its Shift), and plays on to 240 ticks. Returns the hero, as it stands then, with the tower and the point, and
/// whether it still channelled two ticks after the move.
fn human_town_portal_read_with_a_move(queue: bool) -> (dotaoss_proto::UnitView, Vec2, Vec2, bool) {
    use dotaoss_proto::{ItemId, ItemSlot, StatusFlags, Target, UnitKind};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::TOWN_PORTAL_SCROLL,
            }),
            IssuedOrder::cheat(Cheat::Refresh),
        ],
    );
    let tower = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|unit| unit.kind == UnitKind::Tower && unit.team == Team::Radiant)
        .min_by_key(|unit| unit.pos.distance_squared(support::OPEN_MID))
        .map(|unit| (unit.id, unit.pos))
        .expect("a Radiant tower");
    let goal = tower.1 + Vec2::from_ints(300, 0);
    step(
        &mut local,
        &mut sessions,
        &[IssuedOrder::hero(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(tower.0),
        })],
    );
    let channelling = |session: &dotaoss_bot_sdk::BotSession| {
        session.own_hero().unwrap().statuses.bits & StatusFlags::CHANNELLING != 0
    };
    for _ in 0..30 {
        step(&mut local, &mut sessions, &[]);
    }
    assert!(channelling(&sessions[0]), "the read has begun");
    let walk = IssuedOrder::Unit {
        unit: None,
        order: Order::Move {
            target: dotaoss_proto::NavTarget::Pos(goal),
        },
        queue: if queue {
            dotaoss_proto::QueueMode::Append
        } else {
            dotaoss_proto::QueueMode::Now
        },
    };
    step(&mut local, &mut sessions, &[walk]);
    step(&mut local, &mut sessions, &[]);
    let kept = channelling(&sessions[0]);
    for _ in 0..208 {
        step(&mut local, &mut sessions, &[]);
    }
    (sessions[0].own_hero().unwrap().clone(), tower.1, goal, kept)
}

#[test]
fn an_unqueued_move_of_a_human_client_breaks_a_town_portal_read_off() {
    // The server's rule, which the bot action layer's hold does not touch: in Dota a player's plain move order cancels a
    // Town Portal read. The hero never lands, and walks the move from where it stood.
    let (hero, tower, _, kept) = human_town_portal_read_with_a_move(false);
    assert!(!kept, "the move broke the read off");
    assert!(
        !hero.pos.within(tower, Fixed::from_int(700)),
        "the hero never landed at the tower: {:?}",
        hero.pos
    );
}

#[test]
fn a_queued_move_of_a_human_client_waits_for_a_town_portal_read_to_land() {
    // The server's rule, which the bot action layer's hold does not touch: a shift-queued move waits for the read, and
    // the hero walks it after the landing.
    let (hero, _, goal, kept) = human_town_portal_read_with_a_move(true);
    assert!(kept, "the read runs on");
    assert!(
        hero.pos.within(goal, Fixed::from_int(25)),
        "the hero landed, then walked the queued move: {:?}",
        hero.pos
    );
}

#[test]
fn a_move_given_during_a_spell_channel_still_breaks_it_off() {
    // Dota 7.42a (round-5 runs probe9 and probe10): Action_MoveToLocation one second into Freezing Field breaks it,
    // unlike a Town Portal read. A spell's channel shows in the view, an item's does not.
    use dotaoss_proto::{AbilitySlot, Target};
    let maiden = HeroId::CRYSTAL_MAIDEN;
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, maiden), (Team::Dire, HeroId::SHADOW_FIEND)],
        Vec::new(),
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::StartGame, Cheat::Levels { count: 5 }, Cheat::Refresh],
    );
    let field = sessions[0]
        .own_hero()
        .unwrap()
        .abilities
        .iter()
        .position(|ability| ability.id == dotaoss_proto::AbilityId::FREEZING_FIELD)
        .expect("Freezing Field") as u8;
    let field = AbilitySlot::new(field).expect("slot");
    let learn = IssuedOrder::hero(Order::Learn { slot: field });
    step(&mut local, &mut sessions, &[learn]);
    let cast = IssuedOrder::hero(Order::Cast {
        slot: field,
        target: Target::None,
    });
    let streams = step(&mut local, &mut sessions, &[cast]);
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, dotaoss_proto::ServerMsg::OrderRejected { .. })),
        "learned and cast: {streams:?}"
    );
    let mut channelling = false;
    for _ in 0..120 {
        step(&mut local, &mut sessions, &[]);
        if sessions[0]
            .own_hero()
            .unwrap()
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::Channel)
        {
            channelling = true;
            break;
        }
    }
    assert!(channelling, "Freezing Field channels");
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        maiden,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "controller",
        b"local sent = false
        function Think()
            local bot = GetBot()
            if not sent and bot:IsChanneling() then
                sent = true
                bot:Action_MoveToLocation(bot:GetLocation() + Vector(300, 0, 0))
            end
        end",
    )
    .unwrap();
    for _ in 0..3 {
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        step(&mut local, &mut sessions, &turn.bots[0].orders);
    }
    assert!(
        !sessions[0]
            .own_hero()
            .unwrap()
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::Channel),
        "the move broke the spell channel off"
    );
}

#[test]
fn a_teammates_item_use_is_observed_on_its_track_by_every_session_of_the_team() {
    use dotaoss_bot_sdk::bot_actions::BotActionView;
    use dotaoss_proto::{ItemId, ItemSlot, Target};
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, mut sessions) = support::local_with_modifiers(&heroes, Vec::new());
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[
            Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::of::<100>(),
            },
            Cheat::Refresh,
        ],
    );
    let teammate = sessions[1].own_hero().unwrap().id;
    let tower = sessions[1]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| unit.kind == dotaoss_proto::UnitKind::Tower && unit.team == Team::Radiant)
        .expect("a tower of its own")
        .id;
    let enemy = sessions[2].own_hero().unwrap().id;
    assert_eq!(sessions[0].item_use_observation(teammate), None);
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(tower),
        })],
    );
    for session in &sessions[..2] {
        let observed = session
            .item_use_observation(teammate)
            .expect("both Radiant seats are told the use");
        assert_eq!(observed.item, ItemId::TOWN_PORTAL_SCROLL);
        assert_eq!(observed.tick, sessions[0].current().unwrap().tick.index());
    }
    assert_eq!(sessions[0].item_use_observation(enemy), None);
    assert_eq!(
        sessions[0].item_use_observation(sessions[0].own_hero().unwrap().id),
        None,
        "a use by one body is no use by another"
    );
}

/// Reads a Town Portal Scroll to the own tier-1 mid tower, gives `breaker` 30 frames into the channel, and asserts in
/// Lua that the hero stood within 700 of the tower 110 frames after the cast (the 3 s read landed).
fn assert_town_portal_lands_despite(breaker: &str) {
    run_town_portal_read(&format!(
        "local frames, cast = 0, nil
        function Think()
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            frames = frames + 1
            if cast == nil then
                cast = frames
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
            elseif frames - cast == 30 then
                assert(bot:IsChanneling(), 'the read has begun')
                {breaker}
            elseif frames - cast == 110 then
                local d = GetUnitToUnitDistance(bot, tower)
                assert(d < 700, 'the read was broken off: the hero stands ' .. math.floor(d) .. ' from the tower')
            end
        end"
    ), 0);
}

/// Plays `source` as a Workshop pack's `bot_generic` for 120 frames. Seat 0 holds its opening scroll and one more
/// charge, then `extra` more.
fn run_town_portal_read(source: &str, extra: usize) {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    step(
        &mut local,
        &mut sessions,
        &[
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::TOWN_PORTAL_SCROLL,
            }),
            IssuedOrder::cheat(Cheat::Refresh),
        ],
    );
    for _ in 0..extra {
        step(
            &mut local,
            &mut sessions,
            &[IssuedOrder::cheat(Cheat::Item {
                item: ItemId::TOWN_PORTAL_SCROLL,
            })],
        );
    }
    // A Workshop pack: the dota surface (ActionPush_MoveToLocation and the rest) is installed for it alone.
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert("bot_generic", source.as_bytes())
        .expect("bot_generic");
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        dotaoss_lua::SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    for _ in 0..120 {
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        let orders = turn.bots[0].orders.clone();
        step(&mut local, &mut sessions, &orders);
    }
}

#[test]
fn a_move_given_during_a_town_portal_channel_waits_for_the_landing() {
    // Dota 7.42a (round-5 runs probe8 and probe9): Action_MoveToLocation one second into a Town Portal read did not
    // break it; the hero landed at the tower and then walked the move. DotaOSS sends the move unqueued and breaks the
    // channel, so a pack whose mode issues a move each frame never arrives.
    assert_town_portal_lands_despite(
        "bot:Action_MoveToLocation(bot:GetLocation() + Vector(200, 0, 0))",
    );
}

#[test]
fn an_attack_move_given_during_a_town_portal_channel_waits_for_the_landing() {
    // Dota 7.42a (round-5 run probe9): Action_AttackMove one second into the read: the hero landed, then attack-moved.
    assert_town_portal_lands_despite(
        "bot:Action_AttackMove(bot:GetLocation() + Vector(-200, 0, 0))",
    );
}

#[test]
fn a_pushed_move_given_during_a_town_portal_channel_waits_for_the_landing() {
    // Dota 7.42a (round-5 run probe9): ActionPush_MoveToLocation one second into the read: the hero landed, then walked.
    assert_town_portal_lands_despite(
        "bot:ActionPush_MoveToLocation(bot:GetLocation() + Vector(200, 0, 0))",
    );
}

#[test]
fn a_town_portal_read_left_alone_lands_within_one_hundred_and_ten_frames() {
    // The control of the three tests above: with nothing given during the read, the hero lands.
    assert_town_portal_lands_despite("");
}

#[test]
fn clearing_the_actions_during_a_town_portal_read_ends_it_spending_one_of_two_charges() {
    // Dota 7.42a (round-5 runs probe9 and probe10): Action_ClearActions(true) one second into the read ended it at once;
    // a scroll of 2 charges kept 1 with its 80 s cooldown still running (79.1 s left), a scroll of 1 charge was gone.
    run_town_portal_read(
        "local frames, cast = 0, nil
        function Think()
            local bot = GetBot()
            frames = frames + 1
            if cast == nil then
                local scroll = bot:GetItemInSlot(15)
                assert(scroll:GetCurrentCharges() == 2, 'charges before the read ' .. scroll:GetCurrentCharges())
                cast = frames
                bot:Action_UseAbilityOnLocation(scroll, GetTower(GetTeam(), TOWER_MID_1):GetLocation())
            elseif frames - cast == 30 then
                assert(bot:IsChanneling(), 'the read has begun')
                bot:Action_ClearActions(true)
            elseif frames - cast == 32 then
                assert(not bot:IsChanneling(), 'the read still runs')
                local scroll = bot:GetItemInSlot(15)
                assert(scroll ~= nil and scroll:GetCurrentCharges() == 1, 'charges after the cancel ' .. tostring(scroll and scroll:GetCurrentCharges()))
                assert(scroll:GetCooldownTimeRemaining() > 78, 'cooldown after the cancel ' .. scroll:GetCooldownTimeRemaining())
            end
        end",
        0,
    );
}

fn assert_town_portal_lands_despite_as(hero: HeroId, extra_setup: &[IssuedOrder], breaker: &str) {
    use dotaoss_proto::ItemId;
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, hero), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let mut setup = vec![
        IssuedOrder::cheat(Cheat::Levels { count: 2 }),
        IssuedOrder::cheat(Cheat::MaxAbilities),
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        }),
        IssuedOrder::cheat(Cheat::Refresh),
    ];
    setup.extend_from_slice(extra_setup);
    step(&mut local, &mut sessions, &setup);
    let source = format!(
        "local frames, cast = 0, nil
        function Think()
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_TOP_1)
            frames = frames + 1
            if cast == nil then
                cast = frames
                assert(GetUnitToUnitDistance(bot, tower) > 2000, 'starts far from target tower')
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
            elseif frames - cast == 30 then
                assert(bot:IsChanneling(), 'the read has begun')
                {breaker}
            elseif frames - cast == 110 then
                local d = GetUnitToUnitDistance(bot, tower)
                assert(d < 700, 'the read was broken off: the hero stands ' .. math.floor(d) .. ' from the tower')
            end
        end"
    );
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert("bot_generic", source.as_bytes())
        .expect("bot_generic");
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        hero,
        dotaoss_lua::SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    for _ in 0..120 {
        let turn = lua.think(&sessions[0]).unwrap();
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        let orders = turn.bots[0].orders.clone();
        step(&mut local, &mut sessions, &orders);
    }
}

#[test]
fn use_ability_during_a_town_portal_read_does_not_cancel_the_teleport() {
    // Dota 7.42a (round-6 probe): Action_UseAbility(sven_warcry) during a Town Portal Scroll channel
    // does not break the teleport; the hero stays channeling and lands at the target tower.
    assert_town_portal_lands_despite_as(
        HeroId::SVEN,
        &[],
        "local ab = bot:GetAbilityByName('sven_warcry')
         assert(ab ~= nil and ab:IsFullyCastable(), 'warcry castable')
         bot:Action_UseAbility(ab)",
    );
}

#[test]
fn use_ability_on_location_during_a_town_portal_read_does_not_cancel_the_teleport() {
    // Dota 7.42a (round-6 probe): Action_UseAbilityOnLocation(lina_dragon_slave, ...) during a Town
    // Portal Scroll channel does not break the teleport; the hero lands at the target tower.
    assert_town_portal_lands_despite_as(
        HeroId::LINA,
        &[],
        "local ab = bot:GetAbilityByName('lina_dragon_slave')
         assert(ab ~= nil and ab:IsFullyCastable(), 'dragon slave castable')
         bot:Action_UseAbilityOnLocation(ab, bot:GetLocation() + Vector(300, 0, 0))",
    );
}

#[test]
fn attack_unit_during_a_town_portal_read_does_not_cancel_the_teleport() {
    // Dota 7.42a (round-6 probe): Action_AttackUnit on a nearby visible enemy during a Town Portal
    // Scroll channel does not break the teleport; the hero lands at the target tower first.
    let at = support::OPEN_MID;
    assert_town_portal_lands_despite_as(
        HeroId::SVEN,
        &[
            IssuedOrder::cheat(Cheat::Teleport { at }),
            IssuedOrder::cheat(Cheat::CreateCreeps {
                enemy: true,
                at: at + Vec2::from_ints(200, 0),
            }),
        ],
        "local creeps = bot:GetNearbyCreeps(800, true)
         assert(#creeps > 0, 'enemy creep visible')
         bot:Action_AttackUnit(creeps[1], false)",
    );
}
