use crate::support;
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{HeroId, ItemSlot, Order, SlotId, Team};
#[test]
fn swapping_two_slots_issues_an_ordinary_inventory_order() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for (at, session) in sessions.iter().enumerate() {
        let slot = SlotId::new(at as u8).expect("slot");
        let mut lua = crate::support::default_team(session.team(), slot, HeroId::SHADOW_FIEND);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "swap",
            b"function Think() GetBot():ActionImmediate_SwapItems(0,6) end",
        )
        .unwrap();
        let turn = lua.think(session).unwrap();
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1);
        assert_eq!(
            turn.bots[0].orders[0]
                .unit_order()
                .cloned()
                .expect("unit order"),
            Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<6>()
            }
        );
    }
}
#[test]
fn a_finite_path_has_an_interrupting_first_move_and_a_queued_tail() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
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
        "path",
        b"
        local issued = false
        function Think()
            local bot = GetBot()
            if not issued then
                issued = true
                bot:Action_MovePath({Vector(1,2,0),Vector(3,4,0)})
                bot:ActionQueue_MoveToLocation(Vector(5,6,0))
                assert(bot:NumQueuedActions()==3)
                assert(bot:GetQueuedActionType(0)==BOT_ACTION_TYPE_MOVE_TO)
                assert(bot:GetQueuedActionType(2)==BOT_ACTION_TYPE_MOVE_TO)
                assert(bot:GetQueuedActionType(3)==-1)
            else
                assert(bot:GetCurrentActionType()==BOT_ACTION_TYPE_MOVE_TO)
                assert(bot:NumQueuedActions()==2)
            end
        end
    ",
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    let orders = &turn.bots[0].orders;
    assert_eq!(
        orders.len(),
        1,
        "only the controller head is sent to the server"
    );
    assert_eq!(
        orders[0].unit_order().cloned().expect("unit order"),
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9217, 9218))
        }
    );
    assert!(
        orders[0].queue_mode() == dotaoss_proto::QueueMode::Now,
        "waiting waypoints are client state, not server Shift orders"
    );
    support::step_issued(&mut local, &mut sessions, 0, orders);
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.is_empty(),
        "still walking to the first waypoint"
    );
}
#[test]
fn oversized_paths_fail_without_publishing_a_partial_path() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"path_limit",b"function Think() local p={} for i=1,100 do p[i]=Vector(i,1,0) end GetBot():Action_MovePath(p) end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert_eq!(turn.failures.len(), 1);
    assert!(format!("{:?}", turn.failures).contains("movement path exceeds the waypoint limit"));
    assert!(turn.bots.iter().all(|bot| bot.orders.is_empty()));
}
#[test]
fn a_tree_cast_maps_the_host_owned_tree_id_to_an_ordinary_item_target() {
    use dotaoss_proto::{Cheat, ItemId, Target};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Item {
            item: ItemId::TANGO,
        }],
    );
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
        "tree_cast",
        b"function Think() GetBot():Action_UseAbilityOnTree(GetBot():GetItemInSlot(0),0) end",
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders[0]
            .unit_order()
            .cloned()
            .expect("unit order"),
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(sessions[0].statics().trees()[0])
        }
    );
}
#[test]
fn catching_a_path_order_limit_error_cannot_publish_its_partial_prefix() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"path_capacity",b"function Think() local bot=GetBot(); for i=1,64 do bot:ActionImmediate_SwapItems(0,1) end local ok,why=pcall(bot.Action_MovePath,bot,{Vector(1,2,0),Vector(3,4,0)}); assert(not ok and string.find(tostring(why),'order limit exceeded',1,true)) end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 64);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .all(|order| matches!(order.unit_order().cloned(), Some(Order::Swap { .. })))
    );
}
