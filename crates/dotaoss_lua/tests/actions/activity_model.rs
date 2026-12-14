use crate::support;
use dotaoss_client::{Activity, ActivityPhase, ActivityProfile, IssuedOrder};
use dotaoss_proto::{AbilitySlot, Cheat, Order, SlotId, Target, Team, Vec2};

use crate::support::step_sessions as step;

fn seen_unit(session: &dotaoss_client::ClientSession, slot: usize) -> dotaoss_proto::EntityId {
    session
        .current()
        .expect("current view")
        .player(SlotId(slot as u8))
        .expect("player")
        .unit
        .expect("visible unit")
}

fn profile() -> ActivityProfile {
    ActivityProfile {
        idle_ms: Some(1000),
        run_ms: Some(1000),
        flail_ms: Some(1000),
        stunned_ms: Some(1000),
        channel_ms: [Some(1000); 6],
        alternate_attacks: false,
        ..ActivityProfile::default()
    }
}
// This fixture supplies its own one-second clips; no installed content is needed.
/// One turn of an observer that asserts the actor's activity in Lua and moves to a point that names the actor's cycle.
fn query_turn(
    session: &dotaoss_client::ClientSession,
    observer: usize,
    actor: usize,
    expected: i32,
) -> dotaoss_lua::TeamTurn {
    let side = if observer == 0 {
        Team::Radiant
    } else {
        Team::Dire
    };
    let slot = SlotId(observer as u8);
    let mut team = crate::support::default_team(side, slot, dotaoss_proto::HeroId::SHADOW_FIEND);
    team.set_gc_stress(dotaoss_lua::GcStress::Full);
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::Limits::DEFAULT);
    modules
        .set_activity_profile("npc_dota_hero_nevermore", profile())
        .expect("profile");
    team.set_modules(modules).expect("modules");
    let player = if actor == 0 { 0 } else { 5 };
    let source = format!(
        r#"
        function Think()
            local actor=nil
            for _,u in ipairs(GetUnitList(UNIT_LIST_ALL)) do
                if u:IsHero() and u:GetPlayerID()=={player} then actor=u end
            end
            assert(actor)
            assert(not pcall(actor.GetAnimActivity,{{}}))
            assert(not pcall(actor.GetAnimCycle,{{}}))
            assert(actor:GetAnimActivity()=={expected}, "expected {expected}, got "..actor:GetAnimActivity())
            local cycle=actor:GetAnimCycle()
            if {expected}==-1 then assert(cycle==-1) else assert(cycle>=0 and cycle<1) end
            GetBot():Action_MoveToLocation(Vector(1000+cycle*1000,1000,0))
        end
    "#
    );
    team.add_script(
        slot,
        dotaoss_lua::ScriptKind::Takeover,
        "activity_query",
        source.as_bytes(),
    )
    .expect("script");
    let turn = team.think(session).expect("think");
    support::assert_ran_clean(&turn);
    turn
}
/// The cycle the actor is at, read back from the move [`query_turn`] sends.
fn query(
    session: &dotaoss_client::ClientSession,
    observer: usize,
    actor: usize,
    expected: i32,
) -> i32 {
    let turn = query_turn(session, observer, actor, expected);
    assert_eq!(turn.bots[0].orders.len(), 1);
    let Order::Move {
        target: Target::Pos(at),
    } = turn.bots[0].orders[0].order
    else {
        panic!("query-derived move");
    };
    at.x.raw
}
fn fog_reader(side: Team, slot: SlotId, actor: usize) -> dotaoss_lua::LuaTeam {
    let mut team = crate::support::default_team(side, slot, dotaoss_proto::HeroId::SHADOW_FIEND);
    team.set_gc_stress(dotaoss_lua::GcStress::Full);
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::Limits::DEFAULT);
    modules
        .set_activity_profile("npc_dota_hero_nevermore", profile())
        .expect("profile");
    team.set_modules(modules).expect("modules");
    let player = if actor == 0 { 0 } else { 5 };
    let source = format!(
        r#"
        local actor=nil
        function Think()
            if actor==nil then
                for _,u in ipairs(GetUnitList(UNIT_LIST_ALL)) do
                    if u:IsHero() and u:GetPlayerID()=={player} then actor=u end
                end
                assert(actor and actor:GetAnimActivity()>=1500)
            else
                assert(actor:GetAnimActivity()==-1)
                assert(actor:GetAnimCycle()==-1.0)
            end
        end
    "#
    );
    team.add_script(
        slot,
        dotaoss_lua::ScriptKind::Takeover,
        "activity_fog",
        source.as_bytes(),
    )
    .expect("script");
    team
}
#[test]
fn observed_activity_tracks_real_idle_cast_and_attack_without_advancing_in_fog() {
    for observer in [0, 1] {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let actor = 1 - observer;
        {
            let world = local.world_mut();
            world.cheats = true;
            world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
            world.cheat(
                SlotId(0),
                None,
                Cheat::AllVision { on: true },
                &mut Vec::new(),
            );
            for (index, at) in [
                (actor, Vec2::from_ints(9000, 9000)),
                (observer, Vec2::from_ints(9100, 9000)),
            ] {
                let unit = world.seats[index].unit.expect("hero");
                world.cheat(
                    SlotId(index as u8),
                    Some(unit),
                    Cheat::Teleport { at },
                    &mut Vec::new(),
                );
            }
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        let stops: Vec<_> = sessions
            .iter_mut()
            .map(|session| {
                crate::support::issue(
                    session,
                    IssuedOrder::hero(Order::Move {
                        target: Target::None,
                    }),
                )
            })
            .collect();
        step(&mut local, &mut sessions, &[&[stops[0]], &[stops[1]]]);
        let actor_id = seen_unit(&sessions[observer], actor);
        let target = seen_unit(&sessions[actor], observer);
        let idle = sessions[observer]
            .entity(actor_id)
            .expect("seen actor")
            .activity
            .sample(profile())
            .expect("activity");
        assert_eq!(idle.activity, Activity::Idle);
        let before = idle.cycle.expect("known loop");
        let idle_query = query(&sessions[observer], observer, actor, 1500);
        for _ in 0..5 {
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        let idle = sessions[observer]
            .entity(actor_id)
            .expect("seen actor")
            .activity
            .sample(profile())
            .expect("activity");
        assert_eq!(idle.activity, Activity::Idle);
        assert!(idle.cycle.expect("cycle") > before);
        assert!(query(&sessions[observer], observer, actor, 1500) > idle_query);
        let learn = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot(0),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(learn);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let cast = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot(0),
                target: Target::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(cast);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        // Enemy cast view is redacted on the wire (1_r0_3): enemy observers see
        // Activity::Cast { ability: None, slot: None } + Windup from action_phase,
        // while the casting side sees slot + advancing cast cycle.
        let enemy_cast = sessions[observer]
            .entity(actor_id)
            .expect("seen actor")
            .activity
            .sample(profile())
            .expect("activity");
        assert!(matches!(
            enemy_cast.activity,
            Activity::Cast {
                ability: None,
                slot: None,
            }
        ));
        assert_eq!(enemy_cast.phase, ActivityPhase::Windup);
        assert!(enemy_cast.cycle.is_none());
        let own_cast = sessions[actor]
            .entity(seen_unit(&sessions[actor], actor))
            .expect("own actor")
            .activity
            .sample(profile())
            .expect("activity");
        assert!(matches!(
            own_cast.activity,
            Activity::Cast {
                slot: Some(AbilitySlot(0)),
                ..
            }
        ));
        assert_eq!(own_cast.phase, ActivityPhase::Windup);
        let before = own_cast.cycle.expect("cast cycle");
        let cast_query = query(&sessions[actor], actor, actor, 1510);
        step(&mut local, &mut sessions, &[&[], &[]]);
        let own_cast = sessions[actor]
            .entity(seen_unit(&sessions[actor], actor))
            .expect("own actor")
            .activity
            .sample(profile())
            .expect("activity");
        assert!(own_cast.cycle.expect("cast cycle") > before);
        assert!(query(&sessions[actor], actor, actor, 1510) > cast_query);
        let attack = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Attack {
                target: Target::Unit(target),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(attack);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let mut winding = None;
        for _ in 0..90 {
            let seen = sessions[observer]
                .entity(actor_id)
                .expect("actor")
                .activity
                .sample(profile())
                .expect("activity");
            if matches!(seen.activity, Activity::Attack { .. })
                && seen.phase == ActivityPhase::Windup
            {
                winding = Some(seen);
                break;
            }
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        let winding = winding.expect("visible windup");
        let attack_query = query(&sessions[observer], observer, actor, 1503);
        let mut advanced = false;
        for _ in 0..12 {
            step(&mut local, &mut sessions, &[&[], &[]]);
            let seen = sessions[observer]
                .entity(actor_id)
                .expect("actor")
                .activity
                .sample(profile())
                .expect("activity");
            assert!(
                seen.cycle
                    .is_none_or(|cycle| cycle.raw >= 0 && cycle.raw < 65536)
            );
            if seen.phase == ActivityPhase::Windup && seen.cycle > winding.cycle {
                assert!(query(&sessions[observer], observer, actor, 1503) > attack_query);
                advanced = true;
                break;
            }
        }
        assert!(advanced, "visible enemy windup cycle advances");
        let mut backswing = false;
        for _ in 0..60 {
            step(&mut local, &mut sessions, &[&[], &[]]);
            let body = sessions[observer]
                .entity(actor_id)
                .expect("visible attacker");
            if body
                .unit
                .action_phase
                .is_some_and(|phase| phase.phase == dotaoss_proto::UnitActionPhase::AttackBackswing)
            {
                let sample = body.activity.sample(profile()).expect("backswing model");
                assert_eq!(sample.phase, ActivityPhase::Recovery);
                assert!(matches!(sample.activity, Activity::Attack { .. }));
                assert!(
                    sample
                        .cycle
                        .is_some_and(|cycle| cycle.raw >= 0 && cycle.raw < 65536)
                );
                backswing = true;
                break;
            }
        }
        assert!(
            backswing,
            "the authoritative attack backswing reaches the shared model"
        );
        let mut fog = fog_reader(
            if observer == 0 {
                Team::Radiant
            } else {
                Team::Dire
            },
            SlotId(observer as u8),
            actor,
        );
        assert!(
            fog.think(&sessions[observer])
                .expect("visible think")
                .failures
                .is_empty()
        );
        {
            let world = local.world_mut();
            world.cheat(
                SlotId(0),
                None,
                Cheat::AllVision { on: false },
                &mut Vec::new(),
            );
            for (index, at) in [
                (
                    actor,
                    dotaoss_core::fountain_landing_aim(
                        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
                        if actor == 0 {
                            Team::Radiant
                        } else {
                            Team::Dire
                        },
                    ),
                ),
                (
                    observer,
                    dotaoss_core::fountain_landing_aim(
                        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
                        if observer == 0 {
                            Team::Radiant
                        } else {
                            Team::Dire
                        },
                    ),
                ),
            ] {
                let unit = world.seats[index].unit.expect("hero");
                world.cheat(
                    SlotId(index as u8),
                    Some(unit),
                    Cheat::Teleport { at },
                    &mut Vec::new(),
                );
            }
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        let track = sessions[observer].entity(actor_id).expect("remembered");
        assert!(!track.visible);
        assert!(
            fog.think(&sessions[observer])
                .expect("hidden think")
                .failures
                .is_empty()
        );
        let frozen = track.activity;
        for _ in 0..8 {
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert_eq!(
            sessions[observer]
                .entity(actor_id)
                .expect("remembered")
                .activity,
            frozen
        );
    }
}

#[test]
fn real_cast_points_backswings_and_item_channels_publish_their_own_progress() {
    use dotaoss_proto::{ItemId, ItemSlot, UnitActionPhase as Kind};
    for actor in [0, 1] {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        {
            let world = local.world_mut();
            world.cheats = true;
            world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
            let hero = world.seats[actor].unit.expect("actor");
            world.cheat(
                SlotId(actor as u8),
                Some(hero),
                Cheat::Levels { count: 5 },
                &mut Vec::new(),
            );
            world.cheat(
                SlotId(actor as u8),
                Some(hero),
                Cheat::Refresh,
                &mut Vec::new(),
            );
            world.cheat(
                SlotId(0),
                None,
                Cheat::AllVision { on: true },
                &mut Vec::new(),
            );
            world.cheat(
                SlotId(actor as u8),
                Some(hero),
                Cheat::Teleport {
                    at: Vec2::from_ints(9000, 9000),
                },
                &mut Vec::new(),
            );
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        let learn = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot(5),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(learn);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let cast = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot(5),
                target: Target::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(cast);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let unit = sessions[actor].own_hero().expect("caster");
        let point = unit.action_phase.expect("phase");
        assert_eq!(point.phase, Kind::CastPoint);
        // Requiem of Souls AbilityCastPoint 1.67 s = 50.1 ticks, rounded up to whole ticks.
        let cast_ticks = 51;
        assert_eq!(point.elapsed % dotaoss_core::BEATS_PER_TICK, 0);
        assert_eq!(
            point.elapsed / dotaoss_core::BEATS_PER_TICK
                + unit.cast.expect("cast observation").goes_off_in,
            cast_ticks,
            "elapsed plus observed time left equals the catalogue cast point"
        );
        let mut recovered = false;
        for steps in 1..=90 {
            step(&mut local, &mut sessions, &[&[], &[]]);
            let phase = sessions[actor]
                .own_hero()
                .expect("caster")
                .action_phase
                .expect("phase");
            if phase.phase == Kind::CastBackswing {
                assert_eq!(
                    steps,
                    cast_ticks - point.elapsed / dotaoss_core::BEATS_PER_TICK,
                    "exact cast-to-recovery tick"
                );
                // The cast point ends 0.9 of a tick into the 51st tick (51 - 50.1).
                assert_eq!(
                    phase.elapsed,
                    dotaoss_core::BEATS_PER_TICK * 9 / 10,
                    "recovery begins with exactly the cast-point overshoot"
                );
                let observed = sessions[actor]
                    .entity(sessions[actor].own_hero().expect("hero").id)
                    .expect("track")
                    .activity
                    .sample(profile())
                    .expect("activity");
                assert!(
                    matches!(
                        observed.activity,
                        Activity::Cast {
                            ability: None,
                            slot: None
                        }
                    ),
                    "a recovery without an ability observation must not reuse the previous spell"
                );
                recovered = true;
                break;
            }
        }
        assert!(
            recovered,
            "cast recovery is projected separately from its cast point"
        );
        {
            let world = local.world_mut();
            let body = world.seats[actor].unit.expect("hero");

            world.cheat(
                SlotId(actor as u8),
                Some(body),
                Cheat::Item {
                    item: ItemId::TOWN_PORTAL_SCROLL,
                },
                &mut Vec::new(),
            );
            world.cheat(
                SlotId(actor as u8),
                Some(body),
                Cheat::Refresh,
                &mut Vec::new(),
            );
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        assert!(
            sessions[actor]
                .own_hero()
                .expect("hero")
                .town_portal
                .is_some(),
            "scroll in dedicated slot"
        );
        let use_scroll = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::TOWN_PORTAL,
                target: Target::None,
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[actor].push(use_scroll);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
        let mut channel = None;
        for _ in 0..30 {
            // A reader first comes round to where the scroll carries him: no phase until the
            // channel starts.
            let phase = sessions[actor].own_hero().expect("hero").action_phase;
            if let Some(phase) = phase
                && phase.phase == Kind::Channel
            {
                channel = Some(phase);
                break;
            }
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        let channel = channel.expect("real item channel");
        assert_eq!(
            channel.elapsed, 0,
            "the first channel observation begins at zero elapsed beats"
        );
        let hero = sessions[actor].own_hero().expect("hero");
        assert!(
            hero.channel.is_none(),
            "an item channel has no ability identity"
        );
        let activity = sessions[actor]
            .entity(hero.id)
            .expect("tracked caster")
            .activity
            .sample(profile())
            .expect("channel activity");
        assert!(
            matches!(
                activity.activity,
                Activity::Channel {
                    ability: None,
                    slot: None
                }
            ),
            "an item channel must discard the previous spell identity: {:?}",
            activity.activity
        );
        // The actor reads its own read: the move its script gives meanwhile is held back until it lands, so no order.
        let turn = query_turn(&sessions[actor], actor, actor, 1520);
        assert!(turn.bots[0].orders.is_empty(), "{:?}", turn.bots[0].orders);
        step(&mut local, &mut sessions, &[&[], &[]]);
        let next = sessions[actor]
            .own_hero()
            .expect("hero")
            .action_phase
            .expect("phase");
        assert_eq!(next.phase, Kind::Channel);
        assert_eq!(next.elapsed, channel.elapsed + dotaoss_core::BEATS_PER_TICK);
        // item_tpscroll AbilityChannelTime 3.0 s.
        let duration = 90;
        for elapsed in 2..duration {
            step(&mut local, &mut sessions, &[&[], &[]]);
            let phase = sessions[actor]
                .own_hero()
                .expect("hero")
                .action_phase
                .expect("channel not over early");
            assert_eq!(phase.phase, Kind::Channel);
            assert_eq!(phase.elapsed, elapsed * dotaoss_core::BEATS_PER_TICK);
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        assert!(
            sessions[actor]
                .own_hero()
                .expect("hero")
                .action_phase
                .is_none(),
            "channel ends on its exact catalogue tick"
        );
    }
}

#[test]
fn missing_activity_profiles_return_sentinels_without_discarding_orders() {
    use dotaoss_lua::{Keys, Limits, ScriptKind};
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        dotaoss_proto::HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    );
    lua.add_script(SlotId(0),ScriptKind::Takeover,"no_profiles",b"function Think() local b=GetBot(); assert(b:GetAnimActivity()==-1); assert(b:GetAnimCycle()==-1); b:Action_MoveToLocation(Vector(0,0,0)) end").expect("script");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
}
