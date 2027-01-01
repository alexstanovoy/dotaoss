use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{Bot, BotError, Commands, Turn};
use dotaoss_gym::{GymError, MatchSpec, Player, Privileged, Seated, play_match};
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
    assert_eq!(
        play_match(&match_spec(), &mut [&mut left, &mut right]).unwrap_err(),
        GymError::TickLimit {
            tick: 12,
            limit: 12
        }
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
                    let pick = info.picks[seat].clone();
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
