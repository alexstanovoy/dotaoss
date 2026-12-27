use crate::support;
use dotaoss_lua::ScriptKind;
use dotaoss_proto::{HeroId, SlotId, Team};
fn check(session: &dotaoss_bot_sdk::BotSession, index: usize, source: &[u8]) {
    let slot = SlotId::new(index as u8).expect("slot");
    let mut lua = crate::support::default_team(session.team(), slot, HeroId::SHADOW_FIEND);
    lua.add_script(slot, ScriptKind::Takeover, "shared_query", source)
        .unwrap();
    let turn = lua.think(session).unwrap();
    support::assert_ran_clean(&turn);
}
fn both(source: &[u8]) {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for (index, session) in sessions.iter().enumerate() {
        check(session, index, source);
    }
}
#[test]
fn unspent_points_count_one_shared_raze_rank_group() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for index in 0..2 {
        check(
            &sessions[index],
            index,
            b"function Think() assert(GetBot():GetAbilityPoints()==1) end",
        );
        let issued = crate::support::issue(
            &mut sessions[index],
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Learn {
                slot: dotaoss_proto::AbilitySlot::of::<0>(),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[index].push(issued);
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&commands[0], &commands[1]]).unwrap())
        {
            support::fold(session, stream);
        }
        check(
            &sessions[index],
            index,
            b"function Think() assert(GetBot():GetAbilityPoints()==0) end",
        );
    }
}
#[test]
fn projectile_speed_comes_from_the_shared_body_definition() {
    both(b"function Think() assert(GetBot():GetAttackProjectileSpeed()==1200) end");
}
#[test]
fn base_damage_variance_is_half_the_base_damage_interval() {
    both(b"function Think() assert(GetBot():GetBaseDamageVariance()==3) end");
}
#[test]
fn stash_value_counts_a_nonempty_received_stash() {
    let (_, sessions) = support::courier_delivery_setup();
    check(&sessions[0],0,b"function Think() assert(GetBot():GetStashValue()==55,tostring(GetBot():GetStashValue())) end");
}
#[test]
fn extrapolation_without_a_second_observation_keeps_the_received_position() {
    both(b"function Think() local p=GetBot():GetLocation(); local q=GetBot():GetExtrapolatedLocation(2); assert(q.x==p.x and q.y==p.y) end");
}
#[test]
fn attack_target_is_nil_when_the_seat_observes_no_attack() {
    both(b"function Think() assert(GetBot():GetAttackTarget()==nil) end");
}
#[test]
fn bot_identity_uses_the_same_explicit_declaration_as_player_identity() {
    both(b"function Think() assert(GetBot():IsBot()); assert(IsPlayerBot(GetBot():GetPlayerID())) end");
}
#[test]
fn incoming_damage_uses_the_shared_damage_rules() {
    both(b"function Think() local bot=GetBot(); assert(bot:GetActualIncomingDamage(100,DAMAGE_TYPE_PURE)==100); assert(bot:GetActualIncomingDamage(100,DAMAGE_TYPE_MAGICAL)==73,tostring(bot:GetActualIncomingDamage(100,DAMAGE_TYPE_MAGICAL))); assert(bot:GetActualIncomingDamage(0,DAMAGE_TYPE_PHYSICAL)==0) end");
}
#[test]
fn nearby_lane_creeps_do_not_include_base_buildings_or_couriers() {
    both(b"function Think() assert(#GetBot():GetNearbyLaneCreeps(1600,false)==0); assert(#GetBot():GetNearbyLaneCreeps(1600,true)==0) end");
}
#[test]
fn nearby_neutrals_do_not_include_allied_units() {
    both(b"function Think() assert(#GetBot():GetNearbyNeutralCreeps(1600)==0) end");
}
#[test]
fn secret_shop_distance_uses_public_shop_geometry() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for (index, session) in sessions.iter().enumerate() {
        let unit = session.own_hero().unwrap();
        let distance =
            dotaoss_core::distance_from_secret_shop(session.map(), unit.pos, unit.bound).unwrap();
        assert!(distance > 0);
        check(
            session,
            index,
            format!("function Think() assert(GetBot():DistanceFromSecretShop()=={distance}) end")
                .as_bytes(),
        );
    }
}
#[test]
fn populated_nearby_queries_and_attack_target_follow_a_received_encounter() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, DemoUnit, Order, Target, Vec2};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let at = Vec2::from_ints(9216, 9216);
    for index in 0..2 {
        support::teleport(
            &mut local,
            &mut sessions,
            index,
            at + Vec2::from_ints(index as i32 * 400, 0),
        );
    }
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::StartGame,
            Cheat::ClearModifiers {
                target: Target::None,
            },
            Cheat::CreateCreeps {
                enemy: true,
                at: at + Vec2::from_ints(100, 0),
            },
            Cheat::SpawnUnit {
                unit: DemoUnit::Neutral {
                    id: dotaoss_core::NeutralKind::Kobold.id(),
                },
                team: Team::Neutral,
                at: at + Vec2::from_ints(200, 0),
            },
        ],
    );
    check(&sessions[0],0,b"function Think() assert(#GetBot():GetNearbyLaneCreeps(1600,true)>0,'lane'); assert(#GetBot():GetNearbyNeutralCreeps(1600)>0,'neutral') end");
    let creep = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| unit.team == Team::Dire && dotaoss_core::kind_def(unit.kind).lane_creep)
        .unwrap()
        .clone();
    let target = creep.id;
    support::face_toward(&mut local, &mut sessions, 0, creep.pos);
    let attack = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(target),
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[attack], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    check(&sessions[0],0,b"function Think() local target=GetBot():GetAttackTarget(); assert(target and target:GetTeam()==TEAM_DIRE and target:CanBeSeen(),'attack target') end");
}
#[test]
fn extrapolation_projects_the_received_nonzero_velocity() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Order, Vec2};
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let at = sessions[0].own_hero().unwrap().pos;
    let mut order = Some(crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(at + Vec2::from_ints(1000, 0)),
        }),
    ));
    for tick in 0..60 {
        let commands = if tick == 0 {
            order.take().into_iter().collect()
        } else {
            Vec::new()
        };
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&commands, &[]]).unwrap())
        {
            support::fold(session, stream);
        }
        let own = sessions[0].own_hero().unwrap();
        if sessions[0]
            .entity(own.id)
            .unwrap()
            .velocity
            .is_some_and(|velocity| velocity.delta != Vec2::ZERO)
        {
            check(&sessions[0],0,b"function Think() local bot=GetBot(); local p=bot:GetLocation(); local q=bot:GetExtrapolatedLocation(1); assert(q.x~=p.x or q.y~=p.y) end");
            return;
        }
    }
    panic!("the real movement order must yield observed displacement");
}
#[test]
fn hostile_received_armor_and_large_script_damage_are_rejected_before_core_arithmetic() {
    use dotaoss_proto::Fixed;
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().unwrap().id;
    support::advance(&mut sessions[0], |view| {
        view.units
            .iter_mut()
            .find(|unit| unit.id == own)
            .unwrap()
            .armor = Fixed::MIN;
    });
    check(&sessions[0],0,b"function Think() local ok,why=pcall(GetBot().GetActualIncomingDamage,GetBot(),2147483647,DAMAGE_TYPE_PHYSICAL); assert(not ok and string.find(tostring(why),'received damage statistics exceed projection range',1,true)) end");
}
