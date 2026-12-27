//! The gym end to end: real matches through the drivers, the workers and the type split.

mod support;

use std::sync::atomic::{AtomicBool, Ordering};

use dotaoss_gym::{
    Episode, Finished, Game, GameId, GymError, Lockstep, MAX_SEATS, MatchSpec, Privileged,
    SeatEpisode, SetupCheat, Tournament, WorkerConfig, Workers, paired_games,
};
use dotaoss_proto::{Cheat, GameSpan, ItemId, RejectReason, ServerMsg, Team, Tick, Ticks};
use dotaoss_replay::meta::{MetaRecord, stat};

use support::{config, digest, duel, random_orders, to_the_middle};

fn worker_config(threads: usize, queue: usize) -> WorkerConfig {
    WorkerConfig {
        threads,
        queue,
        cpus: None,
        name: "test".to_owned(),
    }
}

/// Everything a Lockstep run showed: every seat's digest after every step, and every game that
/// finished, by position.
type Trace = (Vec<u64>, Vec<(usize, GameId, u32, Option<Team>)>);

fn play(threads: usize, queue: usize, slots: usize, decisions: usize, seconds: u32) -> Trace {
    let config = config(seconds);
    std::thread::scope(|scope| {
        let workers =
            Workers::spawn(scope, worker_config(threads, queue), &config).expect("workers");
        let mut env: Lockstep<SeatEpisode<()>> =
            Lockstep::start(workers, (0..slots).collect(), &()).expect("the first games");
        let (mut digests, mut finished) = (Vec::new(), Vec::new());
        for _ in 0..decisions {
            let actions: Vec<_> = env
                .episodes()
                .iter()
                .map(|episode| random_orders(episode, episode.game()))
                .collect();
            env.step(actions, &(), |position, game: Finished<()>| {
                finished.push((position, game.game, game.tick, game.end.winner));
            })
            .expect("a step");
            for episode in env.episodes() {
                for seat in 0..episode.seat_count() {
                    digests.push(digest(episode.seat(seat)));
                }
            }
        }
        (digests, finished)
    })
}

#[test]
fn trajectories_do_not_depend_on_worker_count_or_queue_size() {
    // Games cut ten seconds after the horn: every slot finishes one and starts the next.
    let alone = play(1, 1, 5, 420, 10);
    let shared = play(4, 5, 5, 420, 10);
    assert!(
        alone.1.len() >= 5,
        "every slot finished a game: {:?}",
        alone.1
    );
    assert_eq!(alone, shared);
}

#[test]
fn a_cut_game_reports_its_end_and_its_slot_plays_the_next_game() {
    let config = config(5);
    let limit = support::after_horn(5);
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(1, 1), &config).expect("workers");
        let mut env: Lockstep<SeatEpisode<()>> =
            Lockstep::start(workers, vec![7], &()).expect("a game");
        let mut ended = None;
        while ended.is_none() {
            let actions: Vec<_> = env.episodes().iter().map(|e| to_the_middle(e)).collect();
            env.step(actions, &(), |_, game| ended = Some(game))
                .expect("a step");
        }
        let ended = ended.expect("a finished game");
        assert_eq!(ended.game, GameId { slot: 7, game: 0 });
        assert!(
            ended.end.limited && ended.end.winner.is_none(),
            "{:?}",
            ended.end
        );
        assert_eq!(ended.tick, limit);
        assert_eq!(
            ended.result, None,
            "a cut game tells no seat its statistics"
        );
        assert_eq!(env.episodes()[0].game(), GameId { slot: 7, game: 1 });
        assert!(
            env.episodes()[0].tick() < limit,
            "the next game starts afresh"
        );
    });
}

/// Every finished game of a tournament: its plan, ending and what each seat's client knew at
/// its end, in plan order.
type Played = Vec<(u64, u32, String, Vec<u64>)>;

fn play_tournament(config: &dotaoss_gym::EpisodeConfig<u64>, parallel: usize, act: bool) -> Played {
    let plans = paired_games(40, 2, 1)
        .expect("a plan")
        .map(|pairing| pairing.seed);
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(3, 4), config).expect("workers");
        let mut tournament: Tournament<SeatEpisode<u64>> =
            Tournament::new(workers, 0, plans, parallel).expect("started");
        let mut results = Vec::new();
        while !tournament.is_over() {
            let actions: Vec<_> = tournament
                .live()
                .iter()
                .map(|episode| match act {
                    true => random_orders(
                        episode,
                        GameId {
                            slot: 0,
                            game: *episode.plan(),
                        },
                    ),
                    false => [const { None }; MAX_SEATS],
                })
                .collect();
            tournament
                .step(actions, |episode, game| {
                    let seats = (0..episode.seat_count())
                        .map(|seat| digest(episode.seat(seat)))
                        .collect();
                    let end = format!("{:?} {:?}", game.end, game.result);
                    results.push((game.plan, game.tick, end, seats));
                    Ok(())
                })
                .expect("a round");
        }
        results.sort();
        results
    })
}

#[test]
fn a_tournament_gives_every_planned_game_the_same_result_at_any_batch_size() {
    let config = seeded(8);
    let one = play_tournament(&config, 1, true);
    assert_eq!(one.len(), 4);
    assert_eq!(one, play_tournament(&config, 3, true));
    // The comparison sees the games themselves: other orders give other final views.
    assert_ne!(one, play_tournament(&config, 3, false));
}

/// Configs of tournament games: the plan is the match seed.
fn seeded(seconds: u32) -> dotaoss_gym::EpisodeConfig<u64> {
    dotaoss_gym::EpisodeConfig {
        decision_ticks: 3,
        spec: Box::new(move |_, seed: &u64| duel(*seed, seconds)),
    }
}

/// A game in which nothing is simulated: it lasts `plan` steps, and panics on an action of 13.
struct Count {
    game: GameId,
    left: u64,
}

impl Episode for Count {
    type Shared = AtomicBool;
    type Plan = u64;
    type Action = u64;
    type Finished = (GameId, u64);
    type Error = GymError;

    fn start(_: &AtomicBool, game: GameId, plan: u64) -> Result<Self, GymError> {
        Ok(Self { game, left: plan })
    }

    fn step(&mut self, ran: &AtomicBool, action: u64) -> Result<Option<(GameId, u64)>, GymError> {
        ran.store(true, Ordering::Relaxed);
        assert_ne!(action, 13, "caller code fails");
        self.left -= 1;
        Ok((self.left == 0).then_some((self.game, action)))
    }

    fn game(&self) -> GameId {
        self.game
    }
}

#[test]
fn a_panicking_episode_fails_its_own_driver_and_no_other() {
    let ran = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(2, 2), &ran).expect("workers");
        let mut failing: Lockstep<Count> =
            Lockstep::start(workers.clone(), (0..4).collect(), &100).expect("started");
        let mut healthy: Lockstep<Count> =
            Lockstep::start(workers, (4..8).collect(), &100).expect("started");
        let failed = failing.step([1, 1, 13, 13], &100, |_, _| {});
        assert_eq!(failed, Err(GymError::Panicked { position: 2 }));
        assert_eq!(
            failing.step([1; 4], &100, |_, _| {}),
            Err(GymError::Poisoned)
        );
        for _ in 0..10 {
            healthy
                .step([1; 4], &100, |_, _| {})
                .expect("the other driver goes on");
        }
    });
    assert!(ran.load(Ordering::Relaxed));
}

