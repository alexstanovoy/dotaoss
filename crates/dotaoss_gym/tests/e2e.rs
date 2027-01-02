//! The gym end to end: real matches through `Envs`, `Match`, `Game`, `CriticView`, and the drivers.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dotaoss_bot_sdk::Commands;
use dotaoss_gym::{
    Access, End, Envs, Episode, Game, GameId, GymError, LocalMessage, Lockstep, Match, MatchSpec,
    Player, Privileged, SetupCheat, Start, Tournament, WorkerConfig, Workers, paired_games,
};
use dotaoss_proto::{
    Cheat, CheatGameTime, CheatGold, EntityId, EventKind, Fixed, GameSpan, HeroId, ItemId,
    ItemSlot, Line, MapId, NavTarget, Order, OutgoingOrder, Pick, PutTarget, RecordedOrder,
    RejectReason, RulePreset, ServerMsg, SlotId, Target, Team, Tick, Ticks, UnitKind, Vec2,
};
use dotaoss_replay::meta::{MetaRecord, stat};

use support::{MATCH_DOMAIN, RUN_SEED, digest, duel, random_orders, to_the_middle};

fn worker_config(threads: usize, queue: usize) -> WorkerConfig {
    WorkerConfig {
        threads,
        queue,
        cpus: None,
        name: "test".to_owned(),
    }
}

fn step_one<A: Access>(
    game: &mut Game<A>,
    orders: &[&[OutgoingOrder]],
    lines: &[&[Line]],
) -> Result<Vec<Vec<ServerMsg>>, GymError> {
    let mut out = Vec::new();
    game.advance::<GymError>(orders, lines, 1, |streams| {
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

/// Everything an `Envs` run showed: every seat's digest after every step, and every game that
/// finished.
type Trace = (Vec<u64>, Vec<(GameId, u32, End, u64)>);

fn play_envs(threads: usize, queue: usize, slots: usize, decisions: usize, seconds: u32) -> Trace {
    let mut envs = Envs::<Player>::with_decision_ticks(
        worker_config(threads, queue),
        slots,
        3,
        move |game: GameId| {
            duel(
                game.seed(RUN_SEED, MATCH_DOMAIN)
                    .expect("a slot below MAX_SLOTS"),
                seconds,
            )
        },
    )
    .expect("envs");
    let (mut digests, mut finished) = (Vec::new(), Vec::new());
    for _ in 0..decisions {
        let actions: Vec<Commands> = envs
            .games()
            .iter()
            .zip(envs.game_ids())
            .map(|(game, &id)| random_orders(game, id))
            .collect();
        for (id, report) in envs.step(&actions).expect("a step") {
            finished.push((id, report.ticks, report.end, report.digest));
        }
        for game in envs.games() {
            for slot in [SlotId::of::<0>(), SlotId::of::<1>()] {
                digests.push(digest(game.session(slot).expect("session")));
            }
        }
    }
    (digests, finished)
}

#[test]
fn trajectories_do_not_depend_on_worker_count_or_queue_size() {
    let alone = play_envs(1, 1, 5, 420, 10);
    let shared = play_envs(4, 5, 5, 420, 10);
    assert!(
        alone.1.len() >= 5,
        "every slot finished a game: {:?}",
        alone.1
    );
    assert_eq!(alone, shared);
}

#[test]
fn a_cut_game_reports_its_end_and_its_slot_plays_the_next_game() {
    let limit = support::after_horn(5);
    let mut envs =
        Envs::<Player>::with_decision_ticks(worker_config(1, 1), 1, 3, move |game: GameId| {
            duel(
                game.seed(RUN_SEED, MATCH_DOMAIN)
                    .expect("a slot below MAX_SLOTS"),
                5,
            )
        })
        .expect("envs");
    let (ended_id, report) = loop {
        let actions: Vec<Commands> = envs.games().iter().map(to_the_middle).collect();
        let done = envs.step(&actions).expect("a step");
        if let Some(first) = done.into_iter().next() {
            break first;
        }
    };
    assert_eq!(ended_id, GameId { slot: 0, game: 0 });
    assert_eq!(report.end, End::Cut);
    assert_eq!(report.ticks, limit);
    assert_eq!(report.stats.slots.len(), 2);
    assert_eq!(envs.game_ids()[0], GameId { slot: 0, game: 1 });
    assert!(
        envs.games()[0].tick() < limit,
        "the next game starts afresh"
    );
}

/// Custom episode wrapping `Match<Player>` to test `Tournament` batch-size invariance.
struct MatchEpisode {
    id: GameId,
    seed: u64,
    game: Match<Player>,
}

impl Episode for MatchEpisode {
    type Shared = u32;
    type Plan = u64;
    type Action = Commands;
    type Finished = (u64, u32, End, u64);
    type Error = GymError;

    fn start(&seconds: &u32, id: GameId, seed: u64) -> Result<Self, GymError> {
        Ok(Self {
            id,
            seed,
            game: Match::start(&duel(seed, seconds), Start::Fresh)?,
        })
    }

    fn step(
        &mut self,
        _: &u32,
        orders: Commands,
    ) -> Result<Option<(u64, u32, End, u64)>, GymError> {
        self.game.give(&orders)?;
        let prog = self.game.advance(3)?;
        if !prog.done() {
            return Ok(None);
        }
        let report = self.game.report().expect("done match has report");
        Ok(Some((self.seed, report.ticks, report.end, report.digest)))
    }

    fn game(&self) -> GameId {
        self.id
    }
}

type Played = Vec<(u64, u32, End, u64, Vec<u64>)>;

fn play_tournament(seconds: u32, parallel: usize, act: bool) -> Played {
    let plans = paired_games(40, 2, 1)
        .expect("a plan")
        .map(|pairing| pairing.seed);
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, worker_config(3, 4), &seconds).expect("workers");
        let mut tournament: Tournament<MatchEpisode> =
            Tournament::new(workers, 0, plans, parallel).expect("started");
        let mut results = Vec::new();
        while !tournament.is_over() {
            let actions: Vec<Commands> = tournament
                .live()
                .iter()
                .map(|ep| {
                    if act {
                        random_orders(
                            &ep.game,
                            GameId {
                                slot: 0,
                                game: ep.seed,
                            },
                        )
                    } else {
                        Commands::empty()
                    }
                })
                .collect();
            tournament
                .step(actions, |ep, (seed, ticks, end, rep_digest)| {
                    let seats = [SlotId::of::<0>(), SlotId::of::<1>()]
                        .into_iter()
                        .map(|slot| digest(ep.game.session(slot).expect("session")))
                        .collect();
                    results.push((seed, ticks, end, rep_digest, seats));
                    Ok(())
                })
                .expect("a round");
        }
        results.sort_by_key(|(seed, ticks, _, rep_digest, _)| (*seed, *ticks, *rep_digest));
        results
    })
}

