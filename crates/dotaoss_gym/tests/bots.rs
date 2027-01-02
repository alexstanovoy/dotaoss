use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{Bot, BotError, Commands, Roster, Turn};
use dotaoss_gym::{
    End, Game, GymError, LocalMessage, Match, MatchSpec, Player, Privileged, Start, play,
};
use dotaoss_proto::{HeroId, OutgoingOrder, Pick, ServerMsg, SlotId, Team};

fn match_spec() -> MatchSpec {
    let picks = [Team::Radiant, Team::Dire]
        .into_iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
            team,
        })
        .collect();
    MatchSpec::solo_mid(picks, 123, 12)
}

fn step_one_wire(
    game: &mut Game<Player>,
    orders: &[&[OutgoingOrder]],
) -> Result<Vec<Vec<ServerMsg>>, GymError> {
    let mut out = Vec::new();
    game.advance::<GymError>(orders, &[], 1, |streams| {
        out = streams
            .iter()
            .map(|stream| {
                stream
                    .iter()
                    .cloned()
                    .map(LocalMessage::into_wire)
                    .collect()
            })
            .collect();
        Ok(())
    })?;
    Ok(out)
}

struct Probe {
    seats: Vec<SlotId>,
    draws: Vec<u64>,
    unsent_calls: u32,
    fail: bool,
}

impl Probe {
    fn single(slot: u8) -> Self {
        Self {
            seats: vec![SlotId::new(slot).expect("slot")],
            draws: vec![],
            unsent_calls: 0,
            fail: false,
        }
    }
}

impl Bot for Probe {
    fn seats(&self) -> &[SlotId] {
        &self.seats
    }
    fn unsent(&mut self) {
        self.unsent_calls += 1;
    }
    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let session = turn.validate(&self.seats, out)?;
        assert_eq!(turn.sessions.len(), 1);
        assert_eq!(session.slot(), Some(self.seats[0]));
        self.draws.push(turn.rng.next_u64());
        if self.fail {
            return Err(BotError::new(std::io::Error::other("turn refused")));
        }
        Ok(())
    }
}

#[test]
fn invalid_ownership_is_refused_before_any_policy_runs() {
    let mut game = Match::<Player>::start(&match_spec(), Start::Fresh).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(0);
    let tick = game.tick();
    assert!(matches!(
        game.step_bots(&mut [&mut left, &mut right]),
        Err(GymError::Config("bot seats overlap"))
    ));
    assert!(left.draws.is_empty());
    assert!(right.draws.is_empty());
    left.seats.push(SlotId::of::<1>());
    assert!(matches!(
        game.step_bots(&mut [&mut left]),
        Err(GymError::Config("a bot cannot control both teams"))
    ));
    assert_eq!(game.tick(), tick);
}

#[test]
fn failed_bot_discards_the_turn_calls_unsent_and_ends_the_episode() {
    let mut game = Match::<Player>::start(&match_spec(), Start::Fresh).unwrap();
    let before = game.session(SlotId::of::<0>()).unwrap().clone();
    let mut left = Probe::single(0);
    let mut right = Probe::single(1);
    right.fail = true;
    let error = game.step_bots(&mut [&mut left, &mut right]).unwrap_err();
    assert!(error.to_string().contains("turn refused"));
    assert_eq!(left.unsent_calls, 1, "earlier bot must receive unsent()");
    assert_eq!(game.session(SlotId::of::<0>()).unwrap(), &before);
    assert_eq!(game.advance(1).unwrap_err(), GymError::Poisoned);
}

#[test]
fn controller_sequences_checkpoint_with_the_match_and_remain_independent() {
    let spec = match_spec();
    let mut game = Match::<Privileged>::start(&spec, Start::Fresh).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(1);
    game.step_bots(&mut [&mut left, &mut right]).unwrap();
    let cp = Arc::new(game.checkpoint());
    let mut other = Match::<Privileged>::start(&spec, Start::From(cp)).unwrap();
    let mut a = Probe::single(0);
    let mut b = Probe::single(1);
    game.step_bots(&mut [&mut left, &mut right]).unwrap();
    other.step_bots(&mut [&mut a, &mut b]).unwrap();
    assert_eq!(game.critic().hash(), other.critic().hash());
    assert_eq!(&left.draws[1..], a.draws);
    assert_eq!(&right.draws[1..], b.draws);
    assert_ne!(left.draws, right.draws);
}

#[test]
fn a_match_cap_has_no_fictitious_draw() {
    let report = play(&match_spec(), [&mut StockBot::sit, &mut StockBot::sit]).expect("cut match");
    assert_eq!(report.end, End::Cut);
    assert_ne!(report.end, End::Draw);
    assert_eq!(report.ticks, 12);
    assert_eq!(report.stats.duration.count(), report.ticks);
    assert_eq!(report.stats.slots.len(), 2);
    assert_eq!(report.stats.slots[0].slot, SlotId::of::<0>());
    assert_eq!(report.stats.slots[1].slot, SlotId::of::<1>());
    assert!(
        report
            .stats
            .slots
            .iter()
            .all(|slot| slot.current_net_worth > 0)
    );
}

#[test]
fn sparse_slots_send_orders_to_their_own_session() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ItemId, Order};
    let mut spec = match_spec();
    spec.picks[0].slot = SlotId::of::<2>();
    spec.picks[1].slot = SlotId::of::<7>();
    let mut game = Match::<Player>::start(&spec, Start::Fresh).unwrap();
    let item = ItemId::IRON_BRANCH;
    game.issue(SlotId::of::<7>(), IssuedOrder::hero(Order::Buy { item }))
        .unwrap();
    game.advance(1).unwrap();
    for (slot, held) in [(2, false), (7, true)] {
        let hero = game
            .seat(SlotId::new(slot).expect("slot"))
            .unwrap()
            .hero()
            .unwrap();
        assert_eq!(hero.items.iter().flatten().any(|row| row.id == item), held);
    }
    let mut bots = [Probe::single(2), Probe::single(7)];
    let [left, right] = &mut bots;
    game.step_bots(&mut [left, right]).unwrap();
    assert!(bots.iter().all(|bot| bot.draws.len() == 1));
}

