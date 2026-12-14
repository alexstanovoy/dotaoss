//! Contracts for the snapshot a seat accepts and shares.
use super::tests::{test_match_info, unit_row, view_at};
use crate::{IngestError, Seat, SessionError, SessionOptions};
use dotaoss_proto::{
    AbilityId, EntityId, Fixed, ServerMsg, SlotId, StatusFlags, Team, UnitKind, UnitView, Vec2,
    WorldView,
};

fn view(units: Vec<UnitView>) -> WorldView {
    let mut view = view_at(1, units);
    view.viewer = None;
    view.players[0].unit = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero)
        .map(|u| u.id);
    view
}

fn accept(view: WorldView) -> Result<(), SessionError> {
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(
        ServerMsg::MatchStart {
            info: test_match_info(),
        },
        &mut (),
    )
    .unwrap();
    match seat.ingest(ServerMsg::Snapshot { view }, &mut ()) {
        Ok(_) => Ok(()),
        Err(err) => {
            assert!(seat.session().unwrap().current().is_none());
            assert_eq!(
                seat.ingest(ServerMsg::Ping, &mut ()),
                Err(IngestError::Session(SessionError::Stream(
                    "server stream already broke the match rules"
                )))
            );
            Err(err.into())
        }
    }
}

#[test]
fn an_unrostered_owner_breaks_the_stream() {
    let mut stray = unit_row(1, UnitKind::Hero, 600);
    stray.owner = Some(SlotId(7));
    let unit = stray.id;
    assert_eq!(
        accept(view(vec![stray])),
        Err(SessionError::UnknownUnitOwner { unit, slot: 7 })
    );
}

#[test]
fn duplicate_teleports_break_the_stream() {
    let teleport = dotaoss_proto::TeleportView {
        slot: SlotId(0),
        team: Team::Radiant,
        building: EntityId {
            idx: 9,
            generation: 1,
        },
        destination: Vec2::ZERO,
        ticks_left: 30,
        ticks_total: 90,
    };
    let mut view = view(Vec::new());
    view.teleports = vec![teleport; 2];
    assert_eq!(accept(view), Err(SessionError::InvalidTeleports));
}

#[test]
fn extreme_swing_duration_is_refused_without_overflow() {
    let mut striker = unit_row(1, UnitKind::CreepMelee, 600);
    striker.owner = None;
    striker.attack_point = u32::MAX;
    striker.attack_damage_min = i32::MAX;
    striker.attack_damage = i32::MAX;
    striker.attack_damage_max = i32::MAX;
    let mut target = unit_row(2, UnitKind::CreepMelee, 600);
    target.owner = None;
    let mut view = view(vec![striker.clone(), target.clone()]);
    view.aggro = vec![dotaoss_proto::AggroView {
        unit: striker.id,
        target: Some(target.id),
        swing: Some(dotaoss_proto::SwingView {
            target: target.id,
            strike_in: u32::MAX,
        }),
        returning: false,
        held_for: Some(0),
        draw_wait: Some(0),
        engaged: false,
        aggressive: false,
        chasing: false,
    }];
    assert_eq!(accept(view), Err(SessionError::AggroOutOfRange(striker.id)));
    let hit = crate::next_hit_raised(&striker, &target, Fixed::ZERO, i32::MAX);
    assert!(hit.least <= hit.most);
}

