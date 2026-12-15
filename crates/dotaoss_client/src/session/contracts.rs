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
    use dotaoss_core::admission::{UnknownReason, Verdict};
    use dotaoss_proto::{Order, RejectReason, Target, Tick};
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    player
        .ingest_snapshot(view_at(1, vec![unit_row(1, UnitKind::Hero, 600)]), &mut ())
        .unwrap();
    let seen = Tick::new(1);
    let unowned = IssuedOrder::hero(Order::Use {
        slot: dotaoss_proto::ItemSlot(0),
        target: Target::None,
    });
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(unowned, seen, |_| -> Result<(), ()> {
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
        player.seated().unwrap().issue(walk, seen, |order| {
            attempted = Some(*order);
            Err("full")
        }),
        Err(SubmitError::Enqueue("full"))
    );
    assert_eq!(player.ledger().last_seq(), None);
    assert_eq!(player.ledger().standing(None), None);
    let mut sent = None;
    assert_eq!(
        player.seated().unwrap().issue(walk, seen, |order| {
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
        Ok(Verdict::Unknown(UnknownReason::HiddenState))
    );
    assert_eq!(seat.issue(glyph, seen, |_| Ok::<_, ()>(())), Ok(2));
}

#[test]
fn a_settlement_releases_capacity_for_another_order() {
    use crate::{ClientSession, IssueError, IssuedOrder, MatchStatic, SubmitError};
    use dotaoss_proto::{
        MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK, Order, OrderDelayView, OrderSettlement, Target,
        Tick,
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
        let seen = seat.latest();
        for _ in 0..MAX_ORDERS_PER_TICK {
            seat.issue(order, seen, |sent| {
                last = Some(*sent);
                Ok::<_, ()>(())
            })
            .unwrap();
        }
    }
    let latest = Tick::new(MAX_ORDER_DELAY_TICKS);
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, latest, |_| -> Result<(), ()> {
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
    let next_seen = Tick::new(snapshot.tick);
    player.ingest_snapshot(snapshot, &mut ()).unwrap();
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, next_seen, |_| Ok::<_, ()>(())),
        Ok(last.seq + 1)
    );
}

#[test]
fn issue_refuses_future_or_stale_seen() {
    use crate::{ClientSession, IssueError, IssuedOrder, MAX_SEEN_LAG, MatchStatic, SubmitError};
    use dotaoss_proto::{Order, Target, Tick};
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    let latest_tick = MAX_SEEN_LAG + 10;
    player
        .ingest_snapshot(
            view_at(latest_tick, vec![unit_row(1, UnitKind::Hero, 600)]),
            &mut (),
        )
        .unwrap();
    let latest = Tick::new(latest_tick);
    let order = IssuedOrder::hero(Order::Move {
        target: Target::None,
    });

    let future = Tick::new(latest_tick + 1);
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, future, |_| -> Result<(), ()> {
                panic!("future seen must not enqueue")
            }),
        Err(SubmitError::Issue(IssueError::FutureSeen {
            seen: future,
            latest,
        }))
    );

    let stale = Tick::new(latest_tick - MAX_SEEN_LAG - 1);
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, stale, |_| -> Result<(), ()> {
                panic!("stale seen must not enqueue")
            }),
        Err(SubmitError::Issue(IssueError::StaleSeen {
            seen: stale,
            latest,
        }))
    );

    assert_eq!(player.ledger().last_seq(), None);

    // Boundary tick `latest - MAX_SEEN_LAG` is still admitted.
    let oldest_valid = Tick::new(latest_tick - MAX_SEEN_LAG);
    let mut sent = None;
    assert_eq!(
        player
            .seated()
            .unwrap()
            .issue(order, oldest_valid, |outgoing| {
                sent = Some(*outgoing);
                Ok::<_, ()>(())
            }),
        Ok(1)
    );
    assert_eq!(sent.unwrap().seen, oldest_valid.index());
}

