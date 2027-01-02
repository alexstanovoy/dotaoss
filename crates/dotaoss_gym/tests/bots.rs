use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{Bot, BotError, Commands, Turn};
use dotaoss_gym::{GymError, MatchOutcome, MatchSpec, Player, Privileged, Seated, play_match};
use dotaoss_proto::{HeroId, Pick, SlotId, Team};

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

struct Probe {
    seats: Vec<SlotId>,
    draws: Vec<u64>,
    fail: bool,
}

impl Probe {
    fn single(slot: u8) -> Self {
        Self {
            seats: vec![SlotId::new(slot).expect("slot")],
            draws: vec![],
            fail: false,
        }
    }
}

impl Bot for Probe {
    fn seats(&self) -> &[SlotId] {
        &self.seats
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
    let mut game = Seated::<Player>::new(&match_spec()).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(0);
    let tick = game.tick();
    assert!(matches!(
        game.step_with(&mut [&mut left, &mut right]),
        Err(GymError::Config("bot seats overlap"))
    ));
    assert!(left.draws.is_empty());
    assert!(right.draws.is_empty());
    left.seats.push(SlotId::of::<1>());
    assert!(matches!(
        game.step_with(&mut [&mut left]),
        Err(GymError::Config("a bot cannot control both teams"))
    ));
    assert_eq!(game.tick(), tick);
}

#[test]
fn failed_bot_discards_the_turn_and_ends_the_episode() {
    let mut game = Seated::<Player>::new(&match_spec()).unwrap();
    let before = game.session(SlotId::of::<0>()).unwrap().clone();
    let mut stock = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut right = Probe::single(1);
    right.fail = true;
    let error = game.step_with(&mut [&mut stock, &mut right]).unwrap_err();
    assert!(error.to_string().contains("turn refused"));
    assert_eq!(game.session(SlotId::of::<0>()).unwrap(), &before);
    assert_eq!(game.step().unwrap_err(), GymError::Poisoned);
}

#[test]
fn controller_sequences_fork_with_the_match_and_remain_independent() {
    let mut game = Seated::<Privileged>::new(&match_spec()).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(1);
    game.step_with(&mut [&mut left, &mut right]).unwrap();
    let mut other = game.fork();
    let mut a = Probe::single(0);
    let mut b = Probe::single(1);
    game.step_with(&mut [&mut left, &mut right]).unwrap();
    other.step_with(&mut [&mut a, &mut b]).unwrap();
    assert_eq!(game.hash(), other.hash());
    assert_eq!(&left.draws[1..], a.draws);
    assert_eq!(&right.draws[1..], b.draws);
    assert_ne!(left.draws, right.draws);
}

#[test]
fn a_match_cap_has_no_fictitious_draw() {
    let mut left = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut right = StockBot::new(vec![SlotId::of::<1>()]).unwrap();
    let result = play_match(&match_spec(), &mut [&mut left, &mut right]).expect("cut match");
    assert_eq!(result.outcome, MatchOutcome::Cut);
    assert_ne!(result.outcome, MatchOutcome::Draw);
    assert_eq!(result.ticks, 12);
    assert_eq!(result.stats.duration.count(), result.ticks);
    assert_eq!(result.stats.slots.len(), 2);
    assert_eq!(result.stats.slots[0].slot, SlotId::of::<0>());
    assert_eq!(result.stats.slots[1].slot, SlotId::of::<1>());
    assert!(
        result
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
    let mut game = Seated::<Player>::new(&spec).unwrap();
    let item = ItemId::IRON_BRANCH;
    game.issue(SlotId::of::<7>(), IssuedOrder::hero(Order::Buy { item }))
        .unwrap();
    game.step().unwrap();
    for (slot, held) in [(2, false), (7, true)] {
        let hero = game
            .session(SlotId::new(slot).expect("slot"))
            .unwrap()
            .own_hero()
            .unwrap();
        assert_eq!(hero.items.iter().flatten().any(|row| row.id == item), held);
    }
    let mut bots = [Probe::single(2), Probe::single(7)];
    let [left, right] = &mut bots;
    game.step_with(&mut [left, right]).unwrap();
    assert!(bots.iter().all(|bot| bot.draws.len() == 1));
}

#[test]
fn play_teams_with_stack_anchors_dire_worker_stack_bytes_once() {
    struct StackProbe {
        seats: [SlotId; 1],
        stack_calls: Vec<(Option<String>, usize)>,
        think_count: usize,
    }

    impl Bot for StackProbe {
        fn seats(&self) -> &[SlotId] {
            &self.seats
        }

        fn set_stack_bytes(&mut self, bytes: usize) {
            let thread = std::thread::current().name().map(str::to_owned);
            self.stack_calls.push((thread, bytes));
        }

        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            turn.validate(&self.seats, out)?;
            if self.seats[0] == SlotId::of::<1>() {
                assert_eq!(
                    self.stack_calls,
                    vec![(Some("arena-dire".to_owned()), 16 << 20)],
                    "arena-dire must call set_stack_bytes before Bot::think"
                );
            }
            self.think_count += 1;
            Ok(())
        }
    }

    let mut spec = match_spec();
    spec.tick_limit = Some(3);
    let mut game = Seated::<Privileged>::new(&spec).unwrap();
    let radiant = Box::new(StackProbe {
        seats: [SlotId::of::<0>()],
        stack_calls: Vec::new(),
        think_count: 0,
    });
    let dire = Box::new(StackProbe {
        seats: [SlotId::of::<1>()],
        stack_calls: Vec::new(),
        think_count: 0,
    });
    let mut observed_dire_calls = Vec::new();
    let mut observed_dire_thinks = 0usize;
    let _totals = game
        .play_teams_with_stack([radiant, dire], true, 16 << 20, |[_rad, dir]| {
            observed_dire_calls = dir.stack_calls.clone();
            observed_dire_thinks = dir.think_count;
        })
        .expect("parallel play_teams_with_stack finishes cleanly at tick limit");
    assert!(observed_dire_thinks >= 3);
    assert_eq!(
        observed_dire_calls,
        vec![(Some("arena-dire".to_owned()), 16 << 20)]
    );
}

#[test]
fn repeated_walk_resends_after_displacement_manta_and_taunt_without_breaking_swings() {
    use dotaoss_bot_sdk::BotSession;
    use dotaoss_bot_sdk::orders::{Delivery, delivery};
    use dotaoss_client_sdk::{IssuedOrder, MatchStatic, SessionOptions};
    use dotaoss_core::{DOTA_ID, map_of};
    use dotaoss_gym::Game;
    use dotaoss_proto::{
        AbilitySlot, AttackTarget, Cheat, ControlKind, EventKind, ItemId, ItemSlot, ModifierTicks,
        NavTarget, Order, OutgoingOrder, ServerMsg, Target, Vec2,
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
                let streams = self.game.step_batches(&batches).expect("step");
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

    // 1. Displaced off arrived goal: repeated walk must be resent and move hero back.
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

    // 2. Manta Style clears the server-side move: repeated retreat must resume.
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

    // 3. Berserker's Call interrupts a retreat: repeated retreat must resume once taunt ends.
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

    // 4. Attack-move repeated every tick must not interrupt swings while aggro shows the target.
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

    // 5. Stunned off goal: repeat is resent at most once every 8 ticks.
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
    use dotaoss_gym::Game;
    use dotaoss_proto::{
        AttackTarget, Cheat, Order, OutgoingOrder, RejectReason, ServerMsg, UnitKind, Vec2,
    };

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
        let streams = game.step_batches(&batches).expect("step");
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

    // 1. Gym / unchecked path: server rejects repeated attacks on dead target at most every 8 ticks
    //    without flooding the refusal ring buffer.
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
        assert_eq!(
            refusals.len(),
            sent_after.len(),
            "refusals retained should match paced sends without flooding"
        );
        assert!(
            refusals.len() < MAX_RECENT_REFUSALS,
            "refusal ring buffer must not saturate"
        );
        assert!(
            refusals
                .iter()
                .all(|r| r.reason == RejectReason::UnknownTarget),
            "expected UnknownTarget refusals, got: {refusals:?}"
        );
    }

    // 2. Live / checked admission path: local refusals on a dead target also pace at 8 ticks
    //    and do not flood the refusal ring buffer, while a first-time refused order retries immediately.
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
        assert!(
            (8..=11).contains(&local_attempts.len()),
            "local refused repeats must pace to ~10 attempts over 80 ticks, got {} ({local_attempts:?})",
            local_attempts.len()
        );
        for pair in local_attempts.windows(2) {
            assert!(
                pair[1] - pair[0] >= 8,
                "local refused repeats must be spaced by at least 8 ticks: {local_attempts:?}"
            );
        }
        assert_eq!(sessions[0].refusals().len(), local_attempts.len());
        assert!(sessions[0].refusals().len() < MAX_RECENT_REFUSALS);

        // A fresh (non-repeat) order that is refused is not held back on the next tick.
        let bogus_target = dotaoss_proto::EntityId::new(999_999, 1);
        let fresh_attack = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Unit(bogus_target),
        });
        assert_eq!(delivery(&sessions[0], fresh_attack.clone()), Delivery::Send);
        send_unchecked(&mut sessions, &mut outbox, 0, fresh_attack.clone());
        step(&mut game, &mut sessions, &mut outbox);
        assert_eq!(
            delivery(&sessions[0], fresh_attack),
            Delivery::Send,
            "a first refused order rolled out of the ledger must not be delayed"
        );
    }
}

