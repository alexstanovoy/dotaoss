use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{BotSeat, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, ItemId, Order, SlotId, Team, Vec2};
fn host() -> LuaTeam {
    LuaTeam::new_measured(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
        true,
    )
    .unwrap()
}
fn movement(x: i32) -> IssuedOrder {
    IssuedOrder::hero(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9216 + x, 9216)),
    })
}
#[test]
fn callback_errors_keep_issued_orders_and_do_not_skip_later_callbacks() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "main",
        b"function Think() GetBot():Action_MoveToLocation(Vector(1,0,0)) end",
    )
    .unwrap();
    lua.add_script(SlotId::of::<0>(),ScriptKind::AbilityItemUsage,"usage",b"function AbilityUsageThink() GetBot():Action_MoveToLocation(Vector(2,0,0)); error('ability callback failed') end function ItemUsageThink() GetBot():Action_MoveToLocation(Vector(3,0,0)) end").unwrap();
    lua.add_script(SlotId::of::<0>(),ScriptKind::ItemPurchase,"purchase",b"function ItemPurchaseThink() assert(GetBot():ActionImmediate_PurchaseItem('item_branches')==PURCHASE_ITEM_SUCCESS); error('purchase callback failed') end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    for expected in ["ability callback failed", "purchase callback failed"] {
        assert!(
            turn.failures
                .iter()
                .any(|failure| failure.error.to_string().contains(expected)),
            "{expected}: {:?}",
            turn.failures
        );
    }
    assert_eq!(
        turn.bots[0].orders,
        vec![
            movement(1),
            movement(2),
            movement(3),
            IssuedOrder::hero(Order::Buy {
                item: ItemId::IRON_BRANCH
            })
        ]
    );
    let outgoing: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&outgoing, &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert!(
        sessions[0]
            .own_hero()
            .unwrap()
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH)
    );
}
#[test]
fn a_team_callback_error_does_not_cancel_the_heros_think() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::TeamDesires,
        "team",
        b"function TeamThink() assert(GetBot() == nil); error('team callback failed') end",
    )
    .unwrap();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "main",
        b"function Think() GetBot():Action_MoveToLocation(Vector(2,0,0)) end",
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert!(
        turn.failures
            .iter()
            .any(|failure| failure.error.to_string().contains("team callback failed"))
    );
    assert_eq!(turn.bots[0].orders, vec![movement(2)]);
}

#[test]
fn mode_on_start_sees_committed_mode_and_desire_even_before_raising() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Mode(1),
        "laning",
        br#"
        function GetDesire() return 0.9 end
        function OnStart()
            local bot = GetBot()
            assert(bot:GetActiveMode() == BOT_MODE_LANING)
            assert(bot:GetActiveModeDesire() == 0.9)
            error('on_start failed')
        end
        function Think()
            local bot = GetBot()
            assert(bot:GetActiveMode() == BOT_MODE_LANING)
            bot:Action_MoveToLocation(Vector(3,0,0))
        end
        "#,
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert!(
        turn.failures
            .iter()
            .any(|failure| failure.error.to_string().contains("on_start failed")),
        "{:?}",
        turn.failures
    );
    assert!(turn.bots[0].orders.contains(&movement(3)));
}