#[test]
fn issue_sends_and_records_exact_seen() {
    use crate::{ClientSession, IssuedOrder, MatchStatic};
    use dotaoss_proto::{
        ItemId, ItemSlot, ItemView, Order, OrderDelayView, OrderSettlement, RejectReason, Target,
        Tick,
    };
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut player =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    let mut hero = unit_row(1, UnitKind::Hero, 600);
    hero.items = vec![Some(ItemView {
        alternate_action: None,
        expires_in: None,
        level: 1,
        id: ItemId::PHASE_BOOTS,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 0,
        aim: Some(dotaoss_proto::Aim::Own),
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        sell_price: None,
    })];
    player
        .ingest_snapshot(view_at(50, vec![hero.clone()]), &mut ())
        .unwrap();
    player.ingest_events(50, &[], &mut ()).unwrap();

    let seen = Tick::new(45);
    let use_phase = IssuedOrder::hero(Order::Use {
        slot: ItemSlot(0),
        target: Target::None,
    });
    let mut sent = None;
    let seq = player
        .seated()
        .unwrap()
        .issue(use_phase, seen, |outgoing| {
            sent = Some(*outgoing);
            Ok::<_, ()>(())
        })
        .unwrap();
    let sent = sent.unwrap();
    assert_eq!(sent.seq, seq);
    assert_eq!(sent.seen, 45);

    // Confirmations must match the recorded `seen` (45), not the latest tick (50).
    let mut wrong_seen = view_at(51, vec![hero.clone()]);
    wrong_seen.order_delays.push(OrderDelayView {
        slot: SlotId(0),
        ticks: 0,
        settled: Some(OrderSettlement {
            connection: None,
            sequence: seq,
            seen: Some(50),
            tick: 51,
        }),
    });
    player.ingest_snapshot(wrong_seen, &mut ()).unwrap();
    player.ingest_events(51, &[], &mut ()).unwrap();
    assert_eq!(player.confirmed_sequence(), 0);

    let mut exact_seen = view_at(52, vec![hero]);
    exact_seen.order_delays.push(OrderDelayView {
        slot: SlotId(0),
        ticks: 0,
        settled: Some(OrderSettlement {
            connection: None,
            sequence: seq,
            seen: Some(45),
            tick: 52,
        }),
    });
    player.ingest_snapshot(exact_seen, &mut ()).unwrap();
    player.ingest_events(52, &[], &mut ()).unwrap();
    assert_eq!(player.confirmed_sequence(), seq);

    // Item-use refusal tracking must also retain the exact `seen` tick (45).
    player
        .ingest(
            ServerMsg::OrderRejected {
                seq,
                reason: RejectReason::OnCooldown,
            },
            &mut (),
        )
        .unwrap();
    let refusal = player.item_use_refusals()[0].expect("recorded item use refusal");
    assert_eq!(refusal.sequence, seq);
    assert_eq!(refusal.issued_at, 45);
    assert_eq!(refusal.reason, RejectReason::OnCooldown);
}