#[test]
fn a_tournament_and_a_lockstep_sharing_one_slot_of_queue_both_finish() {
    let ran = AtomicBool::new(false);
    // Games of 1..=7 steps; each finished game reports its plan's length through its action.
    let plans: Vec<u64> = (0..60).map(|index| 1 + index % 7).collect();
    let alone = std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(1, 1), &ran).expect("workers");
        run_tournament(workers, &plans, 1)
    });
    let shared = std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(1, 1), &ran).expect("workers");
        let env_workers = workers.clone();
        let busy = scope.spawn(move || {
            let mut env: Lockstep<Count> =
                Lockstep::start(env_workers, (0..16).collect(), &3).expect("started");
            let mut games = 0;
            for _ in 0..300 {
                env.step([1; 16], &3, |_, _| games += 1).expect("a step");
            }
            games
        });
        let results = run_tournament(workers, &plans, 5);
        assert_eq!(busy.join().expect("the env thread"), 16 * 100);
        results
    });
    assert_eq!(alone, shared);
    assert_eq!(alone.len(), plans.len());
}

fn run_tournament(
    workers: Workers<'_, Count>,
    plans: &[u64],
    parallel: usize,
) -> Vec<(GameId, u64)> {
    let mut tournament =
        Tournament::new(workers, 3, plans.iter().copied(), parallel).expect("started");
    let mut results = Vec::new();
    while !tournament.is_over() {
        // Never 13: the action that fails.
        let actions: Vec<u64> = tournament
            .live()
            .iter()
            .map(|game| 100 + game.game().game)
            .collect();
        tournament
            .step(actions, |_, finished| {
                results.push(finished);
                Ok(())
            })
            .expect("a round");
    }
    results.sort();
    results
}

#[test]
fn setup_cheats_reach_the_seats_before_the_first_decision() {
    let mut spec = duel(5, 10);
    spec.setup = vec![
        SetupCheat {
            seat: 0,
            cheat: Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<5000>(),
            },
        },
        SetupCheat {
            seat: 1,
            cheat: Cheat::Item {
                item: ItemId::CLARITY,
            },
        },
    ];
    let config = dotaoss_gym::EpisodeConfig {
        decision_ticks: 3,
        spec: Box::new(move |_, _: &()| spec.clone()),
    };
    let env = SeatEpisode::<()>::start(&config, GameId { slot: 0, game: 0 }, ()).expect("a game");
    let plain =
        SeatEpisode::<()>::start(&seeded_plain(), GameId { slot: 0, game: 0 }, ()).expect("a game");
    let gold = |env: &SeatEpisode<()>, seat| env.seat(seat).own_player().and_then(|p| p.gold());
    assert_eq!(gold(&env, 0), gold(&plain, 0).map(|gold| gold + 5000));
    let carries_clarity = env.seat(1).own_hero().is_some_and(|hero| {
        hero.items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::CLARITY)
    });
    assert!(
        carries_clarity,
        "seat 1's client sees the item in its hero's bag"
    );
    assert!(
        env.seat(0).statics().metadata().cheats,
        "told it is a cheat lobby"
    );
}

fn seeded_plain() -> dotaoss_gym::EpisodeConfig<()> {
    dotaoss_gym::EpisodeConfig {
        decision_ticks: 3,
        spec: Box::new(|_, _: &()| duel(5, 10)),
    }
}

#[test]
fn a_rejected_setup_cheat_names_its_seat_and_reason() {
    let mut spec = duel(5, 10);
    spec.setup = vec![SetupCheat {
        seat: 1,
        cheat: Cheat::RemoveHero,
    }];
    let error = Game::<dotaoss_gym::Player>::new(&spec)
        .err()
        .expect("refused");
    assert_eq!(
        error,
        GymError::SetupRejected {
            seat: 1,
            index: 0,
            reason: RejectReason::BadCheat
        }
    );
    assert_eq!(
        error.to_string(),
        "setup cheat 0 of seat 1 was rejected: BadCheat"
    );
}

#[test]
fn recorded_metadata_agrees_with_the_scoreboard() {
    // Long enough for the fight in mid to decide the duel: the gold earned over the match is
    // recorded only by a match that ends, never by one cut at its tick limit.
    let mut spec: MatchSpec = duel(11, 600);
    spec.record_meta = true;
    let config = dotaoss_gym::EpisodeConfig {
        decision_ticks: 3,
        spec: Box::new(move |_, _: &()| spec.clone()),
    };
    let mut env = SeatEpisode::<(), Privileged>::start(&config, GameId { slot: 0, game: 0 }, ())
        .expect("a game");
    let finished = loop {
        let orders = to_the_middle(&env);
        if let Some(finished) = env.step(&config, orders).expect("a step") {
            break finished;
        }
    };
    assert!(
        finished.result.is_some(),
        "the duel is decided before its tick limit (ended at tick {})",
        finished.tick
    );
    let meta = finished.meta.expect("recorded");
    assert_eq!(
        meta.header.wire_fingerprint,
        dotaoss_core::BUILD_FINGERPRINT
    );
    assert_eq!(
        meta.records.first(),
        Some(&MetaRecord::RulesIdentity {
            identity: dotaoss_world::SIM_FINGERPRINT
        })
    );
    let scoreboard = env.truth().stats();
    for scored in &scoreboard.slots {
        let last = meta
            .records
            .iter()
            .rev()
            .find_map(|record| match record {
                MetaRecord::Sample { slot, stats, .. } if *slot == scored.slot.index() => {
                    Some(stats)
                }
                _ => None,
            })
            .expect("a final sample of every seat");
        let value = |id| last.iter().find(|(stat, _)| *stat == id).map(|(_, v)| *v);
        assert_eq!(value(stat::LAST_HITS), Some(i64::from(scored.last_hits)));
        assert_eq!(value(stat::DENIES), Some(i64::from(scored.denies)));
        assert_eq!(value(stat::KILLS), Some(i64::from(scored.kills)));
        assert_eq!(value(stat::DEATHS), Some(i64::from(scored.deaths)));
        assert_eq!(
            value(stat::NET_WORTH),
            Some(i64::from(scored.current_net_worth))
        );
        assert_eq!(value(stat::GOLD_EARNED), Some(i64::from(scored.net_worth)));
    }
    // The comparisons above are of something: a duel decided in mid scores last hits or kills
    // (7.42's heroes, at 20 health a point of strength, fight each other there before they farm).
    let scored: u32 = scoreboard
        .slots
        .iter()
        .map(|seat| u32::from(seat.last_hits) + u32::from(seat.kills))
        .sum();
    assert!(scored > 0, "a duel decided in mid scores something");
}

/// The recorder reads the whole map every tick: a player-access game must not keep one.
#[test]
fn a_player_game_refuses_to_record_the_whole_map() {
    let mut spec = duel(11, 10);
    spec.record_meta = true;
    assert_eq!(
        Game::<dotaoss_gym::Player>::new(&spec).err(),
        Some(GymError::Config(
            "record_meta reads the whole map: only a Game<Privileged> records"
        ))
    );
}