#[test]
fn a_tournament_gives_every_planned_game_the_same_result_at_any_batch_size() {
    let one = play_tournament(8, 1, true);
    assert_eq!(one.len(), 4);
    assert_eq!(one, play_tournament(8, 3, true));
    assert_ne!(one, play_tournament(8, 3, false));
}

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
                amount: CheatGold::of::<5000>(),
            },
        },
        SetupCheat {
            seat: 1,
            cheat: Cheat::Item {
                item: ItemId::CLARITY,
            },
        },
    ];
    let game = Match::<Player>::start(&spec, Start::Fresh).expect("a match");
    let plain = Match::<Player>::start(&duel(5, 10), Start::Fresh).expect("plain match");
    let gold = |m: &Match<Player>, slot| {
        m.session(slot)
            .expect("session")
            .own_player()
            .and_then(|p| p.gold())
    };
    assert_eq!(
        gold(&game, SlotId::of::<0>()),
        gold(&plain, SlotId::of::<0>()).map(|g| g + 5000)
    );
    let carries_clarity = game
        .seat(SlotId::of::<1>())
        .expect("s1")
        .hero()
        .is_some_and(|hero| {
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
        game.session(SlotId::of::<0>())
            .expect("s0")
            .statics()
            .metadata()
            .cheats,
        "told it is a cheat lobby"
    );
}

#[test]
fn a_rejected_setup_cheat_names_its_seat_and_reason() {
    let mut spec = duel(5, 10);
    spec.setup = vec![SetupCheat {
        seat: 1,
        cheat: Cheat::RemoveHero,
    }];
    let error = Game::<Player>::new(&spec).err().expect("refused");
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
    let mut spec: MatchSpec = duel(11, 600);
    spec.record_meta = true;
    let mut m = Match::<Privileged>::start(&spec, Start::Fresh).expect("a match");
    loop {
        let cmds = to_the_middle(&m);
        m.give(&cmds).expect("give");
        let prog = m.advance(3).expect("a step");
        if prog.done() {
            break;
        }
    }
    let report = m.report().expect("finished match has report");
    assert!(
        matches!(report.end, End::Won(_) | End::Draw),
        "the duel is decided before its tick limit (ended at tick {} as {:?})",
        report.ticks,
        report.end
    );
    let meta = m.finish_meta().expect("finish meta").expect("recorded");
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
    let scoreboard = m.critic().stats();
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
    let scored: u32 = scoreboard
        .slots
        .iter()
        .map(|seat| u32::from(seat.last_hits) + u32::from(seat.kills))
        .sum();
    assert!(scored > 0, "a duel decided in mid scores something");
}

#[test]
fn a_player_game_refuses_to_record_the_whole_map() {
    let mut spec = duel(11, 10);
    spec.record_meta = true;
    assert_eq!(
        Game::<Player>::new(&spec).err(),
        Some(GymError::Config(
            "record_meta reads the whole map: only a Game<Privileged> records"
        ))
    );
}

#[test]
fn a_cut_player_match_reports_none_while_running_and_cut_with_stats_at_limit() {
    let mut m = Match::<Player>::start(&duel(1, 1), Start::Fresh).expect("a match");
    assert!(
        m.report().is_none(),
        "a running Player match must not leak scoreboard stats via report()"
    );
    let prog = loop {
        let prog = m.advance(3).expect("a step");
        if prog.done() {
            break prog;
        }
        assert!(
            m.report().is_none(),
            "report() must remain None on every running tick before tick_limit"
        );
    };
    assert!(prog.limited());
    let report = m.report().expect("cut match at tick_limit has a report");
    assert_eq!(report.end, End::Cut);
    assert_eq!(report.stats.slots.len(), 2);
}

