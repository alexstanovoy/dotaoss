use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{EntityId, EventKind, HeroId, Order, SlotId, Team};
use dotaoss_world::local::LocalMatch;
use std::collections::BTreeSet;

fn attack_one_creep_then_stop(hero: HeroId, ranged: bool) {
    let (mut local, mut sessions, target) = support::stationary_creep_encounter(hero);
    let own = sessions[0]
        .own_player()
        .expect("player")
        .unit
        .expect("hero");
    let mut lua = crate::support::default_team(Team::Radiant, SlotId::of::<0>(), hero);
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "once", b"local issued=false function Think() if not issued then local b=GetBot() local c=b:GetNearbyCreeps(1600,true) assert(#c>0) b:Action_AttackUnit(c[1],true) issued=true end end").expect("script");
    let mut projectiles = BTreeSet::new();
    let mut melee_attacks = 0;
    let mut stops = 0;
    let mut stopped_at = None;
    let mut last_tick = sessions[0].current().expect("view").tick;
    for _ in 0..600 {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        for issued in &turn.bots[0].orders {
            if issued.unit_order()
                == Some(&Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                })
            {
                stops += 1;
                stopped_at = Some(last_tick);
            }
        }
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|issued| crate::support::issue(&mut sessions[0], issued.clone()))
            .collect();
        let streams = local.step(&[&orders, &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
        for projectile in &sessions[0].current().expect("view").projectiles {
            if projectile.source == Some(own) && projectile.inflictor.is_none() {
                projectiles.insert(projectile.id);
            }
        }
        for event in sessions[0]
            .recent_events()
            .iter()
            .filter(|event| event.tick > last_tick)
        {
            match event.kind {
                EventKind::Damaged {
                    source: Some(source),
                    target: hit,
                    inflictor: None,
                    removal: false,
                    ..
                }
                | EventKind::Missed {
                    source: Some(source),
                    target: hit,
                } if source == own && hit == target => melee_attacks += 1,
                _ => {}
            }
        }
        last_tick = sessions[0].current().expect("view").tick;
        if stopped_at.is_some_and(|tick| last_tick.index() > tick.index() + 150) {
            break;
        }
    }
    assert_eq!(stops, 1, "the once action emits exactly one Stop");
    assert!(
        sessions[0].own_hero().is_some(),
        "the hero remained alive after stopping"
    );
    assert_eq!(
        if ranged {
            projectiles.len()
        } else {
            melee_attacks
        },
        1,
        "one attack, with no later repeat"
    );
}

#[test]
fn shadow_fiend_launches_one_attack_at_a_creep_then_stops() {
    attack_one_creep_then_stop(HeroId::SHADOW_FIEND, true);
}

#[test]
fn pudge_lands_one_melee_attack_at_a_creep_then_stops() {
    attack_one_creep_then_stop(HeroId::PUDGE, false);
}

fn once_script() -> LuaTeam {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "gap_once", b"local issued=false function Think() if not issued then local b=GetBot() local c=b:GetNearbyCreeps(1600,true) assert(#c>0) b:Action_AttackUnit(c[1],true) issued=true end end").expect("script");
    lua
}

fn step(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    orders: &[dotaoss_proto::OutgoingOrder],
) {
    let streams = local.step(&[orders, &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
}

fn issued(
    session: &mut BotSession,
    turn: dotaoss_lua::TeamTurn,
) -> Vec<dotaoss_proto::OutgoingOrder> {
    support::assert_ran_clean(&turn);
    turn.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(session, order.clone()))
        .collect()
}

fn an_attack_arrived(
    session: &BotSession,
    source: EntityId,
    target: EntityId,
    after: dotaoss_proto::Tick,
) -> bool {
    session.recent_events().iter().any(|event| {
        event.tick > after
            && match event.kind {
                EventKind::Damaged {
                    source: Some(by),
                    target: on,
                    inflictor: None,
                    removal: false,
                    ..
                }
                | EventKind::Missed {
                    source: Some(by),
                    target: on,
                } => by == source && on == target,
                _ => false,
            }
    })
}

#[test]
fn attack_once_resolves_a_missed_snapshot_gap_from_retained_damage() {
    attack_once_think_gap(false);
}

#[test]
fn attack_once_retains_damage_after_unrelated_events_evict_recent_history() {
    attack_once_think_gap(true);
}

fn attack_once_think_gap(evict: bool) {
    let (mut local, mut sessions, target) =
        support::stationary_creep_encounter(HeroId::SHADOW_FIEND);
    let source = sessions[0]
        .own_player()
        .expect("player")
        .unit
        .expect("hero");
    let mut lua = once_script();
    let started = sessions[0].current().expect("view").tick;
    let mut delayed = sessions[0].clone();
    let mut skipped = Vec::new();
    let turn = lua.think(&sessions[0]).expect("request");
    let orders = issued(&mut sessions[0], turn);
    let mut arrived = false;
    for index in 0..300 {
        if an_attack_arrived(&sessions[0], source, target, started) {
            arrived = true;
            break;
        }
        let streams = local
            .step(&[if index == 0 { &orders } else { &[] }, &[]])
            .expect("step");
        for message in &streams[0] {
            if let dotaoss_proto::ServerMsg::Tick(rec) = message {
                skipped.push(dotaoss_proto::SkippedTick {
                    tick: rec.tick,
                    events: rec.events.clone(),
                });
            }
        }
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert!(arrived, "one attack arrived while no thinks ran");
    assert!(
        !sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|shot| shot.source == Some(source) && shot.inflictor.is_none())
    );
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    view.skipped_ticks = skipped;
    support::ingest_tick(&mut delayed, view, Vec::new());
    assert!(delayed.skipped_ticks() > 0);
    assert!(
        delayed
            .entity(source)
            .unwrap()
            .last_damage_dealt
            .is_some_and(|damage| damage.tick > started.index()),
        "completion is retained observed damage, not a launch proxy"
    );
    assert!(
        delayed
            .entity(source)
            .expect("tracked attacker")
            .last_attack_launched
            .is_some_and(|launch| launch.tick > started.index())
    );
    if evict {
        let mut view = delayed.current().expect("view").clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
        view.skipped_ticks.clear();
        support::ingest_tick(
            &mut delayed,
            view,
            vec![
                EventKind::TreeGrew {
                    at: dotaoss_proto::Vec2::from_ints(9216, 9216)
                };
                dotaoss_client_sdk::MAX_RECENT_EVENTS
            ],
        );
        assert!(
            !delayed
                .recent_events()
                .iter()
                .any(|event| matches!(event.kind, EventKind::AttackLaunched { .. })),
            "launch observations stay outside recent history"
        );
    }
    let turn = lua.think(&delayed).expect("resume");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.iter().any(|order| order.unit_order()
            == Some(&Order::Move {
                target: dotaoss_proto::NavTarget::None
            })),
        "a completed shot is not repeated after the gap"
    );
}