#[test]
fn callback_error_summaries_are_bounded_without_losing_the_failure_count() {
    let teams = [
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Dire,
    ];
    let (_, sessions) = support::local(&teams);
    let seats: Vec<_> = (0..5)
        .map(|slot| BotSeat {
            slot: SlotId::new(slot).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    )
    .unwrap();
    for slot in 0..5 {
        for mode in 1..=15 {
            lua.add_script(
                SlotId::new(slot).expect("slot"),
                ScriptKind::Mode(mode),
                "failing_mode",
                b"function GetDesire() error('mode failed') end",
            )
            .unwrap();
        }
    }
    let turn = lua.think(&sessions[0]).unwrap();
    assert_eq!(
        turn.failures.len(),
        64,
        "bounded retained callback diagnostics"
    );
    assert!(
        turn.failures.len() as u64 + turn.hook_activity.suppressed_callback_errors >= 75,
        "each attempted mode failure must be counted"
    );
    assert_eq!(turn.bots.len(), 5, "every configured seat still executes");
}

#[test]
fn a_retained_callback_error_does_not_keep_the_scripts_large_string_allocation() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "large_error",
        b"function Think() error(string.rep('x',65536)) end",
    )
    .unwrap();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::AbilityItemUsage,
        "after_error",
        b"function ItemUsageThink() GetBot():Action_MoveToLocation(Vector(1,0,0)) end",
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert_eq!(turn.failures.len(), 1);
    let luagee::Error::Runtime { message, .. } = &turn.failures[0].error else {
        panic!("runtime failure expected");
    };
    assert!(message.len() <= 2048);
    assert!(
        message.capacity() <= 2048,
        "retained string storage must be bounded, got {}",
        message.capacity()
    );
    assert_eq!(turn.bots[0].orders, vec![movement(1)]);
}

#[test]
fn a_direct_move_uses_unit_pathfinding_around_a_tree_and_arrives() {
    use dotaoss_proto::{Cheat, Fixed};
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let hero = sessions[0].own_hero().unwrap();
    let home = hero.pos;
    let radius = hero.bound;
    let terrain = dotaoss_core::map::Terrain::of(dotaoss_core::DOTA_ID).expect("dota terrain");
    let trees = sessions[0].statics().trees();
    let units = &sessions[0].current().expect("view").units;
    let point_clear = |p: Vec2| {
        let r = radius.to_int() + 16;
        let offsets = [
            (0, 0),
            (r, 0),
            (-r, 0),
            (0, r),
            (0, -r),
            (r, r),
            (-r, r),
            (r, -r),
            (-r, -r),
        ];
        offsets
            .into_iter()
            .all(|(dx, dy)| terrain.walkable(p + Vec2::from_ints(dx, dy)))
            && trees
                .iter()
                .all(|t| !p.within(*t, radius + Fixed::from_int(48)))
            && units
                .iter()
                .all(|u| !p.within(u.pos, u.bound + radius + Fixed::from_int(32)))
    };
    let (from, to) = trees
        .iter()
        .copied()
        .filter(|tree| home.within(*tree, Fixed::from_int(2000)))
        .find_map(|tree| {
            let from = tree - Vec2::from_ints(160, 0);
            let to = tree + Vec2::from_ints(160, 0);
            (point_clear(from) && point_clear(to)).then_some((from, to))
        })
        .expect("nearby tree with walkable endpoints and a blocked straight segment");
    let teleport = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::Teleport { at: from }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[teleport], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    let mut lua = host();
    let source = format!(
        "function Think() GetBot():Action_MoveDirectly(Vector({},{},0)) end",
        to.x.to_int() - 9216,
        to.y.to_int() - 9216
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "direct_move",
        source.as_bytes(),
    )
    .unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(to)
        })]
    );
    let outgoing: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    let mut detoured = false;
    let mut arrived = false;
    for tick in 0..300 {
        let orders = if tick == 0 { outgoing.as_slice() } else { &[] };
        for (session, stream) in sessions.iter_mut().zip(local.step(&[orders, &[]]).unwrap()) {
            support::fold(session, stream);
        }
        let pos = sessions[0].own_hero().unwrap().pos;
        detoured |= (pos.y - from.y).abs() > Fixed::from_int(24);
        if pos.within(to, Fixed::from_int(8)) {
            arrived = true;
            break;
        }
    }
    assert!(arrived, "direct move must finish at its target");
    assert!(
        detoured,
        "unit pathfinding must route around the standing tree"
    );
}
#[cfg(all(feature = "native", target_os = "linux"))]
#[test]
fn the_first_visibility_query_fits_the_production_callback_budget() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let limits = dotaoss_lua::native::NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    )
    .limits;
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        limits,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"first_visibility",b"function Think() assert(IsLocationVisible(GetBot():GetLocation())); GetBot():Action_MoveDirectly(Vector(1,0,0)) end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders, vec![movement(1)]);
}