#[test]
fn a_lane_creep_killing_the_first_mid_tower_finishes_the_match_for_both_seats() {
    use dotaoss_core::rules;

    for (defender_seat, defender, attacker, offset) in [
        (0usize, Team::Radiant, Team::Dire, 100),
        (1usize, Team::Dire, Team::Radiant, -100),
    ] {
        let mut spec = MatchSpec::solo_mid(support::picks(), 17, dotaoss_core::SOLO_MID_TICK_CAP);
        spec.cheats = true;
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let horn = game.critic().horn_tick();
        game.advance::<GymError>(&[&[], &[]], &[], horn, |_| Ok(()))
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
        let omni = game.critic().omniscient();
        let tower_unit = omni
            .units()
            .iter()
            .find(|u| u.kind == UnitKind::Tower && u.team == defender && u.pos == mid_t1_pos)
            .expect("the defending mid tier one");
        let tower = tower_unit.id;
        let pos = tower_unit.pos;
        let tower_handle = game
            .critic()
            .handle_of(defender_seat, tower)
            .expect("defender sees its own mid tower");
        let seen = Tick::new(game.tick());
        let setup_orders = [
            OutgoingOrder {
                seq: 1,
                order: RecordedOrder::Cheat {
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
                order: RecordedOrder::Cheat {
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
        let before_creeps: Vec<_> = omni
            .units()
            .iter()
            .filter(|u| dotaoss_core::kind_def(u.kind).lane_creep && u.team == attacker)
            .map(|u| u.id)
            .collect();
        let batches: [&[OutgoingOrder]; 2] = if defender_seat == 0 {
            [&setup_orders, &[]]
        } else {
            [&[], &setup_orders]
        };
        step_one(&mut game, &batches, &[]).expect("stage tower and creep");
        let spawned_creeps: Vec<_> = game
            .critic()
            .omniscient()
            .units()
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
            &[],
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
                for (seat, stream) in streams.iter().enumerate() {
                    for message in stream {
                        if let Some(ServerMsg::MatchOver { winner, stats }) = message.as_wire() {
                            told[seat] = Some((*winner, stats.clone()));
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
    let hero = game.critic().hero_of(0);
    assert_eq!(hero, fork.critic().hero_of(0));
    for _ in 0..200 {
        let ours = step_one(&mut game, &[&[], &[]], &[]).expect("a tick");
        let theirs = step_one(&mut fork, &[&[], &[]], &[]).expect("a tick");
        assert_eq!(ours, theirs);
    }
    assert_eq!(game.critic().hash(), fork.critic().hash());
}

#[test]
fn a_player_stream_holds_exactly_what_its_seat_is_told() {
    let (mut game, opening) = Game::<Player>::new(&duel(3, 20)).expect("a game");
    assert!(matches!(opening[0][0], ServerMsg::MatchStart { .. }));
    let streams = step_one(&mut game, &[&[], &[]], &[]).expect("a tick");
    let (ServerMsg::Tick(radiant), ServerMsg::Tick(dire)) = (&streams[0][0], &streams[1][0]) else {
        panic!("each tick opens with the seat's Tick record");
    };
    let (radiant, dire) = (&radiant.view, &dire.view);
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
        Game::<Player>::new(&spec).err()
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
        refused(&|spec| spec.map = MapId(u16::MAX)),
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
    let (mut game, _) = Game::<Player>::new(&duel(1, 10)).expect("a game");
    assert_eq!(
        step_one(&mut game, &[&[]], &[]),
        Err(GymError::OrderCount {
            expected: 2,
            got: 1
        })
    );
}

#[test]
fn match_rule_overrides_apply_end_to_end() {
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
            order: RecordedOrder::Cheat {
                unit: None,
                cheat: Box::new(Cheat::Suicide),
            },
            seen: Tick::new(game.tick()),
            layout: None,
        };
        seq += 1;
        step_one(game, &[&[suicide], &[]], &[]).expect("death tick");
    };

    for death in 1..=3 {
        strike_radiant(&mut game);
        assert!(
            !game.is_over(),
            "death {death} must not end a 4-death match"
        );
        let omni = game.critic().omniscient();
        let player = omni.player(SlotId::of::<0>()).expect("Radiant player");
        assert_eq!(player.respawn_left, Ticks::new(149));
        let hero = game.critic().hero_of(0).expect("Radiant hero");
        game.advance::<GymError>(&[&[], &[]], &[], 148, |_| Ok(()))
            .expect("still respawning");
        assert!(game.critic().omniscient().unit(hero).is_none());
        game.advance::<GymError>(&[&[], &[]], &[], 1, |_| Ok(()))
            .expect("respawn tick");
        assert!(game.critic().omniscient().unit(hero).is_some());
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
    assert_eq!(Game::<Player>::new(&spec).err(), refused);
    spec.tick_limit = Some(2);
    spec.setup = vec![SetupCheat {
        seat: 0,
        cheat: Cheat::Gold {
            amount: CheatGold::of::<100>(),
        },
    }];
    assert_eq!(Game::<Player>::new(&spec).err(), refused);
}

#[test]
fn the_tightest_accepted_limit_ends_as_a_cut_on_the_first_step() {
    for (limit, setup) in [
        (2, Vec::new()),
        (
            3,
            vec![Cheat::Gold {
                amount: CheatGold::of::<100>(),
            }],
        ),
    ] {
        let mut spec = duel(1, 10);
        spec.tick_limit = Some(limit);
        spec.setup = setup
            .into_iter()
            .map(|cheat| SetupCheat { seat: 0, cheat })
            .collect();
        let mut m = Match::<Player>::start(&spec, Start::Fresh).expect("a match");
        let prog = m.advance(3).expect("a step");
        assert!(prog.limited());
        assert_eq!(m.tick(), limit);
    }
}

#[test]
fn rosters_with_gaps_in_their_slot_ids_play_through_match() {
    let pick = |slot, team| Pick {
        slot: SlotId::new(slot).expect("slot"),
        team,
        hero: HeroId::SHADOW_FIEND,
    };
    let rosters = [
        (
            dotaoss_core::DOTA_ID,
            RulePreset::SoloMid,
            vec![pick(0, Team::Radiant), pick(5, Team::Dire)],
        ),
        (
            dotaoss_core::DOTA_ID,
            RulePreset::Default,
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
        let spec = MatchSpec::with_preset(map, preset, picks, 9, 600);
        let mut m = Match::<Player>::start(&spec, Start::Fresh).expect("a match");
        for _ in 0..5 {
            assert!(!m.advance(3).expect("a step").done());
        }
        for slot in slots {
            let session = m.session(slot).expect("session");
            assert_eq!(session.slot(), Some(slot));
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
            amount: CheatGold::of::<3721>(),
        },
    }];
    let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
    let tick = game.tick();
    let expected_gold = game
        .critic()
        .omniscient()
        .player(SlotId::of::<0>())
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
        let (mut game, opening) = Game::<Player>::new(&spec).expect("a game");
        let told_cheats = opening[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::MatchStart { info } if info.cheats));
        assert_eq!(
            told_cheats, cheats,
            "the seats are told whether cheats are on"
        );
        let gift = OutgoingOrder {
            seq: 1,
            order: RecordedOrder::Cheat {
                unit: None,
                cheat: Box::new(Cheat::Gold {
                    amount: CheatGold::of::<777>(),
                }),
            },
            seen: Tick::new(game.tick()),
            layout: None,
        };
        let told = step_one(&mut game, &[&[gift], &[]], &[]).expect("a step");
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
    for (map, preset, minutes, expected) in [
        (dotaoss_core::DOTA_ID, RulePreset::SoloMid, 20, 36_900),
        (dotaoss_core::DOTA_ID, RulePreset::Default, 90, 164_700),
    ] {
        let mut spec = MatchSpec::training(map, preset, support::picks(), 17);
        let (game, _) = Game::<Privileged>::new(&spec).expect("training match");
        let horn = game.critic().horn_tick();
        assert_eq!(
            expected,
            horn + minutes * 60 * dotaoss_core::rules::TICKS_PER_SECOND
        );
        assert_eq!(game.tick_limit(), Some(expected));

        let cutoff = 4;
        spec.tick_limit = Some(cutoff);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("capped match");
        let before = game
            .advance::<GymError>(&[&[], &[]], &[], cutoff - 2, |_| Ok(()))
            .expect("before cutoff");
        assert!(!before.done());
        let end = game
            .advance::<GymError>(&[&[], &[]], &[], 3, |streams| {
                for stream in streams.iter() {
                    assert!(stream.iter().any(|message| matches!(
                        message,
                        LocalMessage::Tick(record) if record.tick == Tick::new(cutoff)
                    )));
                    assert!(!stream.iter().any(|message| matches!(
                        message.as_wire(),
                        Some(ServerMsg::MatchOver { .. })
                    )));
                }
                Ok(())
            })
            .expect("at cutoff");
        assert!(end.limited());
        assert_eq!(end.ticks, 1);
        assert_eq!(end.winner(), None);
        assert_eq!(game.tick(), cutoff);
        assert_eq!(
            step_one(&mut game, &[&[], &[]], &[]).expect_err("past limit"),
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
        Audience, Body, CallObjective, Ping, PingAt, PingKind, SayRefusal, Speaker, TeamCall,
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
    let orders: [&[OutgoingOrder]; 3] = [&[], &[], &[]];
    let given: [&[Line]; 3] = [
        &[ping, call.clone(), call.clone(), call.clone(), text],
        &[],
        std::slice::from_ref(&call),
    ];
    let streams = step_one(&mut game, &orders, &given).expect("step");
    assert_eq!(
        streams,
        step_one(&mut fork, &orders, &given).expect("fork step")
    );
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
    game.advance::<GymError>(&orders, &[], step_to_75, |_| Ok(()))
        .expect("advance to 75");
    let muted = step_one(&mut game, &orders, &again).expect("muted");
    assert!(heard(&muted[0]).is_empty());
    assert!(muted[0].contains(&ServerMsg::SayRefused {
        reason: SayRefusal::TooFast {
            retry_in: GameSpan::from_millis(34),
        },
    }));
    let refilled = step_one(&mut game, &orders, &again).expect("refilled");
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
fn match_folds_only_each_seats_delivered_tactical_lines() {
    use dotaoss_proto::{Audience, Body, ResourceCall, TeamCall};

    let mut m = Match::<Player>::start(&duel(5, 10), Start::Fresh).expect("match");
    let line = Line {
        to: Audience::Team,
        body: Body::Call(TeamCall::TeamResource {
            kind: ResourceCall::Glyph,
        }),
    };
    let mut cmds = m.commands();
    cmds.say(SlotId::of::<0>(), line.clone()).expect("say");
    m.give(&cmds).expect("give");
    assert!(!m.advance(3).expect("advance").done());
    let heard: Vec<_> = m
        .session(SlotId::of::<0>())
        .expect("s0")
        .recent_team_lines()
        .map(|heard| &heard.line)
        .collect();
    assert_eq!(heard, [&line]);
    assert_eq!(
        m.session(SlotId::of::<1>())
            .expect("s1")
            .recent_team_lines()
            .count(),
        0
    );
}

#[test]
fn start_late_applies_setup_cheats_and_leaves_match_cheat_free() {
    let spec = duel(5, 10);
    assert!(!spec.cheats);
    let setup = vec![
        SetupCheat {
            seat: 0,
            cheat: Cheat::Gold {
                amount: CheatGold::of::<1500>(),
            },
        },
        SetupCheat {
            seat: 0,
            cheat: Cheat::Levels { count: 4 },
        },
        SetupCheat {
            seat: 0,
            cheat: Cheat::Item {
                item: ItemId::CIRCLET,
            },
        },
        SetupCheat {
            seat: 0,
            cheat: Cheat::SetGameTime {
                seconds: CheatGameTime::of::<600>(),
            },
        },
    ];
    let mut m = Match::<Privileged>::start(&spec, Start::Late(setup)).expect("Start::Late");
    assert!(!m.info().cheats, "MatchStart remains cheat-free");

    let critic = m.critic();
    let omni = critic.omniscient();
    let player0 = omni.player(SlotId::of::<0>()).expect("seat 0");
    assert_eq!(player0.level, 5, "level 1 + 4 setup levels");
    assert!(
        player0.gold().unwrap_or(0) >= 2000,
        "starting gold plus 1500 setup gold"
    );
    assert!(
        critic.clock() >= critic.horn_tick() + 600 * dotaoss_core::rules::TICKS_PER_SECOND,
        "game clock shifted to 10:00"
    );

    // Every seat has a valid SeatView immediately after Start::Late.
    assert_eq!(m.seats().count(), 2);

    // Subsequent cheats are rejected because the match itself is cheat-free.
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::cheat(Cheat::Gold {
            amount: CheatGold::of::<100>(),
        }),
    )
    .expect("issue cheat");
    m.advance(1).expect("step");
    let refused = m
        .session(SlotId::of::<0>())
        .expect("s0")
        .refusals()
        .last()
        .map(|r| r.reason);
    assert_eq!(refused, Some(RejectReason::NoCheats));

    // Empty Start::Late matches Start::Fresh.
    let plain = Match::<Privileged>::start(&spec, Start::Fresh).expect("fresh");
    let empty = Match::<Privileged>::start(&spec, Start::Late(Vec::new())).expect("empty late");
    assert_eq!(plain.critic().hash(), empty.critic().hash());

    // Over-limit setup is refused cleanly.
    let too_many = vec![
        SetupCheat {
            seat: 0,
            cheat: Cheat::Gold {
                amount: CheatGold::of::<1>(),
            },
        };
        dotaoss_gym::MAX_SETUP_CHEATS + 1
    ];
    assert!(matches!(
        Match::<Privileged>::start(&spec, Start::Late(too_many)),
        Err(GymError::Config(_))
    ));

    // Invalid setup cheat is rejected with SetupRejected.
    let bad = vec![SetupCheat {
        seat: 0,
        cheat: Cheat::Destroy {
            target: Target::Unit(EntityId::new(u32::MAX, 1)),
        },
    }];
    assert!(matches!(
        Match::<Privileged>::start(&spec, Start::Late(bad)),
        Err(GymError::SetupRejected {
            seat: 0,
            index: 0,
            ..
        })
    ));
}

#[test]
fn critic_queries_cover_net_worth_borrowed_health_companion_vision_reach_and_snapshot() {
    use dotaoss_gym::{HeroVisionAudit, PrivilegedSnapshot};
    use dotaoss_proto::AbilitySlot;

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
    let mut m = Match::<Privileged>::start(
        &spec,
        Start::Late(vec![
            SetupCheat {
                seat: 0,
                cheat: Cheat::Gold {
                    amount: CheatGold::of::<2000>(),
                },
            },
            SetupCheat {
                seat: 0,
                cheat: Cheat::Item {
                    item: ItemId::ARMLET,
                },
            },
            SetupCheat {
                seat: 0,
                cheat: Cheat::Item {
                    item: ItemId::CIRCLET,
                },
            },
        ]),
    )
    .expect("Start::Late");

    let critic = m.critic();
    let druid = critic.hero_of(0).expect("druid hero");
    let ally = critic.hero_of(1).expect("ally hero");
    let foe = critic.hero_of(2).expect("enemy hero");
    assert_eq!(critic.seat_slot(0), Some(SlotId::of::<0>()));
    assert_eq!(critic.seat_slot(99), None);
    assert_eq!(critic.seat_kda(0), Some((0, 0, 0)));
    assert_eq!(critic.seat_kda(99), None);
    assert!(critic.unit_alive(druid));
    assert!(critic.hero_at_shop(0));
    assert!(critic.shows(Team::Radiant, druid));
    assert!(!critic.shows(Team::Dire, druid));
    assert_eq!(critic.owned_net_worth(99), 0);
    assert_eq!(critic.borrowed_health(druid), 0);
    assert_eq!(critic.borrowed_health(EntityId::new(u32::MAX, 1)), 0);
    assert_eq!(critic.companion(0), None);
    assert_eq!(critic.companion(1), None);

    assert_eq!(critic.reach(druid, druid), Some(Fixed::ZERO));
    let r_df = critic.reach(druid, foe).expect("reach druid->foe");
    let r_fd = critic.reach(foe, druid).expect("reach foe->druid");
    assert_eq!(r_df, r_fd);
    assert!(r_df > Fixed::from_int(1000));
    assert_eq!(critic.reach(druid, EntityId::new(u32::MAX, 1)), None);

    let nw0_before = critic.owned_net_worth(0);
    let nw1_before = critic.owned_net_worth(1);
    let ally_handle = critic.handle_of(0, ally).expect("ally handle");
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Put {
            slot: ItemSlot::new(1).expect("slot 1"),
            target: PutTarget::Unit(ally_handle),
        }),
    )
    .expect("give circlet");
    m.advance(20).expect("walk and give");
    assert_eq!(m.critic().owned_net_worth(0), nw0_before);
    assert_eq!(m.critic().owned_net_worth(1), nw1_before);

    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(0).expect("slot 0"),
            target: Target::None,
        }),
    )
    .expect("armlet on");
    m.advance(20).expect("armlet ramp");
    let borrowed_on = m.critic().borrowed_health(druid);
    assert!(
        borrowed_on > 400,
        "Armlet ramp borrows >400 HP, got {borrowed_on}"
    );
    assert!(m.critic().borrowed_max_health(druid) >= borrowed_on);
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(0).expect("slot 0"),
            target: Target::None,
        }),
    )
    .expect("armlet off");
    m.advance(1).expect("armlet off tick");
    assert_eq!(m.critic().borrowed_health(druid), 0);

    let bear_slot = m
        .critic()
        .omniscient()
        .unit(druid)
        .expect("druid unit")
        .abilities
        .iter()
        .position(|ab| ab.id == dotaoss_proto::AbilityId::SPIRIT_BEAR)
        .expect("Lone Druid has Summon Spirit Bear on bar") as u8;
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::new(bear_slot).expect("bear slot"),
            target: Target::None,
        }),
    )
    .expect("cast bear");
    m.advance(60).expect("summon bear");
    let bear = m
        .critic()
        .companion(0)
        .expect("Lone Druid has a living Spirit Bear companion");
    assert!(m.critic().unit_alive(bear));
    assert!(m.critic().omniscient().unit(bear).is_some());
    assert_eq!(m.critic().companion(1), None);

    let mut audit_one: Vec<HeroVisionAudit> = Vec::new();
    m.critic().vision_audit(SlotId::of::<0>(), &mut audit_one);
    assert_eq!(audit_one.len(), 1);
    assert_eq!(audit_one[0].seat, SlotId::of::<0>());
    assert_eq!(audit_one[0].hero_id(), druid);
    assert!(!audit_one[0].seen_by_enemy);
    m.critic().vision_audit(SlotId::of::<9>(), &mut audit_one);
    assert!(audit_one.is_empty());

    let mut audits_all: Vec<HeroVisionAudit> = Vec::new();
    m.critic().vision_audits(&mut audits_all);
    assert_eq!(audits_all.len(), 3);

    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(9_216, 9_216)),
        }),
    )
    .expect("move");
    m.advance(1).expect("move tick");
    assert!(m.critic().walk_state(0).unfinished);

    let mut snap = PrivilegedSnapshot::default();
    m.critic().snapshot_into(&mut snap);
    let earned_before = snap.seats[0].earned_gold;
    let gold_before = snap.seats[0].gold;
    assert!(m.apply_privileged_cheat(
        0,
        Cheat::Gold {
            amount: CheatGold::of::<100>(),
        }
    ));
    m.critic().snapshot_into(&mut snap);
    assert_eq!(snap.seats[0].gold, gold_before + 100);
    assert_eq!(snap.seats[0].earned_gold, earned_before);
    assert!(m.grant_earned_gold(0, CheatGold::of::<250>()));
    m.critic().snapshot_into(&mut snap);
    assert_eq!(snap.seats[0].gold, gold_before + 350);
    assert_eq!(snap.seats[0].earned_gold, earned_before + 250);
    assert_eq!(snap.seats[0].owned_net_worth, m.critic().owned_net_worth(0));
    assert!(!m.info().cheats);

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

    // Checkpoint captured from Privileged resumes cleanly into Player.
    let cp = Arc::new(m.checkpoint());
    let resumed = Match::<Player>::start(&spec, Start::From(cp)).expect("resumed");
    assert_eq!(resumed.tick(), m.tick());
}

