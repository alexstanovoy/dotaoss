use crate::support;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Limits, LuaTeam, ModuleBank};
use dotaoss_proto::{HeroId, Order, SlotId, Target, Team, Vec2};

fn team(usage: Option<&[u8]>) -> LuaTeam {
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    if let Some(source) = usage {
        modules
            .insert("ability_item_usage_nevermore", source)
            .expect("usage");
    }
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    lua
}

#[test]
fn missing_auxiliary_hooks_learn_and_cast_through_real_orders() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(None);
    let mut requested_cast = false;
    let mut cast_went = false;
    for tick in 0..8000 {
        let turn = lua.think(&sessions[0]).expect("turn");
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        if tick == 0 {
            assert!(
                turn.bots[0]
                    .orders
                    .iter()
                    .any(|order| matches!(order.unit_order().cloned(), Some(Order::Learn { .. }))),
                "default skill point must be spent"
            );
        }
        requested_cast |= turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Cast { .. })));
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect();
        let opponent = crate::support::issue(
            &mut sessions[1],
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(9216, 9216)),
            }),
        );
        let mut ended = false;
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&orders, &[opponent]]).expect("step"))
        {
            ended |= support::fold(session, stream).is_some();
        }
        cast_went |= sessions[0].own_hero().is_some_and(|own| {
            own.abilities
                .iter()
                .any(|ability| !ability.cooldown_left().is_zero())
        });
        if cast_went || ended {
            break;
        }
    }
    assert!(requested_cast);
    assert!(
        cast_went,
        "an emitted cast must actually reach the simulation"
    );
}

#[test]
fn explicit_empty_auxiliary_hooks_remain_authoritative() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(Some(
        b"function AbilityUsageThink() end function AbilityLevelUpThink() end",
    ));
    let turn = lua.think(&sessions[0]).expect("turn");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert!(
        !turn.bots[0]
            .orders
            .iter()
            .any(|order| order.unit_selector().is_none()
                && matches!(
                    order.unit_order().cloned(),
                    Some(Order::Learn { .. } | Order::Cast { .. })
                ))
    );
}

#[test]
fn default_items_use_ready_carried_regeneration_without_repeating_its_active_effect() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for _ in 0..2 {
        let buy = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Buy {
                item: dotaoss_proto::ItemId::HEALING_SALVE,
            }),
        );
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[buy], &[]]).expect("purchase"))
        {
            support::fold(session, stream);
        }
    }
    let mut walk = Some(crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9216, 9216)),
        }),
    ));
    for tick in 0..250 {
        let first = if tick == 0 { walk.take() } else { None };
        let orders = first.as_slice();
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[orders, &[]]).expect("walk step"))
        {
            support::fold(session, stream);
        }
    }
    let mut lua = team(None);
    low_health_step(&mut local, &mut sessions);
    let first = lua.think(&sessions[0]).expect("item turn");
    assert!(first.failures.is_empty(), "{:?}", first.failures);
    let use_item = first.bots[0]
        .orders
        .iter()
        .find(|order| matches!(order.unit_order().cloned(), Some(Order::Use { .. })))
        .expect("regeneration use");
    let issued = crate::support::issue(&mut sessions[0], use_item.clone());
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[issued], &[]]).expect("use step"))
    {
        support::fold(session, stream);
    }
    assert!(
        sessions[0]
            .own_hero()
            .expect("hero")
            .effects
            .iter()
            .any(|effect| effect.inflictor
                == Some(dotaoss_proto::Inflictor::Item(
                    dotaoss_proto::ItemId::HEALING_SALVE
                )))
    );
    low_health_step(&mut local, &mut sessions);
    let second = lua.think(&sessions[0]).expect("active effect turn");
    assert!(second.failures.is_empty(), "{:?}", second.failures);
    assert!(
        !second.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Use { .. })))
    );
}