#[test]
fn play_honors_bot_stack_size_and_calls_set_stack_bytes() {
    struct StackProbe {
        seats: Vec<SlotId>,
        log: Arc<Mutex<Vec<usize>>>,
        thinks: Arc<Mutex<usize>>,
    }

    impl Bot for StackProbe {
        fn seats(&self) -> &[SlotId] {
            &self.seats
        }

        fn stack_size(&self) -> Option<NonZeroUsize> {
            NonZeroUsize::new(8 << 20)
        }

        fn set_stack_bytes(&mut self, bytes: usize) {
            self.log.lock().expect("lock").push(bytes);
        }

        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            turn.validate(&self.seats, out)?;
            *self.thinks.lock().expect("lock") += 1;
            Ok(())
        }
    }

    let mut spec = match_spec();
    spec.tick_limit = Some(3);
    let rad_log = Arc::new(Mutex::new(Vec::new()));
    let dir_log = Arc::new(Mutex::new(Vec::new()));
    let thinks = Arc::new(Mutex::new(0usize));

    let rad_log_c = Arc::clone(&rad_log);
    let dir_log_c = Arc::clone(&dir_log);
    let thinks_r = Arc::clone(&thinks);
    let thinks_d = Arc::clone(&thinks);

    let report = play(
        &spec,
        [
            &mut move |roster: Roster<'_>| {
                Ok(Box::new(StackProbe {
                    seats: roster.seats.iter().map(|s| s.slot).collect(),
                    log: Arc::clone(&rad_log_c),
                    thinks: Arc::clone(&thinks_r),
                }))
            },
            &mut move |roster: Roster<'_>| {
                Ok(Box::new(StackProbe {
                    seats: roster.seats.iter().map(|s| s.slot).collect(),
                    log: Arc::clone(&dir_log_c),
                    thinks: Arc::clone(&thinks_d),
                }))
            },
        ],
    )
    .expect("play finishes at tick limit");

    assert_eq!(report.end, End::Cut);
    assert_eq!(*rad_log.lock().expect("lock"), vec![8 << 20]);
    assert_eq!(*dir_log.lock().expect("lock"), vec![8 << 20]);
    assert!(*thinks.lock().expect("lock") >= 4);
}

#[test]
fn repeated_walk_resends_after_displacement_manta_and_taunt_without_breaking_swings() {
    use dotaoss_bot_sdk::BotSession;
    use dotaoss_bot_sdk::orders::{Delivery, delivery};
    use dotaoss_client_sdk::{IssuedOrder, MatchStatic, SessionOptions};
    use dotaoss_core::{DOTA_ID, map_of};
    use dotaoss_proto::{
        AbilitySlot, AttackTarget, Cheat, ControlKind, EventKind, ItemId, ItemSlot, ModifierTicks,
        NavTarget, Order, Target, Vec2,
    };

    struct RepeatHarness {
        game: Game<Player>,
        sessions: Vec<BotSession>,
        outbox: Vec<Vec<OutgoingOrder>>,
        dealt: i32,
    }

    impl RepeatHarness {
        fn new() -> Self {
            let picks = vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::SNIPER,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::AXE,
                },
            ];
            let mut spec = MatchSpec::solo_mid(picks, 7, 20_000);
            spec.cheats = true;
            let (game, streams) = Game::<Player>::new(&spec).expect("match");
            let sessions: Vec<_> = streams
                .into_iter()
                .enumerate()
                .map(|(seat, stream)| {
                    let mut stream = stream.into_iter();
                    let Some(ServerMsg::MatchStart { info }) = stream.next() else {
                        panic!("expected MatchStart");
                    };
                    let pick = info.picks[seat];
                    let mut session = BotSession::seat(
                        MatchStatic::new(&info).expect("statics"),
                        pick.slot,
                        Some(pick.hero),
                        SessionOptions::default(),
                    )
                    .expect("session");
                    for message in stream {
                        session.ingest(message, &mut ()).expect("fold");
                    }
                    session
                })
                .collect();
            let outbox = vec![Vec::new(); sessions.len()];
            Self {
                game,
                sessions,
                outbox,
                dealt: 0,
            }
        }

        fn send(&mut self, seat: usize, order: IssuedOrder) {
            let mut ready = self.sessions[seat].seated().expect("seated");
            let seen = ready.latest();
            let out = &mut self.outbox[seat];
            ready
                .issue_unchecked(order, seen, |outgoing| {
                    out.push(outgoing.clone());
                    Ok::<_, core::convert::Infallible>(())
                })
                .expect("issued");
        }

        fn deliver(&mut self, order: IssuedOrder) -> Delivery {
            let verdict = delivery(&self.sessions[0], order.clone());
            if verdict == Delivery::Send {
                self.send(0, order);
            }
            verdict
        }

        fn step(&mut self, ticks: u32) {
            for _ in 0..ticks {
                for session in &mut self.sessions {
                    session.end_turn();
                }
                let batches: Vec<&[OutgoingOrder]> =
                    self.outbox.iter().map(Vec::as_slice).collect();
                let streams = step_one_wire(&mut self.game, &batches).expect("step");
                self.outbox.iter_mut().for_each(Vec::clear);
                for (session, stream) in self.sessions.iter_mut().zip(streams) {
                    for message in stream {
                        session.ingest(message, &mut ()).expect("fold");
                    }
                }
                let now = self.sessions[0].current().map(|view| view.tick);
                let me = self.sessions[0].own_hero().map(|hero| hero.id);
                for event in self.sessions[0]
                    .recent_events()
                    .iter()
                    .filter(|event| Some(event.tick) == now)
                {
                    if let EventKind::Damaged {
                        source,
                        amount,
                        inflictor: None,
                        ..
                    } = &event.kind
                        && me.is_some()
                        && *source == me
                    {
                        self.dealt += amount;
                    }
                }
            }
        }

        fn jump(&mut self, seat: usize, at: Vec2) {
            self.send(seat, IssuedOrder::cheat(Cheat::Teleport { at }));
        }

        fn me(&self) -> Vec2 {
            self.sessions[0].own_hero().expect("hero").pos
        }
    }

    fn apart(a: Vec2, b: Vec2) -> i64 {
        let dx = i64::from((a.x - b.x).to_int());
        let dy = i64::from((a.y - b.y).to_int());
        (dx * dx + dy * dy).isqrt()
    }

    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let middle = Vec2::from_ints(
        (radiant.x.to_int() + dire.x.to_int()) / 2,
        (radiant.y.to_int() + dire.y.to_int()) / 2,
    );

    // 1. Displaced off arrived goal
    {
        let mut h = RepeatHarness::new();
        let goal = middle + Vec2::from_ints(-400, -400);
        h.jump(0, goal + Vec2::from_ints(-300, -300));
        h.step(5);
        let walk = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(goal),
        });
        assert_eq!(h.deliver(walk.clone()), Delivery::Send);
        h.step(90);
        assert!(apart(h.me(), goal) < 64, "hero should reach goal first");
        h.jump(0, goal + Vec2::from_ints(-1200, -1200));
        h.step(5);
        let before = apart(h.me(), goal);
        let mut sent = 0u32;
        for _ in 0..30 {
            sent += u32::from(h.deliver(walk.clone()) == Delivery::Send);
            h.step(5);
        }
        assert!(sent >= 1, "displaced hero must resend walk");
        assert!(
            before - apart(h.me(), goal) > 1_000,
            "displaced hero must walk back toward goal, moved {}",
            before - apart(h.me(), goal)
        );
    }

    // 2. Manta Style clears the server-side move
    {
        let mut h = RepeatHarness::new();
        h.jump(0, middle);
        h.step(5);
        let walk = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(radiant),
        });
        assert_eq!(h.deliver(walk.clone()), Delivery::Send);
        h.step(30);
        h.send(
            0,
            IssuedOrder::cheat(Cheat::Item {
                item: ItemId::MANTA,
            }),
        );
        h.step(2);
        let slot = h.sessions[0]
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .position(|held| held.is_some_and(|item| item.id == ItemId::MANTA))
            .expect("manta");
        h.send(
            0,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::new(slot as u8).expect("slot"),
                target: Target::None,
            }),
        );
        h.step(15);
        let before = apart(h.me(), radiant);
        let mut sent = 0u32;
        for _ in 0..30 {
            sent += u32::from(h.deliver(walk.clone()) == Delivery::Send);
            h.step(5);
        }
        assert!(sent >= 1, "manta-stopped hero must resend retreat");
        assert!(
            before - apart(h.me(), radiant) > 1_000,
            "manta-stopped hero must continue retreating, moved {}",
            before - apart(h.me(), radiant)
        );
    }

    // 3. Berserker's Call interrupts a retreat
    {
        let mut h = RepeatHarness::new();
        h.jump(0, middle);
        h.step(5);
        let walk = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(radiant),
        });
        assert_eq!(h.deliver(walk.clone()), Delivery::Send);
        h.step(30);
        h.send(
            1,
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<0>(),
            }),
        );
        let here = h.me();
        h.jump(1, here + Vec2::from_ints(120, 0));
        h.step(3);
        h.send(
            1,
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::None,
            }),
        );
        h.step(90);
        let before = apart(h.me(), radiant);
        let mut sent = 0u32;
        for _ in 0..30 {
            sent += u32::from(h.deliver(walk.clone()) == Delivery::Send);
            h.step(5);
        }
        assert!(sent >= 1, "taunted hero must resend retreat");
        assert!(
            before - apart(h.me(), radiant) > 1_000,
            "taunted hero must continue retreating, moved {}",
            before - apart(h.me(), radiant)
        );
    }

    // 4. Attack-move repeated every tick must not interrupt swings
    {
        let mut h = RepeatHarness::new();
        let spot = middle + Vec2::from_ints(-600, -600);
        h.jump(0, spot);
        h.jump(1, spot + Vec2::from_ints(350, 0));
        h.step(10);
        let march = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Pos(spot + Vec2::from_ints(900, 0)),
        });
        for _ in 0..240 {
            let _ = h.deliver(march.clone());
            h.step(1);
        }
        assert!(
            h.dealt >= 150,
            "repeated attack-move must not cancel swings, dealt only {}",
            h.dealt
        );
    }

    // 5. Stunned off goal: repeat is resent at most once every 8 ticks
    {
        let mut h = RepeatHarness::new();
        h.jump(0, middle);
        h.step(5);
        h.send(
            0,
            IssuedOrder::cheat(Cheat::Control {
                target: Target::None,
                control: ControlKind::Stun,
                ticks: ModifierTicks::new(120).expect("ticks"),
            }),
        );
        h.step(2);
        let walk = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(radiant),
        });
        let mut sent_ticks = Vec::new();
        for _ in 0..40 {
            let tick = h.sessions[0].current().expect("view").tick.index();
            if h.deliver(walk.clone()) == Delivery::Send {
                sent_ticks.push(tick);
            }
            h.step(1);
        }
        assert!(
            sent_ticks.len() >= 4,
            "stunned hero should resend periodically: {sent_ticks:?}"
        );
        for pair in sent_ticks.windows(2) {
            assert!(
                pair[1] - pair[0] >= 8,
                "repeat resends must be spaced by at least 8 ticks: {sent_ticks:?}"
            );
        }
    }
}