#[test]
fn start_late_rejects_persistent_switches_and_records_structure_meta_contiguously() {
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

    for switch in [
        Cheat::Wtf { on: true },
        Cheat::AllVision { on: true },
        Cheat::CreepSpawning { on: false },
        Cheat::Invulnerable { on: true },
    ] {
        assert!(matches!(
            Match::<Privileged>::start(
                &spec,
                Start::Late(vec![SetupCheat {
                    seat: 0,
                    cheat: switch
                }])
            ),
            Err(GymError::SetupRejected {
                seat: 0,
                index: 0,
                reason: RejectReason::NoCheats,
            })
        ));
    }

    let probe = Match::<Privileged>::start(&spec, Start::Fresh).expect("probe match");
    let dire_tower = probe
        .critic()
        .omniscient()
        .units()
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .expect("dire tower")
        .id;

    let mut m = Match::<Privileged>::start(
        &spec,
        Start::Late(vec![SetupCheat {
            seat: 0,
            cheat: Cheat::Destroy {
                target: Target::Unit(dire_tower),
            },
        }]),
    )
    .expect("Start::Late destroy tower");
    assert_eq!(m.tick(), 2);
    assert!(!m.critic().unit_alive(dire_tower));
    assert!(!m.info().cheats);
    m.advance(1).expect("tick 3");
    let meta = m.finish_meta().expect("finish").expect("meta recorded");
    assert!(
        meta.records.iter().any(|rec| matches!(
            rec,
            MetaRecord::Structure {
                tick: 2,
                team: 1,
                ..
            }
        )),
        "Start::Late + record_meta must record Structure on setup tick 2: {:?}",
        meta.records
    );
}

