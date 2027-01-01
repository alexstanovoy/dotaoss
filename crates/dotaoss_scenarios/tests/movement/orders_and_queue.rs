//! Orders, fog refusal, patrol, follow, attack-move, hold/stop, shift-queue, and same-tick queue caps.

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId;
use dotaoss_proto::AbilitySlot;
use dotaoss_proto::DamageKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::MapId;
use dotaoss_proto::Order;
use dotaoss_proto::RejectReason;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::{pt, quiet, sturdy};
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Interval;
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
            target: dotaoss_proto::AttackTarget::None,
        }),
    )]);
    let queued_move = IssuedOrder::hero(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(pt(8000, 8000)),
    })
    .queued();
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
    assert_eq!(s.view(rad).queue().len(), rules::MAX_QUEUED_ORDERS);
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
            target: dotaoss_proto::AttackTarget::Pos(arena_east(1200)),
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
        target: dotaoss_proto::NavTarget::Pos(p2),
    });
    assert!(!s.view(sf).queue().is_empty());
    s.hero(sf).move_to(p1);
    assert!(s.view(sf).queue().is_empty());

    // Queued Shadowraze commits only after reaching p1.
    s.hero(sf).order_queued(Order::Cast {
        slot: AbilitySlot::of::<0>(),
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
        target: dotaoss_proto::NavTarget::Pos(p3),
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
                target: dotaoss_proto::NavTarget::Pos(offset(h0, 150, 0)),
            }),
            IssuedOrder::courier(
                courier.id(),
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(offset(c0, 150, 0)),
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
        target: dotaoss_proto::NavTarget::Pos(ARENA_WEST),
    };
    s.step_issued(sf, &[IssuedOrder::hero(walk)]);
    let raze = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    };
    let queued = s.issue(sf, IssuedOrder::hero(raze).queued());
    let rejected = s.step_orders_raw(&[&[queued], &[]]);
    assert_eq!(rejected[0], vec![RejectReason::NotLearned]);
    assert!(s.view(sf).queue().is_empty());
    let resumed: Vec<Order> = s
        .resume_seat(sf)
        .into_iter()
        .filter_map(|o| match o.order {
            dotaoss_proto::RecordedOrder::Unit { order, .. } => Some(order),
            _ => None,
        })
        .collect();
    assert_eq!(resumed, vec![walk]);
}

#[test]
fn replace_queued_keeps_tp_channel_replaces_pending_queue_and_fires_on_landing() {
    use dotaoss_proto::{ItemSlot, MapId, QueueMode, StatusFlags};

    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(MapId::DOTA)
        .cheats(true)
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND), Seat::dire(HeroId::AXE)])
        .build();

    s.hero(rad)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);

    let tower = s
        .view_of(rad)
        .as_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Radiant)
        .map(|u| (u.id, u.pos))
        .expect("Radiant tower");
    let tp_start = s.view(rad).pos;
    let p1 = offset(tower.1, 200, 0);
    let p2 = offset(tower.1, 0, 200);
    let p3 = offset(tower.1, -200, 0);
    let p4 = offset(tower.1, 300, 0);

    let mark = s.checkpoint();
    s.hero(rad).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Unit(tower.0),
    });
    assert!(
        s.view(rad).statuses.bits & StatusFlags::CHANNELLING != 0,
        "TP scroll channel must start immediately"
    );

    // Append two shift-queued moves behind the TP channel.
    s.hero(rad)
        .order_queued(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p1),
        })
        .order_queued(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p2),
        });
    assert!(s.view(rad).statuses.bits & StatusFlags::CHANNELLING != 0);
    assert_eq!(s.view(rad).queue().len(), 2);

    // ReplaceQueued keeps the TP channel intact and replaces both queued moves with p3.
    s.hero(rad).order_replace_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(p3),
    });
    assert!(s.view(rad).statuses.bits & StatusFlags::CHANNELLING != 0);
    assert_eq!(
        s.view(rad).queue(),
        vec![Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p3)
        }]
    );

    // A second ReplaceQueued overwrites the 1-slot pending queue with p4 without breaking TP.
    s.hero(rad).order_replace_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(p4),
    });
    assert!(s.view(rad).statuses.bits & StatusFlags::CHANNELLING != 0);
    assert_eq!(
        s.view(rad).queue(),
        vec![Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p4)
        }]
    );
    assert_eq!(
        s.server_admission(
            rad,
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(p4)
            },
            QueueMode::ReplaceQueued,
        ),
        Ok(())
    );

    // Wait for TP completion and verify the hero landed near the tower and immediately walks to p4.
    s.wait_until(5.s(), "TP scroll completes", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, dotaoss_proto::EventKind::Teleported { .. }))
    });
    let landed_pos = s.view(rad).pos;
    assert!(
        dist(landed_pos, tp_start) > 500.0,
        "hero must have teleported away from fountain"
    );
    assert!(
        dist(landed_pos, tower.1) < 700.0,
        "hero must have landed near the target tower"
    );
    // Zero-latency handoff: on the very next simulation beat after landing, the hero starts moving toward p4.
    s.advance(34.ms());
    assert!(
        s.view(rad).queue().is_empty(),
        "queued ReplaceQueued move must be taken up immediately after TP landing"
    );
    assert!(
        dist(s.view(rad).pos, p4) < dist(landed_pos, p4),
        "hero must advance toward p4 immediately after TP landing"
    );
    s.wait_within_timeout(rad, p4, 30, 4.s());
}