#[test]
fn repeated_attack_after_target_dies_paces_resends_and_preserves_refusals() {
    use dotaoss_bot_sdk::orders::{Delivery, delivery};
    use dotaoss_bot_sdk::{BotSession, MAX_RECENT_REFUSALS};
    use dotaoss_client_sdk::{IssueError, IssuedOrder, MatchStatic, SessionOptions, SubmitError};
    use dotaoss_core::{DOTA_ID, map_of};
    use dotaoss_proto::{AttackTarget, Cheat, Order, RejectReason, UnitKind, Vec2};

    let open = || {
        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SNIPER,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ];
        let mut spec = MatchSpec::solo_mid(picks, 7, 20_000);
        spec.cheats = true;
        let (game, streams) = Game::<Player>::new(&spec).expect("match");
        let sessions: Vec<_> = streams
            .into_iter()
            .enumerate()
            .map(|(seat, stream)| {
                let mut stream = stream.into_iter();
                let Some(ServerMsg::MatchStart { info }) = stream.next() else {
                    panic!("expected MatchStart");
                };
                let pick = info.picks[seat];
                let mut session = BotSession::seat(
                    MatchStatic::new(&info).expect("statics"),
                    pick.slot,
                    Some(pick.hero),
                    SessionOptions::default(),
                )
                .expect("session");
                for message in stream {
                    session.ingest(message, &mut ()).expect("fold");
                }
                session
            })
            .collect();
        (game, sessions)
    };

    let step = |game: &mut Game<Player>,
                sessions: &mut [BotSession],
                outbox: &mut [Vec<OutgoingOrder>]| {
        for session in sessions.iter_mut() {
            session.end_turn();
        }
        let batches: Vec<&[OutgoingOrder]> = outbox.iter().map(Vec::as_slice).collect();
        let streams = step_one_wire(game, &batches).expect("step");
        outbox.iter_mut().for_each(Vec::clear);
        for (session, stream) in sessions.iter_mut().zip(streams) {
            for message in stream {
                session.ingest(message, &mut ()).expect("fold");
            }
        }
    };

    let send_unchecked = |sessions: &mut [BotSession],
                          outbox: &mut [Vec<OutgoingOrder>],
                          seat: usize,
                          order: IssuedOrder| {
        let mut ready = sessions[seat].seated().expect("seated");
        let seen = ready.latest();
        let out = &mut outbox[seat];
        ready
            .issue_unchecked(order, seen, |outgoing| {
                out.push(outgoing.clone());
                Ok::<_, core::convert::Infallible>(())
            })
            .expect("issued");
    };

    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let middle = Vec2::from_ints(
        (radiant.x.to_int() + dire.x.to_int()) / 2,
        (radiant.y.to_int() + dire.y.to_int()) / 2,
    );

    // 1. Gym / unchecked path
    {
        let (mut game, mut sessions) = open();
        let mut outbox = vec![Vec::new(); 2];
        send_unchecked(
            &mut sessions,
            &mut outbox,
            0,
            IssuedOrder::cheat(Cheat::Teleport { at: middle }),
        );
        send_unchecked(
            &mut sessions,
            &mut outbox,
            1,
            IssuedOrder::cheat(Cheat::Teleport {
                at: middle + Vec2::from_ints(300, 0),
            }),
        );
        for _ in 0..5 {
            step(&mut game, &mut sessions, &mut outbox);
        }

        let axe_id = sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
            .expect("axe visible")
            .id;
        let attack = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Unit(axe_id),
        });

        let mut sent_before = 0u32;
        for _ in 0..60 {
            if delivery(&sessions[0], attack.clone()) == Delivery::Send {
                send_unchecked(&mut sessions, &mut outbox, 0, attack.clone());
                sent_before += 1;
            }
            step(&mut game, &mut sessions, &mut outbox);
        }
        assert_eq!(
            sent_before, 1,
            "live attack repeat should send once while target lives"
        );

        send_unchecked(
            &mut sessions,
            &mut outbox,
            1,
            IssuedOrder::cheat(Cheat::Suicide),
        );
        for _ in 0..2 {
            step(&mut game, &mut sessions, &mut outbox);
        }
        assert!(
            sessions[0].current().expect("view").unit(axe_id).is_none(),
            "axe should be dead and absent from view"
        );

        let mut sent_after = Vec::new();
        for _ in 0..80 {
            let tick = sessions[0].current().expect("view").tick.index();
            if delivery(&sessions[0], attack.clone()) == Delivery::Send {
                send_unchecked(&mut sessions, &mut outbox, 0, attack.clone());
                sent_after.push(tick);
            }
            step(&mut game, &mut sessions, &mut outbox);
        }
        assert!(
            (8..=11).contains(&sent_after.len()),
            "refused repeat after target death must pace to ~10 sends over 80 ticks, got {} ({sent_after:?})",
            sent_after.len()
        );
        for pair in sent_after.windows(2) {
            assert!(
                pair[1] - pair[0] >= 8,
                "refused repeats must be spaced by at least 8 ticks: {sent_after:?}"
            );
        }
        let refusals = sessions[0].refusals();
        assert_eq!(refusals.len(), sent_after.len());
        assert!(refusals.len() < MAX_RECENT_REFUSALS);
        assert!(
            refusals
                .iter()
                .all(|r| r.reason == RejectReason::UnknownTarget)
        );
    }

    // 2. Live / checked admission path
    {
        let (mut game, mut sessions) = open();
        let mut outbox = vec![Vec::new(); 2];
        send_unchecked(
            &mut sessions,
            &mut outbox,
            0,
            IssuedOrder::cheat(Cheat::Teleport { at: middle }),
        );
        send_unchecked(
            &mut sessions,
            &mut outbox,
            1,
            IssuedOrder::cheat(Cheat::Teleport {
                at: middle + Vec2::from_ints(300, 0),
            }),
        );
        for _ in 0..5 {
            step(&mut game, &mut sessions, &mut outbox);
        }

        let axe_id = sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
            .expect("axe visible")
            .id;
        let attack = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Unit(axe_id),
        });

        assert_eq!(delivery(&sessions[0], attack.clone()), Delivery::Send);
        {
            let mut ready = sessions[0].seated().expect("seated");
            let seen = ready.latest();
            ready
                .issue(attack.clone(), seen, |outgoing| {
                    outbox[0].push(outgoing.clone());
                    Ok::<_, core::convert::Infallible>(())
                })
                .expect("live attack admitted");
        }
        step(&mut game, &mut sessions, &mut outbox);
        send_unchecked(
            &mut sessions,
            &mut outbox,
            1,
            IssuedOrder::cheat(Cheat::Suicide),
        );
        for _ in 0..2 {
            step(&mut game, &mut sessions, &mut outbox);
        }

        let mut local_attempts = Vec::new();
        for _ in 0..80 {
            let tick = sessions[0].current().expect("view").tick.index();
            if delivery(&sessions[0], attack.clone()) == Delivery::Send {
                let mut ready = sessions[0].seated().expect("seated");
                let seen = ready.latest();
                let res = ready.issue(attack.clone(), seen, |outgoing| {
                    outbox[0].push(outgoing.clone());
                    Ok::<_, core::convert::Infallible>(())
                });
                assert!(
                    matches!(
                        res,
                        Err(SubmitError::Issue(IssueError::Refused(
                            RejectReason::UnknownTarget
                        )))
                    ),
                    "expected local UnknownTarget refusal, got {res:?}"
                );
                local_attempts.push(tick);
            }
            step(&mut game, &mut sessions, &mut outbox);
        }
        assert!((8..=11).contains(&local_attempts.len()));
        for pair in local_attempts.windows(2) {
            assert!(pair[1] - pair[0] >= 8);
        }
        assert_eq!(sessions[0].refusals().len(), local_attempts.len());
        assert!(sessions[0].refusals().len() < MAX_RECENT_REFUSALS);

        let bogus_target = dotaoss_proto::EntityId::new(999_999, 1);
        let fresh_attack = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Unit(bogus_target),
        });
        assert_eq!(delivery(&sessions[0], fresh_attack.clone()), Delivery::Send);
        send_unchecked(&mut sessions, &mut outbox, 0, fresh_attack.clone());
        step(&mut game, &mut sessions, &mut outbox);
        assert_eq!(delivery(&sessions[0], fresh_attack), Delivery::Send);
    }
}