/// A player learns the final statistics only from `MatchOver`, as a client does; a game cut at
/// its tick limit tells none.
#[test]
fn a_cut_player_game_reports_no_result_and_no_metadata() {
    let config = config(1);
    let mut env =
        SeatEpisode::<()>::start(&config, GameId { slot: 0, game: 0 }, ()).expect("a game");
    let finished = loop {
        if let Some(finished) = env
            .step(&config, [const { None }; MAX_SEATS])
            .expect("a step")
        {
            break finished;
        }
    };
    assert!(finished.end.limited);
    assert_eq!(finished.result, None);
    assert!(finished.meta.is_none());
}

/// A creep can finish the first mid tower while both heroes are idle.
#[test]
fn a_lane_creep_killing_the_first_mid_tower_finishes_the_match_for_both_seats() {
    use dotaoss_core::rules;
    use dotaoss_proto::{EventKind, OutgoingOrder, Target, UnitKind, Vec2};

    for (defender_seat, defender, attacker, offset) in [
        (0usize, Team::Radiant, Team::Dire, 100),
        (1usize, Team::Dire, Team::Radiant, -100),
    ] {
        let mut spec = MatchSpec::solo_mid(support::picks(), 17, dotaoss_core::SOLO_MID_TICK_CAP);
        spec.cheats = true;
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let horn = game.truth().horn_tick();
        game.advance::<GymError>(&[None, None], horn, |_| Ok(()))
            .expect("reach the horn");

        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let towers = if defender == Team::Radiant {
            map.radiant_towers
        } else {
            map.dire_towers
        };
        let mid_t1_pos = towers
            .iter()
            .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 1)
            .expect("defending mid tier-1 tower in map def")
            .2;
        let full = game.truth().full_view();
        let tower_unit = full
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Tower && u.team == defender && u.pos == mid_t1_pos)
            .expect("the defending mid tier one");
        let tower = tower_unit.id;
        let pos = tower_unit.pos;
        let tower_handle = game
            .truth()
            .handle_of(defender_seat, tower)
            .expect("defender sees its own mid tower");
        let seen = Tick::new(game.tick());
        let setup_orders = [
            OutgoingOrder {
                seq: 1,
                order: dotaoss_proto::RecordedOrder::Cheat {
                    unit: None,
                    cheat: Box::new(Cheat::SetVitals {
                        target: Target::Unit(tower_handle),
                        vitals: dotaoss_proto::CheatVitals::Hp(dotaoss_proto::CheatHp::of::<1>()),
                    }),
                },
                seen,
                layout: None,
            },
            OutgoingOrder {
                seq: 2,
                order: dotaoss_proto::RecordedOrder::Cheat {
                    unit: None,
                    cheat: Box::new(Cheat::CreateCreeps {
                        enemy: true,
                        at: pos + Vec2::from_ints(offset, offset),
                    }),
                },
                seen,
                layout: None,
            },
        ];
        let before_creeps: Vec<_> = full
            .units
            .iter()
            .filter(|u| dotaoss_core::kind_def(u.kind).lane_creep && u.team == attacker)
            .map(|u| u.id)
            .collect();
        let batches: [&[OutgoingOrder]; 2] = if defender_seat == 0 {
            [&setup_orders, &[]]
        } else {
            [&[], &setup_orders]
        };
        game.step_batches(&batches).expect("stage tower and creep");
        let spawned_creeps: Vec<_> = game
            .truth()
            .full_view()
            .units
            .iter()
            .filter(|u| {
                dotaoss_core::kind_def(u.kind).lane_creep
                    && u.team == attacker
                    && !before_creeps.contains(&u.id)
            })
            .map(|u| u.id)
            .collect();
        assert!(!spawned_creeps.is_empty(), "spawned attacking lane creeps");

        let mut killer = None;
        let mut told = [None, None];
        game.advance_with_facts::<GymError>(
            &[&[], &[]],
            3 * rules::TICKS_PER_SECOND,
            |streams, _, events, _| {
                for event in events {
                    if let EventKind::Died {
                        unit,
                        killer: source,
                        ..
                    } = event.kind()
                        && unit == tower
                    {
                        killer = source;
                    }
                }
                for (seat, stream) in streams.into_iter().enumerate() {
                    for message in stream {
                        if let ServerMsg::MatchOver { winner, stats } = message {
                            told[seat] = Some((winner, stats));
                        }
                    }
                }
                Ok(())
            },
        )
        .expect("advance without hero orders");
        assert!(
            killer.is_some_and(|id| spawned_creeps.contains(&id)),
            "{defender:?} tower killer={killer:?}, spawned={spawned_creeps:?}"
        );
        let [Some((winner, stats)), Some((other_winner, other_stats))] = told else {
            panic!("every seat should receive the result");
        };
        assert_eq!(winner, attacker);
        assert_eq!(other_winner, winner);
        assert_eq!(other_stats, stats);
        assert_eq!(game.result(), Some((winner, &stats)));
        assert_eq!(stats.duration, Ticks::new(game.tick()));
    }
}

#[test]
fn a_privileged_fork_plays_the_same_future() {
    let (mut game, _) = Game::<Privileged>::new(&duel(3, 20)).expect("a game");
    let mut fork = game.clone();
    let hero = game.truth().hero_of(0);
    assert_eq!(hero, fork.truth().hero_of(0));
    let none = [None, None];
    for _ in 0..200 {
        let ours = game.step(&none).expect("a tick");
        let theirs = fork.step(&none).expect("a tick");
        assert_eq!(ours, theirs);
    }
    assert_eq!(
        format!("{:?}", game.truth().full_view()),
        format!("{:?}", fork.truth().full_view())
    );
}

#[test]
fn a_player_stream_holds_exactly_what_its_seat_is_told() {
    let (mut game, opening) = Game::<dotaoss_gym::Player>::new(&duel(3, 20)).expect("a game");
    assert!(matches!(opening[0][0], ServerMsg::MatchStart { .. }));
    let streams = game.step(&[None, None]).expect("a tick");
    let (ServerMsg::Tick(radiant), ServerMsg::Tick(dire)) = (&streams[0][0], &streams[1][0]) else {
        panic!("each tick opens with the seat's Tick record");
    };
    let (radiant, dire) = (&radiant.view, &dire.view);
    // Each side's view holds its own player's gold and not the enemy's.
    let gold = |view: &dotaoss_proto::WorldView, slot| {
        view.players
            .iter()
            .find(|p| p.slot.index() == slot)
            .and_then(|p| p.gold())
    };
    assert!(gold(radiant, 0).is_some() && gold(radiant, 1).is_none());
    assert!(gold(dire, 1).is_some() && gold(dire, 0).is_none());
}

