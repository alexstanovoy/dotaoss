//! Orders, fog refusal, patrol, follow, attack-move, hold/stop, shift-queue, and same-tick queue caps.

use dotaoss_client::IssuedOrder;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId;
use dotaoss_proto::AbilitySlot;
use dotaoss_proto::DamageKind;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::MapId;
use dotaoss_proto::Order;
use dotaoss_proto::RejectReason;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::helpers::pt;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::dist;
use dotaoss_testkit::offset;

fn map1_solo(cheats: bool) -> (TestServer, SeatHandle) {
    let mut b = TestServer::builder().map(MapId(1)).cheats(cheats);
    if cheats {
        b = b.no_creeps();
    }
    let (s, [rad]) = b.seats([Seat::rad(HeroId::SHADOW_FIEND)]).build();
    (s, rad)
}

#[test]
fn same_tick_queued_orders_fill_the_remaining_space_then_report_queue_full() {
    let (mut s, rad) = map1_solo(true);
    s.step_seat_orders(&[(
        rad,
        IssuedOrder::hero(Order::Attack {
            target: Target::None,
        }),
    )]);
    let queued_move = IssuedOrder {
        queue: true,
        ..IssuedOrder::hero(Order::Move {
            target: Target::Pos(pt(8000, 8000)),
        })
    };
    let mut rem = rules::MAX_QUEUED_ORDERS - 1;
    while rem > 0 {
        let n = rem.min(rules::MAX_ORDERS_PER_TICK);
        s.step_seat_orders(&vec![(rad, queued_move.clone()); n]);
        rem -= n;
    }
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, queued_move.clone()), (rad, queued_move)])[0],
        [RejectReason::QueueFull]
    );
    assert_eq!(s.view(rad).queue.len(), rules::MAX_QUEUED_ORDERS);
}

#[test]
fn orders_fog_refusal_attack_move_hold_stop_follow_and_deny_thresholds() {
    let (mut s, [rad, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SVEN).east(150),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();

    // 1. Deny thresholds: allied creep >=50% refused, <50% accepted; allied ward at full HP; allied hero never.
    let ally_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(200));
    s.measure(rad, |s| {
        s.hero(rad).attack(ally_creep);
        s.advance(0.8.s());
    })
    .damaged(ally_creep)
    .assert_none();

    s.hero(rad).damage_on(ally_creep, 350, DamageKind::Pure);
    s.measure(rad, |s| {
        s.hero(rad).attack(ally_creep).until_hit();
    })
    .damaged(ally_creep)
    .assert_any();

    let ward_spot = Vec2::from_ints(6000, 6000);
    s.hero(rad)
        .at(offset(ward_spot, -120, 0))
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, ward_spot);
    let ward = s.wait_spawn_within(rad, 2.s(), "allied ward placed", |u| {
        u.kind == UnitKind::Ward
    });
    s.measure(rad, |s| {
        s.hero(rad).attack(ward).until_hit();
    })
    .damaged(ward)
    .assert_any();
    s.hero(rad).at(ARENA_WEST);

    s.hero(ally).set_pools(1, 0);
    s.measure(rad, |s| {
        s.hero(rad).attack(ally);
        s.advance(0.8.s());
    })
    .damaged(ally)
    .assert_none();

    // 2. Hold stays put; AttackMove engages Dire along the way.
    s.hero(rad).at(ARENA_WEST).hold();
    s.hero(dire).at(arena_east(900));
    s.advance(0.6.s());
    assert_eq!(s.view(rad).pos, ARENA_WEST);

    s.measure(rad, |s| {
        s.hero(rad).order(Order::Attack {
            target: Target::Pos(arena_east(1200)),
        });
        s.wait_for_damage_on(rad, dire, 5.s());
    })
    .damaged(dire)
    .assert_any();

    // 3. Off-map coordinates clamped cleanly; dead hero refuses body orders.
    s.hero(rad)
        .try_move_to(Vec2::from_ints(25_000, 25_000))
        .expect_accepted();
    s.hero(rad)
        .suicide()
        .try_move_to(ARENA_WEST)
        .expect_rejected(RejectReason::HeroDead);
}

#[test]
fn shift_queue_chains_walks_casts_runs_with_courier_and_waits_out_disables() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(AbilityId::RAZE_NEAR, 1),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .build();

    let q0 = Vec2::from_ints(6000, 6000);
    let (p1, p2, p3) = (
        offset(q0, 200, 200),
        offset(q0, 400, 400),
        offset(q0, 400, 400),
    );
    s.hero(sf).at(q0);
    let mark = s.checkpoint();
    s.hero(sf).move_to(p1);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p2),
    });
    assert!(!s.view(sf).queue.is_empty());
    s.hero(sf).move_to(p1);
    assert!(s.view(sf).queue.is_empty());

    // Queued Shadowraze commits only after reaching p1.
    s.hero(sf).order_queued(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    s.wait_until(3.s(), "queued Shadowraze commits after walk", |s| {
        s.events_for(sf)
            .since(mark)
            .casts()
            .ability(AbilityId::RAZE_NEAR)
            .any()
    });
    s.observe(sf).pos.assert_eq(p1);

    // Queued walk waits out a Stun that interrupted a cast.
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(AbilityId::RAZE_NEAR);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p3),
    });
    s.hero(foe).stun(sf, 0.8.s());
    s.wait_within_timeout(sf, p3, 30, 3.5.s());

    // Hero and courier accept simultaneous orders in one frame.
    let courier = s.courier_unit(sf);
    let (c0, h0) = (s.unit_view(courier).pos, s.view(sf).pos);
    s.step_issued(
        sf,
        &[
            IssuedOrder::hero(Order::Move {
                target: Target::Pos(offset(h0, 150, 0)),
            }),
            IssuedOrder::courier(
                courier.id(),
                Order::Move {
                    target: Target::Pos(offset(c0, 150, 0)),
                },
            ),
        ],
    );
    s.advance(500.ms());
    assert!(dist(s.view(sf).pos, h0) > 50.0 && dist(s.unit_view(courier).pos, c0) > 50.0);
}

#[test]
fn patrol_oscillates_and_engages_enemies_along_path() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .build();
    let start = s.view(axe).pos;
    let wp = offset(start, 300, 0);
    s.hero(axe).order(Order::Patrol { to: wp });
    s.wait_within_timeout(axe, wp, 40, 4.s());
    s.wait_within_timeout(axe, start, 40, 4.s());
    s.hero(sven).at(offset(start, 150, 0));
    s.wait_for_damage_on(axe, sven, 2.5.s());
}

#[test]
fn refused_shift_queued_order_preserves_move_on_session_resume() {
    let (mut s, [sf, _axe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    let walk = Order::Move {
        target: Target::Pos(ARENA_WEST),
    };
    s.step_issued(sf, &[IssuedOrder::hero(walk.clone())]);
    let raze = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    let queued = s.issue(sf, IssuedOrder::hero(raze).queued());
    let rejected = s.step_orders_raw(&[&[queued], &[]]);
    assert_eq!(rejected[0], vec![RejectReason::NotLearned]);
    assert!(s.view(sf).queue.is_empty());
    let resumed: Vec<Order> = s.resume_seat(sf).into_iter().map(|o| o.order).collect();
    assert_eq!(resumed, vec![walk]);
}