#[test]
fn match_spec_matches_lobby_seed_enables_default_neutral_items_and_hides_seed() {
    use dotaoss_core::DOTA_ID;
    use dotaoss_gym::LocalLobby;
    use dotaoss_proto::RulePreset;
    use dotaoss_world::{LocalLobbyKits as _, MatchConfig};

    const SEED: u64 = 0x0012_3456_789a_bcde;
    const TICKS: u32 = 2_000;
    let heroes = [
        HeroId::SHADOW_FIEND,
        HeroId::AXE,
        HeroId::LINA,
        HeroId::SVEN,
        HeroId::MIRANA,
        HeroId::PUDGE,
        HeroId::URSA,
        HeroId::JUGGERNAUT,
        HeroId::ANTIMAGE,
        HeroId::DROW_RANGER,
    ];
    let picks: Vec<Pick> = (0u8..)
        .zip(heroes)
        .map(|(slot, hero)| Pick {
            slot: SlotId::new(slot).expect("slot"),
            team: if slot < 5 { Team::Radiant } else { Team::Dire },
            hero,
        })
        .collect();

    let spec = MatchSpec::new(DOTA_ID, picks.clone(), SEED, 20_000);
    let (mut game, streams) = Game::<Privileged>::new(&spec).expect("match");
    let Some(ServerMsg::MatchStart { info }) = streams[7].first() else {
        panic!("expected MatchStart");
    };
    let told = (**info).clone();
    assert_eq!(
        told.neutral_items,
        MatchConfig::default_neutral_items(DOTA_ID, RulePreset::Default),
        "standard Dota MatchSpec must default neutral_items to the server default"
    );
    assert_ne!(
        told.match_id, SEED,
        "public match_id must not expose the raw match seed"
    );

    let none: [&[OutgoingOrder]; 10] = [&[]; 10];
    game.advance::<GymError>(&none, &[], TICKS, |_| Ok(()))
        .expect("tick");
    let spec_hash = game.critic().hash();

    let mut guess_spec = MatchSpec::new(told.map, told.picks.clone(), told.match_id, 20_000);
    guess_spec.rules = told.rules;
    let (mut guessed, _) = Game::<Privileged>::new(&guess_spec).expect("guessed match");
    guessed
        .advance::<GymError>(&none, &[], TICKS, |_| Ok(()))
        .expect("tick");
    assert_ne!(
        guessed.critic().hash(),
        spec_hash,
        "a seat must not be able to replay the match RNG from its public match_id"
    );

    let mut lobby = LocalLobby::new(DOTA_ID, RulePreset::Default, SEED, false).expect("lobby");
    for pick in &picks {
        assert!(lobby.pick_and_ready(pick.slot, pick.hero), "{pick:?}");
    }
    let (mut from_lobby, _) = lobby.start().expect("start");
    for _ in 0..TICKS {
        let step = from_lobby.step_shared(&none, &[]).expect("step");
        from_lobby.recycle_streams(step.streams);
    }
    assert_eq!(
        spec_hash,
        from_lobby.hash(),
        "MatchSpec and LocalLobby with the same seed must produce identical worlds"
    );
}