#[test]
fn drivers_and_matches_refuse_what_is_out_of_bounds() {
    let ran = AtomicBool::new(false);
    std::thread::scope(|scope| {
        assert_eq!(
            Workers::<Count>::spawn(scope, worker_config(0, 1), &ran).err(),
            Some(GymError::Config("worker threads must be 1..=MAX_THREADS"))
        );
        let workers = Workers::spawn(scope, worker_config(1, 1), &ran).expect("workers");
        assert_eq!(
            Lockstep::<Count>::start(workers.clone(), vec![1, 1], &1).err(),
            Some(GymError::Config(
                "Lockstep slots must be distinct and below MAX_SLOTS"
            ))
        );
        let mut env: Lockstep<Count> = Lockstep::start(workers, vec![0, 1], &5).expect("started");
        assert_eq!(
            env.step([1], &5, |_, _| {}),
            Err(GymError::ActionCount {
                expected: 2,
                got: 1
            })
        );
    });
    let refused = |change: &dyn Fn(&mut MatchSpec)| {
        let mut spec = duel(1, 10);
        change(&mut spec);
        Game::<dotaoss_gym::Player>::new(&spec).err()
    };
    assert_eq!(
        refused(&|spec| spec.tick_limit = Some(0)),
        Some(GymError::Config("tick_limit must be 1..=MAX_TICK_LIMIT"))
    );
    assert_eq!(
        refused(&|spec| spec.picks.clear()),
        Some(GymError::Config("a match needs 1..=MAX_SEATS seats"))
    );
    let eleven = support::picks()
        .into_iter()
        .cycle()
        .take(11)
        .collect::<Vec<_>>();
    assert_eq!(
        refused(&|spec| spec.picks = eleven.clone()),
        Some(GymError::Config("a match needs 1..=MAX_SEATS seats"))
    );
    assert_eq!(
        refused(&|spec| spec.map = dotaoss_proto::MapId(u16::MAX)),
        Some(GymError::Config("the map is not one DotaOSS plays"))
    );
    assert_eq!(
        refused(&|spec| spec.death_limit_override = Some(0)),
        Some(GymError::Config(
            "death_limit_override must be 1..=MAX_DEATH_LIMIT_OVERRIDE"
        ))
    );
    assert_eq!(
        refused(&|spec| spec.death_limit_override = Some(dotaoss_gym::MAX_DEATH_LIMIT_OVERRIDE + 1)),
        Some(GymError::Config(
            "death_limit_override must be 1..=MAX_DEATH_LIMIT_OVERRIDE"
        ))
    );
    assert_eq!(
        refused(&|spec| spec.fixed_respawn_override = Some(0)),
        Some(GymError::Config(
            "fixed_respawn_override must be 1..=MAX_TICK_LIMIT"
        ))
    );
    assert_eq!(
        refused(&|spec| spec.fixed_respawn_override = Some(dotaoss_gym::MAX_TICK_LIMIT + 1)),
        Some(GymError::Config(
            "fixed_respawn_override must be 1..=MAX_TICK_LIMIT"
        ))
    );
    let err = refused(&|spec| spec.rules.death_limit = dotaoss_gym::MAX_DEATH_LIMIT_OVERRIDE + 1)
        .expect("out-of-range rules.death_limit must be refused");
    assert!(
        err.to_string()
            .contains(&(dotaoss_gym::MAX_DEATH_LIMIT_OVERRIDE + 1).to_string())
            && err
                .to_string()
                .contains(&dotaoss_gym::MAX_DEATH_LIMIT_OVERRIDE.to_string()),
        "{err}"
    );
    let err = refused(&|spec| spec.rules.fixed_respawn_ticks = Some(Ticks::ZERO))
        .expect("zero rules.fixed_respawn_ticks must be refused");
    assert!(
        err.to_string().contains("0")
            && err
                .to_string()
                .contains(&dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS.to_string()),
        "{err}"
    );
    let err = refused(&|spec| {
        spec.rules.fixed_respawn_ticks = Some(Ticks::new(dotaoss_gym::MAX_TICK_LIMIT + 1))
    })
    .expect("out-of-range rules.fixed_respawn_ticks must be refused");
    assert!(
        err.to_string()
            .contains(&(dotaoss_gym::MAX_TICK_LIMIT + 1).to_string()),
        "{err}"
    );
    let err = refused(&|spec| spec.rules.pregame_ticks = Ticks::new(u32::MAX))
        .expect("huge rules.pregame_ticks must be refused");
    assert!(
        err.to_string().contains(&u32::MAX.to_string())
            && err
                .to_string()
                .contains(&dotaoss_core::rules::MAX_PREGAME_TICKS.to_string()),
        "{err}"
    );
    let (mut game, _) = Game::<dotaoss_gym::Player>::new(&duel(1, 10)).expect("a game");
    assert_eq!(
        game.step(&[None]),
        Err(GymError::OrderCount {
            expected: 2,
            got: 1
        })
    );
}

#[test]
fn match_rule_overrides_apply_end_to_end() {
    use dotaoss_proto::{OutgoingOrder, SlotId};

    let mut spec = duel(7, 1000);
    spec.cheats = true;
    spec.death_limit_override = Some(4);
    spec.fixed_respawn_override = Some(150);
    let (mut game, opening) = Game::<Privileged>::new(&spec).expect("a game");
    let ServerMsg::MatchStart { info } = &opening[0][0] else {
        panic!("opening stream starts with MatchStart");
    };
    assert_eq!(info.rules.death_limit, 4);
    assert_eq!(info.rules.fixed_respawn_ticks, Some(Ticks::new(150)));

    let mut seq = 1u32;
    let mut strike_radiant = |game: &mut Game<Privileged>| {
        let suicide = OutgoingOrder {
            seq,
            order: dotaoss_proto::RecordedOrder::Cheat {
                unit: None,
                cheat: Box::new(Cheat::Suicide),
            },
            seen: Tick::new(game.tick()),
            layout: None,
        };
        seq += 1;
        game.step(&[Some(suicide), None]).expect("death tick");
    };

    for death in 1..=3 {
        strike_radiant(&mut game);
        assert!(
            !game.is_over(),
            "death {death} must not end a 4-death match"
        );
        let player = game
            .truth()
            .full_view()
            .player(SlotId::of::<0>())
            .expect("Radiant player")
            .clone();
        // Suicide executes before the tick's respawn countdown step, leaving 149 ticks after tick 1.
        assert_eq!(player.respawn_left, Ticks::new(149));
        let hero = game.truth().hero_of(0).expect("Radiant hero");
        game.advance::<GymError>(&[None, None], 148, |_| Ok(()))
            .expect("still respawning");
        assert!(game.truth().full_view().unit(hero).is_none());
        game.advance::<GymError>(&[None, None], 1, |_| Ok(()))
            .expect("respawn tick");
        assert!(game.truth().full_view().unit(hero).is_some());
    }

    strike_radiant(&mut game);
    assert!(game.is_over());
    assert_eq!(game.result().map(|(winner, _)| winner), Some(Team::Dire));
}

#[test]
fn a_tick_limit_with_no_tick_left_after_the_opening_and_setup_is_refused() {
    let refused = Some(GymError::Config(
        "tick_limit leaves no tick after the opening and setup",
    ));
    let mut spec = duel(1, 10);
    spec.tick_limit = Some(1);
    assert_eq!(Game::<dotaoss_gym::Player>::new(&spec).err(), refused);
    spec.tick_limit = Some(2);
    spec.setup = vec![SetupCheat {
        seat: 0,
        cheat: Cheat::Gold {
            amount: dotaoss_proto::CheatGold::of::<100>(),
        },
    }];
    assert_eq!(Game::<dotaoss_gym::Player>::new(&spec).err(), refused);
}

