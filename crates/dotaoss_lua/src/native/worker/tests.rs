use super::*;

const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();

/// A Radiant team around a hand-driven worker thread, as `start_sources` builds one.
fn native_team(
    requests: SyncSender<Request>,
    replies: Receiver<Reply>,
    worker: JoinHandle<()>,
    timeout: Duration,
) -> NativeTeam {
    NativeTeam::running(
        requests,
        replies,
        worker,
        Team::Radiant,
        Vec::new(),
        timeout,
    )
}

/// A team whose first request gets the wall time of a live tick from when it is
/// sent. A test thread that stalled before that would miss the tick without
/// ever asking the worker.
fn native_team_late_once_asked(
    requests: SyncSender<Request>,
    replies: Receiver<Reply>,
    worker: JoinHandle<()>,
) -> NativeTeam {
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    native.after_send = Some(Box::new(|timeout| *timeout = Duration::from_millis(33)));
    native
}

#[test]
fn a_discarded_courier_turn_retries_its_unpublished_request() {
    use dotaoss_proto::{HeroId, Order, SlotId};
    let (mut local, mut sessions) = support::courier_delivery_setup();
    let (requests, input) = mpsc::sync_channel(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (ready, startup) = mpsc::channel();
    let (entered, waiting) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.hero_selection = HeroSelection::Fixed;
    let worker = thread::Builder::new()
        .stack_size(crate::native::WORKER_STACK_SIZE)
        .spawn(move || {
            let (mut lua, _) =
                build(config, support::courier_modules(false), Some(&input), None).expect("setup");
            ready.send(()).expect("ready");
            let mut held = false;
            run_with_reply_hook(&mut lua, input, output, |reply| {
                if !held
                    && reply.as_ref().is_ok_and(|turn| {
                        turn.bots.iter().any(|bot| {
                            bot.orders.iter().any(|order| {
                                order.unit_selector().is_some()
                                    && matches!(order.unit_order(), Some(Order::Cast { .. }))
                            })
                        })
                    })
                {
                    held = true;
                    entered.send(()).expect("courier reply");
                    blocked.recv_timeout(HANG_GUARD).expect("release reply");
                }
            });
        })
        .expect("worker");
    startup.recv_timeout(HANG_GUARD).expect("startup");
    let mut native = native_team_late_once_asked(requests, replies, worker);
    assert!(matches!(
        native.think(&sessions[0]),
        Err(NativeError::Deadline)
    ));
    assert_eq!(native.deadline_ticks(), 1);
    waiting
        .recv_timeout(HANG_GUARD)
        .expect("withheld courier result");
    release.send(()).expect("release");
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[], &[]]).expect("next tick"))
    {
        support::fold(session, stream);
    }
    // The first deadline is real; retry timing is not the contract under test.
    native.timeout = HANG_GUARD;
    let retried = native.think(&sessions[0]).expect("retry");
    assert_eq!(
        native.deadline_ticks(),
        1,
        "recovery must not erase an earlier missed deadline"
    );
    assert!(retried.failures.is_empty(), "{:?}", retried.failures);
    assert!(retried.bots[0].orders.iter().any(|order| {
        order.unit_selector().is_some() && matches!(order.unit_order(), Some(Order::Cast { .. }))
    }));
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("exit");
}

#[test]
fn lifecycle_drop_returns_before_an_inflight_worker_is_released() {
    let (release, blocked) = mpsc::channel();
    let (entered, waiting) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        entered.send(()).expect("entered");
        blocked.recv().expect("release");
        done.send(()).expect("done");
    });
    waiting.recv_timeout(HANG_GUARD).expect("worker blocked");
    let (requests, _) = mpsc::sync_channel(1);
    let (_, replies) = mpsc::sync_channel(1);
    let native = native_team(requests, replies, worker, Duration::ZERO);
    let (returned, dropped) = mpsc::channel();
    let caller = thread::spawn(move || {
        drop(native);
        returned.send(()).expect("caller returned");
    });
    let completed = dropped.recv_timeout(HANG_GUARD).is_ok();
    release.send(()).expect("release");
    finished.recv_timeout(HANG_GUARD).expect("worker exits");
    caller.join().expect("caller exits");
    assert!(
        completed,
        "dropping a retired worker waited for its computation"
    );
}