#[test]
fn missing_purchase_hooks_equip_the_bot_without_rebuying_completed_starting_goals() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let initial = sessions[0].current().expect("view").players[0]
        .gold()
        .expect("own gold");
    let mut lua = team(None);
    let mut branch_buys = 0;
    for tick in 0..20 {
        let turn = lua.think(&sessions[0]).expect("turn");
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        let purchases: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .filter(|order| matches!(order.unit_order().cloned(), Some(Order::Buy { .. })))
            .collect();
        if tick == 0 {
            assert_eq!(purchases.len(), 1, "an unoverridden bot must equip itself");
        }
        branch_buys += purchases.iter().filter(|order| matches!(order.unit_order().cloned(), Some(Order::Buy { item }) if dotaoss_core::item_by_key("item_branches") == Some(item))).count();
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
    }
    assert_eq!(branch_buys, 2);
    assert!(
        sessions[0].current().expect("view").players[0]
            .gold()
            .expect("own gold")
            < initial
    );
    assert!(
        sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .count()
            >= 2
    );
}

#[test]
fn upgraded_equipment_satisfies_its_component_goals() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let branch = dotaoss_core::item_by_key("item_branches").expect("branch");
    let buy = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy { item: branch }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[buy], &[]]).expect("step"))
    {
        support::fold(session, stream);
    }
    let own = sessions[0].own_hero().expect("hero");
    let source = own.id;
    let template = *own.items.iter().flatten().next().expect("item template");
    support::advance(&mut sessions[0], |view| {
        view.players[0].set_gold(Some(10000));
        let own = view
            .units
            .iter_mut()
            .find(|unit| unit.id == source)
            .expect("hero");
        own.items.fill(None);
        for (slot, key) in [
            "item_branches",
            "item_branches",
            "item_wraith_band",
            "item_bottle",
            "item_power_treads",
        ]
        .into_iter()
        .enumerate()
        {
            let id = dotaoss_core::item_by_key(key).expect("equipment");
            let definition = dotaoss_core::item_def(id).expect("definition");
            own.items[slot] = Some(dotaoss_proto::ItemView {
                id,
                mode: definition.mode,
                charges: (definition.charges > 0).then_some(definition.charges),
                ..template
            });
        }
    });
    let turn = team(None).think(&sessions[0]).expect("turn");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    let wand = dotaoss_core::item_by_key("item_magic_wand").expect("wand");
    let boots = dotaoss_core::item_by_key("item_boots").expect("boots");
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|order| order.unit_order() == Some(&Order::Buy { item: wand }))
    );
    assert!(
        !turn.bots[0]
            .orders
            .iter()
            .any(|order| order.unit_order() == Some(&Order::Buy { item: boots }))
    );
}

fn low_health_step(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [dotaoss_bot_sdk::BotSession],
) {
    let source = sessions[0].own_hero().expect("hero").id;
    let mut streams = local.step(&[&[], &[]]).expect("observation step");
    for message in &mut streams[0] {
        if let dotaoss_proto::ServerMsg::Tick(rec) = message {
            rec.view
                .units
                .iter_mut()
                .find(|unit| unit.id == source)
                .expect("hero")
                .hp = 1;
        }
    }
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
}

#[test]
fn native_casting_requires_zero_cooldown_and_enough_observed_mana() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[dotaoss_proto::Cheat::AllVision { on: true }],
    );
    let original = sessions[0].current().expect("view").clone();
    for (cooldown, enough, expected) in [(0, true, true), (1, true, false), (0, false, false)] {
        let mut session = sessions[0].clone();
        let mut view = original.clone();
        let own = session.own_hero().expect("hero").id;
        let hero = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own)
            .expect("hero");
        hero.pos = Vec2::from_ints(9216, 9216);
        hero.facing = dotaoss_proto::Angle { brads: 0 };
        if let Some(queue) = hero.queue_mut() {
            queue.clear();
        }
        hero.statuses.bits = 0;
        for ability in &mut hero.abilities {
            ability.level = Some(0);
            ability.set_learnable(Some(false));
        }
        let ability = &mut hero.abilities[0];
        assert_eq!(ability.id, dotaoss_proto::AbilityId::RAZE_NEAR);
        ability.level = Some(1);
        ability.passive = false;
        ability.set_cooldown_left(dotaoss_proto::Ticks::new(cooldown));
        let cost = ability.mana_cost().unwrap();
        assert!(cost > 0);
        hero.mana = if enough { cost } else { cost - 1 };
        hero.max_mana = hero.max_mana.max(cost);
        let book = hero.abilities.clone();
        if let Some(kit) = view
            .players
            .iter_mut()
            .find(|player| player.slot == SlotId::of::<0>())
            .expect("player")
            .kit_mut()
        {
            kit.abilities = book;
        }
        let enemy = view
            .units
            .iter_mut()
            .find(|unit| unit.team == Team::Dire && unit.hero.is_some())
            .expect("enemy");
        enemy.pos = Vec2::from_ints(9216 + dotaoss_core::rules::RAZE_DISTANCE[0], 9216);
        enemy.statuses.bits = 0;
        view.tick = session
            .current()
            .expect("view")
            .tick
            .saturating_add(dotaoss_proto::Ticks::new(1));
        support::ingest_tick(&mut session, view, Vec::new());
        let turn = team(None).think(&session).expect("turn");
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        assert_eq!(
            turn.bots[0].orders.iter().any(|order| matches!(
                order.unit_order(),
                Some(Order::Cast {
                    slot,
                    target: Target::None
                }) if *slot == dotaoss_proto::AbilitySlot::of::<0>()
            )),
            expected,
            "cooldown={cooldown}, enough={enough}"
        );
    }
}