#[test]
fn match_spec_matches_lobby_seed_enables_default_neutral_items_and_hides_seed() {
    use dotaoss_core::DOTA_ID;
    use dotaoss_gym::{Game, LocalLobby};
    use dotaoss_proto::{OutgoingOrder, RulePreset, ServerMsg};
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

    for _ in 0..TICKS {
        game.advance::<GymError>(&[const { None }; 10], 1, |_| Ok(()))
            .expect("tick");
    }
    let spec_hash = game.truth().hash();

    // A match built from the public match_id must not reproduce the original match.
    let mut guess_spec = MatchSpec::new(told.map, told.picks.clone(), told.match_id, 20_000);
    guess_spec.rules = told.rules;
    let (mut guessed, _) = Game::<Privileged>::new(&guess_spec).expect("guessed match");
    for _ in 0..TICKS {
        guessed
            .advance::<GymError>(&[const { None }; 10], 1, |_| Ok(()))
            .expect("tick");
    }
    assert_ne!(
        guessed.truth().hash(),
        spec_hash,
        "a seat must not be able to replay the match RNG from its public match_id"
    );

    // A lobby match with the same seed and picks must produce the exact same world hash.
    let mut lobby = LocalLobby::new(DOTA_ID, RulePreset::Default, SEED, false).expect("lobby");
    for pick in &picks {
        assert!(lobby.pick_and_ready(pick.slot, pick.hero), "{pick:?}");
    }
    let (mut from_lobby, _) = lobby.start().expect("start");
    let none: [&[OutgoingOrder]; 10] = [&[]; 10];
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
    use dotaoss_gym::Game;
    use dotaoss_proto::{Cheat, ItemId, ItemSlot, Order, RejectReason, ServerMsg, Target};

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

    let step = |game: &mut Game<Player>,
                sessions: &mut [BotSession],
                orders: &[Vec<dotaoss_proto::OutgoingOrder>]| {
        let refs: Vec<&[dotaoss_proto::OutgoingOrder]> = orders.iter().map(Vec::as_slice).collect();
        let told = game.step_batches(&refs).expect("step");
        for (session, stream) in sessions.iter_mut().zip(told) {
            for msg in stream {
                session.ingest(msg, &mut ()).expect("ingest");
            }
        }
    };

    // Give Phase Boots and activate them so they go on cooldown.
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

    // Now Phase Boots are on cooldown: start a BotActions item use and let local issue() refuse it.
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
    assert!(
        matches!(
            refused,
            Err(SubmitError::Issue(IssueError::Refused(
                RejectReason::OnCooldown
            )))
        ),
        "expected local OnCooldown refusal, got {refused:?}"
    );
    assert_eq!(
        sessions[0]
            .refusals()
            .last()
            .map(|r| (r.slot, r.sequence, r.reason)),
        Some((SlotId::of::<0>(), None, RejectReason::OnCooldown)),
        "local refusal must be recorded with sequence = None"
    );

    step(&mut game, &mut sessions, &[Vec::new(), Vec::new()]);
    actions.update(&sessions[0]);
    assert_eq!(
        actions.current_type(),
        BotActionType::Idle,
        "local item refusal must release BotActions on the very next tick"
    );
}

