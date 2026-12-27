use crate::support;
use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{ServerMsg, SlotId, Team};

fn team(slots: &[u8]) -> LuaTeam {
    support::sf_slots_team(Team::Radiant, slots, Limits::DEFAULT)
}

#[test]
fn minion_think_moves_its_courier_through_the_real_order_path() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let courier = sessions[0].own_courier().expect("owned courier").clone();
    let mut lua = team(&[0]);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Minion,
        "minion",
        b"function MinionThink(unit) unit:Action_MoveToLocation(Vector(0,0,0)) end",
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    let hero: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|order| order.unit_selector().is_none())
        .cloned()
        .collect();
    let courier_orders: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|order| order.unit_selector() == Some(courier.id))
        .cloned()
        .collect();
    assert_eq!(
        hero,
        vec![
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::Pos(support::pregame_laning_goal(
                    sessions[0].map(),
                    Team::Radiant
                ))
            }),
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Learn {
                slot: dotaoss_proto::AbilitySlot::of::<0>()
            }),
            dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Buy {
                item: dotaoss_proto::ItemId::IRON_BRANCH
            }),
        ],
        "missing hero hooks use native pregame movement and retain learning and purchase defaults"
    );
    assert_eq!(
        courier_orders,
        vec![dotaoss_client_sdk::IssuedOrder::courier(
            courier.id,
            dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9216, 9216))
            }
        )]
    );
    assert_eq!(
        turn.bots[0].orders.len(),
        hero.len() + courier_orders.len(),
        "no other unit receives orders"
    );
    let mut first = Some(
        turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect::<Vec<_>>(),
    );
    for _ in 0..30 {
        let streams = local
            .step(&[first.take().as_deref().unwrap_or(&[]), &[]])
            .expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            assert!(
                !stream
                    .iter()
                    .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
                "courier move is accepted"
            );
            support::fold(session, stream);
        }
    }
    assert_ne!(
        sessions[0].own_courier().expect("courier still alive").pos,
        courier.pos
    );
}

#[test]
fn a_bot_cannot_move_another_seats_cached_courier() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Radiant, Team::Dire]);
    let mut lua = team(&[0, 1]);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Minion,
        "save_courier",
        b"function MinionThink(unit) _G.saved_courier=unit end",
    )
    .expect("script");
    lua.add_script(
        SlotId::of::<1>(),
        ScriptKind::Takeover,
        "foreign_courier",
        br#"
        function Think()
            assert(_G.saved_courier)
            local ok,err=pcall(function() _G.saved_courier:Action_MoveToLocation(Vector(0,0,0)) end)
            assert(not ok and string.find(err,'visible living courier',1,true))
        end
    "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(turn.bots.iter().all(|bot| bot.orders.is_empty()));
}

#[test]
fn a_cached_courier_absent_from_the_current_view_cannot_be_moved() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let courier = sessions[0].own_courier().expect("owned courier").id;
    let mut lua = team(&[0]);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "stale_courier",
        br#"
        function Think()
            local saved=GetBot().saved_courier
            if saved then
                local ok,err=pcall(function() saved:Action_MoveToLocation(Vector(0,0,0)) end)
                assert(not ok and string.find(err,'visible living courier',1,true))
            end
        end
    "#,
    )
    .expect("script");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Minion,
        "save_courier",
        b"function MinionThink(unit) GetBot().saved_courier=unit end",
    )
    .expect("script");
    assert!(
        lua.think(&sessions[0])
            .expect("first think")
            .failures
            .is_empty()
    );
    support::advance(&mut sessions[0], |view| {
        view.units.retain(|unit| unit.id != courier);
    });
    assert!(
        sessions[0].entity(courier).is_some(),
        "the remembered handle still exists"
    );
    let turn = lua.think(&sessions[0]).expect("second think");
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.is_empty());
}

/// A unit the seat owns besides its hero and courier (a summon, an illusion, a dominated creep)
/// is shown to MinionThink and moved through the order that names it, which the world takes.
#[test]
fn minion_think_drives_an_owned_summon_through_the_real_order_path() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{AbilitySlot, Cheat, HeroId, Order, Target, Vec2};
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::FURION),
            (Team::Dire, HeroId::SHADOW_FIEND),
        ],
        Vec::new(),
    );
    let tree_at = sessions[0].own_hero().expect("hero").pos + Vec2::from_ints(150, 0);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::PlantTree { at: tree_at }],
    );
    let learn = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<2>(),
        }),
    );
    let cast = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<2>(),
            target: Target::Pos(tree_at),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn, cast], &[]]);
    for _ in 0..30 {
        if sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .any(|unit| {
                unit.owner == Some(SlotId::of::<0>())
                    && unit.hero.is_none()
                    && unit.kind != dotaoss_proto::UnitKind::Courier
            })
        {
            break;
        }
        support::advance_sessions(&mut local, &mut sessions, 1);
    }
    let courier = sessions[0].own_courier().expect("owned courier").id;
    let summon = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId::of::<0>())
                && unit.hero.is_none()
                && unit.kind != dotaoss_proto::UnitKind::Courier
        })
        .expect("the summon in view")
        .id;
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::FURION,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Minion,
        "minion",
        b"function MinionThink(unit) unit:Action_MoveToLocation(Vector(0,0,0)) end",
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    let moved = |unit| {
        turn.bots[0].orders.iter().any(|order| {
            order.unit_selector() == Some(unit)
                && matches!(
                    order.unit_order().cloned(),
                    Some(dotaoss_proto::Order::Move { .. })
                )
        })
    };
    assert!(moved(courier), "the courier keeps its hook");
    assert!(moved(summon), "the summon is driven");
    let issued: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|order| order.unit_selector() == Some(summon))
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    let streams = local.step(&[&issued, &[]]).expect("step");
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
        "the world takes the summon's order"
    );
}
