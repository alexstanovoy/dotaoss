use crate::support;
use dotaoss_bot::BotSession;
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{GcStress, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{
    Cheat, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team, UnitActionPhase, UnitKind, Vec2,
};
use dotaoss_world::local::LocalMatch;

fn team(index: usize) -> Team {
    if index == 0 {
        Team::Radiant
    } else {
        Team::Dire
    }
}
use crate::support::step_sessions as step;

fn hidden_attack(observer: usize) -> (LocalMatch, Vec<BotSession>) {
    let actor = 1 - observer;
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, opening) =
        support::opening_heroes_with_cheats(&heroes, Vec::new(), dotaoss_core::DOTA_ID);
    let mut sessions = support::sessions(opening, &[HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        observer,
        &[
            Cheat::CreepSpawning { on: false },
            Cheat::StartGame,
            Cheat::AllVision { on: true },
            Cheat::SpawnNeutrals,
            Cheat::Item {
                item: ItemId::SENTRY_WARD,
            },
        ],
    );
    // Pick a neutral camp far from observer's towers/fountain and stand actor within SF's 525
    // attack range while keeping > 250 units from the camp (so Sentry's 150u placement vision at
    // actor never reveals any neutral creep in the camp).
    let map = sessions[observer].map();
    let terrain = dotaoss_core::Terrain::of(dotaoss_core::DOTA_ID).expect("terrain");
    let observer_home = dotaoss_core::fountain_landing_aim(map, team(observer));
    let mut chosen = None;
    for camp in map.camps {
        let near_building = sessions[observer]
            .current()
            .expect("view")
            .units
            .iter()
            .filter(|u| u.team == team(observer) && u.hero.is_none() && u.kind != UnitKind::Courier)
            .any(|b| b.pos.within(camp.pos, dotaoss_proto::Fixed::from_int(2200)));
        if near_building {
            continue;
        }
        for &(dx, dy) in &[
            (-360, 0),
            (360, 0),
            (0, -360),
            (0, 360),
            (-260, -260),
            (260, 260),
            (-260, 260),
            (260, -260),
        ] {
            let candidate = camp.pos + Vec2::from_ints(dx, dy);
            let cast_from = candidate + Vec2::from_ints(-120, 0);
            if !terrain.walkable(candidate) || !terrain.walkable(cast_from) {
                continue;
            }
            support::teleport(&mut local, &mut sessions, actor, candidate);
            let actual_actor_pos = sessions[actor].own_hero().expect("actor hero").pos;
            let visible_neutral = sessions[actor]
                .current()
                .expect("actor view")
                .units
                .iter()
                .filter(|unit| {
                    unit.neutral_creep.is_some()
                        && unit
                            .pos
                            .within(actual_actor_pos, dotaoss_proto::Fixed::from_int(480))
                        && !unit
                            .pos
                            .within(actual_actor_pos, dotaoss_proto::Fixed::from_int(200))
                })
                .min_by_key(|unit| {
                    let rx = i64::from(unit.pos.x.raw) - i64::from(actual_actor_pos.x.raw);
                    let ry = i64::from(unit.pos.y.raw) - i64::from(actual_actor_pos.y.raw);
                    rx * rx + ry * ry
                })
                .map(|unit| unit.id);
            if let Some(nid) = visible_neutral {
                chosen = Some((nid, actual_actor_pos, cast_from));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (neutral_id, actual_actor_pos, ward_cast_pos) =
        chosen.expect("walkable attacker position with direct sight and attack range of a neutral");
    let actor_home = dotaoss_core::fountain_landing_aim(sessions[actor].map(), team(actor));

    // Park actor at fountain while observer places the Sentry Ward so neither hero aggros.
    support::teleport(&mut local, &mut sessions, actor, actor_home);
    support::teleport(&mut local, &mut sessions, observer, ward_cast_pos);
    // Place a Sentry Ward at the attacker's position: Dota grants bounded 150-unit placement
    // ground vision for 12s, keeping the attacker visible while the neutral stays hidden.
    let place_ward = support::issue(
        &mut sessions[observer],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(actual_actor_pos),
        }),
    );
    let mut commands = [Vec::new(), Vec::new()];
    commands[observer].push(place_ward);
    step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
    for _ in 0..20 {
        if sessions[observer]
            .current()
            .expect("observer view")
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::WardSentry && unit.team == team(observer))
        {
            break;
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    assert!(
        sessions[observer]
            .current()
            .expect("observer view")
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::WardSentry && unit.team == team(observer)),
        "sentry ward placed for bounded placement vision"
    );
    let retreat = support::issue(
        &mut sessions[observer],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: observer_home },
        }),
    );
    let stop = support::issue(
        &mut sessions[observer],
        IssuedOrder::hero(Order::Move {
            target: Target::None,
        }),
    );
    let fog_on = support::issue(
        &mut sessions[observer],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::AllVision { on: false },
        }),
    );
    let return_actor = support::issue(
        &mut sessions[actor],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: actual_actor_pos,
            },
        }),
    );
    let mut commands = [Vec::new(), Vec::new()];
    commands[observer].extend([retreat, stop, fog_on]);
    commands[actor].push(return_actor);
    step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
    let attack = support::issue(
        &mut sessions[actor],
        IssuedOrder::hero(Order::Attack {
            target: Target::Unit(neutral_id),
        }),
    );
    let mut commands = [Vec::new(), Vec::new()];
    commands[actor].push(attack);
    step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
    for _ in 0..40 {
        let view = sessions[observer].current().expect("observer view");
        if let Some(seen) = view
            .units
            .iter()
            .find(|unit| unit.hero.is_some() && unit.team == team(actor))
            && matches!(
                seen.action_phase.map(|p| p.phase),
                Some(UnitActionPhase::AttackWindup)
            )
        {
            assert!(
                view.units.iter().all(|unit| unit.neutral_creep.is_none()),
                "observer cannot see any neutral"
            );
            return (local, sessions);
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    panic!("ordinary attack reaches a wind-up");
}

fn reader(observer: usize) -> LuaTeam {
    let actor = 1 - observer;
    let slot = SlotId(observer as u8);
    let mut reader = crate::support::default_team(team(observer), slot, HeroId::SHADOW_FIEND);
    reader.set_gc_stress(GcStress::Full);
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .set_activity_profile(
            "npc_dota_hero_nevermore",
            dotaoss_bot::ActivityProfile {
                idle_ms: Some(1000),
                ..Default::default()
            },
        )
        .expect("fixture profile");
    reader.set_modules(modules).expect("modules");
    let player = if actor == 0 { 0 } else { 5 };
    let source = format!(
        r#"
        local calls,actor,previous=0,nil,nil
        function Think()
            calls=calls+1
            if actor==nil then
                for _,u in ipairs(GetUnitList(UNIT_LIST_ENEMY_HEROES)) do
                    if u:GetPlayerID()=={player} then actor=u end
                end
            end
            assert(actor)
            assert(not pcall(actor.GetAnimActivity,{{}}))
            assert(not pcall(actor.GetAnimCycle,{{}}))
            local activity,cycle=actor:GetAnimActivity(),actor:GetAnimCycle()
            if calls<3 then
                assert(activity==ACTIVITY_ATTACK,'a visible hidden-target wind-up must be an attack')
                assert(cycle>=0 and cycle<1)
                if previous then assert(cycle>previous,'the observed wind-up cycle advances') end
                previous=cycle
            elseif calls==3 then assert(activity==-1 and cycle==-1.0) else assert(activity==ACTIVITY_IDLE and cycle>=0 and cycle<1) end
            GetBot():Action_MoveToLocation(Vector(cycle*100,0,0))
        end
    "#
    );
    reader
        .add_script(
            slot,
            ScriptKind::Takeover,
            "hidden_target_activity",
            source.as_bytes(),
        )
        .expect("script");
    reader
}
fn think(reader: &mut LuaTeam, session: &BotSession) {
    let turn = reader.think(session).expect("think");
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders.len(),
        1,
        "queries keep their derived order"
    );
}
#[test]
fn both_animation_getters_observe_a_hidden_target_windup_and_return_sentinels_after_sight_loss() {
    for observer in [0, 1] {
        let actor = 1 - observer;
        let (mut local, mut sessions) = hidden_attack(observer);
        let attacker = sessions[observer]
            .current()
            .expect("observer view")
            .units
            .iter()
            .find(|unit| unit.hero.is_some() && unit.team == team(actor))
            .expect("visible attacker")
            .id;
        let mut reader = reader(observer);
        let first = sessions[observer]
            .current()
            .expect("view")
            .unit(attacker)
            .expect("seen")
            .action_phase
            .expect("phase");
        think(&mut reader, &sessions[observer]);
        let mut advanced = false;
        for ticks in 1..=12 {
            step(&mut local, &mut sessions, &[&[], &[]]);
            let phase = sessions[observer]
                .current()
                .expect("view")
                .unit(attacker)
                .expect("seen")
                .action_phase
                .expect("phase");
            if phase.phase == UnitActionPhase::AttackWindup && phase.elapsed > first.elapsed {
                let speed = sessions[observer]
                    .current()
                    .expect("view")
                    .unit(attacker)
                    .expect("actor")
                    .attack_speed;
                // Shadow Fiend: 100 base attack speed + 25 agility; every 100 of it adds 1000
                // beats of progress to the animation per tick.
                assert_eq!(speed, 125);
                assert_eq!(
                    phase.elapsed.count(),
                    first.elapsed.count() + ticks * 1250,
                    "exact visible wind-up progress per tick"
                );
                advanced = true;
                break;
            }
        }
        assert!(
            advanced,
            "real server wind-up progresses while its target is hidden"
        );
        think(&mut reader, &sessions[observer]);
        let observed_position = sessions[observer]
            .current()
            .expect("view")
            .unit(attacker)
            .expect("seen")
            .pos;
        let fountain = dotaoss_core::fountain_landing_aim(
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            team(actor),
        );
        support::teleport(&mut local, &mut sessions, actor, fountain);
        assert!(
            sessions[observer]
                .current()
                .expect("view")
                .unit(attacker)
                .is_none(),
            "hidden body and phase absent"
        );
        think(&mut reader, &sessions[observer]);
        let frozen = sessions[observer]
            .entity(attacker)
            .expect("remembered actor")
            .activity;
        for _ in 0..3 {
            step(&mut local, &mut sessions, &[&[], &[]]);
            assert!(
                sessions[observer]
                    .current()
                    .expect("view")
                    .unit(attacker)
                    .is_none()
            );
            assert_eq!(
                sessions[observer]
                    .entity(attacker)
                    .expect("remembered actor")
                    .activity,
                frozen,
                "a clock out of sight is exactly frozen"
            );
        }
        let return_order = support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport {
                    at: observed_position,
                },
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(return_order);
        let streams = local
            .step(&[&commands[0], &commands[1]])
            .expect("return to sight");
        let mut omitted = false;
        for (index, (session, mut stream)) in sessions.iter_mut().zip(streams).enumerate() {
            if index == observer {
                for message in &mut stream {
                    if let dotaoss_proto::ServerMsg::Tick(rec) = message {
                        for unit in &mut rec.view.units {
                            if unit.hero.is_some() && unit.team == team(actor) {
                                unit.action_phase = None;
                                omitted = true;
                            }
                        }
                    }
                }
            }
            support::fold(session, stream);
        }
        assert!(
            omitted,
            "exercise a carried body without a phase observation"
        );
        think(&mut reader, &sessions[observer]);
    }
}
