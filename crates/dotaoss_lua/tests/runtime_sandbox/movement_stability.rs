use crate::support;
use dotaoss_lua::{BotSeat, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};
#[test]
fn the_observation_history_query_does_not_replace_the_scripts_movement_intent() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = LuaTeam::new_measured(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId(0),
            hero: HeroId::SHADOW_FIEND,
        }],
        dotaoss_lua::native::NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        )
        .limits,
        support::DEFAULT_KEYS,
        true,
    )
    .unwrap();
    lua.add_script(SlotId(0),ScriptKind::Takeover,"stability_fixture",b"local frame=0 function Think() frame=frame+1;local b=GetBot();assert(type(b.GetMovementDirectionStability)=='function','stability API absent');local stability=b:GetMovementDirectionStability();if frame==1 then assert(stability==0,'missing history must return bounded 0') end if frame>40 then assert(type(stability)=='number' and stability>0,'fully observed history must answer') end assert(type(stability)=='number' and stability>=0 and stability<=1) b:Action_MoveDirectly(Vector(-6000,-6500,0)) end").unwrap();
    let start = sessions[0].own_hero().unwrap().pos;
    for _ in 0..90 {
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
        assert_eq!(turn.hook_activity.native, 0);
        assert_eq!(turn.bots[0].orders.len(), 1);
        assert!(
            matches!(turn.bots[0].orders[0].order,dotaoss_proto::Order::Move {target:dotaoss_proto::Target::Pos(at)} if at==dotaoss_proto::Vec2::from_ints(3216,2716))
        );
        let outgoing: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|&issued| crate::support::issue(&mut sessions[0], issued))
            .collect();
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&outgoing, &[]]).unwrap())
        {
            support::fold(session, stream);
        }
    }
    assert_ne!(sessions[0].own_hero().unwrap().pos, start);
}

#[test]
fn hidden_movement_differences_cannot_enter_a_seats_stability_query() {
    use dotaoss_client::IssuedOrder;
    use dotaoss_proto::{Cheat, Order, Target, Vec2};
    fn setup() -> (
        dotaoss_server::local::LocalMatch,
        Vec<dotaoss_client::ClientSession>,
        LuaTeam,
    ) {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        let at = support::OPEN_MID;
        let positions = [at, at + Vec2::from_ints(284, 0)];
        let commands: Vec<_> = (0..2)
            .map(|at| {
                crate::support::issue(
                    &mut sessions[at],
                    IssuedOrder::hero(Order::Cheat {
                        cheat: Cheat::Teleport { at: positions[at] },
                    }),
                )
            })
            .collect();
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[commands[0]], &[commands[1]]]).unwrap())
        {
            support::fold(session, stream);
        }
        let keys = support::DEFAULT_KEYS;
        let seats = [BotSeat {
            slot: SlotId(0),
            hero: HeroId::SHADOW_FIEND,
        }];
        let limits =
            dotaoss_lua::native::NativeConfig::new(Team::Radiant, seats.to_vec(), keys).limits;
        let mut lua = LuaTeam::new(Team::Radiant, &seats, limits, keys).unwrap();
        lua.add_script(SlotId(0),ScriptKind::Takeover,"hidden_history",b"local enemy local frame=0 function Think() frame=frame+1;if not enemy then enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1];assert(enemy) end local value=enemy:GetMovementDirectionStability();if frame>31 and frame<=40 then assert(type(value)=='number' and value>=0 and value<=1,'visible window must fill') elseif frame>40 then assert(value==0,'hidden or newly visible history must report bounded 0') end GetBot():Action_MoveDirectly(Vector(-6000,-6500,0)) end").unwrap();
        (local, sessions, lua)
    }
    let (mut a, mut sa, mut la) = setup();
    let (mut b, mut sb, mut lb) = setup();
    let enemy = sa[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| unit.team == Team::Dire && unit.kind == dotaoss_proto::UnitKind::Hero)
        .unwrap()
        .id;
    let home =
        dotaoss_core::fountain_landing_aim(dotaoss_core::map_of(dotaoss_core::DOTA_ID), Team::Dire);
    for _ in 0..40 {
        let aa = la.think(&sa[0]).unwrap();
        let bb = lb.think(&sb[0]).unwrap();
        support::assert_ran_clean(&aa);
        support::assert_ran_clean(&bb);
        let oa: Vec<_> = aa.bots[0]
            .orders
            .iter()
            .map(|&order| crate::support::issue(&mut sa[0], order))
            .collect();
        let ob: Vec<_> = bb.bots[0]
            .orders
            .iter()
            .map(|&order| crate::support::issue(&mut sb[0], order))
            .collect();
        for (session, stream) in sa.iter_mut().zip(a.step(&[&oa, &[]]).unwrap()) {
            support::fold(session, stream);
        }
        for (session, stream) in sb.iter_mut().zip(b.step(&[&ob, &[]]).unwrap()) {
            support::fold(session, stream);
        }
    }
    for (local, sessions) in [(&mut a, &mut sa), (&mut b, &mut sb)] {
        let hide = crate::support::issue(
            &mut sessions[1],
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at: home },
            }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[], &[hide]]).unwrap())
        {
            support::fold(session, stream);
        }
        assert!(sessions[0].current().unwrap().unit(enemy).is_none());
    }
    let mut hidden_differed = false;
    for tick in 0..40 {
        let aa = la.think(&sa[0]).unwrap();
        let bb = lb.think(&sb[0]).unwrap();
        support::assert_ran_clean(&aa);
        support::assert_ran_clean(&bb);
        assert_eq!(aa.bots[0].orders, bb.bots[0].orders);
        let own_a: Vec<_> = aa.bots[0]
            .orders
            .iter()
            .map(|&order| crate::support::issue(&mut sa[0], order))
            .collect();
        let own_b: Vec<_> = bb.bots[0]
            .orders
            .iter()
            .map(|&order| crate::support::issue(&mut sb[0], order))
            .collect();
        let hidden = crate::support::issue(
            &mut sb[1],
            IssuedOrder::hero(Order::Move {
                target: Target::Pos(
                    home + if tick < 20 {
                        Vec2::from_ints(-400, 0)
                    } else {
                        Vec2::from_ints(0, 384)
                    },
                ),
            }),
        );
        for (session, stream) in sa.iter_mut().zip(a.step(&[&own_a, &[]]).unwrap()) {
            support::fold(session, stream);
        }
        for (session, stream) in sb.iter_mut().zip(b.step(&[&own_b, &[hidden]]).unwrap()) {
            support::fold(session, stream);
        }
        hidden_differed |= sa[1].own_hero().unwrap().pos != sb[1].own_hero().unwrap().pos;
    }
    assert!(hidden_differed, "the hidden movement paths really differ");
    for (local, sessions, lua) in [(&mut a, &mut sa, &mut la), (&mut b, &mut sb, &mut lb)] {
        let near = sessions[0].own_hero().unwrap().pos + Vec2::from_ints(224, 0);
        let show = crate::support::issue(
            &mut sessions[1],
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at: near },
            }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[], &[show]]).unwrap())
        {
            support::fold(session, stream);
        }
        assert!(sessions[0].current().unwrap().unit(enemy).is_some());
        let turn = lua.think(&sessions[0]).unwrap();
        support::assert_ran_clean(&turn);
    }
}