#[test]
fn local_item_refusal_releases_bot_actions_in_one_tick() {
    use dotaoss_bot_sdk::BotSession;
    use dotaoss_bot_sdk::bot_actions::{BotAction, BotActionMode, BotActionType, BotActions};
    use dotaoss_client_sdk::{
        AckPolicy, IssueError, IssuedOrder, MatchStatic, SessionOptions, SubmitError,
    };
    use dotaoss_proto::{Cheat, ItemId, ItemSlot, Order, RejectReason, Target};

    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        },
    ];
    let mut spec = MatchSpec::solo_mid(picks, 77, 500);
    spec.cheats = true;
    let (mut game, opening) = Game::<Player>::new(&spec).expect("match");
    let info = match &opening[0][0] {
        ServerMsg::MatchStart { info } => (**info).clone(),
        _ => panic!("expected MatchStart"),
    };
    let statics = MatchStatic::new(&info).expect("statics");
    let mut sessions: Vec<BotSession> = info
        .picks
        .iter()
        .zip(opening)
        .map(|(pick, stream)| {
            let mut s = BotSession::seat(
                statics.clone(),
                pick.slot,
                None,
                SessionOptions {
                    ack: AckPolicy::Never,
                    ..SessionOptions::default()
                },
            )
            .expect("seat");
            for msg in stream.into_iter().skip(1) {
                s.ingest(msg, &mut ()).expect("opening");
            }
            s
        })
        .collect();

    let step =
        |game: &mut Game<Player>, sessions: &mut [BotSession], orders: &[Vec<OutgoingOrder>]| {
            let refs: Vec<&[OutgoingOrder]> = orders.iter().map(Vec::as_slice).collect();
            let told = step_one_wire(game, &refs).expect("step");
            for (session, stream) in sessions.iter_mut().zip(told) {
                for msg in stream {
                    session.ingest(msg, &mut ()).expect("ingest");
                }
            }
        };

    let mut init = Vec::new();
    for order in [
        IssuedOrder::cheat(Cheat::StartGame),
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::PHASE_BOOTS,
        }),
    ] {
        let seen = sessions[0].tick().expect("tick");
        sessions[0]
            .seated()
            .expect("seat")
            .issue_unchecked(order, seen, |o| {
                init.push(o.clone());
                Ok::<(), ()>(())
            })
            .expect("issue");
    }
    step(&mut game, &mut sessions, &[init, Vec::new()]);
    step(&mut game, &mut sessions, &[Vec::new(), Vec::new()]);

    let use_boots = Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    };
    let mut first_use = Vec::new();
    let seen = sessions[0].tick().expect("tick");
    sessions[0]
        .seated()
        .expect("seat")
        .issue(IssuedOrder::hero(use_boots), seen, |o| {
            first_use.push(o.clone());
            Ok::<(), ()>(())
        })
        .expect("first activation succeeds");
    step(&mut game, &mut sessions, &[first_use, Vec::new()]);
    step(&mut game, &mut sessions, &[Vec::new(), Vec::new()]);

    let hero = sessions[0].own_hero().expect("hero").clone();
    let mut actions = BotActions::default();
    actions.bind(Some(hero.id));
    actions
        .request(
            BotAction::ordinary(use_boots, &hero).expect("action"),
            BotActionMode::Replace,
        )
        .expect("request");
    assert_eq!(actions.start_ready(&sessions[0]), Some(use_boots));
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    let seen = sessions[0].tick().expect("tick");
    let refused =
        sessions[0]
            .seated()
            .expect("seat")
            .issue(IssuedOrder::hero(use_boots), seen, |_| Ok::<(), ()>(()));
    assert!(matches!(
        refused,
        Err(SubmitError::Issue(IssueError::Refused(
            RejectReason::OnCooldown
        )))
    ));
    assert_eq!(
        sessions[0]
            .refusals()
            .last()
            .map(|r| (r.slot, r.sequence, r.reason)),
        Some((SlotId::of::<0>(), None, RejectReason::OnCooldown))
    );

    step(&mut game, &mut sessions, &[Vec::new(), Vec::new()]);
    actions.update(&sessions[0]);
    assert_eq!(actions.current_type(), BotActionType::Idle);
}