#[test]
fn the_tightest_accepted_limit_ends_as_a_cut_on_the_first_step() {
    for (limit, setup) in [
        (2, Vec::new()),
        (
            3,
            vec![Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<100>(),
            }],
        ),
    ] {
        let mut spec = duel(1, 10);
        spec.tick_limit = Some(limit);
        spec.setup = setup
            .into_iter()
            .map(|cheat| SetupCheat { seat: 0, cheat })
            .collect();
        let config = dotaoss_gym::EpisodeConfig {
            decision_ticks: 3,
            spec: Box::new(move |_, _: &()| spec.clone()),
        };
        let mut env =
            SeatEpisode::<()>::start(&config, GameId { slot: 0, game: 0 }, ()).expect("a game");
        let finished = env
            .step(&config, [const { None }; MAX_SEATS])
            .expect("a step")
            .expect("cut at once");
        assert!(finished.end.limited);
        assert_eq!(finished.tick, limit);
    }
}

#[test]
fn rosters_with_gaps_in_their_slot_ids_play_through_seat_episode() {
    use dotaoss_proto::{HeroId, Pick, SlotId};
    let pick = |slot, team| Pick {
        slot: SlotId::new(slot).expect("slot"),
        team,
        hero: HeroId::SHADOW_FIEND,
    };
    let rosters = [
        (
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::SoloMid,
            vec![pick(0, Team::Radiant), pick(5, Team::Dire)],
        ),
        (
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::Default,
            vec![
                pick(1, Team::Radiant),
                pick(2, Team::Radiant),
                pick(6, Team::Dire),
                pick(7, Team::Dire),
            ],
        ),
    ];
    for (map, preset, picks) in rosters {
        let slots: Vec<SlotId> = picks.iter().map(|pick| pick.slot).collect();
        let config = dotaoss_gym::EpisodeConfig {
            decision_ticks: 3,
            spec: Box::new(move |_, _: &()| {
                MatchSpec::with_preset(map, preset, picks.clone(), 9, 600)
            }),
        };
        let mut env =
            SeatEpisode::<()>::start(&config, GameId { slot: 0, game: 0 }, ()).expect("a game");
        for _ in 0..5 {
            assert!(
                env.step(&config, [const { None }; MAX_SEATS])
                    .expect("a step")
                    .is_none()
            );
        }
        for (seat, slot) in slots.iter().enumerate() {
            let session = env.seat(seat);
            assert_eq!(session.slot(), Some(*slot));
            assert!(
                session
                    .own_player()
                    .is_some_and(|player| player.gold().is_some())
            );
        }
    }
}

#[test]
fn a_restated_world_is_told_to_every_seat_as_a_fresh_snapshot() {
    let mut spec = duel(3, 20);
    spec.setup = vec![SetupCheat {
        seat: 0,
        cheat: Cheat::Gold {
            amount: dotaoss_proto::CheatGold::of::<3721>(),
        },
    }];
    let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
    let tick = game.tick();
    let expected_gold = game
        .truth()
        .full_view()
        .player(dotaoss_proto::SlotId::of::<0>())
        .and_then(|p| p.gold());
    let told = game.restate();
    let ServerMsg::Tick(record) = &told[0][0] else {
        panic!("a restated tick opens with the Tick record");
    };
    let view = &record.view;
    assert_eq!(view.tick, Tick::new(tick));
    let gold = view
        .players
        .iter()
        .find(|p| p.slot.index() == 0)
        .and_then(|p| p.gold());
    assert_eq!(gold, expected_gold);
    assert!(record.events.is_empty());
}

#[test]
fn a_spec_that_takes_cheats_accepts_one_mid_game_and_one_that_does_not_refuses_it() {
    for cheats in [false, true] {
        let mut spec = duel(5, 10);
        spec.cheats = cheats;
        let (mut game, opening) = Game::<dotaoss_gym::Player>::new(&spec).expect("a game");
        let told_cheats = opening[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::MatchStart { info } if info.cheats));
        assert_eq!(
            told_cheats, cheats,
            "the seats are told whether cheats are on"
        );
        let gift = dotaoss_proto::OutgoingOrder {
            seq: 1,
            order: dotaoss_proto::RecordedOrder::Cheat {
                unit: None,
                cheat: Box::new(Cheat::Gold {
                    amount: dotaoss_proto::CheatGold::of::<777>(),
                }),
            },
            seen: Tick::new(game.tick()),
            layout: None,
        };
        let told = game.step(&[Some(gift), None]).expect("a step");
        let refused = told[0].iter().find_map(|message| match message {
            ServerMsg::OrderRejected { reason, .. } => Some(*reason),
            _ => None,
        });
        let expected = (!cheats).then_some(RejectReason::NoCheats);
        assert_eq!(refused, expected, "cheats {cheats}");
    }
}

#[test]
fn training_maps_stop_at_their_exact_default_cutoff() {
    use dotaoss_proto::{RulePreset, ServerMsg};

    for (map, preset, minutes, expected) in [
        (dotaoss_core::DOTA_ID, RulePreset::SoloMid, 20, 36_900),
        (dotaoss_core::DOTA_ID, RulePreset::Default, 90, 164_700),
    ] {
        let mut spec = MatchSpec::training(map, preset, support::picks(), 17);
        let (game, _) = Game::<Privileged>::new(&spec).expect("training match");
        let horn = game.truth().horn_tick();
        assert_eq!(
            expected,
            horn + minutes * 60 * dotaoss_core::rules::TICKS_PER_SECOND
        );
        assert_eq!(game.tick_limit(), Some(expected));

        // Verify the exact tick_limit cutoff boundary without stepping tens of thousands of ticks.
        let cutoff = 4;
        spec.tick_limit = Some(cutoff);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("capped match");
        let before = game
            .advance::<GymError>(&[None, None], cutoff - 2, |_| Ok(()))
            .unwrap();
        assert!(!before.done());
        let end = game
            .advance::<GymError>(&[None, None], 3, |streams| {
                for stream in streams {
                    assert!(stream.iter().any(|message| matches!(
                        message,
                        ServerMsg::Tick(record) if record.tick == Tick::new(cutoff)
                    )));
                    assert!(
                        !stream
                            .iter()
                            .any(|message| matches!(message, ServerMsg::MatchOver { .. }))
                    );
                }
                Ok(())
            })
            .unwrap();
        assert!(end.limited);
        assert_eq!(end.ticks, 1);
        assert_eq!(end.winner, None);
        assert_eq!(game.tick(), cutoff);
        assert_eq!(
            game.step(&[None, None]).unwrap_err(),
            GymError::TickLimit {
                tick: cutoff,
                limit: cutoff
            }
        );
        assert_eq!(game.tick(), cutoff);
    }
}

