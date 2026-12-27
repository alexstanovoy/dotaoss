use crate::support;

use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team, Vec2};

#[test]
fn creep_aoe_search_excludes_allied_buildings_during_a_solo_mid_tick_loop() {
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
        "creep_area",
        br#"
        function Think()
            local b=GetBot()
            local area=b:FindAoELocation(false,false,b:GetLocation(),0,1600,0,0)
            assert(area.count==0, 'a creep search must not count buildings')
            b:Action_MoveToLocation(b:GetLocation())
        end
    "#,
    )
    .expect("script");
    for _ in 0..30 {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|issued| crate::support::issue(&mut sessions[0], issued.clone()))
            .collect();
        let streams = local.step(&[&orders, &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
}

fn a_session_with_a_visible_moving_opponent() -> dotaoss_bot_sdk::BotSession {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for _ in 0..2000 {
        let order = dotaoss_client_sdk::IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9216, 9216)),
        });
        let radiant = crate::support::issue(&mut sessions[0], order.clone());
        let dire = crate::support::issue(&mut sessions[1], order);
        let streams = local.step(&[&[radiant], &[dire]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
        if sessions[0].entities().iter().any(|track| {
            track.unit.kind == dotaoss_proto::UnitKind::Hero
                && track.unit.team == Team::Dire
                && track.visible
                && track
                    .velocity
                    .is_some_and(|velocity| velocity.delta != Vec2::ZERO)
        }) {
            return sessions.remove(0);
        }
    }
    panic!("the two heroes never saw each other moving");
}

#[test]
#[allow(
    clippy::float_arithmetic,
    reason = "compare an observed finite displacement with the engine coordinate projection"
)]
fn aoe_future_delay_projects_only_the_observed_enemy_motion() {
    let session = a_session_with_a_visible_moving_opponent();
    let track = session
        .entities()
        .iter()
        .find(|track| {
            track.visible
                && track.unit.kind == dotaoss_proto::UnitKind::Hero
                && track.unit.team == Team::Dire
        })
        .expect("opponent");
    let velocity = track.velocity.expect("observed motion");
    let coordinate = |position: dotaoss_proto::Fixed, delta: dotaoss_proto::Fixed| {
        (f64::from(position.raw) + f64::from(delta.raw) * 15.0 / f64::from(velocity.elapsed_ticks))
            / 65536.0
            - 9216.0
    };
    let source = format!(
        "function Think() local b=GetBot() local a=b:FindAoELocation(true,true,b:GetLocation(),1600,0,0.5,0) assert(a.count==1) assert((a.targetloc-Vector({},{},0)):Length2D()<0.01,'future location must use observed movement') end",
        coordinate(track.unit.pos.x, velocity.delta.x),
        coordinate(track.unit.pos.y, velocity.delta.y)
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
        "future_area",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(&session).expect("think");
    support::assert_ran_clean(&turn);
}

/// One `Think` of `body` for the Radiant hero, with the Dire hero in sight and moving; `body` sees it as `enemy`.
#[track_caller]
fn think_with_a_moving_enemy_in_sight(body: &str) {
    let session = a_session_with_a_visible_moving_opponent();
    let source = format!(
        "function Think() local bot = GetBot() local enemy = bot:GetNearbyHeroes(1600, true, BOT_MODE_NONE)[1] \
         assert(enemy ~= nil and enemy:GetExtrapolatedLocation(1).x ~= enemy:GetLocation().x, 'a moving enemy in sight') \
         {body} end"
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
        "far_prediction",
        source.as_bytes(),
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(&session).expect("think"));
}

#[test]
fn an_extrapolation_far_off_the_map_is_the_linear_prediction() {
    // Dota 7.42a (round-5 run p6aoe): GetExtrapolatedLocation(1e6) of a walking hero was its location plus its
    // velocity times a million, 2.3e8 units from the map; DotaOSS answered nil.
    think_with_a_moving_enemy_in_sight(
        "local at, next, later = enemy:GetLocation(), enemy:GetExtrapolatedLocation(1), enemy:GetExtrapolatedLocation(1e6) \
         assert(later ~= nil, 'a prediction far off the map') \
         assert(math.abs(later.x - (at.x + (next.x - at.x) * 1e6)) < 1, 'x ' .. later.x) \
         assert(math.abs(later.y - (at.y + (next.y - at.y) * 1e6)) < 1, 'y ' .. later.y)",
    );
}

#[test]
fn an_extrapolation_by_a_delay_that_is_no_number_is_no_number() {
    // Dota 7.42a (round-5 run p6aoe): an infinite delay gave (inf, inf) for a walking hero; DotaOSS refused it.
    think_with_a_moving_enemy_in_sight(
        "local later = enemy:GetExtrapolatedLocation(math.huge) \
         assert(later.x - later.x ~= 0 and later.y - later.y ~= 0, 'finite ' .. later.x .. ', ' .. later.y)",
    );
}

#[test]
fn an_area_search_does_not_raise_for_a_prediction_far_off_the_map() {
    // The same unit predicted 3e7 units away is out of every reach; DotaOSS raised "predicted location is outside
    // protocol coordinates". Dota 7.42a answered a count for every delay from 1e3 to 3e6 (round-5 runs p6aoe and p6aoe2).
    think_with_a_moving_enemy_in_sight(
        "local area = bot:FindAoELocation(true, true, bot:GetLocation(), 1600, 200, 1e5, 0) \
         assert(area.count == 0, 'count ' .. area.count)",
    );
}

#[test]
fn an_area_search_counts_a_unit_at_its_predicted_place_far_off_the_map() {
    // Dota 7.42a (round-5 run p6aoe): FindAoELocation(false, true, base, 32767, 200, -100, 0) counted the walking hero
    // alone and named its place 100 s before, 30 km off the map; the search must reach such a place, not raise.
    think_with_a_moving_enemy_in_sight(
        "local there = enemy:GetExtrapolatedLocation(1e3) \
         local area = bot:FindAoELocation(true, true, there, 0, 200, 1e3, 0) \
         assert(area.count == 1, 'count ' .. area.count) \
         assert((area.targetloc - there):Length2D() < 0.01, 'target ' .. area.targetloc.x .. ', ' .. area.targetloc.y)",
    );
}

#[test]
fn an_area_search_with_a_negative_delay_looks_back_along_the_velocity() {
    // Dota 7.42a (round-5 run p6aoe): a delay of -100 counted the walking hero at its place 100 s before.
    think_with_a_moving_enemy_in_sight(
        "local before = enemy:GetExtrapolatedLocation(-100) \
         local area = bot:FindAoELocation(true, true, before, 0, 200, -100, 0) \
         assert(area.count == 1, 'count ' .. area.count)",
    );
}

#[test]
fn nearby_enemy_hero_queries_ignore_the_allied_mode_filter() {
    let session = a_session_with_a_visible_moving_opponent();
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "enemy_modes", b"function Think() local b=GetBot() assert(#b:GetNearbyHeroes(1600,true,99)==1,'enemy mode is not known or filtered') end").expect("script");
    let turn = lua.think(&session).expect("think");
    support::assert_ran_clean(&turn);
}