/// A unit told to see farther than any unit of the game can lights no more than the farthest
/// sight there is: a view of thousands of such units cannot make the fog take for ever. The
/// base blockers light their own cells whatever the view holds, so only the cells the unit adds
/// to those are measured.
#[cfg(feature = "replay")]
#[test]
fn a_unit_told_to_see_past_the_farthest_sight_there_is_lights_no_farther() {
    use dotaoss_core::{CellGrid, rules};
    let cells = rules::GRID_CELLS * rules::GRID_CELLS;
    let mut info = test_match_info();
    info.terrain_cells = rules::GRID_CELLS as u32;
    info.terrain_rle = vec![
        (u16::MAX, 0x80),
        ((cells - usize::from(u16::MAX)) as u16, 0x80),
    ];
    let statics = crate::MatchStatic::new(&info).expect("an open map");
    let ground = crate::SightGround::lay(&statics, None).expect("the sight rule's grid");
    let centre = (rules::GRID_CELLS / 2, rules::GRID_CELLS / 2);
    let mut unit = unit_row(1, UnitKind::Hero, 600);
    unit.pos = CellGrid::cell_center(centre);
    unit.vision_radius = Some(Fixed::MAX);
    let mut lit = vec![false; cells];
    let mut lit_without_the_unit = vec![false; cells];
    ground.lit(&view(vec![unit]), Team::Radiant, &mut lit);
    ground.lit(&view(Vec::new()), Team::Radiant, &mut lit_without_the_unit);
    let reach = (dotaoss_core::MAX_VISION / rules::GRID_CELL_SIZE + 1) as usize;
    let farthest = lit
        .iter()
        .enumerate()
        .filter(|(at, lit)| **lit && !lit_without_the_unit[*at])
        .map(|(at, _)| {
            let (x, y) = (at % rules::GRID_CELLS, at / rules::GRID_CELLS);
            x.abs_diff(centre.0).max(y.abs_diff(centre.1))
        })
        .max();
    assert!(farthest.is_some(), "the unit sees");
    assert!(
        farthest <= Some(reach),
        "a cell {farthest:?} cells away is lit, past the farthest sight's {reach}"
    );
}

#[test]
fn a_declared_delayed_roar_windup_is_accepted_but_a_longer_one_breaks_the_stream() {
    let mut boss = unit_row(1, UnitKind::Roshan, 600);
    boss.owner = None;
    boss.team = Team::Neutral;
    boss.neutral_creep = Some(dotaoss_core::NeutralKind::Roshan.id());
    boss.statuses.bits = StatusFlags::CASTING | StatusFlags::STUNNED;
    for (ticks, accepted) in [(15, true), (16, false)] {
        let mut boss = boss.clone();
        boss.cast = Some(dotaoss_proto::CastView {
            ability: Some(dotaoss_core::NeutralAbility::RevengeRoar.id()),
            goes_off_in: ticks,
        });
        let expected = if accepted {
            Ok(())
        } else {
            Err(SessionError::CastOutOfRange(boss.id))
        };
        assert_eq!(
            accept(view(vec![boss])),
            expected,
            "declared windup boundary {ticks}"
        );
    }
}

#[test]
fn forced_motion_and_channel_snapshots_reject_unknown_abilities_heights_and_incompatible_status() {
    use dotaoss_proto::{ChannelView, ForcedPhase, ForcedView};
    let throw = dotaoss_core::NeutralAbility::GrabAndThrow.id();
    let body = unit_row(1, UnitKind::Hero, 600);
    for (phase, height, ability, stunned, accepted) in [
        (ForcedPhase::Held, 0, throw, true, true),
        (ForcedPhase::Held, 1, throw, true, false),
        (ForcedPhase::Airborne, 100, throw, true, true),
        (ForcedPhase::Airborne, 101, throw, true, false),
        (ForcedPhase::Airborne, -1, throw, true, false),
        (ForcedPhase::Airborne, 50, AbilityId::MEAT_HOOK, true, false),
        (ForcedPhase::Airborne, 50, throw, false, false),
    ] {
        let mut body = body.clone();
        body.forced = Some(ForcedView {
            ability,
            phase,
            height: Fixed::from_int(height),
            inflictor: Some(dotaoss_proto::Inflictor::Ability(ability)),
        });
        body.statuses.bits = if stunned { StatusFlags::STUNNED } else { 0 };
        let expected = if accepted {
            Ok(())
        } else {
            Err(SessionError::ForcedOutOfRange(body.id))
        };
        assert_eq!(accept(view(vec![body])), expected);
    }
    let duration = dotaoss_core::ability_def(throw).expect("Throw").duration;
    for (ability, elapsed, channeling, accepted) in [
        (throw, duration, true, true),
        (throw, duration + 1, true, false),
        (throw, 0, false, false),
        (AbilityId::MEAT_HOOK, 0, true, false),
    ] {
        let mut body = body.clone();
        body.channel = Some(ChannelView { ability, elapsed });
        body.statuses.bits = if channeling {
            StatusFlags::CHANNELLING
        } else {
            0
        };
        let expected = if accepted {
            Ok(())
        } else {
            Err(SessionError::ChannelOutOfRange(body.id))
        };
        assert_eq!(accept(view(vec![body])), expected);
    }
}