#[test]
fn the_entity_tracker_restarts_observed_history_after_a_death_and_respawn_gap() {
    use dotaoss_client::IssuedOrder;
    use dotaoss_proto::{Cheat, Order};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let hero = sessions[0].own_hero().unwrap().id;
    fn advance(
        local: &mut dotaoss_server::local::LocalMatch,
        sessions: &mut [dotaoss_client::ClientSession],
        orders: &[IssuedOrder],
    ) {
        let outgoing: Vec<_> = orders
            .iter()
            .map(|&order| crate::support::issue(&mut sessions[0], order))
            .collect();
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&outgoing, &[]]).unwrap())
        {
            support::fold(session, stream);
        }
    }
    for _ in 0..31 {
        advance(&mut local, &mut sessions, &[]);
    }
    assert_eq!(
        sessions[0]
            .entity(hero)
            .unwrap()
            .direction_history
            .stability(30),
        Some(1.0)
    );
    advance(
        &mut local,
        &mut sessions,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Suicide,
        })],
    );
    assert!(
        sessions[0].entity(hero).unwrap().last_death.is_some(),
        "the shared tracker folded the death event"
    );
    for _ in 0..3 {
        advance(&mut local, &mut sessions, &[]);
        assert_eq!(
            sessions[0]
                .entity(hero)
                .unwrap()
                .direction_history
                .stability(30),
            None
        );
    }
    advance(
        &mut local,
        &mut sessions,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Respawn,
        })],
    );
    let track = sessions[0].entity(hero).unwrap();
    assert!(track.visible);
    assert!(
        track.last_death.is_none(),
        "the observed respawn traversed the tracker reset branch"
    );
    assert_eq!(track.direction_history.stability(30), None);
    for _ in 0..30 {
        advance(&mut local, &mut sessions, &[]);
    }
    assert_eq!(
        sessions[0]
            .entity(hero)
            .unwrap()
            .direction_history
            .stability(30),
        None
    );
    advance(&mut local, &mut sessions, &[]);
    assert_eq!(
        sessions[0]
            .entity(hero)
            .unwrap()
            .direction_history
            .stability(30),
        Some(1.0)
    );
}

#[test]
fn the_entity_tracker_keeps_consecutive_positions_across_a_death_and_immediate_respawn() {
    use dotaoss_client::IssuedOrder;
    use dotaoss_proto::{Cheat, Order};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let hero = sessions[0].own_hero().unwrap().id;
    for _ in 0..31 {
        for (session, stream) in sessions.iter_mut().zip(local.step(&[&[], &[]]).unwrap()) {
            support::fold(session, stream);
        }
    }
    assert!(
        sessions[0]
            .entity(hero)
            .unwrap()
            .direction_history
            .stability(30)
            .is_some()
    );
    let commands: Vec<_> = [Cheat::Suicide, Cheat::Respawn]
        .into_iter()
        .map(|cheat| {
            crate::support::issue(&mut sessions[0], IssuedOrder::hero(Order::Cheat { cheat }))
        })
        .collect();
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&commands, &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert_eq!(sessions[0].own_hero().unwrap().id, hero);
    assert!(
        sessions[0]
            .entity(hero)
            .unwrap()
            .direction_history
            .stability(30)
            .is_some(),
        "death is not an observation gap"
    );
    for (session, stream) in sessions.iter_mut().zip(local.step(&[&[], &[]]).unwrap()) {
        support::fold(session, stream);
    }
    let track = sessions[0].entity(hero).unwrap();
    assert!(track.last_death.is_none());
    assert!(
        track.direction_history.stability(30).is_some(),
        "the respawn tracker branch must retain consecutive observations"
    );
}