fn creep_crowd_session(count: usize) -> dotaoss_bot_sdk::BotSession {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut session = sessions.remove(0);
    let template = session.own_hero().expect("hero").clone();
    support::advance(&mut session, |view| {
        for index in 0..count {
            let mut creep = template.clone();
            creep.id = dotaoss_proto::EntityId::new(
                100_000 + u32::try_from(index).expect("bounded crowd"),
                0,
            );
            assert!(
                !view.units.iter().any(|unit| unit.id == creep.id),
                "fixture ids are distinct"
            );
            creep.kind = dotaoss_proto::UnitKind::CreepMelee;
            creep.team = Team::Dire;
            support::redact_enemy_unit(&mut creep);
            creep.hero = None;
            creep.owner = None;
            creep.abilities.clear();
            creep.items.clear();
            creep.town_portal = None;
            creep.effects.clear();
            if let Some(queue) = creep.queue_mut() {
                queue.clear();
            }
            creep.pos.x.raw += i32::try_from(index % 7).expect("column") * 40 * 65536;
            creep.pos.y.raw += i32::try_from(index / 7).expect("row") * 40 * 65536;
            view.units.push(creep);
        }
        view.units.sort_by_key(|unit| unit.id);
    });
    session
}

fn crowd_query(limits: Limits) -> LuaTeam {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        limits,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "crowd_area", br#"
        function Think()
            local bot=GetBot()
            bot:ActionImmediate_SwapItems(0,0)
            local ok,area=pcall(function() return bot:FindAoELocation(true,false,bot:GetLocation(),600,250,0,0) end)
            assert(ok, 'ordinary geometry does not fail')
            assert(area.count==40, 'the complete visible group is found')
            bot:Action_MoveToLocation(area.targetloc)
        end
    "#).expect("script");
    lua
}

#[test]
fn forty_creeps_allow_an_aoe_query_and_following_orders_with_native_fuel() {
    let session = creep_crowd_session(40);
    let mut lua = crowd_query(
        Limits::DEFAULT
            .with_fuel_per_call(125_000)
            .with_fuel_per_tick(500_000),
    );
    let turn = lua.think(&session).expect("think");
    support::assert_ran_clean(&turn);
    assert_eq!(
        turn.bots[0].orders.len(),
        2,
        "the query leaves fuel for the rest of the turn"
    );
}

#[test]
fn an_aoe_query_exhausts_a_small_budget_after_preserving_the_accepted_prefix() {
    let session = creep_crowd_session(160);
    let mut lua = crowd_query(
        Limits::DEFAULT
            .with_fuel_per_call(2_000)
            .with_fuel_per_tick(10_000),
    );
    let turn = lua.think(&session).expect("think");
    assert_eq!(turn.failures.len(), 1);
    assert!(
        matches!(
            turn.failures[0].error,
            luagee::Error::Limit(luagee::Limit::FuelPerCall)
        ),
        "{:?}",
        turn.failures
    );
    assert_eq!(
        turn.bots[0].orders,
        vec![dotaoss_client_sdk::IssuedOrder::hero(Order::Swap {
            from: dotaoss_proto::ItemSlot::of::<0>(),
            to: dotaoss_proto::ItemSlot::of::<0>()
        })],
        "fuel exhaustion aborts pcall and later statements while retaining the earlier accepted order"
    );
}