#[test]
fn session_tracks_seat_identity() {
    use dotaoss_proto::{LobbySlot, PickPhase, PlayerId, Role, SeatIdentity, SeatKey, TickMode};

    let lobby_msg = |slots| ServerMsg::LobbyState {
        slots,
        same_heroes: false,
        pick: PickPhase::Waiting,
        heroes: Vec::new(),
    };

    // 1. Watching (spectator) seat: pre-start LobbyState, SeatIdentity, vacated slot, post-start updates & departures.
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(
        lobby_msg(vec![
            LobbySlot {
                slot: SlotId(0),
                team: Team::Radiant,
                name: "Alice".into(),
                role: Some(Role::Player),
                hero: None,
                ready: true,
            },
            LobbySlot {
                slot: SlotId(1),
                team: Team::Dire,
                name: "BotOne".into(),
                role: Some(Role::Bot),
                hero: None,
                ready: true,
            },
            LobbySlot {
                slot: SlotId(2),
                team: Team::Radiant,
                name: "Transient".into(),
                role: Some(Role::Player),
                hero: None,
                ready: false,
            },
        ]),
        &mut (),
    )
    .unwrap();
    assert_eq!(
        seat.seat_identity(SlotId(2)).map(|id| id.name.as_str()),
        Some("Transient")
    );
    // An empty-name LobbySlot clears a vacated pre-start seat while preserving occupied seats.
    seat.ingest(
        lobby_msg(vec![
            LobbySlot {
                slot: SlotId(0),
                team: Team::Radiant,
                name: "Alice".into(),
                role: Some(Role::Player),
                hero: None,
                ready: true,
            },
            LobbySlot {
                slot: SlotId(1),
                team: Team::Dire,
                name: "BotOne".into(),
                role: Some(Role::Bot),
                hero: None,
                ready: true,
            },
            LobbySlot {
                slot: SlotId(2),
                team: Team::Radiant,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            },
        ]),
        &mut (),
    )
    .unwrap();
    assert_eq!(seat.seat_identity(SlotId(2)), None);

    let bot_id = SeatIdentity {
        slot: SlotId(1),
        name: "BotOne".into(),
        bot: true,
        version: Some("v2.1".into()),
    };
    seat.ingest(ServerMsg::SeatIdentity(bot_id.clone()), &mut ())
        .unwrap();
    assert_eq!(seat.seat_identity(SlotId(1)), Some(&bot_id));

    let mut info = test_match_info();
    info.picks.push(dotaoss_proto::Pick {
        slot: SlotId(1),
        team: Team::Dire,
        hero: dotaoss_proto::HeroId::SHADOW_FIEND,
    });
    seat.ingest(ServerMsg::MatchStart { info: info.clone() }, &mut ())
        .unwrap();
    let session = seat.session_mut().unwrap();
    assert_eq!(
        session.seat_identity(SlotId(0)),
        Some(&SeatIdentity {
            slot: SlotId(0),
            name: "Alice".into(),
            bot: false,
            version: None,
        })
    );
    assert_eq!(session.seat_identity(SlotId(1)), Some(&bot_id));
    assert_eq!(session.seat_identity(SlotId(9)), None);

    // An explicit post-start SeatIdentity updates the session's tracked record.
    let updated_alice = SeatIdentity {
        slot: SlotId(0),
        name: "Alice".into(),
        bot: false,
        version: Some("v3.0".into()),
    };
    session
        .ingest(ServerMsg::SeatIdentity(updated_alice.clone()), &mut ())
        .unwrap();
    assert_eq!(session.seat_identity(SlotId(0)), Some(&updated_alice));

    // A matching post-start LobbyState preserves the already-announced version.
    session
        .ingest(
            lobby_msg(vec![LobbySlot {
                slot: SlotId(0),
                team: Team::Radiant,
                name: "Alice".into(),
                role: Some(Role::Player),
                hero: None,
                ready: true,
            }]),
            &mut (),
        )
        .unwrap();
    assert_eq!(session.seat_identity(SlotId(0)), Some(&updated_alice));

    // ParticipantLeft and empty-name post-start LobbySlot clear vacated identities.
    session
        .ingest(
            ServerMsg::ParticipantLeft {
                player_id: PlayerId(2),
                slot: Some(SlotId(1)),
            },
            &mut (),
        )
        .unwrap();
    assert_eq!(session.seat_identity(SlotId(1)), None);
    session
        .ingest(
            lobby_msg(vec![LobbySlot {
                slot: SlotId(0),
                team: Team::Radiant,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            }]),
            &mut (),
        )
        .unwrap();
    assert_eq!(session.seat_identity(SlotId(0)), None);

    // 2. Seated client: identity survives reconnect (Welcome + MatchStart -> Resumed)
    // and refreshes on re-announced SeatIdentity after ParticipantLeft.
    let seated = crate::Seated {
        player: PlayerId(1),
        slot: SlotId(0),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        hero: Some(info.picks[0].hero),
        rejoin: None,
    };
    let mut seated_stream = Seat::new(seated, SessionOptions::default());
    seated_stream
        .ingest(
            lobby_msg(vec![
                LobbySlot {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    name: "Alice".into(),
                    role: Some(Role::Player),
                    hero: None,
                    ready: true,
                },
                LobbySlot {
                    slot: SlotId(1),
                    team: Team::Dire,
                    name: "BotOne".into(),
                    role: Some(Role::Bot),
                    hero: None,
                    ready: true,
                },
            ]),
            &mut (),
        )
        .unwrap();
    seated_stream
        .ingest(ServerMsg::SeatIdentity(updated_alice.clone()), &mut ())
        .unwrap();
    seated_stream
        .ingest(ServerMsg::MatchStart { info: info.clone() }, &mut ())
        .unwrap();
    assert_eq!(seated_stream.seat_identity(SlotId(0)), Some(&updated_alice));

    // Peer departs, then client reconnects on a fresh Welcome + MatchStart.
    seated_stream
        .ingest(
            ServerMsg::ParticipantLeft {
                player_id: PlayerId(2),
                slot: Some(SlotId(1)),
            },
            &mut (),
        )
        .unwrap();
    assert_eq!(seated_stream.seat_identity(SlotId(1)), None);
    seated_stream
        .ingest(
            ServerMsg::Welcome {
                player_id: PlayerId(3),
                slot: Some(SlotId(0)),
                tick_rate: 30,
                mode: TickMode::Lockstep,
                rejoin: SeatKey([0; 32]),
            },
            &mut (),
        )
        .unwrap();
    assert!(matches!(
        seated_stream
            .ingest(ServerMsg::MatchStart { info }, &mut ())
            .unwrap(),
        crate::Ingested::Resumed { .. }
    ));
    assert_eq!(seated_stream.seat_identity(SlotId(0)), Some(&updated_alice));
    assert_eq!(seated_stream.seat_identity(SlotId(1)), None);
    seated_stream
        .ingest(ServerMsg::SeatIdentity(bot_id.clone()), &mut ())
        .unwrap();
    assert_eq!(seated_stream.seat_identity(SlotId(1)), Some(&bot_id));
}