#[test]
fn lockstep_pings_and_calls_are_canonical_team_only_and_throttled_per_slot() {
    use dotaoss_proto::{
        Audience, Body, CallObjective, HeroId, Line, MapId, Pick, Ping, PingAt, PingKind,
        SayRefusal, SlotId, Speaker, TeamCall, Vec2,
    };

    let mut picks = support::picks();
    picks.push(Pick {
        slot: SlotId::of::<4>(),
        team: Team::Radiant,
        hero: HeroId::LINA,
    });
    let spec = MatchSpec::new(MapId(0), picks, 17, None);
    let (mut game, _) = Game::<Privileged>::new(&spec).expect("a match");
    let call = Line {
        to: Audience::Team,
        body: Body::Call(TeamCall::Objective {
            kind: CallObjective::Roshan,
            lane: None,
        }),
    };
    let point = Vec2::from_ints(9012, 9127);
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Gather,
            at: PingAt::Spot(point),
        }),
    };
    let spot = Vec2::from_ints(8960, 9088);
    let quantized = Body::Ping(Ping {
        kind: PingKind::Gather,
        at: PingAt::Spot(spot),
    });
    let text = Line {
        to: Audience::Team,
        body: Body::Text("look".into()),
    };
    let mut fork = game.clone();
    let orders: [&[_]; 3] = [&[], &[], &[]];
    let given: [&[_]; 3] = [
        &[ping, call.clone(), call.clone(), call.clone(), text],
        &[],
        std::slice::from_ref(&call),
    ];
    let streams = game.step_with_lines(&orders, &given).unwrap();
    assert_eq!(streams, fork.step_with_lines(&orders, &given).unwrap());
    let heard = |stream: &[ServerMsg]| -> Vec<(Option<Tick>, Speaker, Body)> {
        stream
            .iter()
            .filter_map(|message| match message {
                ServerMsg::Heard(heard) => {
                    Some((heard.tick, heard.from.clone(), heard.line.body.clone()))
                }
                _ => None,
            })
            .collect()
    };
    let own = (Some(Tick::new(1)), Speaker::Seat(SlotId::of::<0>()));
    assert_eq!(
        heard(&streams[0]),
        [
            (own.0, own.1.clone(), quantized),
            (own.0, own.1.clone(), call.body.clone()),
            (own.0, own.1, call.body.clone()),
            (
                Some(Tick::new(1)),
                Speaker::Seat(SlotId::of::<4>()),
                call.body.clone()
            ),
        ],
    );
    assert_eq!(heard(&streams[2]), heard(&streams[0]));
    assert!(heard(&streams[1]).is_empty());
    assert!(streams[0].contains(&ServerMsg::SayRefused {
        reason: SayRefusal::TooFast {
            retry_in: GameSpan::from_millis(2500),
        },
    }));
    assert!(streams[0].contains(&ServerMsg::SayRefused {
        reason: SayRefusal::NotAllowed
    }));
    assert!(
        !streams[2]
            .iter()
            .any(|message| matches!(message, ServerMsg::SayRefused { .. }))
    );

    let again = [std::slice::from_ref(&call), &[], &[]];
    let step_to_75 = 75u32.checked_sub(game.tick()).expect("before tick 75");
    game.advance::<GymError>(&[None, None, None], step_to_75, |_| Ok(()))
        .unwrap();
    let muted = game.step_with_lines(&orders, &again).unwrap();
    assert!(heard(&muted[0]).is_empty());
    assert!(muted[0].contains(&ServerMsg::SayRefused {
        reason: SayRefusal::TooFast {
            retry_in: GameSpan::from_millis(34),
        },
    }));
    let refilled = game.step_with_lines(&orders, &again).unwrap();
    assert_eq!(
        heard(&refilled[2]),
        [(
            Some(Tick::new(76)),
            Speaker::Seat(SlotId::of::<0>()),
            call.body
        )]
    );
}

#[test]
fn seat_episode_folds_only_each_seats_delivered_tactical_lines() {
    use dotaoss_gym::SeatActions;
    use dotaoss_proto::{Audience, Body, Line, ResourceCall, TeamCall};

    struct Action(Line);
    impl SeatActions for Action {
        const PER_SEAT: usize = 1;

        fn seat(&self, _: usize) -> &[Option<dotaoss_client_sdk::IssuedOrder>] {
            &[]
        }

        fn lines(&self, seat: usize) -> &[Line] {
            if seat == 0 {
                std::slice::from_ref(&self.0)
            } else {
                &[]
            }
        }
    }

    let cfg = config(10);
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, Action>::start(
        &cfg,
        GameId { slot: 0, game: 0 },
        (),
    )
    .unwrap();
    let line = Line {
        to: Audience::Team,
        body: Body::Call(TeamCall::TeamResource {
            kind: ResourceCall::Glyph,
        }),
    };
    assert!(env.step(&cfg, Action(line.clone())).unwrap().is_none());
    let heard: Vec<_> = env
        .seat(0)
        .recent_team_lines()
        .map(|heard| &heard.line)
        .collect();
    assert_eq!(heard, [&line]);
    assert_eq!(env.seat(1).recent_team_lines().count(), 0);
}