#[test]
fn action_phase_snapshots_reject_elapsed_time_for_idle() {
    for (elapsed, accepted) in [(0, true), (1, false)] {
        let mut body = unit_row(1, UnitKind::Hero, 600);
        body.action_phase = Some(dotaoss_proto::ActionPhaseView {
            phase: dotaoss_proto::UnitActionPhase::IdleMove,
            elapsed,
        });
        let expected = if accepted {
            Ok(())
        } else {
            Err(SessionError::ActionPhaseOutOfRange(body.id))
        };
        assert_eq!(accept(view(vec![body])), expected);
    }
}

fn spectator() -> crate::ClientSession {
    crate::ClientSession::spectator(
        crate::MatchStatic::new(&test_match_info()).unwrap(),
        SessionOptions::default(),
    )
}

#[test]
fn a_seat_is_known_by_the_last_body_it_stood_in() {
    let mut session = spectator();
    for (idx, start, end) in [(1, 10, 60), (2, 600, 601)] {
        let hero = unit_row(idx, UnitKind::Hero, 600);
        let id = hero.id;
        session
            .ingest_snapshot(
                WorldView {
                    tick: start,
                    ..view(vec![hero])
                },
                &mut (),
            )
            .unwrap();
        session
            .ingest_snapshot(
                WorldView {
                    tick: end,
                    ..view(vec![])
                },
                &mut (),
            )
            .unwrap();
        assert_eq!(session.body_of(SlotId(0)), Some(id));
        assert_eq!(session.body_of(SlotId(1)), None);
        let (held, stale) = session.known(id).expect("remember the last body");
        assert_eq!((held.id, stale), (id, end - start));
    }
}

#[test]
fn a_thousand_heroes_of_one_seat_leave_one_memory_after_expiry() {
    let mut session = spectator();
    let units = (1..=1000)
        .map(|idx| unit_row(idx, UnitKind::Hero, 600))
        .collect();
    let mut snapshot = view(units);
    let ids: Vec<_> = snapshot.units.iter().map(|body| body.id).collect();
    snapshot.players[0].unit = None;
    session.ingest_snapshot(snapshot, &mut ()).unwrap();
    session
        .ingest_snapshot(
            WorldView {
                tick: 2000,
                ..view(vec![])
            },
            &mut (),
        )
        .unwrap();
    assert_eq!(
        ids.iter()
            .filter(|id| session.known(**id).is_some())
            .count(),
        1
    );
}

#[test]
fn only_a_seat_with_a_snapshot_in_an_open_match_can_submit() {
    use crate::{ClientSession, IssueError, MatchStatic};
    use dotaoss_proto::MatchStats;
    let mut watcher = spectator();
    assert!(matches!(watcher.seated(), Err(IssueError::NotSeated)));
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    assert!(matches!(player.seated(), Err(IssueError::NoBaseline)));
    player
        .ingest_snapshot(view_at(1, vec![unit_row(1, UnitKind::Hero, 600)]), &mut ())
        .unwrap();
    player.ingest_events(1, &[], &mut ()).unwrap();
    assert!(player.seated().is_ok());
    player
        .ingest(
            ServerMsg::MatchOver {
                winner: Team::Radiant,
                stats: MatchStats {
                    duration: 1,
                    slots: vec![],
                    leaves: vec![],
                },
            },
            &mut (),
        )
        .unwrap();
    assert!(matches!(player.seated(), Err(IssueError::Ended)));
}