#[test]
fn lifecycle_startup_deadline_returns_before_setup_is_released() {
    let (release, blocked) = mpsc::channel();
    let (entered, waiting) = mpsc::channel();
    let (returned, result) = mpsc::channel();
    let caller = thread::spawn(move || {
        let mut config = NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: dotaoss_proto::SlotId::of::<0>(),
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        );
        config.deterministic = false;
        config.startup_timeout = Duration::from_millis(1);
        let outcome = NativeTeam::start(config, ModuleBank::new(Limits::DEFAULT), move || {
            entered.send(()).expect("entered");
            blocked.recv().expect("release");
        });
        returned
            .send(matches!(outcome, Err(NativeError::Deadline)))
            .expect("result");
    });
    waiting.recv_timeout(HANG_GUARD).expect("setup blocked");
    let completed = result.recv_timeout(HANG_GUARD).ok();
    release.send(()).expect("release");
    caller.join().expect("caller exits");
    assert_eq!(
        completed,
        Some(true),
        "startup timeout synchronously joined setup"
    );
}

#[test]
fn native_limits_cannot_disable_fuel_enforcement() {
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: dotaoss_proto::SlotId::of::<0>(),
            hero: dotaoss_proto::HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.limits.fuel_per_call = u64::MAX;
    assert!(matches!(
        NativeTeam::new(config, ModuleBank::new(Limits::DEFAULT)),
        Err(NativeError::Setup(_))
    ));
}

mod initialization;

use crate::test_support as support;

#[test]
fn one_late_reply_is_discarded_without_retiring_the_worker() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let (requests, input) = mpsc::sync_channel::<Request>(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::channel();
    let worker = thread::spawn(move || {
        let old = input.recv().expect("first request");
        blocked
            .recv_timeout(HANG_GUARD)
            .expect("release late request");
        if output
            .send(Ok(marker_turn(old.memory.tick().expect("tick").index())))
            .is_err()
        {
            return;
        }
        if let Ok(fresh) = input.recv_timeout(HANG_GUARD) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test may drop replies receiver after validating fresh turn"
            )]
            let _ = output.send(Ok(marker_turn(fresh.memory.tick().expect("tick").index())));
        }
    });
    let mut native = native_team_late_once_asked(requests, replies, worker);
    let first = native.think(&sessions[0]);
    let active = !native.retired();
    release.send(()).expect("release");
    support::advance(&mut sessions[0], |_| {});
    let tick = sessions[0].current().expect("view").tick;
    // The first miss is real: the worker is held. That the next tick fits 33 ms of wall time is not the contract under
    // test, and a loaded machine stalls any thread longer than that.
    native.timeout = HANG_GUARD;
    let fresh = native.think(&sessions[0]);
    let recovered_streak = native.late_ticks;
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("worker exits");
    assert!(matches!(first, Err(NativeError::Deadline)));
    assert!(active, "a single 33ms miss must not retire the team");
    let fresh = fresh.expect("worker handles next tick");
    assert_eq!(
        recovered_streak, 0,
        "a timely tick resets the deadline streak"
    );
    assert_eq!(
        fresh.bots[0].orders[0]
            .unit_order()
            .cloned()
            .expect("unit order"),
        dotaoss_proto::Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(
                tick.index() as i32,
                0,
            ))
        }
    );
}

fn marker_turn(tick: u32) -> TeamTurn {
    TeamTurn {
        statistics: None,
        bots: vec![crate::BotTurn {
            chat: Vec::new(),
            actions: Vec::new(),
            slot: dotaoss_proto::SlotId::of::<0>(),
            orders: vec![dotaoss_client_sdk::IssuedOrder::hero(
                dotaoss_proto::Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(
                        tick as i32,
                        0,
                    )),
                },
            )],
        }],
        failures: Vec::new(),
        hook_activity: crate::HookActivity::default(),
    }
}