#[test]
fn silenced_hexed_and_muted_stock_bot_issues_zero_refused_casts_or_items() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{
        AbilitySlot, Cheat, ControlKind, ItemId, ModifierTicks, Order, Target, Vec2,
    };

    for control in [ControlKind::Silence, ControlKind::Hex, ControlKind::Mute] {
        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<5>(),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ];
        let mut spec = MatchSpec::solo_mid(picks, 91, 600);
        spec.cheats = true;
        let mut game = Match::<Player>::start(&spec, Start::Fresh).expect("match");
        let mid = Vec2::from_ints(9_216, 9_216);

        game.issue(SlotId::of::<0>(), IssuedOrder::cheat(Cheat::StartGame))
            .expect("start");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::cheat(Cheat::Levels { count: 4 }),
        )
        .expect("levels");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::cheat(Cheat::Teleport { at: mid }),
        )
        .expect("tp radiant");
        game.issue(
            SlotId::of::<5>(),
            IssuedOrder::cheat(Cheat::Teleport {
                at: mid + Vec2::from_ints(200, 0),
            }),
        )
        .expect("tp dire");
        if control == ControlKind::Mute {
            game.issue(
                SlotId::of::<0>(),
                IssuedOrder::cheat(Cheat::Item {
                    item: ItemId::FAERIE_FIRE,
                }),
            )
            .expect("faerie fire");
            game.issue(
                SlotId::of::<0>(),
                IssuedOrder::cheat(Cheat::SetVitals {
                    target: Target::None,
                    vitals: dotaoss_proto::CheatVitals::from_options(
                        Some(dotaoss_proto::CheatHp::of::<150>()),
                        None,
                    )
                    .expect("vitals"),
                }),
            )
            .expect("low hp");
        }
        game.advance(1).expect("init step 1");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<0>(),
            }),
        )
        .expect("learn raze");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::cheat(Cheat::Control {
                target: Target::None,
                control,
                ticks: ModifierTicks::new(200).expect("ticks"),
            }),
        )
        .expect("apply control");
        game.advance(1).expect("init step 2");

        let mut radiant = StockBot::new(vec![SlotId::of::<0>()]).expect("stock");
        let mut dire = Probe::single(5);
        for _ in 0..90 {
            game.step_bots(&mut [&mut radiant, &mut dire])
                .expect("step_bots");
        }
        let refused: Vec<_> = game
            .session(SlotId::of::<0>())
            .expect("s0")
            .refusals()
            .iter()
            .filter(|r| {
                matches!(
                    r.order,
                    IssuedOrder::Unit {
                        order: Order::Cast { .. } | Order::Use { .. },
                        ..
                    }
                )
            })
            .cloned()
            .collect();
        assert!(
            refused.is_empty(),
            "StockBot under {control:?} must emit 0 refused casts/item uses, got {} (first: {:?})",
            refused.len(),
            refused.first()
        );
    }
}

#[test]
fn debug_pause_action_pauses_match_and_stops_play_bots() {
    use dotaoss_proto::MatchAction;

    struct Pauser {
        seat: [SlotId; 1],
        at_tick: u32,
        fired: bool,
    }
    impl Bot for Pauser {
        fn seats(&self) -> &[SlotId] {
            &self.seat
        }
        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            let _ = turn.validate(&self.seat, out)?;
            if !self.fired && turn.tick.index() >= self.at_tick {
                self.fired = true;
                out.action(self.seat[0], MatchAction::DebugPause)
                    .map_err(BotError::new)?;
            }
            Ok(())
        }
    }

    let mut game = Match::<Player>::start(&match_spec(), Start::Fresh).expect("match");
    let mut pauser = Pauser {
        seat: [SlotId::of::<0>()],
        at_tick: 3,
        fired: false,
    };
    let mut other = Probe::single(1);
    game.step_bots(&mut [&mut pauser, &mut other])
        .expect("t1->2");
    game.step_bots(&mut [&mut pauser, &mut other])
        .expect("t2->3");
    let tick_before = game.tick();
    assert_eq!(tick_before, 3);
    let stepped = game
        .step_bots(&mut [&mut pauser, &mut other])
        .expect("debug pause step");
    assert_eq!(game.tick(), tick_before);
    assert!(stepped.paused);
    assert!(game.is_paused());
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .pause()
            .is_some()
    );
    let frozen = game.advance(1).expect("frozen step");
    assert_eq!(game.tick(), tick_before);
    assert!(frozen.paused);
    game.resume_debug_pause();
    assert!(!game.is_paused());
    let resumed = game.advance(1).expect("resumed step");
    assert_eq!(game.tick(), tick_before + 1);
    assert!(!resumed.paused);
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .pause()
            .is_none()
    );

    let mut pauser = Pauser {
        seat: [SlotId::of::<0>()],
        at_tick: 4,
        fired: false,
    };
    let mut other = Probe::single(1);
    let mut m = Match::<Player>::start(&match_spec(), Start::Fresh).expect("match");
    let stopped = m
        .play_bots(&mut [&mut pauser, &mut other])
        .expect("stopped");
    assert_eq!(stopped.end, End::Stopped);
    assert_eq!(stopped.ticks, 4);
    assert_eq!(stopped.stats.duration.count(), stopped.ticks);
    assert_eq!(stopped.stats.slots.len(), 2);

    struct Suicider([SlotId; 1]);
    impl Bot for Suicider {
        fn seats(&self) -> &[SlotId] {
            &self.0
        }
        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            let _ = turn.validate(&self.0, out)?;
            out.push(
                self.0[0],
                dotaoss_client_sdk::IssuedOrder::cheat(dotaoss_proto::Cheat::Suicide),
            )
            .map_err(BotError::new)
        }
    }
    let mut win_spec = match_spec();
    win_spec.cheats = true;
    win_spec.rules.death_limit = 1;
    let mut loser = Suicider([SlotId::of::<0>()]);
    let mut winner = Probe::single(1);
    let mut win_match = Match::<Player>::start(&win_spec, Start::Fresh).expect("win match");
    let won = win_match
        .play_bots(&mut [&mut loser, &mut winner])
        .expect("won");
    assert_eq!(won.end, End::Won(Team::Dire));
    assert_eq!(won.stats.duration.count(), won.ticks);
    assert_eq!(won.stats.slots.len(), 2);
    assert_eq!(won.stats.slots[0].deaths, 1);
}