#[test]
fn an_older_inflight_shot_can_complete_the_current_once_action_on_impact() {
    let (mut local, mut sessions, target) =
        support::stationary_creep_encounter(HeroId::SHADOW_FIEND);
    let source = sessions[0]
        .own_player()
        .expect("player")
        .unit
        .expect("hero");
    let old = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(target),
        }),
    );
    step(&mut local, &mut sessions, &[old]);
    let mut airborne = false;
    for _ in 0..300 {
        if sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|shot| shot.source == Some(source) && shot.inflictor.is_none())
        {
            airborne = true;
            break;
        }
        step(&mut local, &mut sessions, &[]);
    }
    assert!(airborne, "an older shot is in flight");
    let mut lua = once_script();
    let requested = sessions[0].current().expect("view").tick;
    let turn = lua.think(&sessions[0]).expect("new request");
    let orders = issued(&mut sessions[0], turn);
    step(&mut local, &mut sessions, &orders);
    for _ in 0..60 {
        if an_attack_arrived(&sessions[0], source, target, requested) {
            break;
        }
        step(&mut local, &mut sessions, &[]);
    }
    assert!(an_attack_arrived(&sessions[0], source, target, requested));
    let turn = lua.think(&sessions[0]).expect("older impact");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.iter().any(|order| order.unit_order()
            == Some(&Order::Move {
                target: dotaoss_proto::NavTarget::None
            })),
        "the reference notifies the current once action for any damage dealt, including an older shot"
    );
    let orders = issued(&mut sessions[0], turn);
    step(&mut local, &mut sessions, &orders);
    for _ in 0..120 {
        step(&mut local, &mut sessions, &[]);
    }
    assert!(
        sessions[0]
            .entity(source)
            .unwrap()
            .last_attack_launched
            .is_some_and(|launch| launch.tick <= requested.index()),
        "no new shot after the older impact ended the action"
    );
}

#[test]
fn a_same_target_attack_is_a_noop_even_when_the_once_argument_changes() {
    let (mut local, mut sessions, _) = support::stationary_creep_encounter(HeroId::SHADOW_FIEND);
    let source = sessions[0]
        .own_player()
        .expect("player")
        .unit
        .expect("hero");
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
        "replace_once",
        br#"
        local issued=false
        function Think()
            if not issued then
                local bot=GetBot()
                local target=bot:GetNearbyCreeps(1600,true)[1]
                assert(target)
                bot:Action_AttackUnit(target,true)
                bot:Action_AttackUnit(target,false)
                issued=true
            end
        end
    "#,
    )
    .expect("script");
    let started = sessions[0].current().unwrap().tick;
    let mut launches = BTreeSet::new();
    let mut stops = 0;
    for _ in 0..180 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        stops += turn.bots[0]
            .orders
            .iter()
            .filter(|order| {
                order.unit_order()
                    == Some(&Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    })
            })
            .count();
        let orders = issued(&mut sessions[0], turn);
        step(&mut local, &mut sessions, &orders);
        if let Some(launch) = sessions[0]
            .entity(source)
            .and_then(|track| track.last_attack_launched)
            .filter(|launch| launch.tick > started.index())
        {
            launches.insert(launch.tick);
        }
    }
    assert_eq!(
        stops, 1,
        "the same-target false argument cannot replace the reference's existing once action"
    );
    assert_eq!(
        launches.len(),
        1,
        "the same-target request does not turn the existing once action into continuous attacks"
    );
}