#[test]
fn consecutive_late_ticks_retire_a_still_busy_worker_without_queueing_more_work() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let (requests, input) = mpsc::sync_channel::<Request>(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::channel();
    let worker = thread::spawn(move || {
        let request = input.recv().expect("request");
        blocked.recv_timeout(HANG_GUARD).expect("release");
        #[expect(
            clippy::let_underscore_must_use,
            reason = "test drops native team after retiring without reading the late reply"
        )]
        let _ = output.send(Ok(marker_turn(
            request.memory.tick().expect("tick").index(),
        )));
        assert!(
            input.try_recv().is_err(),
            "only one request may be in flight"
        );
    });
    let mut native = native_team_late_once_asked(requests, replies, worker);
    let mut retired = Vec::new();
    for _ in 0..3 {
        assert!(matches!(
            native.think(&sessions[0]),
            Err(NativeError::Deadline)
        ));
        retired.push(native.retired());
        support::advance(&mut sessions[0], |_| {});
    }
    release.send(()).expect("release");
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("worker exits");
    assert_eq!(retired, vec![false, false, true]);
}

#[test]
fn a_discarded_completion_turn_requeues_stop_until_a_turn_is_accepted() {
    use dotaoss_proto::{HeroId, Order, SlotId};
    let (mut local, mut sessions, _) = support::stationary_creep_encounter(HeroId::SHADOW_FIEND);
    let source = sessions[0].own_hero().expect("hero").id;
    let (requests, input) = mpsc::sync_channel(1);
    let (output, replies) = mpsc::sync_channel(1);
    let (ready, startup) = mpsc::channel();
    let (entered, waiting) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.insert("bots/bot_nevermore", b"local issued=false function Think() if not issued then local b=GetBot() local c=b:GetNearbyCreeps(1600,true) assert(#c>0) b:Action_AttackUnit(c[1],true) issued=true end end").expect("script");
    let config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    let worker = thread::Builder::new()
        .stack_size(crate::native::WORKER_STACK_SIZE)
        .spawn(move || {
            let (mut lua, _) = build(config, modules, Some(&input), None).expect("worker setup");
            ready.send(()).expect("ready");
            let mut held = false;
            run_with_reply_hook(&mut lua, input, output, |reply| {
                if !held
                    && reply.as_ref().is_ok_and(|turn| {
                        turn.bots.iter().any(|bot| {
                            bot.orders.iter().any(|order| {
                                order.unit_order()
                                    == Some(&Order::Move {
                                        target: dotaoss_proto::NavTarget::None,
                                    })
                            })
                        })
                    })
                {
                    held = true;
                    entered.send(()).expect("completion reached");
                    blocked
                        .recv_timeout(HANG_GUARD)
                        .expect("release completion");
                }
            });
        })
        .expect("thread");
    startup.recv_timeout(HANG_GUARD).expect("ready");
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    let mut waiting = Some(waiting);
    let mut late_completion = false;
    let mut stops = 0;
    let mut accepted_stop = None;
    for _ in 0..600 {
        let completion_due = !late_completion
            && sessions[0]
                .entity(source)
                .and_then(|unit| unit.last_damage_dealt)
                .is_some();
        native.timeout = HANG_GUARD;
        if completion_due {
            let ready = waiting.take().expect("one withheld completion");
            native.after_send = Some(Box::new(move |timeout| {
                ready
                    .recv_timeout(HANG_GUARD)
                    .expect("actual completion reaches the reply barrier");
                *timeout = Duration::ZERO;
            }));
        }
        let orders = match native.think(&sessions[0]) {
            Ok(turn) => {
                assert!(turn.failures.is_empty());
                turn.bots
                    .into_iter()
                    .flat_map(|bot| bot.orders)
                    .collect::<Vec<_>>()
            }
            Err(NativeError::Deadline) => {
                assert!(
                    completion_due,
                    "only the deliberately expired completion deadline may elapse"
                );
                late_completion = true;
                release.send(()).expect("release");
                Vec::new()
            }
            Err(error) => panic!("unexpected worker error: {error}"),
        };
        let stop_count = orders
            .iter()
            .filter(|order| {
                order.unit_order()
                    == Some(&Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    })
            })
            .count();
        stops += stop_count;
        if stop_count > 0 {
            accepted_stop.get_or_insert(sessions[0].current().expect("view").tick);
        }
        let orders: Vec<_> = orders
            .into_iter()
            .map(|order| crate::test_support::issue(&mut sessions[0], order))
            .collect();
        let streams = local.step(&[&orders, &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
        if accepted_stop.is_some_and(|tick| {
            sessions[0].current().expect("view").tick.index() > tick.index() + 60
        }) {
            break;
        }
    }
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("exit");
    assert!(
        late_completion,
        "the actual completion reply was withheld across the expired deadline"
    );
    assert_eq!(
        stops, 1,
        "the discarded completion must be retried exactly once"
    );
    assert!(
        sessions[0]
            .entity(source)
            .and_then(|unit| unit.last_attack_launched)
            .is_some()
    );
}

#[test]
fn live_and_recorded_calls_share_a_panic_guard() {
    assert_eq!(
        guarded_call(|| panic!("injected host failure")).unwrap_err(),
        NativeError::Panicked
    );
    assert!(guarded_call(|| Ok(TeamTurn::default())).is_ok());
}

#[test]
fn callback_failures_with_committed_orders_are_not_reported_as_discarded_turns() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = LuaTeam::new_measured(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: dotaoss_proto::HeroId::SHADOW_FIEND,
        }],
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
        true,
    )
    .unwrap();
    lua.add_script(SlotId::of::<0>(),crate::ScriptKind::Takeover,"callback_failure",b"function Think() GetBot():Action_MoveToLocation(Vector(1,2,0)); error('after committed move') end").unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert_eq!(turn.failures.len(), 1);
    assert_eq!(turn.bots[0].orders.len(), 1);
    let mut summary = crate::statistics::RunStatistics::default();
    record_turn(&mut summary, &turn, Verdict::Accepted);
    assert_eq!(summary.script_failures, 1);
    assert_eq!(summary.discarded.total, 0);
}