#[test]
fn critic_owned_net_worth_matches_alchemist_gifted_scepter_and_clockwerk_eaten_chainmail() {
    use dotaoss_gym::PrivilegedSnapshot;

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
    let mut m = Match::<Privileged>::start(
        &spec,
        Start::Late(vec![SetupCheat {
            seat: 0,
            cheat: Cheat::Item {
                item: dotaoss_core::SCEPTER_ITEM,
            },
        }]),
    )
    .expect("alchemist Start::Late");
    let ally = m.critic().hero_of(1).expect("ally hero");
    let ally_handle = m.critic().handle_of(0, ally).expect("ally handle");
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(0).expect("slot 0"),
            target: Target::Unit(ally_handle),
        }),
    )
    .expect("gift scepter");
    m.advance(20).expect("gift ticks");
    let mut snap = PrivilegedSnapshot::default();
    m.critic().snapshot_into(&mut snap);
    assert!(
        snap.seats[1].upgrades.scepter_blessing,
        "ally received Alchemist Scepter blessing"
    );
    assert_eq!(m.critic().owned_net_worth(1), 4800);
    assert_eq!(snap.seats[1].owned_net_worth, 4800);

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
    let mut m = Match::<Privileged>::start(
        &spec,
        Start::Late(vec![SetupCheat {
            seat: 0,
            cheat: Cheat::Item {
                item: ItemId::CHAINMAIL,
            },
        }]),
    )
    .expect("clockwerk Start::Late");
    let clock = m.critic().hero_of(0).expect("clockwerk hero");
    let clock_handle = m.critic().handle_of(0, clock).expect("clock handle");
    m.issue(
        SlotId::of::<0>(),
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(0).expect("slot 0"),
            target: Target::Unit(clock_handle),
        }),
    )
    .expect("eat chainmail");
    m.advance(5).expect("eat ticks");
    m.critic().snapshot_into(&mut snap);
    assert!(
        snap.seats[0].bag_items[0].is_none(),
        "Chainmail was consumed from inventory"
    );
    assert_eq!(m.critic().owned_net_worth(0), 1100);
    assert_eq!(snap.seats[0].owned_net_worth, 1100);
}