#[test]
fn replace_queued_non_channeling_states_and_full_queue_override() {
    use dotaoss_proto::QueueMode;

    let (mut s, [sf, _axe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    let start = ARENA_WEST;
    let p1 = offset(start, 300, 0);
    let p2 = offset(p1, 0, 300);
    let p3 = offset(p2, -250, 0);
    s.hero(sf).at(start);

    // 1. Idle hero: ReplaceQueued executes immediately without sitting in the queue.
    s.hero(sf).order_replace_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(p1),
    });
    assert!(s.view(sf).queue().is_empty());
    s.advance(100.ms());
    assert!(
        dist(s.view(sf).pos, p1) < dist(start, p1),
        "idle hero must execute ReplaceQueued immediately"
    );

    // 2. Active walk with a full 32-entry shift-queue: Append fails with QueueFull,
    //    while ReplaceQueued succeeds and replaces all 32 queued orders with a single slot.
    let fill_move = IssuedOrder::hero(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(p3),
    })
    .queued();
    let mut rem = rules::MAX_QUEUED_ORDERS;
    while rem > 0 {
        let n = rem.min(rules::MAX_ORDERS_PER_TICK);
        s.step_seat_orders(&vec![(sf, fill_move.clone()); n]);
        rem -= n;
    }
    assert_eq!(s.view(sf).queue().len(), rules::MAX_QUEUED_ORDERS);
    assert_eq!(
        s.server_admission(
            sf,
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(p2)
            },
            QueueMode::Append,
        ),
        Err(RejectReason::QueueFull)
    );
    assert_eq!(
        s.server_admission(
            sf,
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(p2)
            },
            QueueMode::ReplaceQueued,
        ),
        Ok(())
    );
    s.hero(sf).order_replace_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(p2),
    });
    assert_eq!(
        s.view(sf).queue(),
        vec![Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p2)
        }]
    );

    // Current walk to p1 completes first, then hero automatically transitions to p2.
    s.wait_within_timeout(sf, p1, 30, 3.s());
    s.wait_within_timeout(sf, p2, 30, 3.s());

    // 3. QueueMode::Now still interrupts an active walk and clears the pending queue.
    s.hero(sf)
        .order(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(start),
        })
        .order_replace_queued(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p3),
        });
    assert_eq!(s.view(sf).queue().len(), 1);
    s.hero(sf).order(Order::Move {
        target: dotaoss_proto::NavTarget::None,
    });
    assert!(s.view(sf).queue().is_empty());
}

#[test]
#[ignore = "pv3 RED: an attack order on a healthy allied creep ends in attack range (live 582 off; dotaoss beside it)"]
fn attack_order_on_a_healthy_allied_creep_ends_in_attack_range() {
    // Live: Sniper sent at a creep 1000 away stops 582 from it, his 550 of range and the two hulls,
    // and a melee hero stops at his own range the same way.
    let (mut s, [sniper, _]) = TestServer::arena([
        quiet(Seat::rad(HeroId::SNIPER).level(10)),
        sturdy(HeroId::AXE, 1600),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(sniper, Team::Radiant, arena_east(1000));
    s.unit(creep).hold();
    s.hero(sniper).attack(creep);
    s.advance(4.s());
    // Control: he has walked up to it.
    s.observe(sniper).pos.assert_within(
        arena_east(1000),
        Interval::data(
            "attack range 550 and hulls of 24 and 8, and one step of walking",
            Fixed::ZERO..=Fixed::from_int(592),
        ),
    );
    s.observe(sniper)
        .pos
        .assert_outside(arena_east(1000), Fixed::from_int(570));
}

#[test]
#[ignore = "pv3 RED: an attack order on a healthy allied creep does not become a deny (live 0; dotaoss 128)"]
fn attack_order_on_a_healthy_allied_creep_does_not_become_a_deny() {
    // Live: the creep falls to 36% of its health two seconds after the order and is left alone;
    // the same order given again denies it.
    let (mut s, [sniper, _]) = TestServer::arena([
        quiet(Seat::rad(HeroId::SNIPER).level(10)),
        sturdy(HeroId::AXE, 1600),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(sniper, Team::Radiant, arena_east(400));
    s.unit(creep).hold();
    s.hero(sniper).attack(creep);
    s.advance(2.s());
    s.unit(creep).set_vitals(Some(200), None);
    let low = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(low, creep).by_attack().assert_eq(0);
    // Control: a fresh order does.
    s.hero(sniper).attack(creep);
    s.advance(2.s());
    s.observe_damage_since(low, creep).by_attack().assert_gt(0);
}
