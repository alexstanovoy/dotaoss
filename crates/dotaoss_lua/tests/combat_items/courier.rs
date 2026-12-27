use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_lua::{Limits, LuaTeam};
use dotaoss_proto::{AbilityId, HeroId, ItemId, Order, SlotId, Team};

fn team(fail: bool) -> LuaTeam {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(support::courier_modules(fail))
        .expect("modules");
    lua.load_pack().expect("pack");
    lua
}
fn command(
    session: &BotSession,
    order: &dotaoss_client_sdk::IssuedOrder,
    ability: AbilityId,
) -> bool {
    let Some(courier) = session.own_courier() else {
        return false;
    };
    order.unit_selector() == Some(courier.id)
        && matches!(order.unit_order().cloned(), Some(Order::Cast { slot, .. }) if courier.abilities.get(usize::from(slot.index())).is_some_and(|entry| entry.id == ability))
}

#[test]
fn missing_courier_hooks_fetch_and_deliver_with_bounded_retries() {
    let (mut local, mut sessions) = support::courier_delivery_setup();
    let mut lua = team(false);
    let (mut fetched, mut delivered) = (0, 0);
    let mut received = false;
    let mut delivery_ticks = Vec::new();
    for tick in 0..3000 {
        let turn = lua.think(&sessions[0]).expect("turn");
        support::assert_ran_clean(&turn);
        fetched += turn.bots[0]
            .orders
            .iter()
            .filter(|order| command(&sessions[0], order, AbilityId::TAKE_STASH))
            .count();
        let deliveries = turn.bots[0]
            .orders
            .iter()
            .filter(|order| command(&sessions[0], order, AbilityId::DELIVER))
            .count();
        assert!(deliveries <= 1);
        if deliveries == 1 {
            delivery_ticks.push(sessions[0].current().expect("view").tick);
        }
        delivered += deliveries;
        if tick == 0 {
            assert_eq!(fetched, 1, "stash needs a courier request");
        }
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect();
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&orders, &[]]).expect("step"))
        {
            support::fold(session, stream);
        }
        received |= sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH);
        if received {
            break;
        }
    }
    assert!(received);
    assert_eq!(fetched, 1);
    assert!(delivered > 0);
    assert!(
        delivery_ticks
            .windows(2)
            .all(|ticks| ticks[1].index().saturating_sub(ticks[0].index()) == 30),
        "delivery retry ticks: {delivery_ticks:?}"
    );
}

#[test]
fn a_later_hook_error_keeps_its_published_native_courier_request() {
    let (mut local, mut sessions) = support::courier_delivery_setup();
    let mut lua = team(true);
    let rejected = lua.think(&sessions[0]).expect("first turn");
    assert_eq!(rejected.failures.len(), 1);
    assert!(rejected.bots[0].orders.iter().any(|order| command(
        &sessions[0],
        order,
        AbilityId::TAKE_STASH
    )));
    let outgoing: Vec<_> = rejected.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&outgoing, &[]]).expect("next tick"))
    {
        support::fold(session, stream);
    }
    let retried = lua.think(&sessions[0]).expect("retry");
    support::assert_ran_clean(&retried);
    assert!(!retried.bots[0].orders.iter().any(|order| command(
        &sessions[0],
        order,
        AbilityId::TAKE_STASH
    )));
}

#[test]
fn an_explicit_minion_hook_exclusively_controls_the_courier() {
    let (_, sessions) = support::courier_delivery_setup();
    for source in [
        "function MinionThink(unit) end",
        "function MinionThink(unit) unit:Action_MoveToLocation(Vector(0,0,0)) end",
    ] {
        let mut lua = support::seat_team(
            Team::Radiant,
            SlotId::of::<0>(),
            HeroId::SHADOW_FIEND,
            Limits::DEFAULT,
            support::DEFAULT_KEYS,
        );
        let modules = support::courier_modules(false);

        lua.set_modules(modules).expect("modules");
        lua.load_pack().expect("pack");
        lua.add_script(
            SlotId::of::<0>(),
            dotaoss_lua::ScriptKind::Minion,
            "=minion_override",
            source.as_bytes(),
        )
        .expect("minion source");
        let turn = lua.think(&sessions[0]).expect("turn");
        support::assert_ran_clean(&turn);
        assert!(
            !turn.bots[0].orders.iter().any(|order| command(
                &sessions[0],
                order,
                AbilityId::TAKE_STASH
            )),
            "explicit minion behavior replaces native courier management"
        );
        let courier = sessions[0].own_courier().expect("courier").id;
        let moves = turn.bots[0]
            .orders
            .iter()
            .filter(|order| {
                order.unit_selector() == Some(courier)
                    && matches!(order.unit_order().cloned(), Some(Order::Move { .. }))
            })
            .count();
        assert_eq!(moves, usize::from(source.contains("Action_MoveToLocation")));
    }
}

#[test]
fn an_unchanged_unacknowledged_courier_request_retries_exactly_on_its_30_tick_lease() {
    let (_, sessions) = support::courier_delivery_setup();
    let mut session = sessions[0].clone();
    let mut view = session.current().expect("view").clone();
    let mut lua = team(false);
    let mut requested = Vec::new();
    for elapsed in 0..=90 {
        if elapsed > 0 {
            view.tick = session
                .current()
                .expect("view")
                .tick
                .saturating_add(dotaoss_proto::Ticks::new(1));
            support::ingest_tick(&mut session, view.clone(), Vec::new());
        }
        let turn = lua.think(&session).expect("turn");
        support::assert_ran_clean(&turn);
        let count = turn.bots[0]
            .orders
            .iter()
            .filter(|order| command(&session, order, AbilityId::TAKE_STASH))
            .count();
        assert!(count <= 1);
        if count == 1 {
            requested.push(elapsed);
        }
    }
    assert_eq!(requested, vec![0, 30, 60, 90]);
}