#[test]
fn second_seat_item_refusal_releases_team_lua_bot_in_one_tick() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ScriptKind};
    use dotaoss_proto::{Cheat, ItemId, ItemSlot, Order, RejectReason, Target};

    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::LINA,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        },
    ];
    let mut spec = MatchSpec::solo_mid(picks, 88, 500);
    spec.cheats = true;
    let mut game = Seated::<Player>::new(&spec).expect("seated");

    game.issue(SlotId::of::<1>(), IssuedOrder::cheat(Cheat::StartGame))
        .expect("start");
    game.issue(
        SlotId::of::<1>(),
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::PHASE_BOOTS,
        }),
    )
    .expect("boots");
    game.step().expect("step 1");
    game.step().expect("step 2");
    game.issue(
        SlotId::of::<1>(),
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    )
    .expect("put boots on cooldown");
    game.step().expect("step 3");
    game.step().expect("step 4");

    // Seat 1 tries to use boots while on cooldown on its first Think, then checks whether
    // GetCurrentActionType() returned to NONE (0) on subsequent ticks (reporting ticks via chat).
    let script = br#"
        local tried = false
        local reported = false
        local elapsed = 0
        function Think()
            local me = GetBot()
            if not tried then
                tried = true
                local boots = me:GetItemInSlot(0)
                assert(boots ~= nil, "expected boots in slot 0")
                me:Action_UseAbility(boots)
                return
            end
            elapsed = elapsed + 1
            if not reported and me:GetCurrentActionType() == BOT_ACTION_TYPE_IDLE then
                reported = true
                me:ActionImmediate_Chat(tostring(elapsed), false)
            end
        end
    "#;
    let seats = [
        BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        },
        BotSeat {
            slot: SlotId::of::<1>(),
            hero: HeroId::LINA,
        },
    ];
    let mut radiant = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua team");
    radiant
        .add_script(SlotId::of::<1>(), ScriptKind::Takeover, "=seat1", script)
        .expect("script");
    let mut dire = Probe::single(5);

    let mut released_after = None;
    for _ in 0..20 {
        game.step_with(&mut [&mut radiant, &mut dire])
            .expect("step_with");
        assert_eq!(
            radiant.last_turn().failure_count(),
            0,
            "lua failure: {:?}",
            radiant.last_turn().failures
        );
        for line in &radiant.last_turn().bots[1].chat {
            if let dotaoss_proto::Body::Text(text) = &line.body {
                released_after = text.parse::<i32>().ok();
            }
        }
        if released_after.is_some() {
            break;
        }
    }
    assert_eq!(
        released_after,
        Some(1),
        "second seat's refused item use must release BotActions in 1 tick, got {released_after:?}"
    );

    // Non-item refused orders (e.g. buying an unaffordable item) must also appear in refusals() with order & reason.
    let expensive = IssuedOrder::hero(Order::Buy {
        item: ItemId::BLINK_DAGGER,
    });
    game.issue(SlotId::of::<0>(), expensive.clone())
        .expect("issue buy");
    game.step().expect("step after buy");
    let buy_refusal = game
        .refusals()
        .into_iter()
        .find(|r| r.slot == SlotId::of::<0>() && r.order == expensive)
        .expect("non-item buy refusal must be retained");
    assert_eq!(buy_refusal.reason, RejectReason::NotEnoughGold);
    assert!(buy_refusal.sequence.is_some());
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
        let mut game = Seated::<Player>::new(&spec).expect("seated");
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
        game.step().expect("init step 1");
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
        game.step().expect("init step 2");

        let mut radiant = StockBot::new(vec![SlotId::of::<0>()]).expect("stock");
        let mut dire = Probe::single(5);
        for _ in 0..90 {
            game.step_with(&mut [&mut radiant, &mut dire])
                .expect("step_with");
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
fn debug_pause_action_pauses_seated_match_and_stops_play_match() {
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

    let mut game = Seated::<Player>::new(&match_spec()).expect("seated");
    let mut pauser = Pauser {
        seat: [SlotId::of::<0>()],
        at_tick: 3,
        fired: false,
    };
    let mut other = Probe::single(1);
    game.step_with(&mut [&mut pauser, &mut other])
        .expect("t1->2");
    game.step_with(&mut [&mut pauser, &mut other])
        .expect("t2->3");
    let tick_before = game.tick();
    assert_eq!(tick_before, 3);
    let stepped = game
        .step_with(&mut [&mut pauser, &mut other])
        .expect("debug pause step");
    assert_eq!(
        stepped.tick, tick_before,
        "DebugPause must stop the tick from advancing"
    );
    assert!(stepped.paused);
    assert!(game.is_paused());
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .pause()
            .is_some(),
        "DebugPause must reach the match and populate session.pause()"
    );
    // Repeated step while paused stays frozen, and resume_debug_pause lets it advance again.
    let frozen = game.step().expect("frozen step");
    assert_eq!(frozen.tick, tick_before);
    assert!(frozen.paused);
    game.resume_debug_pause();
    assert!(!game.is_paused());
    let resumed = game.step().expect("resumed step");
    assert_eq!(resumed.tick, tick_before + 1);
    assert!(!resumed.paused);
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .pause()
            .is_none()
    );

    // play_match stops cleanly with MatchOutcome::Stopped when a bot emits DebugPause.
    let mut pauser = Pauser {
        seat: [SlotId::of::<0>()],
        at_tick: 4,
        fired: false,
    };
    let mut other = Probe::single(1);
    let stopped = play_match(&match_spec(), &mut [&mut pauser, &mut other]).expect("stopped");
    assert_eq!(stopped.outcome, MatchOutcome::Stopped);
    assert_eq!(stopped.ticks, 4);
    assert_eq!(stopped.stats.duration.count(), stopped.ticks);
    assert_eq!(stopped.stats.slots.len(), 2);
    assert_eq!(stopped.stats.slots[0].slot, SlotId::of::<0>());
    assert_eq!(stopped.stats.slots[1].slot, SlotId::of::<1>());
    assert!(
        stopped
            .stats
            .slots
            .iter()
            .all(|slot| slot.current_net_worth > 0)
    );

    // play_match returns MatchOutcome::Won with stats when a side wins.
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
    let won = play_match(&win_spec, &mut [&mut loser, &mut winner]).expect("won");
    assert_eq!(won.outcome, MatchOutcome::Won(Team::Dire));
    assert_eq!(won.stats.duration.count(), won.ticks);
    assert_eq!(won.stats.slots.len(), 2);
    assert_eq!(won.stats.slots[0].deaths, 1);

    // A Workshop Lua script calling DebugPause() reaches the gym and stops play_match cleanly.
    use dotaoss_lua::{BotSeat, Keys, LuaTeam, ModuleBank, SCRIPT_LIMITS};
    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        b"local n = 0 function Think() n = n + 1 if n == 3 then DebugPause() end end",
    )
    .expect("insert");
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        SCRIPT_LIMITS,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua");
    lua.set_modules(bank).expect("workshop modules");
    lua.load_pack().expect("pack");
    let mut dire = Probe::single(1);
    let lua_stopped = play_match(&match_spec(), &mut [&mut lua, &mut dire]).expect("lua stop");
    assert_eq!(lua_stopped.outcome, MatchOutcome::Stopped);
    assert_eq!(lua_stopped.ticks, 3);
    assert_eq!(lua_stopped.stats.duration.count(), lua_stopped.ticks);
    assert_eq!(lua_stopped.stats.slots.len(), 2);
    assert!(
        lua_stopped
            .stats
            .slots
            .iter()
            .all(|slot| slot.current_net_worth > 0)
    );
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

    let mut game = Seated::<Player>::new(&match_spec()).expect("seated");
    let mut bot = BuyAndPause {
        seat: [SlotId::of::<0>()],
        at_tick: 3,
        fired: false,
    };
    let mut other = Probe::single(1);
    game.step_with(&mut [&mut bot, &mut other]).expect("t1->2");
    game.step_with(&mut [&mut bot, &mut other]).expect("t2->3");
    let stepped = game
        .step_with(&mut [&mut bot, &mut other])
        .expect("buy + pause step");
    assert!(stepped.paused);
    assert!(game.is_paused());

    let session = game.session(SlotId::of::<0>()).expect("s0");
    assert!(
        session.pending_orders().is_empty(),
        "paused turn order must not remain pending in client session"
    );
    let buy = IssuedOrder::hero(Order::Buy {
        item: ItemId::IRON_BRANCH,
    });
    assert!(
        session
            .refusals()
            .iter()
            .any(|r| r.reason == RejectReason::NotReady && r.order == buy),
        "paused turn order must record a NotReady refusal, got: {:?}",
        session.refusals()
    );

    // Resume and step six ticks: the refused buy did not land and pending stays empty.
    game.resume_debug_pause();
    for _ in 0..6 {
        game.step().expect("resumed step");
    }
    let session = game.session(SlotId::of::<0>()).expect("s0");
    assert!(session.pending_orders().is_empty());
    assert!(
        !session
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH),
        "refused buy must not execute after resume"
    );

    // A fresh buy after resuming succeeds cleanly.
    game.issue(SlotId::of::<0>(), buy).expect("retry buy");
    game.step().expect("buy step");
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .own_hero()
            .expect("hero")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH),
        "buy after resume must succeed"
    );
}

