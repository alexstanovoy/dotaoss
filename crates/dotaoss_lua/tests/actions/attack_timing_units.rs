use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team, Vec2};

fn assert_query_move(turn: &dotaoss_lua::TeamTurn, attack_speed: i32) {
    support::assert_ran_clean(turn);
    assert_eq!(turn.bots[0].orders.len(), 1);
    assert_eq!(turn.bots[0].orders[0].unit_selector(), None);
    assert_eq!(
        turn.bots[0].orders[0]
            .unit_order()
            .cloned()
            .expect("unit order"),
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9716, 9216 + attack_speed * 10)),
        }
    );
}

fn fold_step(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [BotSession],
    by_seat: &[&[dotaoss_proto::OutgoingOrder]],
) {
    for (session, stream) in sessions.iter_mut().zip(local.step(by_seat).expect("step")) {
        assert!(
            !stream
                .iter()
                .any(|message| matches!(message, dotaoss_proto::ServerMsg::OrderRejected { .. })),
            "the query move and purchase must be accepted"
        );
        support::fold(session, stream);
    }
}

#[test]
fn attack_timing_uses_base_point_seconds_and_a_speed_multiplier_after_a_real_purchase() {
    let gloves = dotaoss_core::item_by_key("item_gloves").expect("attack-speed item");
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut lua = support::seat_team(
            side,
            SlotId::new(index as u8).expect("slot"),
            HeroId::SHADOW_FIEND,
            Limits::DEFAULT,
            support::DEFAULT_KEYS,
        );
        lua.add_script(SlotId::new(index as u8).expect("slot"),ScriptKind::Takeover,"=attack_timing_units",br#"
            function Think()
                local bot=GetBot()
                assert(math.abs(bot:GetAttackPoint()-0.5)<0.000001, 'base attack point must stay in seconds')
                assert(math.abs(bot:GetSecondsPerAttack()*bot:GetAttackSpeed()-1.6)<0.002, 'speed is normalized to one, not one hundred')
                bot:Action_MoveToLocation(Vector(math.floor(bot:GetAttackPoint()*1000+0.5),math.floor(bot:GetAttackSpeed()*1000+0.5),0))
            end
        "#).expect("script");
        let before = sessions[index].own_hero().expect("hero").clone();
        assert_eq!(
            before.attack_speed,
            dotaoss_proto::Fixed::from_int(125),
            "SF's base100 plus25agility"
        );
        let first = lua.think(&sessions[index]).expect("before purchase");
        assert_query_move(&first, before.attack_speed.to_int());
        let mut orders: Vec<_> = first.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[index], order.clone()))
            .collect();
        orders.push(crate::support::issue(
            &mut sessions[index],
            IssuedOrder::hero(Order::Buy { item: gloves }),
        ));
        let mut by_seat = [Vec::new(), Vec::new()];
        by_seat[index] = orders;
        fold_step(&mut local, &mut sessions, &[&by_seat[0], &by_seat[1]]);
        let after = sessions[index].own_hero().expect("hero after purchase");
        assert!(after.items.iter().flatten().any(|item| item.id == gloves));
        assert!(after.attack_speed > before.attack_speed);
        assert!(
            after.attack_point < before.attack_point,
            "the wire's effective windup changes with attack speed"
        );
        assert!(after.attack_time < before.attack_time);
        let speed = after.attack_speed;
        let next = lua.think(&sessions[index]).expect("after purchase");
        assert_query_move(&next, speed.to_int());
        let outgoing: Vec<_> = next.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[index], order.clone()))
            .collect();
        let mut by_seat = [Vec::new(), Vec::new()];
        by_seat[index] = outgoing;
        fold_step(&mut local, &mut sessions, &[&by_seat[0], &by_seat[1]]);
    }
}