#[test]
fn replay_sink_matches_local_match_authoritative_tape_record_for_record() {
    use dotaoss_proto::{Audience, Body, Ping, PingAt, PingKind, ReplayRecord};
    use dotaoss_world::{LocalMatchKits as _, OrderDelay};
    use std::sync::Mutex;

    let picks = (0..10u8)
        .map(|slot| Pick {
            slot: SlotId::new(slot).expect("slot"),
            team: if slot < 5 { Team::Radiant } else { Team::Dire },
            hero: [HeroId::SHADOW_FIEND, HeroId::PUDGE, HeroId::LINA][usize::from(slot) % 3],
        })
        .collect::<Vec<_>>();
    let mut spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks.clone(), 47, 120);
    spec.record_replay = true;
    spec.order_delays = vec![OrderDelay { base: 2, jitter: 2 }];

    let secrets = dotaoss_world::MatchSecrets::seeded(spec.seed);
    let cfg = dotaoss_world::MatchConfig {
        match_id: secrets.match_id,
        master_key: secrets.master_key,
        stream: secrets.stream,
        picks,
        map: spec.map,
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: spec.neutral_items,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        rules: spec.rules,
        catalogue: spec.catalogue,
        economy_events: Vec::new(),
    };
    let (mut raw, opening) =
        dotaoss_world::local::LocalMatch::new_recorded(&cfg, &spec.order_delays).expect("raw");
    let mut reference = Vec::new();
    reference.push(ReplayRecord::Msg(opening[0][0].clone()));
    reference.extend(raw.take_records());

    let mut m = Match::<Privileged>::new(&spec).expect("gym match");
    let captured = Arc::new(Mutex::new(Vec::<ReplayRecord>::new()));
    let sink_buf = Arc::clone(&captured);
    m.record(move |rec: &ReplayRecord| {
        sink_buf.lock().expect("lock").push(rec.clone());
        Ok(())
    })
    .expect("attach sink");

    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Danger,
            at: PingAt::Spot(Vec2::from_ints(5_000, 5_000)),
        }),
    };
    let move_order = dotaoss_client_sdk::IssuedOrder::hero(Order::Move {
        target: NavTarget::Pos(Vec2::from_ints(6_000, 6_000)),
    });

    for step in 0..119 {
        let mut raw_orders: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); 10];
        let mut raw_lines: Vec<Vec<Line>> = vec![Vec::new(); 10];
        if step == 10 {
            let seq = m
                .issue(SlotId::of::<0>(), move_order.clone())
                .expect("issue move");
            let seen = Tick::new(m.tick());
            raw_orders[0].push(OutgoingOrder {
                seq,
                order: RecordedOrder::Unit {
                    unit: None,
                    order: Order::Move {
                        target: NavTarget::Pos(Vec2::from_ints(6_000, 6_000)),
                    },
                    queue: dotaoss_proto::QueueMode::Now,
                },
                seen,
                layout: None,
            });
            let mut cmds = m.commands();
            cmds.say(SlotId::of::<0>(), ping.clone()).expect("say");
            m.give(&cmds).expect("give ping");
            raw_lines[0].push(ping.clone());
        }
        let o_slices: Vec<&[OutgoingOrder]> = raw_orders.iter().map(Vec::as_slice).collect();
        let l_slices: Vec<&[Line]> = raw_lines.iter().map(Vec::as_slice).collect();
        raw.step_with_lines(&o_slices, &l_slices).expect("raw step");
        reference.extend(raw.take_records());
        let prog = m.advance(1).expect("gym step");
        if prog.done() {
            break;
        }
    }
    reference.push(ReplayRecord::Msg(ServerMsg::MatchAborted {
        reason: dotaoss_proto::AbortReason::TimeLimit,
        stats: Some(raw.stats()),
    }));

    let got = captured.lock().expect("lock").clone();
    assert_eq!(got.len(), reference.len());
    assert_eq!(got, reference);
    assert!(
        got.iter().any(|r| matches!(r, ReplayRecord::Heard(_))),
        "must contain Heard record"
    );
    let opening_spectate = got
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Spectate(frame)) if frame.tick == Tick::new(1) => {
                Some(frame)
            }
            _ => None,
        })
        .expect("opening Spectate frame on tick 1");
    assert!(
        !opening_spectate.events.is_empty(),
        "opening tick must carry authoritative events"
    );
}

#[test]
fn replay_sink_requires_record_replay_and_finish_recording_closes_with_stopped() {
    use dotaoss_proto::{AbortReason, ReplayRecord};
    use std::sync::Mutex;

    let mut no_replay = duel(21, 100);
    no_replay.record_meta = true;
    let mut m = Match::<Privileged>::new(&no_replay).expect("match");
    assert!(matches!(
        m.record(|_: &ReplayRecord| Ok(())),
        Err(GymError::Config(_))
    ));

    let mut player_replay = duel(21, 100);
    player_replay.record_replay = true;
    assert!(matches!(
        Match::<Player>::new(&player_replay),
        Err(GymError::Config(_))
    ));

    let mut long_spec = duel(29, 20_000);
    long_spec.record_replay = true;
    let mut m = Match::<Privileged>::new(&long_spec).expect("long match");
    let raw_records = Arc::new(Mutex::new(Vec::<ReplayRecord>::new()));
    let sink_raw = Arc::clone(&raw_records);
    m.record(move |rec: &ReplayRecord| {
        sink_raw.lock().expect("lock").push(rec.clone());
        Ok(())
    })
    .expect("attach sink");
    m.advance(10).expect("advance 10");
    m.finish_recording().expect("finish recording");
    let closed_count = raw_records.lock().expect("lock").len();
    assert!(matches!(
        raw_records.lock().expect("lock").last(),
        Some(ReplayRecord::Msg(ServerMsg::MatchAborted {
            reason: AbortReason::Stopped,
            stats: Some(_),
        }))
    ));
    assert!(matches!(
        m.record(|_: &ReplayRecord| Ok(())),
        Err(GymError::Config(_))
    ));
    m.advance(20).expect("post-finish ticks");
    assert_eq!(
        raw_records.lock().expect("lock").len(),
        closed_count,
        "later ticks must never append records after finish_recording"
    );
}