#[test]
fn orders_issued_on_debug_pause_turn_record_not_ready_refusal_and_clear_pending() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ItemId, MatchAction, Order, RejectReason};

    struct BuyAndPause {
        seat: [SlotId; 1],
        at_tick: u32,
        fired: bool,
    }
    impl Bot for BuyAndPause {
        fn seats(&self) -> &[SlotId] {
            &self.seat
        }
        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            let _ = turn.validate(&self.seat, out)?;
            if !self.fired && turn.tick.index() >= self.at_tick {
                self.fired = true;
                out.push(
                    self.seat[0],
                    IssuedOrder::hero(Order::Buy {
                        item: ItemId::IRON_BRANCH,
                    }),
                )
                .map_err(BotError::new)?;
                out.action(self.seat[0], MatchAction::DebugPause)
                    .map_err(BotError::new)?;
            }
            Ok(())
        }
    }

    let mut game = Match::<Player>::start(&match_spec(), Start::Fresh).expect("match");
    let mut bot = BuyAndPause {
        seat: [SlotId::of::<0>()],
        at_tick: 3,
        fired: false,
    };
    let mut other = Probe::single(1);
    game.step_bots(&mut [&mut bot, &mut other]).expect("t1->2");
    game.step_bots(&mut [&mut bot, &mut other]).expect("t2->3");
    let stepped = game
        .step_bots(&mut [&mut bot, &mut other])
        .expect("buy + pause step");
    assert!(stepped.paused);
    assert!(game.is_paused());

    let session = game.session(SlotId::of::<0>()).expect("s0");
    assert!(session.pending_orders().is_empty());
    let buy = IssuedOrder::hero(Order::Buy {
        item: ItemId::IRON_BRANCH,
    });
    assert!(
        session
            .refusals()
            .iter()
            .any(|r| r.reason == RejectReason::NotReady && r.order == buy)
    );

    game.resume_debug_pause();
    game.advance(6).expect("resumed steps");
    let session = game.session(SlotId::of::<0>()).expect("s0");
    assert!(session.pending_orders().is_empty());
    assert!(
        !session
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH)
    );

    game.issue(SlotId::of::<0>(), buy).expect("retry buy");
    game.advance(1).expect("buy step");
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH)
    );
}

#[test]
fn shop_plan_agrees_with_client_and_server_on_fallen_courier_and_permanent_upgrades() {
    use dotaoss_bot_sdk::memory::Snapshot;
    use dotaoss_bot_sdk::shop::{Buyer, Plan, Purchase};
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_core::admission::Verdict;
    use dotaoss_proto::{
        Cheat, CheatGold, ItemId, ItemSlot, Order, QueueMode, RejectReason, Target,
    };

    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::MORPHLING,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let mut spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 1414, 5_000);
    spec.cheats = true;
    let mut game = Match::<Player>::start(&spec, Start::Fresh).expect("match");

    game.issue(SlotId::of::<0>(), IssuedOrder::cheat(Cheat::StartGame))
        .expect("start");
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Levels { count: 14 }),
    )
    .expect("levels");
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Gold {
            amount: CheatGold::of::<30_000>(),
        }),
    )
    .expect("gold");
    game.advance(1).expect("s1");

    let courier_id = game
        .session(SlotId::of::<0>())
        .expect("s0")
        .own_courier()
        .expect("courier")
        .id;
    let parts = dotaoss_core::purchase_parts(ItemId::POWER_TREADS, &[], None);
    assert_eq!(parts.len(), 3, "Power Treads has three parts");
    for (idx, &part) in parts.iter().enumerate() {
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::hero(Order::Buy { item: part }),
        )
        .expect("buy part");
        game.advance(1).expect("step buy");
        if idx + 1 == parts.len() {
            break;
        }
        let hero_slot = game
            .session(SlotId::of::<0>())
            .expect("s0")
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .enumerate()
            .find_map(|(slot_idx, held)| {
                held.filter(|item| item.id == part)
                    .and_then(|_| u8::try_from(slot_idx).ok().and_then(ItemSlot::new))
            })
            .expect("bought part in hero bag");
        let stash_slot = ItemSlot::new(9 + idx as u8).expect("stash slot");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::hero(Order::Swap {
                from: hero_slot,
                to: stash_slot,
            }),
        )
        .expect("swap to stash");
        game.advance(1).expect("step stash");
        let courier_slot = ItemSlot::new(idx as u8).expect("courier slot");
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::courier(
                courier_id,
                Order::Swap {
                    from: stash_slot,
                    to: courier_slot,
                },
            ),
        )
        .expect("swap to courier");
        game.advance(1).expect("step courier");
    }

    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Destroy {
            target: Target::Unit(courier_id),
        }),
    )
    .expect("destroy courier");
    game.advance(1).expect("step destroy");
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .own_courier()
            .is_none()
    );
    game.advance(520).expect("wait forget");
    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    assert!(s0.entity(courier_id).is_none());
    assert_eq!(
        s0.own_player()
            .and_then(|p| p.courier_bag())
            .map(|bag| bag.iter().flatten().count()),
        Some(2)
    );

    let buy_treads = Order::Buy {
        item: ItemId::POWER_TREADS,
    };
    let client_verdict =
        s0.admission_facts()
            .expect("facts")
            .admit(None, buy_treads, QueueMode::Now);
    assert_eq!(client_verdict, Verdict::Illegal(RejectReason::NothingToBuy));

    let snapshot = Snapshot::capture(s0).expect("snapshot");
    let mut plan = Plan::observed(&snapshot);
    let mut staged = false;
    let code = plan
        .buy(
            &snapshot,
            SlotId::of::<0>(),
            ItemId::POWER_TREADS,
            Buyer::Hero,
            || {
                staged = true;
                Ok::<(), ()>(())
            },
        )
        .expect("buy");
    assert!(!staged && matches!(code, Purchase::Disallowed));
    game.issue(SlotId::of::<0>(), IssuedOrder::hero(buy_treads))
        .expect("issue treads");
    game.advance(1).expect("step treads");
    assert_eq!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .refusals()
            .last()
            .map(|r| r.reason),
        Some(RejectReason::NothingToBuy)
    );

    let blessing = dotaoss_core::item_by_key("item_ultimate_scepter_2").expect("blessing");
    let secret_shop = dotaoss_core::map_of(dotaoss_core::DOTA_ID).secret_shops[0].pos;
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Teleport { at: secret_shop }),
    )
    .expect("tp secret shop");
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Item { item: blessing }),
    )
    .expect("grant blessing");
    game.advance(3).expect("step blessing");
    let buy_blessing = Order::Buy { item: blessing };
    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    assert_eq!(
        s0.admission_facts()
            .expect("facts")
            .admit(None, buy_blessing, QueueMode::Now),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    let snapshot = Snapshot::capture(s0).expect("snapshot");
    let mut plan = Plan::observed(&snapshot);
    let mut staged = false;
    let code = plan
        .buy(&snapshot, SlotId::of::<0>(), blessing, Buyer::Hero, || {
            staged = true;
            Ok::<(), ()>(())
        })
        .expect("second blessing");
    assert!(!staged && matches!(code, Purchase::Disallowed));
    game.issue(SlotId::of::<0>(), IssuedOrder::hero(buy_blessing))
        .expect("issue second blessing");
    game.advance(1).expect("step second blessing");
    assert_eq!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .refusals()
            .last()
            .map(|r| r.reason),
        Some(RejectReason::ItemRestricted)
    );
}