#[test]
fn lua_team_bot_trait_continues_past_skipped_tick_and_rejects_repeated_tick() {
    use dotaoss_bot_sdk::BotRng;
    use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam};

    let mut game = Seated::<Player>::new(&match_spec()).expect("seated");
    let seats = [SlotId::of::<0>()];
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua");
    let mut rng = BotRng::new(1);
    let mut commands = Commands::for_seats(&seats).expect("commands");

    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    let tick1 = s0.tick().expect("tick 1");
    Bot::think(
        &mut lua,
        Turn {
            tick: tick1,
            sessions: &[s0],
            rng: &mut rng,
        },
        &mut commands,
    )
    .expect("tick 1");

    // Advance two ticks without invoking lua (simulating a skipped tick).
    game.step().expect("step 1");
    game.step().expect("step 2");
    commands.clear();
    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    let tick3 = s0.tick().expect("tick 3");
    assert_eq!(tick3.index(), tick1.index() + 2);
    Bot::think(
        &mut lua,
        Turn {
            tick: tick3,
            sessions: &[s0],
            rng: &mut rng,
        },
        &mut commands,
    )
    .expect("LuaTeam Bot::think must accept a skipped tick");

    // Repeating tick 3 must still be refused.
    commands.clear();
    assert!(
        Bot::think(
            &mut lua,
            Turn {
                tick: tick3,
                sessions: &[s0],
                rng: &mut rng,
            },
            &mut commands,
        )
        .is_err(),
        "LuaTeam Bot::think must reject a repeated tick"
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
    let mut game = Seated::<Player>::new(&spec).expect("seated");

    // Start game, level hero to 15 so courier respawn exceeds DEFAULT_FORGET_AFTER_TICKS (480).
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
    game.step().expect("s1");

    let courier_id = game
        .session(SlotId::of::<0>())
        .expect("s0")
        .own_courier()
        .expect("courier")
        .id;
    let parts = dotaoss_core::purchase_parts(ItemId::POWER_TREADS, &[], None);
    assert_eq!(parts.len(), 3, "Power Treads has three parts");
    // Move two parts onto the courier via stash and keep the third on the hero.
    for (idx, &part) in parts.iter().enumerate() {
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::hero(Order::Buy { item: part }),
        )
        .expect("buy part");
        game.step().expect("step buy");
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
        game.step().expect("step stash");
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
        game.step().expect("step courier");
    }

    // Destroy the courier and advance past DEFAULT_FORGET_AFTER_TICKS (480) so entity tracking
    // drops the courier while PlayerView::courier_bag still holds its items.
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Destroy {
            target: Target::Unit(courier_id),
        }),
    )
    .expect("destroy courier");
    game.step().expect("step destroy");
    assert!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .own_courier()
            .is_none(),
        "courier must be dead"
    );
    for _ in 0..520 {
        game.step().expect("wait forget");
    }
    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    assert!(
        s0.entity(courier_id).is_none(),
        "courier track must have expired after DEFAULT_FORGET_AFTER_TICKS"
    );
    assert_eq!(
        s0.own_player()
            .and_then(|p| p.courier_bag())
            .map(|bag| bag.iter().flatten().count()),
        Some(2),
        "PlayerView::courier_bag must still hold the fallen courier's two parts"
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
    assert!(
        !staged && matches!(code, Purchase::Disallowed),
        "Plan::buy must agree with client and server when fallen courier holds remaining Treads parts (got code {}, staged={staged})",
        code as i16
    );
    // Confirm the server also refuses with NothingToBuy.
    game.issue(SlotId::of::<0>(), IssuedOrder::hero(buy_treads))
        .expect("issue treads");
    game.step().expect("step treads");
    assert_eq!(
        game.session(SlotId::of::<0>())
            .expect("s0")
            .refusals()
            .last()
            .map(|r| r.reason),
        Some(RejectReason::NothingToBuy)
    );

    // Part 2: Already holding Aghanim's Blessing at a secret shop -> Plan::buy must reject a
    // second one (matching client admission and server ItemRestricted).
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
    for _ in 0..3 {
        game.step().expect("step blessing");
    }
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
    assert!(
        !staged && matches!(code, Purchase::Disallowed),
        "Plan::buy must refuse a second Aghanim's Blessing (got code {}, staged={staged})",
        code as i16
    );
    game.issue(SlotId::of::<0>(), IssuedOrder::hero(buy_blessing))
        .expect("issue second blessing");
    game.step().expect("step second blessing");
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
    let mut game = Seated::<Player>::new(&spec).expect("seated");
    game.issue(SlotId::of::<0>(), IssuedOrder::cheat(Cheat::StartGame))
        .expect("start");
    game.step().expect("s1");

    // Put an Iron Branch in Radiant's stash by teleporting the hero out of base and buying one.
    let mid = Vec2::from_ints(9_216, 9_216);
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::cheat(Cheat::Teleport { at: mid }),
    )
    .expect("tp hero");
    game.step().expect("s2");
    game.issue(
        SlotId::of::<0>(),
        IssuedOrder::hero(Order::Buy {
            item: ItemId::IRON_BRANCH,
        }),
    )
    .expect("buy branch to stash");
    game.step().expect("s3");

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
        // Walk diagonally from Radiant fountain out of the home shop trigger (0..1800u along +x,+y).
        let delta = step_idx * 71; // ~100u per step along diagonal
        let target = fountain + Vec2::from_ints(delta, delta);
        game.issue(
            SlotId::of::<0>(),
            IssuedOrder::cheat_on(Some(courier_id), Cheat::Teleport { at: target }),
        )
        .expect("tp courier");
        game.step().expect("step tp");

        let s0 = game.session(SlotId::of::<0>()).expect("s0");
        let stash_slot = ItemSlot::of::<9>();
        let bag_slot = ItemSlot::of::<0>();
        // Swap whichever side currently holds the branch.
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
        game.step().expect("step swap");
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