#[test]
fn fuzz_session_ingest_seeds_decode_and_ingest_cleanly() {
    use dotaoss_proto::{PlayerId, ServerMsg, TickMode, decode_payload};
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/session_ingest");
    for name in ["seed-seat", "seed-spectator"] {
        let data = std::fs::read(root.join(name)).expect("session_ingest seed file exists");
        let (&mode, mut rest) = data.split_first().expect("non-empty seed");
        let mut seat = if mode & 1 == 0 {
            Seat::watching(SessionOptions::default())
        } else {
            Seat::new(
                crate::Seated {
                    player: PlayerId(1),
                    slot: SlotId((mode >> 4) & 0x0f),
                    tick_rate: 30,
                    mode: if mode & 2 != 0 {
                        TickMode::Realtime
                    } else {
                        TickMode::Lockstep
                    },
                    hero: None,
                    rejoin: None,
                },
                SessionOptions::default(),
            )
        };
        let mut frames = 0usize;
        while let Some((prefix, after)) = rest.split_first_chunk::<2>() {
            let len = usize::from(u16::from_le_bytes(*prefix));
            assert!(len <= after.len(), "{name}: truncated frame {frames}");
            let (frame, tail) = after.split_at(len);
            rest = tail;
            let msg: ServerMsg = decode_payload(frame)
                .unwrap_or_else(|e| panic!("{name} frame {frames} failed to decode: {e}"));
            seat.ingest(msg, &mut ())
                .unwrap_or_else(|e| panic!("{name} frame {frames} failed to ingest: {e}"));
            frames += 1;
        }
        assert!(frames >= 2, "{name}: expected non-trivial seed frames");
        assert!(
            seat.session().is_some(),
            "{name}: seed must establish a live session"
        );
    }
}