#[test]
fn request_capture_does_not_overwrite_worker_view_preparation_cost() {
    let mut turn = TeamTurn {
        statistics: Some(crate::statistics::TurnStatistics {
            capture_ns: 7,
            ..Default::default()
        }),
        ..Default::default()
    };
    account_request_capture(&mut turn, 11);
    let mut summary = crate::statistics::RunStatistics::default();
    record_turn(&mut summary, &turn, Verdict::Accepted);
    assert_eq!(turn.statistics.as_ref().unwrap().capture_ns, 18);
    assert_eq!(
        serde_json::to_value(&summary).unwrap()["capture_ns"]["max"].as_u64(),
        Some(18)
    );
}

#[test]
fn the_match_result_and_the_summary_count_one_ledger_and_keep_discarded_turns_apart() {
    let (requests, _input) = mpsc::sync_channel(1);
    let (_output, replies) = mpsc::sync_channel(1);
    let mut native = native_team(requests, replies, thread::spawn(|| {}), HANG_GUARD);
    native.statistics = Some(Default::default());
    let failure = || crate::ScriptFailure {
        slot: SlotId::of::<0>(),
        script: "test".to_owned(),
        phase: "Think",
        error: crate::engine::Error::Limit(crate::engine::Limit::FuelPerCall),
        fuel_budget: Some(crate::FuelBudgetClass::PerCall),
        fuel_exhaustions: 0,
        report: false,
    };
    let turn = TeamTurn {
        statistics: Some(crate::statistics::TurnStatistics::default()),
        hook_activity: crate::HookActivity {
            suppressed_team_errors: 3,
            suppressed_callback_errors: 7,
            ..Default::default()
        },
        failures: vec![failure(), failure()],
        ..Default::default()
    };
    native.settle(&turn, Verdict::Accepted);
    native.settle(&turn, Verdict::Discarded);
    native.settle(&turn, Verdict::Discarded);
    assert_eq!(
        native.failures(),
        FailureLedger {
            accepted: 12,
            discarded: 24
        }
    );
    let summary = native.statistics().expect("measured");
    assert_eq!(
        (summary.script_failures, summary.discarded_script_failures),
        (12, 24)
    );
}