#[test]
fn start_from_rejects_mismatched_spec_and_refused_match_actions_record_faults() {
    use dotaoss_proto::MatchAction;

    let spec = duel(11, 1_000);
    let mut m = Match::<Privileged>::new(&spec).expect("match");
    let cp = Arc::new(m.checkpoint());

    let mut wrong_limit = spec.clone();
    wrong_limit.tick_limit = Some(5_000);
    assert!(matches!(
        Match::<Player>::start(&wrong_limit, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mirrored = spec.mirrored();
    assert!(matches!(
        Match::<Player>::start(&mirrored, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut wrong_seed = spec.clone();
    wrong_seed.seed = 999;
    assert!(matches!(
        Match::<Player>::start(&wrong_seed, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut wrong_cheats = spec.clone();
    wrong_cheats.cheats = true;
    assert!(matches!(
        Match::<Player>::start(&wrong_cheats, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut cmds = m.commands();
    cmds.action(SlotId::of::<0>(), MatchAction::Unpause)
        .expect("stage unpause");
    assert_eq!(m.give(&cmds).expect("give"), 0);
    assert_eq!(m.faults().len(), 1);
    assert_eq!(m.faults()[0].tick, m.tick());
    assert_eq!(m.faults()[0].seat, 0);
    assert!(m.faults()[0].message.contains("Unpause"));
    let report = m.stop();
    assert_eq!(report.faults.len(), 1);
    assert!(report.faults[0].message.contains("refused"));
}

#[test]
fn envs_privileged_preserves_recorded_meta_on_finished_report() {
    let mut envs = Envs::<Privileged>::new(worker_config(1, 1), 1, |_| {
        let mut spec = MatchSpec::solo_mid(support::picks(), 7, 20);
        spec.record_meta = true;
        spec
    })
    .expect("envs");
    for _ in 0..30 {
        let cmds = vec![envs.games()[0].commands()];
        let done = envs.step(&cmds).expect("step");
        if let Some((id, report)) = done.into_iter().next() {
            assert_eq!(id, GameId { slot: 0, game: 0 });
            assert_eq!(report.end, End::Cut);
            let meta = report
                .meta
                .expect("Envs<Privileged> must return recorded metadata");
            assert!(
                !meta.records.is_empty(),
                "recorded metadata must contain records"
            );
            return;
        }
    }
    panic!("expected game to finish within 30 ticks");
}

#[test]
fn replay_sink_closes_on_early_stop_play_bots_pause_and_envs_pause() {
    use dotaoss_bot_sdk::{Bot, BotError, Turn};
    use dotaoss_gym::ReplaySink;
    use dotaoss_proto::{AbortReason, MatchAction, ReplayRecord};
    use std::sync::Mutex;

    #[derive(Default)]
    struct SinkLog {
        records: Vec<ReplayRecord>,
        finish_calls: usize,
        fail_finish: bool,
    }

    struct CountingSink(Arc<Mutex<SinkLog>>);

    impl ReplaySink for CountingSink {
        fn push(&mut self, record: &ReplayRecord) -> Result<(), String> {
            self.0.lock().expect("lock").records.push(record.clone());
            Ok(())
        }

        fn finish(&mut self) -> Result<(), String> {
            let mut log = self.0.lock().expect("lock");
            log.finish_calls += 1;
            if log.fail_finish {
                return Err("disk full".to_owned());
            }
            Ok(())
        }
    }

    let make_sink = || {
        let log = Arc::new(Mutex::new(SinkLog::default()));
        (Arc::clone(&log), CountingSink(log))
    };

    let assert_closed_once =
        |log: &Arc<Mutex<SinkLog>>, expected_reason: AbortReason, label: &str| {
            let guard = log.lock().expect("lock");
            let aborts = guard
                .records
                .iter()
                .filter(|rec| {
                    matches!(
                        rec,
                        ReplayRecord::Msg(ServerMsg::MatchAborted { reason, stats: Some(_) })
                            if *reason == expected_reason
                    )
                })
                .count();
            assert_eq!(
                aborts, 1,
                "{label}: expected exactly one MatchAborted({expected_reason:?})"
            );
            assert!(
                matches!(
                    guard.records.last(),
                    Some(ReplayRecord::Msg(ServerMsg::MatchAborted { reason, stats: Some(_) }))
                        if *reason == expected_reason
                ),
                "{label}: last record must be MatchAborted({expected_reason:?})"
            );
            assert_eq!(
                guard.finish_calls, 1,
                "{label}: ReplaySink::finish() must be called exactly once"
            );
        };

    let mut spec = duel(31, 200);
    spec.record_replay = true;

    // 1. stop() before tick limit closes the sink with MatchAborted(Stopped) and calls finish().
    let (log, sink) = make_sink();
    let mut m = Match::<Privileged>::new(&spec).expect("match");
    m.record(sink).expect("attach");
    m.advance(10).expect("advance");
    let report = m.stop();
    assert_eq!(report.end, End::Stopped);
    assert!(report.faults.is_empty());
    assert_closed_once(&log, AbortReason::Stopped, "stop() early");

    // 2. play_bots stopped by DebugPause closes the sink with MatchAborted(Stopped) and calls finish().
    struct PauseAtBot(Vec<SlotId>, u32);
    impl Bot for PauseAtBot {
        fn seats(&self) -> &[SlotId] {
            &self.0
        }
        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            if turn.tick.index() == self.1 {
                out.action(self.0[0], MatchAction::DebugPause)
                    .map_err(BotError::new)?;
            }
            Ok(())
        }
    }

    let (log, sink) = make_sink();
    let mut m = Match::<Privileged>::new(&spec).expect("match");
    m.record(sink).expect("attach");
    let mut p0 = PauseAtBot(vec![spec.picks[0].slot], 10);
    let mut p1 = PauseAtBot(vec![spec.picks[1].slot], 9_999);
    let report = m.play_bots(&mut [&mut p0, &mut p1]).expect("play_bots");
    assert_eq!(report.end, End::Stopped);
    assert_closed_once(&log, AbortReason::Stopped, "play_bots pause");
    // Subsequent finish_recording() / stop() must remain idempotent.
    m.finish_recording().expect("idempotent finish_recording");
    assert_eq!(m.stop().end, End::Stopped);
    assert_closed_once(&log, AbortReason::Stopped, "play_bots pause after stop");

    // 3. Envs match stopped by DebugPause routes through stop() and closes the sink.
    let env_spec = spec.clone();
    let mut envs =
        Envs::<Privileged>::new(worker_config(1, 1), 1, move |_| env_spec.clone()).expect("envs");
    let (log, sink) = make_sink();
    envs.games_mut()[0].record(sink).expect("attach in envs");
    let mut saw_stopped = false;
    for step in 0..20 {
        let mut cmds = envs.games()[0].commands();
        if step == 10 {
            cmds.action(spec.picks[0].slot, MatchAction::DebugPause)
                .expect("stage pause");
        }
        if let Some((_, report)) = envs.step(&[cmds]).expect("step").pop() {
            assert_eq!(report.end, End::Stopped);
            assert!(report.faults.is_empty());
            saw_stopped = true;
            break;
        }
    }
    assert!(saw_stopped, "Envs match must stop on DebugPause");
    assert_closed_once(&log, AbortReason::Stopped, "Envs pause");

    // 4. Sink error inside stop() is recorded in Report::faults rather than silently dropped.
    let (log, sink) = make_sink();
    log.lock().expect("lock").fail_finish = true;
    let mut m = Match::<Privileged>::new(&spec).expect("match");
    m.record(sink).expect("attach");
    m.advance(5).expect("advance");
    let report = m.stop();
    assert_eq!(report.end, End::Stopped);
    assert_eq!(report.faults.len(), 1);
    assert!(
        report.faults[0].message.contains("disk full"),
        "expected sink error in faults, got: {:?}",
        report.faults
    );

    // 5. Idempotency: tick limit then stop(), and finish_recording() then stop().
    let mut short_spec = spec.clone();
    short_spec.tick_limit = Some(50);
    let (log, sink) = make_sink();
    let mut m = Match::<Privileged>::new(&short_spec).expect("match");
    m.record(sink).expect("attach");
    let prog = m.advance(100).expect("advance to limit");
    assert_eq!(prog.end, Some(End::Cut));
    let report = m.stop();
    assert_eq!(report.end, End::Cut);
    assert_closed_once(&log, AbortReason::TimeLimit, "tick limit then stop");

    let (log, sink) = make_sink();
    let mut m = Match::<Privileged>::new(&short_spec).expect("match");
    m.record(sink).expect("attach");
    m.advance(10).expect("advance");
    m.finish_recording().expect("finish_recording");
    m.advance(10).expect("advance after close");
    let report = m.stop();
    assert_eq!(report.end, End::Stopped);
    assert_closed_once(&log, AbortReason::Stopped, "finish_recording then stop");
}

#[test]
fn replay_sink_drops_and_closes_on_first_push_error() {
    use dotaoss_gym::ReplaySink;
    use dotaoss_proto::ReplayRecord;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FailSinkState {
        records: Vec<ReplayRecord>,
        finish_calls: usize,
        fail_at: Option<usize>,
    }

    struct FailOnceSink {
        state: Arc<Mutex<FailSinkState>>,
        dropped: Arc<AtomicBool>,
    }

    impl ReplaySink for FailOnceSink {
        fn push(&mut self, record: &ReplayRecord) -> Result<(), String> {
            let mut state = self.state.lock().expect("lock");
            if state.fail_at == Some(state.records.len()) {
                state.fail_at = None;
                return Err("disk full".to_owned());
            }
            state.records.push(record.clone());
            Ok(())
        }

        fn finish(&mut self) -> Result<(), String> {
            self.state.lock().expect("lock").finish_calls += 1;
            Ok(())
        }
    }

    impl Drop for FailOnceSink {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    let mut spec = duel(37, 200);
    spec.record_replay = true;
    let state = Arc::new(Mutex::new(FailSinkState {
        fail_at: Some(12),
        ..FailSinkState::default()
    }));
    let dropped = Arc::new(AtomicBool::new(false));
    let mut m = Match::<Privileged>::new(&spec).expect("match");
    m.record(FailOnceSink {
        state: Arc::clone(&state),
        dropped: Arc::clone(&dropped),
    })
    .expect("attach");

    let mut error_count = 0usize;
    let mut count_at_error = None;
    while m.tick() < 30 {
        if let Err(err) = m.advance(1) {
            assert!(matches!(err, GymError::Meta(ref msg) if msg.contains("disk full")));
            error_count += 1;
            assert!(
                dropped.load(Ordering::SeqCst),
                "sink must be dropped immediately on first push error"
            );
            count_at_error = Some(state.lock().expect("lock").records.len());
        }
    }
    assert_eq!(error_count, 1, "expected exactly one push failure");
    let expected_len = count_at_error.expect("error observed");
    assert_eq!(
        state.lock().expect("lock").records.len(),
        expected_len,
        "zero subsequent records may be pushed after a push failure"
    );

    m.finish_recording()
        .expect("finish_recording after failed sink");
    assert!(matches!(
        m.record(|_: &ReplayRecord| Ok(())),
        Err(GymError::Config(_))
    ));
    assert_eq!(m.stop().end, End::Stopped);
    let guard = state.lock().expect("lock");
    assert_eq!(guard.records.len(), expected_len);
    assert_eq!(
        guard.finish_calls, 0,
        "failed sink must not have finish() called after being dropped"
    );
}

#[test]
fn start_from_rejects_fork_recording_and_mismatched_non_wire_spec_fields() {
    use dotaoss_proto::ReplayRecord;

    // 1. Forking a recorded Match<Privileged> via Start::From refuses record() with clear error.
    let mut rec_spec = duel(41, 200);
    rec_spec.record_replay = true;
    let mut recorded = Match::<Privileged>::new(&rec_spec).expect("recorded match");
    recorded.advance(15).expect("advance");
    let rec_cp = Arc::new(recorded.checkpoint());

    for wait in [0u32, 5] {
        let mut fork =
            Match::<Privileged>::start(&rec_spec, Start::From(Arc::clone(&rec_cp))).expect("fork");
        if wait > 0 {
            fork.advance(wait).expect("advance fork");
        }
        let err = fork
            .record(|_: &ReplayRecord| Ok(()))
            .expect_err("forked match must refuse record()");
        assert!(
            matches!(err, GymError::Config(msg) if msg.contains("fork") || msg.contains("Start::From")),
            "expected clear fork error, got: {err:?}"
        );
    }

    // 2. Start::From rejects mismatches in non-wire spec fields and unrecorded recording flags.
    let base = duel(43, 200);
    let m = Match::<Privileged>::new(&base).expect("base match");
    let cp = Arc::new(m.checkpoint());

    let mut diff_delays = base.clone();
    diff_delays.order_delays = vec![dotaoss_world::OrderDelay { base: 4, jitter: 0 }];
    assert!(matches!(
        Match::<Privileged>::start(&diff_delays, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut diff_immortal_heroes = base.clone();
    diff_immortal_heroes.immortal_heroes = true;
    assert!(matches!(
        Match::<Privileged>::start(&diff_immortal_heroes, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut diff_immortal_structures = base.clone();
    diff_immortal_structures.immortal_structures = true;
    assert!(matches!(
        Match::<Privileged>::start(&diff_immortal_structures, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut diff_economy = base.clone();
    diff_economy.economy_events = vec![dotaoss_world::EconomyEvent {
        slot: SlotId::of::<0>(),
        tick: 100,
        gold: 500,
        items: Vec::new(),
    }];
    assert!(matches!(
        Match::<Privileged>::start(&diff_economy, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut diff_spawn = base.clone();
    diff_spawn.spawn_modifiers = vec![dotaoss_world::SpawnModifier {
        select: dotaoss_world::SpawnSelector {
            team: None,
            targets: vec![dotaoss_world::SpawnTarget::Category(
                dotaoss_world::SpawnCategory::Hero,
            )],
        },
        spec: dotaoss_proto::ModifierSpec::NOMINAL,
        duration: dotaoss_world::ModifierDuration::MatchLong,
    }];
    assert!(matches!(
        Match::<Privileged>::start(&diff_spawn, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut enable_meta = base.clone();
    enable_meta.record_meta = true;
    assert!(matches!(
        Match::<Privileged>::start(&enable_meta, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));

    let mut enable_replay = base.clone();
    enable_replay.record_replay = true;
    assert!(matches!(
        Match::<Privileged>::start(&enable_replay, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));
    assert!(matches!(
        Match::<Player>::start(&enable_replay, Start::From(Arc::clone(&cp))),
        Err(GymError::Config(_))
    ));
}
