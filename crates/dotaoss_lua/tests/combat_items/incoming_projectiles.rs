use crate::support;
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, Order, SlotId, Target, Team, Vec2};

use crate::support::step_sessions as step;

fn seen_unit(session: &dotaoss_client::ClientSession, slot: usize) -> dotaoss_proto::EntityId {
    session
        .current()
        .expect("view")
        .player(SlotId(slot as u8))
        .expect("player")
        .unit
        .expect("target")
}

fn reader(observer: usize, actor: usize) -> LuaTeam {
    let slot = SlotId(observer as u8);
    let mut team = crate::support::default_team(
        if observer == 0 {
            Team::Radiant
        } else {
            Team::Dire
        },
        slot,
        HeroId::SHADOW_FIEND,
    );
    team.set_gc_stress(dotaoss_lua::GcStress::Full);
    let player = if actor == 0 { 0 } else { 5 };
    let source = format!(
        r#"
        local phase,caster=0,nil
        function Think()
            phase=phase+1
            local bot=GetBot()
            assert(not pcall(bot.GetIncomingTrackingProjectiles,{{}}))
            local shots=bot:GetIncomingTrackingProjectiles()
            assert(type(shots)=='table' and #shots>0)
            local shot=shots[1]
            assert(shot.location.x>=-216 and shot.location.x<=384)
            assert(shot.location.y==84, "projectile y="..shot.location.y)
            assert(shot.is_attack==true and shot.is_dodgeable==true)
            assert(shot.ability==nil)
            if phase==1 then
                caster=shot.caster
                assert(caster and caster:GetPlayerID()=={player})
                assert(shot.playerid=={player})
                assert(type(caster:GetIncomingTrackingProjectiles())=='table')
            else
                assert(shot.caster==nil and shot.playerid==-1)
                assert(caster:GetIncomingTrackingProjectiles()==nil)
            end
            bot:Action_MoveToLocation(shot.location)
        end
    "#
    );
    team.add_script(
        slot,
        ScriptKind::Takeover,
        "incoming_projectiles",
        source.as_bytes(),
    )
    .expect("script");
    team
}
#[test]
fn incoming_attacks_follow_real_missiles_without_revealing_an_unseen_caster() {
    for observer in [0, 1] {
        let actor = 1 - observer;
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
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
                // Place both actors 300 units north of the rock at (9550, 9000).
                (actor, Vec2::from_ints(9000, 9300)),
                (observer, Vec2::from_ints(9550, 9300)),
            ] {
                let id = world.seats[index].unit.expect("hero");
                world.cheat(
                    SlotId(index as u8),
                    Some(id),
                    Cheat::Teleport { at },
                    &mut Vec::new(),
                );
            }
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        let stops: Vec<_> = sessions
            .iter_mut()
            .map(|s| {
                crate::support::issue(
                    s,
                    IssuedOrder::hero(Order::Move {
                        target: Target::None,
                    }),
                )
            })
            .collect();
        step(&mut local, &mut sessions, &[&[stops[0]], &[stops[1]]]);
        let target = seen_unit(&sessions[actor], observer);
        let attack = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Attack {
                target: Target::Unit(target),
            }),
        );
        let mut orders = [Vec::new(), Vec::new()];
        orders[actor].push(attack);
        step(&mut local, &mut sessions, &[&orders[0], &orders[1]]);
        let mut found = false;
        for _ in 0..90 {
            if sessions[observer]
                .current()
                .expect("view")
                .projectiles
                .iter()
                .any(|p| p.target == Some(seen_unit(&sessions[observer], observer)))
            {
                found = true;
                break;
            }
            step(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(found, "real attack missile");
        let mut reader = reader(observer, actor);
        let turn = reader.think(&sessions[observer]).expect("seen think");
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1, "query-derived move");
        {
            let world = local.world_mut();
            world.cheat(
                SlotId(0),
                None,
                Cheat::AllVision { on: false },
                &mut Vec::new(),
            );
            let id = world.seats[actor].unit.expect("actor");
            let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
            let at = dotaoss_core::fountain_landing_aim(
                map,
                if actor == 0 {
                    Team::Radiant
                } else {
                    Team::Dire
                },
            );
            world.cheat(
                SlotId(actor as u8),
                Some(id),
                Cheat::Teleport { at },
                &mut Vec::new(),
            );
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
        let turn = reader
            .think(&sessions[observer])
            .expect("unseen caster think");
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1, "missile remains observed");
    }
}

#[test]
fn tracking_spell_disjointability_is_independent_of_attack_classification() {
    use dotaoss_proto::{AbilityId, Angle, EntityId, Inflictor, ProjectileView};
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let session = &mut sessions[0];
    let mut view = session.current().unwrap().clone();
    let target = session.own_hero().unwrap();
    view.tick += 1;
    view.projectiles = [true, false]
        .into_iter()
        .enumerate()
        .map(|(index, disjointable)| ProjectileView {
            id: EntityId {
                idx: 2000 + index as u32,
                generation: 1,
            },
            pos: target.pos,
            facing: Angle::default(),
            team: Team::Dire,
            source: None,
            target: Some(target.id),
            inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
            seen_by: None,
            model: None,
            disjointable,
            homing: true,
        })
        .collect();
    support::ingest_tick(session, view, Vec::new());
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "spell_projectiles",
        br#"
        function Think()
            local shots = GetBot():GetIncomingTrackingProjectiles()
            assert(#shots == 2 and not shots[1].is_attack and not shots[2].is_attack)
            assert(shots[1].is_dodgeable and not shots[2].is_dodgeable)
        end
        "#,
    )
    .unwrap();
    let turn = lua.think(session).unwrap();
    support::assert_ran_clean(&turn);
}