#[test]
fn courier_stash_swap_admission_matches_server_across_base_distances() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_core::admission::Verdict;
    use dotaoss_proto::{Cheat, ItemId, ItemSlot, Order, QueueMode, RejectReason, Vec2};

    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let mut spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 1515, 2_000);
    spec.cheats = true;
    let mut game = Match::<Player>::start(&spec, Start::Fresh).expect("match");
    game.issue(SlotId::of::<0>(), IssuedOrder::cheat(Cheat::StartGame))
        .expect("start");
    game.advance(1).expect("s1");

    let mid = Vec2::from_ints(9_216, 9_216);
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Teleport { at: mid }),
    )
    .expect("tp hero");
    game.advance(1).expect("s2");
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::hero(Order::Buy {
            item: ItemId::IRON_BRANCH,
        }),
    )
    .expect("buy branch to stash");
    game.advance(1).expect("s3");

    let fountain = dotaoss_core::fountain_pos(
        game.session(SlotId::of::<0>()).expect("s0").map(),
        Team::Radiant,
    );
    let courier_id = game
        .session(SlotId::of::<0>())
        .expect("s0")
        .own_courier()
        .expect("courier")
        .id;

    let mut saw_legal = false;
    let mut saw_illegal = false;
    for step_idx in 0..=18 {
        let delta = step_idx * 71;
        let target = fountain + Vec2::from_ints(delta, delta);
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::cheat_on(Some(courier_id), Cheat::Teleport { at: target }),
        )
        .expect("tp courier");
        game.advance(1).expect("step tp");

        let s0 = game.session(SlotId::of::<0>()).expect("s0");
        let stash_slot = ItemSlot::of::<9>();
        let bag_slot = ItemSlot::of::<0>();
        let (from, to) = if s0
            .own_player()
            .and_then(|p| p.stash())
            .is_some_and(|st| st[0].is_some())
        {
            (stash_slot, bag_slot)
        } else {
            (bag_slot, stash_slot)
        };
        let swap = Order::Swap { from, to };
        let verdict =
            s0.admission_facts()
                .expect("facts")
                .admit(Some(courier_id), swap, QueueMode::Now);
        let refusals_before = s0.refusals().len();
        game.issue(SlotId::of::<0>(), IssuedOrder::courier(courier_id, swap))
            .expect("issue swap");
        game.advance(1).expect("step swap");
        let s0 = game.session(SlotId::of::<0>()).expect("s0");
        let server_refused = (s0.refusals().len() > refusals_before)
            .then(|| s0.refusals().last().expect("refusal").reason);

        match (verdict, server_refused) {
            (Verdict::Legal, None) => saw_legal = true,
            (Verdict::Illegal(RejectReason::NotAtShop), Some(RejectReason::NotAtShop)) => {
                saw_illegal = true;
            }
            (client, server) => panic!(
                "courier stash swap mismatch at step {step_idx} (dist~{}): client={client:?}, server={server:?}",
                step_idx * 100
            ),
        }
    }
    assert!(saw_legal, "expected courier inside fountain to succeed");
    assert!(saw_illegal, "expected courier outside fountain to fail");
}

#[test]
fn running_and_paused_matches_return_none_from_report_and_stop_consumes_match() {
    use dotaoss_proto::MatchAction;

    let mut spec = match_spec();
    spec.tick_limit = Some(300);
    let mut player = Match::<Player>::new(&spec).expect("player match");
    assert!(player.report().is_none());
    player.advance(5).expect("advance 5");
    assert!(player.report().is_none(), "running match must return None");

    // DebugPause + advance while paused must NOT expose hidden stats via report().
    player
        .match_action(SlotId::of::<0>(), MatchAction::DebugPause)
        .expect("debug pause");
    assert!(player.is_paused());
    assert!(player.report().is_none(), "paused match must return None");
    let paused = player.advance(1).expect("paused advance");
    assert!(paused.paused);
    assert!(player.report().is_none());

    // Resuming via resume_debug_pause clears pause and advances cleanly to End::Cut at tick_limit.
    player.resume_debug_pause();
    assert!(!player.is_paused());
    assert!(
        player.report().is_none(),
        "resumed running match still returns None"
    );
    let progress = player.advance(1_000).expect("advance to limit");
    assert_eq!(progress.end, Some(End::Cut));
    let cut = player.report().expect("cut match has report");
    assert_eq!(cut.end, End::Cut);
    assert_eq!(cut.ticks, 300);

    // Early stop() consumes self and reports End::Stopped (not End::Cut).
    let mut early = Match::<Player>::new(&spec).expect("early match");
    early.advance(10).expect("advance 10");
    assert!(early.report().is_none());
    let stopped = early.stop();
    assert_eq!(stopped.end, End::Stopped);
    assert_eq!(stopped.ticks, 11);

    // play_bots stopped by DebugPause permanently stops the match so resume cannot reopen play.
    struct PauseOnce([SlotId; 1], bool);
    impl Bot for PauseOnce {
        fn seats(&self) -> &[SlotId] {
            &self.0
        }
        fn think(&mut self, _turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            if !self.1 {
                self.1 = true;
                out.action(self.0[0], MatchAction::DebugPause)
                    .map_err(BotError::new)?;
            }
            Ok(())
        }
    }
    let mut m = Match::<Player>::new(&spec).expect("play_bots match");
    let mut p = PauseOnce([SlotId::of::<0>()], false);
    let mut d = Probe::single(1);
    let r = m.play_bots(&mut [&mut p, &mut d]).expect("play_bots");
    assert_eq!(r.end, End::Stopped);
    m.resume_debug_pause();
    let advance_err = m.advance(1).expect_err("stopped match must refuse advance");
    assert_eq!(advance_err, GymError::MatchStopped);
    let msg = advance_err.to_string();
    assert!(
        !msg.contains("workers") && msg.contains("stopped"),
        "stopped match error text must refer to the match, not workers: {msg}"
    );
    assert_eq!(
        m.match_action(SlotId::of::<0>(), MatchAction::Unpause)
            .err(),
        Some(GymError::MatchStopped)
    );
}

#[test]
fn match_give_returns_exact_queued_count_with_repeat_suppression() {
    let spec = match_spec();
    let mut m = Match::<Player>::new(&spec).expect("match");
    let dest = dotaoss_proto::Vec2::from_ints(6_000, 6_000);
    let move_order = dotaoss_bot_sdk::move_to(dotaoss_proto::NavTarget::Pos(dest));

    // Two identical move orders in one batch: the first updates the session ledger so the
    // second is suppressed by delivery(), yielding queued == 1 (not 2).
    let mut cmds = m.commands();
    cmds.push(SlotId::of::<0>(), move_order).expect("first");
    cmds.push(SlotId::of::<0>(), move_order).expect("second");
    assert_eq!(m.give(&cmds).expect("give"), 1);

    // Next tick with the same standing order is suppressed (queued == 0).
    m.advance(1).expect("tick");
    assert_eq!(m.give(&cmds).expect("repeat give"), 0);
}