fn recipe_nodes(id: dotaoss_proto::ItemId) -> usize {
    let mut pending = vec![(id, 0u8)];
    let mut nodes = 0;
    while let Some((id, depth)) = pending.pop() {
        assert!(depth <= 16);
        nodes += 1;
        if let Some(recipe) = dotaoss_core::item_def(id)
            .expect("definition")
            .recipes()
            .find(|recipe| !recipe.by_charges)
        {
            pending.extend(recipe.parts.iter().map(|part| (*part, depth + 1)));
        }
    }
    nodes
}

#[test]
fn an_exhausted_equipment_projection_keeps_the_scripted_body_order() {
    let (_, sessions) = support::courier_delivery_setup();
    let mut session = sessions[0].clone();
    let mut view = session.current().expect("view").clone();
    let template = *view
        .players
        .iter()
        .find(|player| player.slot == SlotId::of::<0>())
        .expect("player")
        .stash()
        .expect("stash")
        .iter()
        .flatten()
        .next()
        .expect("owned item");
    let heavy = dotaoss_core::Catalogue::FULL
        .sold_items()
        .max_by_key(|id| recipe_nodes(*id))
        .expect("complex item");
    assert!(
        recipe_nodes(heavy) >= 9,
        "fixture must exercise deep recipes"
    );
    let item = |id| dotaoss_proto::ItemView { id, ..template };
    let mut bag: Vec<_> = [
        "item_magic_wand",
        "item_wraith_band",
        "item_bottle",
        "item_power_treads",
        "item_dragon_lance",
    ]
    .iter()
    .map(|key| Some(item(dotaoss_core::item_by_key(key).expect("equipment"))))
    .collect();
    bag.resize(dotaoss_proto::limits::HERO_ITEM_SLOTS, Some(item(heavy)));
    let own = session.own_hero().expect("hero").id;
    view.units
        .iter_mut()
        .find(|unit| unit.id == own)
        .expect("hero")
        .items = bag.clone();
    let player = view
        .players
        .iter_mut()
        .find(|player| player.slot == SlotId::of::<0>())
        .expect("player");
    if let Some(kit) = player.kit_mut() {
        kit.items = bag;
    }
    player.set_stash(Some(vec![Some(item(heavy)); 6]));
    let courier = view
        .units
        .iter_mut()
        .find(|unit| {
            unit.kind == dotaoss_proto::UnitKind::Courier && unit.owner == Some(SlotId::of::<0>())
        })
        .expect("courier");
    courier.items = vec![Some(item(heavy)); dotaoss_proto::limits::COURIER_ITEM_SLOTS];
    view.tick = session
        .current()
        .expect("view")
        .tick
        .saturating_add(dotaoss_proto::Ticks::new(1));
    support::ingest_tick(&mut session, view, Vec::new());
    let mut lua=team(Some(b"function AbilityUsageThink() end function AbilityLevelUpThink() end function ItemUsageThink() end"));
    lua.add_script(SlotId::of::<0>(),dotaoss_lua::ScriptKind::Mode(1),"equipment_projection",b"function GetDesire() return 1 end function Think() GetBot():Action_MoveToLocation(Vector(1,2,0)) end").expect("mode");
    lua.add_script(
        SlotId::of::<0>(),
        dotaoss_lua::ScriptKind::Minion,
        "explicit_courier",
        b"function MinionThink(unit) end",
    )
    .expect("minion");
    let turn = lua.think(&session).expect("bounded projection");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(
        turn.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9217, 9218))
        })]
    );
}