#[test]
fn pending_orders_lifecycle_tracks_conflicts_rejections_settlement_and_reconnect() {
    use crate::{ClientSession, IssuedOrder, MatchStatic};
    use dotaoss_core::admission::{UnknownReason, Verdict, admit};
    use dotaoss_proto::{
        GlyphView, Order, OrderDelayView, OrderSettlement, PlayerId, RejectReason, Target, Team,
        Tick,
    };

    let statics = MatchStatic::new(&test_match_info()).expect("statics");
    let mut session =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).expect("seat");
    session.bind_connection(PlayerId(7));

    let fountain = session.map().fountains[0];
    let make_view = |tick: u32, ready_after: u32, settled: Option<OrderSettlement>| {
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.pos = fountain;
        let mut view = view_at(tick, vec![hero]);
        view.players[0].gold = Some(1_000);
        view.glyphs.push(GlyphView {
            team: Team::Radiant,
            active_for: 0,
            ready_after: Some(ready_after),
            charges: Some(1),
        });
        if settled.is_some() {
            view.order_delays.push(OrderDelayView {
                slot: SlotId(0),
                ticks: 0,
                settled,
            });
        }
        view
    };

    session
        .ingest_snapshot(make_view(1, 0, None), &mut ())
        .expect("snap 1");
    session.ingest_events(1, &[], &mut ()).expect("events 1");
    assert!(session.pending_orders().is_empty());

    // Ready Glyph is Legal before issuance.
    let facts = session.admission_facts().expect("facts");
    assert_eq!(admit(&facts, None, Order::Glyph, false), Verdict::Legal);

    // Issue Glyph: pending_orders records seq 1; conflicting Glyph becomes Unknown(QueueState)
    // in both ReadySeat::check and SeatCandidateTable::from_session, yet ReadySeat::issue does
    // not refuse Unknown so the host can arbitrate.
    let mut sent = Vec::new();
    let seq1 = session
        .seated()
        .expect("seated")
        .issue(IssuedOrder::hero(Order::Glyph), Tick::new(1), |o| {
            sent.push(*o);
            Ok::<_, ()>(())
        })
        .expect("issue glyph");
    assert_eq!(seq1, 1);
    assert_eq!(session.pending_orders().len(), 1);
    assert_eq!(
        session
            .seated()
            .expect("seated")
            .check(&IssuedOrder::hero(Order::Glyph)),
        Ok(Verdict::Unknown(UnknownReason::QueueState))
    );
    let table = crate::candidate_table::SeatCandidateTable::from_session(&session)
        .expect("candidate table with pending glyph");
    assert_eq!(
        table.seat_actions().glyph,
        Verdict::Unknown(UnknownReason::QueueState),
        "SeatCandidateTable must observe PendingOrders via session.admission_facts()"
    );

    // Issue a conflicting same-body Buy while Glyph is pending, then prove a snapshot-Illegal
    // same-body Use (empty slot) is NEVER downgraded to QueueState even by a conflicting pending
    // order on the same body.
    let seq_buy = session
        .seated()
        .expect("seated")
        .issue(
            IssuedOrder::hero(Order::Buy {
                item: dotaoss_proto::ItemId::CIRCLET,
            }),
            Tick::new(1),
            |o| {
                sent.push(*o);
                Ok::<_, ()>(())
            },
        )
        .expect("issue buy");
    let empty_use = IssuedOrder::hero(Order::Use {
        slot: dotaoss_proto::ItemSlot(0),
        target: Target::None,
    });
    assert_eq!(
        session.seated().expect("seated").check(&empty_use),
        Ok(Verdict::Illegal(RejectReason::EmptySlot))
    );
    session.ingest_rejection(seq_buy, RejectReason::InventoryFull);

    // Server rejection removes seq 1 immediately and restores Legal.
    session.ingest_rejection(seq1, RejectReason::OnCooldown);
    assert!(session.pending_orders().is_empty());
    assert_eq!(
        session
            .seated()
            .expect("seated")
            .check(&IssuedOrder::hero(Order::Glyph)),
        Ok(Verdict::Legal)
    );

    // Proven refusal on the EXACT same conflicting order (Glyph on cooldown while Glyph is
    // pending) must still return Illegal(OnCooldown), never QueueState.
    let seq2 = session
        .seated()
        .expect("seated")
        .issue(IssuedOrder::hero(Order::Glyph), Tick::new(1), |o| {
            sent.push(*o);
            Ok::<_, ()>(())
        })
        .expect("issue glyph 2");
    assert_eq!(session.pending_orders().len(), 1);
    session
        .ingest_snapshot(make_view(2, 120, None), &mut ())
        .expect("snap 2 cooldown");
    session.ingest_events(2, &[], &mut ()).expect("events 2");
    assert_eq!(
        session
            .seated()
            .expect("seated")
            .check(&IssuedOrder::hero(Order::Glyph)),
        Ok(Verdict::Illegal(RejectReason::OnCooldown)),
        "conflicting pending Glyph must never mask snapshot OnCooldown refusal"
    );

    // Settle seq 2 via OrderSettlement on tick 3 -> pending clears.
    session
        .ingest_snapshot(
            make_view(
                3,
                0,
                Some(OrderSettlement {
                    connection: Some(PlayerId(7)),
                    sequence: seq2,
                    seen: Some(1),
                    tick: 3,
                }),
            ),
            &mut (),
        )
        .expect("snap 3");
    session.ingest_events(3, &[], &mut ()).expect("events 3");
    assert!(
        session.pending_orders().is_empty(),
        "settled order must be cleared from pending_orders"
    );

    // Reconnect (new PlayerId) clears unconfirmed pending orders.
    let _seq3 = session
        .seated()
        .expect("seated")
        .issue(IssuedOrder::hero(Order::Glyph), Tick::new(3), |o| {
            sent.push(*o);
            Ok::<_, ()>(())
        })
        .expect("issue glyph 3");
    assert_eq!(session.pending_orders().len(), 1);
    session.bind_connection(PlayerId(8));
    assert!(
        session.pending_orders().is_empty(),
        "reconnect must clear stale pending_orders"
    );
}