#[test]
fn begin_with_applies_setup_cheats_and_leaves_match_cheat_free() {
    use std::sync::Arc;

    use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
    use dotaoss_proto::{CheatGameTime, CheatGold, OutgoingOrder, RecordedOrder, SlotId};

    let spec = duel(5, 10);
    assert!(!spec.cheats);
    let setup = [
        Cheat::Gold {
            amount: CheatGold::of::<1500>(),
        },
        Cheat::Levels { count: 4 },
        Cheat::Item {
            item: ItemId::CIRCLET,
        },
        Cheat::SetGameTime {
            seconds: CheatGameTime::of::<600>(),
        },
    ];
    let (mut game, opening) = Game::<Privileged>::begin_with(&spec, &setup).expect("begin_with");
    let info = match opening[0].first() {
        Some(ServerMsg::MatchStart { info }) => info.clone(),
        other => panic!("expected MatchStart, got {other:?}"),
    };
    assert!(!info.cheats, "MatchStart remains cheat-free");

    let truth = game.truth();
    assert!(
        truth.full_view().cheats.is_none(),
        "full view exposes no cheat switches on a cheat-free match"
    );
    let player0 = truth
        .full_view()
        .player(SlotId::of::<0>())
        .cloned()
        .expect("seat 0");
    assert_eq!(player0.level, 5, "level 1 + 4 setup levels");
    assert!(
        player0.gold().unwrap_or(0) >= 2000,
        "starting gold plus 1500 setup gold"
    );
    assert!(
        truth.clock() >= truth.horn_tick() + 600 * dotaoss_core::rules::TICKS_PER_SECOND,
        "game clock shifted to 10:00"
    );

    // Every seat's opening stream folds cleanly into a real ClientSession.
    let statics = MatchStatic::new(&info).expect("match static");
    for (seat, stream) in opening.into_iter().enumerate() {
        let slot = info.picks[seat].slot;
        let mut session =
            ClientSession::seat(Arc::clone(&statics), slot, None, SessionOptions::default())
                .expect("seat session");
        for message in stream.into_iter().skip(1) {
            session
                .ingest(message, &mut ())
                .expect("valid opening message");
        }
        assert!(session.current().is_some());
    }

    // Subsequent cheats are rejected because the match itself is cheat-free.
    let later_cheat = OutgoingOrder {
        seq: 1,
        order: RecordedOrder::Cheat {
            unit: None,
            cheat: Box::new(Cheat::Gold {
                amount: CheatGold::of::<100>(),
            }),
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    let told = game.step(&[Some(later_cheat), None]).expect("step");
    let refused = told[0].iter().find_map(|message| match message {
        ServerMsg::OrderRejected { reason, .. } => Some(*reason),
        _ => None,
    });
    assert_eq!(refused, Some(RejectReason::NoCheats));

    // Empty setup matches plain Game::new.
    let (plain, plain_open) = Game::<Privileged>::new(&spec).expect("plain");
    let (empty, empty_open) = Game::<Privileged>::begin_with(&spec, &[]).expect("empty");
    assert_eq!(plain.truth().hash(), empty.truth().hash());
    assert_eq!(plain_open, empty_open);

    // Over-limit setup is refused cleanly.
    let too_many = vec![
        Cheat::Gold {
            amount: CheatGold::of::<1>(),
        };
        dotaoss_gym::MAX_SETUP_CHEATS + 1
    ];
    assert!(matches!(
        Game::<Privileged>::begin_with(&spec, &too_many),
        Err(GymError::Config(_))
    ));

    // Invalid setup cheat is rejected with SetupRejected and leaves no cheat flag behind.
    let bad = [Cheat::Destroy {
        target: dotaoss_proto::Target::Unit(dotaoss_proto::EntityId::new(u32::MAX, 1)),
    }];
    assert!(matches!(
        Game::<Privileged>::begin_with(&spec, &bad),
        Err(GymError::SetupRejected {
            seat: 0,
            index: 0,
            ..
        })
    ));
}

#[test]
fn truth_queries_cover_net_worth_borrowed_health_companion_vision_reach_and_snapshot() {
    use dotaoss_gym::{HeroVisionAudit, PrivilegedSnapshot};
    use dotaoss_proto::{
        AbilitySlot, CheatGold, Fixed, HeroId, ItemSlot, NavTarget, Order, OutgoingOrder, Pick,
        PutTarget, QueueMode, RecordedOrder, SlotId, Target, Vec2,
    };

    // 1. Owned net worth (owner, not carrier), reach, walk_state, shows, unit_pos, unit_alive,
    //    privileged_cheat, grant_earned_gold, and snapshot buffer reuse.
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::LONE_DRUID,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::SVEN,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 41, 2000);
    let (mut game, _) = Game::<Privileged>::begin_with(
        &spec,
        &[
            Cheat::Gold {
                amount: CheatGold::of::<2000>(),
            },
            Cheat::Item {
                item: ItemId::ARMLET,
            },
            Cheat::Item {
                item: ItemId::CIRCLET,
            },
        ],
    )
    .expect("begin_with");

    let truth = game.truth();
    let druid = truth.hero_of(0).expect("druid hero");
    let ally = truth.hero_of(1).expect("ally hero");
    let foe = truth.hero_of(2).expect("enemy hero");
    assert_eq!(truth.seat_slot(0), Some(SlotId::of::<0>()));
    assert_eq!(truth.seat_slot(99), None);
    assert_eq!(truth.seat_kda(0), Some((0, 0, 0)));
    assert_eq!(truth.seat_kda(99), None);
    assert!(truth.unit_alive(druid));
    assert!(truth.hero_at_shop(0));
    assert!(truth.shows(Team::Radiant, druid));
    assert!(!truth.shows(Team::Dire, druid));
    assert_eq!(truth.owned_net_worth(99), 0);
    assert_eq!(truth.borrowed_health(druid), 0);
    assert_eq!(
        truth.borrowed_health(dotaoss_proto::EntityId::new(u32::MAX, 1)),
        0
    );
    assert_eq!(truth.companion(0), None);
    assert_eq!(truth.companion(1), None);

    // Reach: 0 to self, symmetric, non-zero between heroes at different positions, None for unknown.
    assert_eq!(truth.reach(druid, druid), Some(Fixed::ZERO));
    let r_df = truth.reach(druid, foe).expect("reach druid->foe");
    let r_fd = truth.reach(foe, druid).expect("reach foe->druid");
    assert_eq!(r_df, r_fd);
    assert!(r_df > Fixed::from_int(1000));
    assert_eq!(
        truth.reach(druid, dotaoss_proto::EntityId::new(u32::MAX, 1)),
        None
    );

    // Hand seat 0's Circlet (slot 1) to ally seat 1: owned_net_worth stays on seat 0!
    let nw0_before = truth.owned_net_worth(0);
    let nw1_before = truth.owned_net_worth(1);
    let ally_handle = truth.handle_of(0, ally).expect("ally handle");
    let give_circlet = OutgoingOrder {
        seq: 1,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Put {
                slot: ItemSlot::new(1).expect("slot 1"),
                target: PutTarget::Unit(ally_handle),
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.advance::<GymError>(&[Some(give_circlet), None, None], 20, |_| Ok(()))
        .expect("walk and give");
    assert_eq!(game.truth().owned_net_worth(0), nw0_before);
    assert_eq!(game.truth().owned_net_worth(1), nw1_before);

    // Toggle Armlet (slot 0) on and advance through its ramp: borrowed_health rises and drops on off.
    let toggle_on = OutgoingOrder {
        seq: 2,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Use {
                slot: ItemSlot::new(0).expect("slot 0"),
                target: Target::None,
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.advance::<GymError>(&[Some(toggle_on), None, None], 20, |_| Ok(()))
        .expect("armlet ramp");
    let borrowed_on = game.truth().borrowed_health(druid);
    assert!(
        borrowed_on > 400,
        "Armlet ramp borrows >400 HP, got {borrowed_on}"
    );
    assert!(game.truth().borrowed_max_health(druid) >= borrowed_on);
    let toggle_off = OutgoingOrder {
        seq: 3,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Use {
                slot: ItemSlot::new(0).expect("slot 0"),
                target: Target::None,
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.step(&[Some(toggle_off), None, None])
        .expect("armlet off");
    assert_eq!(game.truth().borrowed_health(druid), 0);

    // Lone Druid casts Summon Spirit Bear: Truth::companion finds the summoned bear.
    let bear_slot = game
        .truth()
        .full_view()
        .unit(druid)
        .expect("druid unit")
        .abilities
        .iter()
        .position(|ab| ab.id == dotaoss_proto::AbilityId::SPIRIT_BEAR)
        .expect("Lone Druid has Summon Spirit Bear on bar") as u8;
    let cast_bear = OutgoingOrder {
        seq: 5,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot::new(bear_slot).expect("bear slot"),
                target: Target::None,
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.advance::<GymError>(&[Some(cast_bear), None, None], 60, |_| Ok(()))
        .expect("summon bear");
    let bear = game
        .truth()
        .companion(0)
        .expect("Lone Druid has a living Spirit Bear companion");
    assert!(game.truth().unit_alive(bear));
    assert!(game.truth().full_view().unit(bear).is_some());
    assert_eq!(game.truth().companion(1), None);

    // Vision audit (per-slot and all-seats) reuses buffer and reports exact hero_id().
    let mut audit_one: Vec<HeroVisionAudit> = Vec::new();
    game.truth().vision_audit(SlotId::of::<0>(), &mut audit_one);
    assert_eq!(audit_one.len(), 1);
    assert_eq!(audit_one[0].seat, SlotId::of::<0>());
    assert_eq!(audit_one[0].hero_id(), druid);
    assert!(!audit_one[0].seen_by_enemy);
    game.truth().vision_audit(SlotId::of::<9>(), &mut audit_one);
    assert!(audit_one.is_empty());

    let mut audits_all: Vec<HeroVisionAudit> = Vec::new();
    game.truth().vision_audits(&mut audits_all);
    assert_eq!(audits_all.len(), 3);

    // Walk state detects an ongoing walk order.
    let move_far = OutgoingOrder {
        seq: 6,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Move {
                target: NavTarget::Pos(Vec2::from_ints(9_216, 9_216)),
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.step(&[Some(move_far), None, None]).expect("move");
    assert!(game.truth().walk_state(0).unfinished);

    // Mid-match privileged cheat + earned gold grant leave match cheat-free.
    let mut snap = PrivilegedSnapshot::default();
    game.truth().privileged_snapshot_into(&mut snap);
    let earned_before = snap.seats[0].earned_gold;
    let gold_before = snap.seats[0].gold;
    assert!(game.apply_privileged_cheat(
        0,
        Cheat::Gold {
            amount: CheatGold::of::<100>(),
        }
    ));
    game.truth().privileged_snapshot_into(&mut snap);
    assert_eq!(snap.seats[0].gold, gold_before + 100);
    assert_eq!(
        snap.seats[0].earned_gold, earned_before,
        "unearned bonus gold does not inflate earned_gold"
    );
    assert!(game.grant_earned_gold(0, CheatGold::of::<250>()));
    game.truth().privileged_snapshot_into(&mut snap);
    assert_eq!(snap.seats[0].gold, gold_before + 350);
    assert_eq!(snap.seats[0].earned_gold, earned_before + 250);
    assert_eq!(
        snap.seats[0].owned_net_worth,
        game.truth().owned_net_worth(0)
    );
    assert!(game.truth().full_view().cheats.is_none());

    // Normal public export of check_spawn_modifier without unstable.
    let spawn_mod = dotaoss_world::SpawnModifier {
        select: dotaoss_world::SpawnSelector {
            team: None,
            targets: vec![dotaoss_world::SpawnTarget::Category(
                dotaoss_world::SpawnCategory::Hero,
            )],
        },
        spec: dotaoss_proto::ModifierSpec::NOMINAL,
        duration: dotaoss_world::ModifierDuration::MatchLong,
    };
    assert!(dotaoss_world::check_spawn_modifier(&spawn_mod).is_ok());
}

#[test]
fn begin_with_rejects_persistent_switches_and_records_structure_meta_contiguously() {
    use dotaoss_proto::{Cheat, HeroId, Pick, RejectReason, SlotId, Target, UnitKind};

    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SVEN,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let mut spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 73, 500);
    spec.record_meta = true;

    // Persistent cheat toggles are refused on cheat-free begin_with so AllVision / Wtf never leak.
    for switch in [
        Cheat::Wtf { on: true },
        Cheat::AllVision { on: true },
        Cheat::CreepSpawning { on: false },
        Cheat::Invulnerable { on: true },
    ] {
        assert!(matches!(
            Game::<Privileged>::begin_with(&spec, &[switch]),
            Err(GymError::SetupRejected {
                seat: 0,
                index: 0,
                reason: RejectReason::NoCheats,
            })
        ));
    }

    // Discover an authoritative Dire tower EntityId from a plain match of the same spec.
    let (probe, _) = Game::<Privileged>::new(&spec).expect("probe match");
    let dire_tower = probe
        .truth()
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .expect("dire tower")
        .id;

    // Destroy the tower via begin_with on a recorded match and confirm MetaRecord::Structure
    // is emitted on the setup tick (tick 2), matching MatchSpec::setup recording semantics.
    let (mut game, _) = Game::<Privileged>::begin_with(
        &spec,
        &[Cheat::Destroy {
            target: Target::Unit(dire_tower),
        }],
    )
    .expect("begin_with destroy tower");
    assert_eq!(game.tick(), 2);
    assert!(!game.truth().unit_alive(dire_tower));
    assert!(game.truth().full_view().cheats.is_none());
    game.step(&[None, None]).expect("tick 3");
    let meta = game.finish().expect("finish").expect("meta recorded");
    assert!(
        meta.records.iter().any(|rec| matches!(
            rec,
            MetaRecord::Structure {
                tick: 2,
                team: 1,
                ..
            }
        )),
        "begin_with + record_meta must record Structure on setup tick 2: {:?}",
        meta.records
    );
}

#[test]
fn truth_owned_net_worth_matches_alchemist_gifted_scepter_and_clockwerk_eaten_chainmail() {
    use dotaoss_gym::PrivilegedSnapshot;
    use dotaoss_proto::{
        Cheat, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, Pick, QueueMode, RecordedOrder,
        SlotId, Target,
    };

    // 1. Alchemist gifts Aghanim's Scepter to ally starting with 600g: canonical worth is
    //    600 + 4200 = 4800 (discounted from 5800 blessing cost by the 1600 recipe).
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::ALCHEMIST,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::SVEN,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 81, 500);
    let (mut game, _) = Game::<Privileged>::begin_with(
        &spec,
        &[Cheat::Item {
            item: dotaoss_core::SCEPTER_ITEM,
        }],
    )
    .expect("alchemist begin_with");
    let ally = game.truth().hero_of(1).expect("ally hero");
    let ally_handle = game.truth().handle_of(0, ally).expect("ally handle");
    let gift_scepter = OutgoingOrder {
        seq: 1,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Use {
                slot: ItemSlot::new(0).expect("slot 0"),
                target: Target::Unit(ally_handle),
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.advance::<GymError>(&[Some(gift_scepter), None, None], 20, |_| Ok(()))
        .expect("gift scepter");
    let mut snap = PrivilegedSnapshot::default();
    game.truth().privileged_snapshot_into(&mut snap);
    assert!(
        snap.seats[1].upgrades.scepter_blessing,
        "ally received Alchemist Scepter blessing"
    );
    assert_eq!(game.truth().owned_net_worth(1), 4800);
    assert_eq!(snap.seats[1].owned_net_worth, 4800);

    // 2. Clockwerk starts with 600g and eats a Chainmail (500g): canonical worth is 1100.
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::RATTLETRAP,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 82, 500);
    let (mut game, _) = Game::<Privileged>::begin_with(
        &spec,
        &[Cheat::Item {
            item: ItemId::CHAINMAIL,
        }],
    )
    .expect("clockwerk begin_with");
    let clock = game.truth().hero_of(0).expect("clockwerk hero");
    let clock_handle = game.truth().handle_of(0, clock).expect("clock handle");
    let eat_chainmail = OutgoingOrder {
        seq: 1,
        order: RecordedOrder::Unit {
            unit: None,
            order: Order::Use {
                slot: ItemSlot::new(0).expect("slot 0"),
                target: Target::Unit(clock_handle),
            },
            queue: QueueMode::Now,
        },
        seen: Tick::new(game.tick()),
        layout: None,
    };
    game.advance::<GymError>(&[Some(eat_chainmail), None], 5, |_| Ok(()))
        .expect("eat chainmail");
    game.truth().privileged_snapshot_into(&mut snap);
    assert!(
        snap.seats[0].bag_items[0].is_none(),
        "Chainmail was consumed from inventory"
    );
    assert_eq!(game.truth().owned_net_worth(0), 1100);
    assert_eq!(snap.seats[0].owned_net_worth, 1100);
}
