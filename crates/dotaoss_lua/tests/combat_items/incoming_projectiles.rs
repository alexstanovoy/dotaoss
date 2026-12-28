use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, Order, SlotId, Team, Vec2};

use crate::support::step_sessions as step;

fn seen_unit(session: &dotaoss_bot_sdk::BotSession, slot: usize) -> dotaoss_proto::EntityId {
    session
        .current()
        .expect("view")
        .player(SlotId::new(slot as u8).expect("slot"))
        .expect("player")
        .unit
        .expect("target")
}

fn reader(observer: usize, actor: usize) -> LuaTeam {
    let slot = SlotId::new(observer as u8).expect("slot");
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
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            0,
            &[Cheat::StartGame, Cheat::AllVision { on: true }],
        );
        // Place both actors 300 units north of the rock at (9550, 9000).
        support::teleport(
            &mut local,
            &mut sessions,
            actor,
            Vec2::from_ints(9000, 9300),
        );
        support::teleport(
            &mut local,
            &mut sessions,
            observer,
            Vec2::from_ints(9550, 9300),
        );
        let stops: Vec<_> = sessions
            .iter_mut()
            .map(|s| {
                crate::support::issue(
                    s,
                    IssuedOrder::hero(Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    }),
                )
            })
            .collect();
        step(&mut local, &mut sessions, &[&stops[0..1], &stops[1..2]]);
        let target = seen_unit(&sessions[actor], observer);
        let attack = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(target),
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
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let at = dotaoss_core::fountain_landing_aim(
            map,
            if actor == 0 {
                Team::Radiant
            } else {
                Team::Dire
            },
        );
        let fog_off = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::AllVision { on: false }),
        );
        let retreat = crate::support::issue(
            &mut sessions[actor],
            IssuedOrder::cheat(Cheat::Teleport { at }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[0].push(fog_off);
        commands[actor].push(retreat);
        step(&mut local, &mut sessions, &[&commands[0], &commands[1]]);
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
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    view.projectiles = [true, false]
        .into_iter()
        .enumerate()
        .map(|(index, disjointable)| ProjectileView {
            id: EntityId::new(2000 + index as u32, 1),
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
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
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

#[test]
fn incoming_orb_attack_reports_is_attack_true_alongside_plain_attack_and_spell() {
    use dotaoss_proto::{AbilitySlot, AttackTarget, NavTarget, Target};

    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::DROW_RANGER),
            (Team::Dire, HeroId::VENGEFUL_SPIRIT),
        ],
        Vec::new(),
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::StartGame, Cheat::AllVision { on: true }],
    );
    support::teleport(&mut local, &mut sessions, 0, Vec2::from_ints(9000, 9300));
    support::teleport(&mut local, &mut sessions, 1, Vec2::from_ints(9550, 9300));

    // Learn Frost Arrows on Drow (slot 0) and Magic Missile on Vengeful Spirit (slot 0), then hold.
    let learn0 = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
    );
    let learn1 = support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
    );
    step(&mut local, &mut sessions, &[&[learn0], &[learn1]]);
    let stop0 = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: NavTarget::None,
        }),
    );
    let stop1 = support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Move {
            target: NavTarget::None,
        }),
    );
    step(&mut local, &mut sessions, &[&[stop0], &[stop1]]);

    let wait_missile =
        |local: &mut _, sessions: &mut [dotaoss_bot_sdk::BotSession], target: usize| {
            let target_id = seen_unit(&sessions[target], target);
            for _ in 0..90 {
                if sessions[target]
                    .current()
                    .expect("view")
                    .projectiles
                    .iter()
                    .any(|p| p.target == Some(target_id))
                {
                    return;
                }
                step(local, sessions, &[&[], &[]]);
            }
            panic!("expected incoming tracking projectile on seat {target}");
        };

    // 1. Real orb attack (Drow Ranger Frost Arrows): is_attack == true, ability == frost_arrows.
    let dire_from_rad = seen_unit(&sessions[0], 1);
    let cast_orb = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(dire_from_rad),
        }),
    );
    step(&mut local, &mut sessions, &[&[cast_orb], &[]]);
    wait_missile(&mut local, &mut sessions, 1);

    let mut orb_bot = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::VENGEFUL_SPIRIT);
    orb_bot
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "orb_incoming",
            br#"
            function Think()
                local shots = GetBot():GetIncomingTrackingProjectiles()
                assert(#shots == 1, "expected 1 orb missile, got " .. #shots)
                local shot = shots[1]
                assert(shot.is_attack == true, "orb attack must report is_attack == true")
                assert(shot.is_dodgeable == true, "orb attack must be dodgeable")
                assert(shot.ability ~= nil, "visible orb attack must report orb ability handle")
                assert(shot.ability:GetName() == "drow_ranger_frost_arrows",
                    "unexpected orb ability: " .. tostring(shot.ability:GetName()))
            end
            "#,
        )
        .expect("orb script");
    support::assert_ran_clean(&orb_bot.think(&sessions[1]).expect("orb think"));

    // Stop Drow and let the Frost Arrow finish landing before firing a plain attack.
    let stop_after_orb = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: NavTarget::None,
        }),
    );
    step(&mut local, &mut sessions, &[&[stop_after_orb], &[]]);
    for _ in 0..45 {
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    assert!(
        sessions[1].current().expect("view").projectiles.is_empty(),
        "control: orb missile cleared before plain attack"
    );

    // 2. Plain attack from Drow Ranger: is_attack == true, ability == nil.
    let dire_target = seen_unit(&sessions[0], 1);
    let plain_attack = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Unit(dire_target),
        }),
    );
    step(&mut local, &mut sessions, &[&[plain_attack], &[]]);
    wait_missile(&mut local, &mut sessions, 1);

    let mut plain_bot =
        support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::VENGEFUL_SPIRIT);
    plain_bot
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "plain_incoming",
            br#"
            function Think()
                local shots = GetBot():GetIncomingTrackingProjectiles()
                assert(#shots >= 1, "expected plain attack missile")
                local shot = shots[1]
                assert(shot.is_attack == true, "plain attack must report is_attack == true")
                assert(shot.is_dodgeable == true, "plain attack must be dodgeable")
                assert(shot.ability == nil, "plain attack must report ability == nil")
            end
            "#,
        )
        .expect("plain script");
    support::assert_ran_clean(&plain_bot.think(&sessions[1]).expect("plain think"));

    // 3. Spell projectile (Vengeful Spirit Magic Missile): is_attack == false.
    let rad_from_dire = seen_unit(&sessions[1], 0);
    let cast_spell = support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(rad_from_dire),
        }),
    );
    step(&mut local, &mut sessions, &[&[], &[cast_spell]]);
    wait_missile(&mut local, &mut sessions, 0);

    let mut spell_bot =
        support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::DROW_RANGER);
    spell_bot
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "spell_incoming",
            br#"
            function Think()
                local shots = GetBot():GetIncomingTrackingProjectiles()
                assert(#shots >= 1, "expected spell missile")
                local shot = shots[1]
                assert(shot.is_attack == false, "spell missile must report is_attack == false")
                assert(shot.is_dodgeable == true, "Magic Missile is dodgeable")
                assert(shot.ability ~= nil and shot.ability:GetName() == "vengefulspirit_magic_missile",
                    "unexpected spell ability: " .. tostring(shot.ability and shot.ability:GetName()))
            end
            "#,
        )
        .expect("spell script");
    support::assert_ran_clean(&spell_bot.think(&sessions[0]).expect("spell think"));
}