#[test]
fn worker_limit_is_configurable_per_caller_and_rejects_zero() {
    let counter = AtomicUsize::new(0);
    // Custom tight cap of 2 allows 2 and rejects the 3rd until one drops.
    let p1 = WorkerPermit::acquire_from(&counter, Some(2)).expect("1st");
    let p2 = WorkerPermit::acquire_from(&counter, Some(2)).expect("2nd");
    assert!(matches!(
        WorkerPermit::acquire_from(&counter, Some(2)),
        Err(NativeError::Setup(_))
    ));
    drop(p1);
    let p3 = WorkerPermit::acquire_from(&counter, Some(2)).expect("after release");
    drop((p2, p3));
    assert_eq!(counter.load(Ordering::Acquire), 0);

    // Custom cap above the default 32 allows 36 and refuses the 37th.
    let mut high = Vec::new();
    for _ in 0..36 {
        high.push(WorkerPermit::acquire_from(&counter, Some(36)).expect("under 36"));
    }
    assert!(matches!(
        WorkerPermit::acquire_from(&counter, Some(36)),
        Err(NativeError::Setup(_))
    ));
    // Unlimited (`None`) still succeeds even while 36 permits are active.
    let extra = WorkerPermit::acquire_from(&counter, None).expect("unlimited");
    drop((high, extra));
    assert_eq!(counter.load(Ordering::Acquire), 0);

    // NativeConfig validates `Some(0)` as an invalid setup and accepts custom/unlimited caps.
    let make_cfg = || {
        NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: SlotId::of::<0>(),
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            }],
            crate::test_support::DEFAULT_KEYS,
        )
    };
    let mut zero_cfg = make_cfg();
    zero_cfg.max_workers = Some(0);
    assert!(matches!(
        NativeTeam::new(zero_cfg, ModuleBank::new(SCRIPT_LIMITS)),
        Err(NativeError::Setup(_))
    ));

    let mut unlimited_cfg = make_cfg();
    unlimited_cfg.max_workers = None;
    let worker =
        NativeTeam::new(unlimited_cfg, ModuleBank::new(SCRIPT_LIMITS)).expect("unlimited worker");
    drop(worker);
}

#[test]
fn deterministic_requests_share_team_memory_arc_and_skip_undo_checkpoints() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let session = &sessions[0];
    let expected_mem = session.team_memory().expect("team memory");
    assert_eq!(Arc::strong_count(expected_mem), 1);

    // Deterministic mode sends checkpoint=false and shares the TeamMemory Arc by pointer.
    let (requests, input) = mpsc::sync_channel::<Request>(1);
    let (output, replies) = mpsc::sync_channel(1);
    let expected_ptr = Arc::as_ptr(expected_mem) as usize;
    let worker = thread::spawn(move || {
        let req = input.recv().expect("deterministic request");
        assert!(
            !req.checkpoint,
            "deterministic turn must not request undo checkpoint"
        );
        assert!(!req.previous_discarded);
        assert_eq!(Arc::as_ptr(&req.memory) as usize, expected_ptr);
        assert_eq!(Arc::strong_count(&req.memory), 2);
        let tick = req.memory.tick().expect("tick").index();
        drop(req);
        output
            .send(Ok(marker_turn(tick)))
            .expect("send deterministic marker turn");
    });
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    native.deterministic = true;
    native.think(session).expect("deterministic turn");
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("worker exits");
    assert_eq!(
        Arc::strong_count(expected_mem),
        1,
        "worker releases its TeamMemory Arc clone"
    );

    // Live deadline mode sends checkpoint=true and still shares the TeamMemory Arc by pointer.
    let (requests, input) = mpsc::sync_channel::<Request>(1);
    let (output, replies) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let req = input.recv().expect("live request");
        assert!(
            req.checkpoint,
            "live deadline turn must request undo checkpoint"
        );
        assert_eq!(Arc::as_ptr(&req.memory) as usize, expected_ptr);
        let tick = req.memory.tick().expect("tick").index();
        drop(req);
        output
            .send(Ok(marker_turn(tick)))
            .expect("send live marker turn");
    });
    let mut native = native_team(requests, replies, worker, HANG_GUARD);
    native.deterministic = false;
    native.think(session).expect("live turn");
    let worker = native.worker.take().expect("worker");
    drop(native);
    worker.join().expect("worker exits");
    assert_eq!(Arc::strong_count(expected_mem), 1);
}