#[test]
fn refusal_and_failed_enqueue_leave_the_next_order_number_available() {
    use crate::{ClientSession, IssueError, IssuedOrder, MatchStatic, SubmitError};
    use dotaoss_proto::{Order, RejectReason, Target};
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    player
        .ingest_snapshot(view_at(1, vec![unit_row(1, UnitKind::Hero, 600)]), &mut ())
        .unwrap();
    let unowned = IssuedOrder::hero(Order::Use {
        slot: dotaoss_proto::ItemSlot(0),
        target: Target::None,
    });
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(unowned, |_| -> Result<(), ()> {
                panic!("a refused order reached the sender")
            }),
        Err(SubmitError::Issue(IssueError::Refused(
            RejectReason::EmptySlot
        )))
    );
    let walk = IssuedOrder::hero(Order::Move {
        target: Target::Pos(Vec2::from_ints(900, 900)),
    });
    let mut attempted = None;
    assert_eq!(
        player.seated().unwrap().issue(walk, |order| {
            attempted = Some(*order);
            Err("full")
        }),
        Err(SubmitError::Enqueue("full"))
    );
    assert_eq!(player.ledger().last_seq(), None);
    assert_eq!(player.ledger().standing(None), None);
    let mut sent = None;
    assert_eq!(
        player.seated().unwrap().issue(walk, |order| {
            sent = Some(*order);
            Ok::<_, ()>(())
        }),
        Ok(1)
    );
    assert_eq!(sent, attempted);
    assert_eq!(sent.unwrap().seen, 1);
    assert_eq!(player.ledger().standing(None), Some((1, walk)));
    let glyph = IssuedOrder::hero(Order::Glyph);
    let mut seat = player.seated().unwrap();
    assert_eq!(
        seat.check(&glyph),
        dotaoss_core::admission::Verdict::Unknown
    );
    assert_eq!(seat.issue(glyph, |_| Ok::<_, ()>(())), Ok(2));
}

#[test]
fn a_settlement_releases_capacity_for_another_order() {
    use crate::{ClientSession, IssueError, IssuedOrder, MatchStatic, SubmitError};
    use dotaoss_proto::{
        MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK, Order, OrderDelayView, OrderSettlement, Target,
    };
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    let hero = unit_row(1, UnitKind::Hero, 600);
    let order = IssuedOrder::hero(Order::Move {
        target: Target::None,
    });
    let mut last = None;
    for tick in 0..=MAX_ORDER_DELAY_TICKS {
        player
            .ingest_snapshot(view_at(tick, vec![hero.clone()]), &mut ())
            .unwrap();
        player.ingest_events(tick, &[], &mut ()).unwrap();
        let mut seat = player.seated().unwrap();
        for _ in 0..MAX_ORDERS_PER_TICK {
            seat.issue(order, |sent| {
                last = Some(*sent);
                Ok::<_, ()>(())
            })
            .unwrap();
        }
    }
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, |_| -> Result<(), ()> {
                panic!("cannot commit when full")
            }),
        Err(SubmitError::Issue(IssueError::TooManyPending))
    );
    let last = last.unwrap();
    let mut snapshot = view_at(last.seen + 1, vec![hero]);
    snapshot.order_delays.push(OrderDelayView {
        slot: SlotId(0),
        ticks: 0,
        settled: Some(OrderSettlement {
            connection: None,
            sequence: last.seq,
            seen: Some(last.seen),
            tick: snapshot.tick,
        }),
    });
    player.ingest_snapshot(snapshot, &mut ()).unwrap();
    assert_eq!(
        player.seated().unwrap().issue(order, |_| Ok::<_, ()>(())),
        Ok(last.seq + 1)
    );
}
