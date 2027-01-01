//! Deterministic host-tick Pause, Disconnect Grace, Abandon, and Leave rules (Dota 7029).

use dotaoss_core::{DEMO_ID, map_of, preset_rules};
use dotaoss_proto::{
    HeroId, MatchLeave, Order, PAUSE_RESUME_TICKS, Pick, RejectReason, RulePreset, SlotId, Team,
    Vec2,
};
use dotaoss_testkit::draft_match::{
    AllPickTimings, DISCONNECT_ABANDON_TICKS, DraftSeat, DraftSetup, EARLY_PAUSE_BAN_TICKS,
    HostFact, Match, MatchAction, MatchCommand, MatchSecrets, MatchSetup, OrderDelay,
    PAUSE_COOLDOWN_TICKS, PAUSE_MAX_TICKS, PAUSE_MIN_TICKS, PAUSE_NORMAL_LOCK_TICKS, Phase,
    SubmitError,
};

use dotaoss_scenarios::helpers::{base_setup, submit};

fn four_player_fixed_setup(grace: Option<u32>, delays: Vec<OrderDelay>) -> MatchSetup {
    let mut setup = base_setup(
        RulePreset::Default,
        DraftSetup::Fixed(vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::AXE,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::SVEN,
            },
            Pick {
                slot: SlotId::of::<2>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId::of::<3>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
        ]),
    );
    setup.delays = delays;
    setup.disconnect_grace_ticks = grace;
    setup
}

#[test]
fn pause_enforces_7029_early_ban_cooldown_locks_resume_and_max_duration() {
    assert_eq!(EARLY_PAUSE_BAN_TICKS, 180 * 30);
    assert_eq!(PAUSE_COOLDOWN_TICKS, 300 * 30);
    assert_eq!(PAUSE_MIN_TICKS, 30);
    assert_eq!(PAUSE_NORMAL_LOCK_TICKS, 150);
    assert_eq!(PAUSE_RESUME_TICKS, 90);
    assert_eq!(PAUSE_MAX_TICKS, 300 * 30);

    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &four_player_fixed_setup(None, Vec::new()),
        &MatchSecrets::from_seed(401),
    )
    .expect("match");
    // Mark slot 1 as dummy to prove dummy seats NEVER bypass the 3:00 early pause ban.
    m.set_seat_flags(SlotId::of::<1>(), true, true);
    m.host(HostFact::Disconnected(SlotId::of::<1>()));
    m.step();

    // Early pause (< 3:00 post-horn) is blocked when no real player is disconnected.
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Match(MatchAction::Pause)
        ),
        Err(SubmitError::Order(RejectReason::NotReady))
    );
    assert_eq!(m.phase(), Phase::PreGame);

    // MatchAction::DebugPause bypasses early ban and freezes simulation ticks while host ticks keep advancing.
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Match(MatchAction::DebugPause),
    )
    .expect("debug pause action");
    let sim_before = m.sim_tick().expect("sim tick");
    let host_before = m.tick();
    assert!(matches!(
        m.phase(),
        Phase::Paused { by: Some(slot) } if slot == SlotId::of::<0>()
    ));

    // Gameplay orders are rejected with NotReady while paused.
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<2>(),
            MatchCommand::Unit {
                unit: None,
                order: Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(500, 500)),
                },
                queue: dotaoss_proto::QueueMode::Now,
            },
        ),
        Err(SubmitError::Order(RejectReason::NotReady))
    );

    // Advance 29 host ticks (< PAUSE_MIN_TICKS = 30): sim tick stays frozen, ally unpause refused.
    for _ in 0..29 {
        m.step();
    }
    assert_eq!(m.tick().index(), host_before.index() + 29);
    assert_eq!(m.sim_tick(), Some(sim_before));
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Match(MatchAction::Unpause)
        ),
        Err(SubmitError::Order(RejectReason::NotReady))
    );

    // Tick 30 reaches PAUSE_MIN_TICKS: enemy still locked (5s = 150 ticks), ally may unpause.
    m.step();
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<1>(),
            MatchCommand::Match(MatchAction::Unpause)
        ),
        Err(SubmitError::Order(RejectReason::NotReady))
    );
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Match(MatchAction::Unpause),
    )
    .expect("ally unpause starts 3s countdown");
    assert_eq!(
        m.pause_ticks_until_resume(),
        Some(PAUSE_RESUME_TICKS as u32)
    );

    // Advance 89 ticks: still paused with 1 tick left; tick 90 clears pause, tick 91 advances sim.
    for _ in 0..89 {
        m.step();
        assert!(matches!(m.phase(), Phase::Paused { .. }));
        assert_eq!(m.sim_tick(), Some(sim_before));
    }
    m.step();
    assert_eq!(m.phase(), Phase::PreGame);
    assert_eq!(m.sim_tick(), Some(sim_before));
    m.step();
    assert_eq!(
        m.sim_tick().map(|t| t.index()),
        Some(sim_before.index() + 1)
    );

    // Auto-resume triggers 3s countdown at PAUSE_MAX_TICKS (9,000 host ticks = 300 s).
    submit(
        &mut m,
        SlotId::of::<2>(),
        MatchCommand::Match(MatchAction::DebugPause),
    )
    .expect("second debug pause action");
    for _ in 0..(PAUSE_MAX_TICKS - 1) {
        m.step();
    }
    assert_eq!(m.pause_ticks_until_resume(), None);
    m.step();
    assert_eq!(
        m.pause_ticks_until_resume(),
        Some(PAUSE_RESUME_TICKS as u32)
    );
    for _ in 0..PAUSE_RESUME_TICKS {
        m.step();
    }
    assert_eq!(m.phase(), Phase::PreGame);
}

#[test]
fn pause_disconnect_episode_lock_is_shared_and_never_rearms() {
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &four_player_fixed_setup(None, Vec::new()),
        &MatchSecrets::from_seed(402),
    )
    .expect("match");
    m.step();

    m.host(HostFact::Disconnected(SlotId::of::<0>()));
    submit(
        &mut m,
        SlotId::of::<2>(),
        MatchCommand::Match(MatchAction::Pause),
    )
    .expect("pause allowed with real disconnect");
    let pause1 = m.pause().expect("active pause");
    assert_eq!(pause1.paused_by, Some(SlotId::of::<2>()));
    assert_eq!(pause1.unpause_lock, dotaoss_proto::Ticks::new(900));

    for _ in 0..PAUSE_MIN_TICKS {
        m.step();
    }
    submit(
        &mut m,
        SlotId::of::<2>(),
        MatchCommand::Match(MatchAction::Unpause),
    )
    .expect("unpause");
    for _ in 0..PAUSE_RESUME_TICKS {
        m.step();
    }
    assert_eq!(m.phase(), Phase::PreGame);
    m.step();
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<2>(),
            MatchCommand::Match(MatchAction::Pause)
        ),
        Err(SubmitError::Order(RejectReason::NotReady)),
        "seat 2 is on 5-minute pause cooldown"
    );

    m.host(HostFact::Disconnected(SlotId::of::<2>()));
    submit(
        &mut m,
        SlotId::of::<3>(),
        MatchCommand::Match(MatchAction::Pause),
    )
    .expect("seat 3 pauses");
    let lock2 = m.pause().expect("second pause").unpause_lock;
    assert_eq!(
        lock2,
        dotaoss_proto::Ticks::new(900 - (PAUSE_MIN_TICKS + u32::from(PAUSE_RESUME_TICKS) + 1)),
        "re-pause must reuse original disconnect episode deadline"
    );

    m.host(HostFact::Reconnected(SlotId::of::<0>()));
    m.host(HostFact::Reconnected(SlotId::of::<2>()));
    let after_reconnect = m.pause().expect("pause after reconnect");
    assert!(after_reconnect.unpause_lock.count() <= u32::from(PAUSE_NORMAL_LOCK_TICKS));
}

#[test]
fn disconnect_grace_abandons_at_exact_9000_sim_ticks_and_freezes_while_paused() {
    assert_eq!(DISCONNECT_ABANDON_TICKS, 5 * 60 * 30);

    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &four_player_fixed_setup(Some(DISCONNECT_ABANDON_TICKS), Vec::new()),
        &MatchSecrets::from_seed(403),
    )
    .expect("match");
    m.step();

    // First half of cumulative 5-minute grace (4,500 sim ticks).
    m.host(HostFact::Disconnected(SlotId::of::<1>()));
    for _ in 0..4_500 {
        m.step();
    }
    assert!(m.leaves().is_empty());
    assert_eq!(m.outcome(), None);

    // Pause for 50 host ticks: disconnect grace MUST NOT tick while paused.
    m.debug_pause(SlotId::of::<0>()).expect("debug pause");
    for _ in 0..50 {
        m.step();
    }
    assert!(m.leaves().is_empty());
    m.resume_debug_pause();

    // Reconnect for 10 sim ticks: grace does not advance while connected.
    m.host(HostFact::Reconnected(SlotId::of::<1>()));
    for _ in 0..10 {
        m.step();
    }
    assert!(m.leaves().is_empty());

    // Disconnect again: 4,499 more sim ticks -> alive (8,999 < 9,000); 9,000th sim tick -> abandoned + forfeit!
    m.host(HostFact::Disconnected(SlotId::of::<1>()));
    for _ in 0..4_499 {
        m.step();
    }
    assert!(m.leaves().is_empty());
    assert_eq!(m.outcome(), None);

    m.step();
    assert_eq!(m.leaves().len(), 1);
    assert_eq!(m.leaves()[0].slot, SlotId::of::<1>());
    let outcome = m
        .outcome()
        .expect("dire forfeited when sole player abandoned");
    assert_eq!(outcome.winner, Some(Team::Radiant));
    assert_eq!(m.forfeit_leaver(), Some(SlotId::of::<1>()));
}

#[test]
fn leave_in_draft_or_strategy_cancels_match_and_mid_match_forfeits_team() {
    let seats = vec![
        DraftSeat {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            bot: false,
            dummy: false,
        },
        DraftSeat {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            bot: false,
            dummy: false,
        },
    ];
    let mut draft_match = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(
            RulePreset::SoloMid,
            DraftSetup::AllPick(AllPickTimings::standard(seats)),
        ),
        &MatchSecrets::from_seed(404),
    )
    .expect("draft");
    draft_match.step();
    submit(
        &mut draft_match,
        SlotId::of::<1>(),
        MatchCommand::Match(MatchAction::Leave),
    )
    .expect("leave in draft");
    let cancelled = draft_match.outcome().expect("cancelled outcome");
    assert_eq!(cancelled.winner, None);
    assert_eq!(
        draft_match.leaves(),
        &[MatchLeave {
            slot: SlotId::of::<1>(),
            tick: dotaoss_proto::Tick::ZERO
        }]
    );

    let mut live = Match::new_with(
        &dotaoss_world::KITS,
        &four_player_fixed_setup(None, vec![OrderDelay { base: 3, jitter: 0 }; 4]),
        &MatchSecrets::from_seed(405),
    )
    .expect("live");
    live.step();
    submit(
        &mut live,
        SlotId::of::<1>(),
        MatchCommand::Unit {
            unit: None,
            order: Order::Buy {
                item: dotaoss_proto::ItemId::BOOTS,
            },
            queue: dotaoss_proto::QueueMode::Now,
        },
    )
    .expect("delayed order accepted before leave");
    submit(
        &mut live,
        SlotId::of::<1>(),
        MatchCommand::Match(MatchAction::Leave),
    )
    .expect("leave mid-match");
    assert_eq!(
        submit(
            &mut live,
            SlotId::of::<1>(),
            MatchCommand::Seat(dotaoss_proto::SeatOrder::Glyph),
        ),
        Err(SubmitError::Order(RejectReason::NotReady))
    );
    assert_eq!(
        live.pending_forfeit(),
        Some((Team::Radiant, SlotId::of::<1>()))
    );
    live.step();
    let outcome = live.outcome().expect("radiant forfeit victory");
    assert_eq!(outcome.winner, Some(Team::Radiant));
    assert_eq!(live.forfeit_leaver(), Some(SlotId::of::<1>()));
    assert_eq!(live.leaves()[0].tick, dotaoss_proto::Tick::new(1));
    assert!(live.leaves()[0].tick.index() < live.stats().duration.count());
}

#[test]
fn host_abandoned_pre_spawn_cancels_abandoned_blocks_say_and_both_team_abandon_ends_cleanly() {
    // 1. HostFact::Abandoned before spawn cancels the match cleanly (matching Leave).
    let seats = vec![
        DraftSeat::player(SlotId::of::<1>(), Team::Dire),
        DraftSeat::player(SlotId::of::<0>(), Team::Radiant),
    ];
    let mut pre = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(
            RulePreset::Default,
            DraftSetup::AllPick(AllPickTimings::standard(seats)),
        ),
        &MatchSecrets::from_seed(405),
    )
    .expect("unsorted seats sorted cleanly");
    pre.host(HostFact::Abandoned(SlotId::of::<0>()));
    let cancelled = pre.outcome().expect("cancelled on pre-spawn abandon");
    assert_eq!(cancelled.winner, None);
    assert_eq!(pre.leaves().len(), 1);
    assert_eq!(pre.leaves()[0].slot, SlotId::of::<0>());

    // 2. Both teams abandoning on the same tick via disconnect grace ends Match with winner: None,
    //    and an abandoned seat cannot submit Say.
    let mut both = Match::new_with(
        &dotaoss_world::KITS,
        &four_player_fixed_setup(Some(10), Vec::new()),
        &MatchSecrets::from_seed(406),
    )
    .expect("both");
    both.step();
    both.host(HostFact::Abandoned(SlotId::of::<2>()));
    assert_eq!(
        submit(
            &mut both,
            SlotId::of::<2>(),
            MatchCommand::Say(dotaoss_proto::Line {
                to: dotaoss_proto::Audience::All,
                body: dotaoss_proto::Body::Text("ghost".into()),
            }),
        ),
        Err(SubmitError::Chat(dotaoss_proto::SayRefusal::NotAllowed))
    );
    for slot in [SlotId::of::<0>(), SlotId::of::<1>(), SlotId::of::<3>()] {
        both.host(HostFact::Disconnected(slot));
    }
    for _ in 0..9 {
        both.step();
        assert_eq!(both.outcome(), None);
    }
    both.step();
    assert_eq!(both.pending_forfeit(), None);
    let draw = both
        .outcome()
        .expect("simultaneous both-team abandon ends match");
    assert_eq!(draw.winner, None);
}

/// Steps the match through a pause of `by` and the countdown that ends it.
fn pause_and_resume(m: &mut Match, by: SlotId) {
    submit(m, by, MatchCommand::Match(MatchAction::Pause)).expect("a pause left");
    for _ in 0..PAUSE_MIN_TICKS {
        m.step();
    }
    submit(m, by, MatchCommand::Match(MatchAction::Unpause)).expect("the pausing side resumes");
    for _ in 0..PAUSE_RESUME_TICKS {
        m.step();
    }
}

#[test]
#[ignore = "pv3 RED: a player may pause as often as the cooldown allows"]
fn a_player_may_pause_three_times_a_match() {
    let seats = [
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
        (Team::Radiant, HeroId::PUDGE),
    ];
    let picks = seats.iter().enumerate().map(|(index, &(team, hero))| Pick {
        slot: SlotId::new(index as u8).expect("slot"),
        team,
        hero,
    });
    let mut setup = base_setup(RulePreset::Default, DraftSetup::Fixed(picks.collect()));
    // Fifteen minutes of cooldowns pass faster on a map without lanes and camps.
    setup.map = DEMO_ID;
    setup.rules = preset_rules(map_of(DEMO_ID), RulePreset::Default);
    let mut m =
        Match::new_with(&dotaoss_world::KITS, &setup, &MatchSecrets::from_seed(23)).expect("match");
    m.step();
    // With a teammate gone a player may pause before the third minute too.
    m.host(HostFact::Disconnected(SlotId::of::<0>()));
    let pauser = SlotId::of::<2>();
    for _ in 0..3 {
        pause_and_resume(&mut m, pauser);
        for _ in 0..PAUSE_COOLDOWN_TICKS {
            m.step();
        }
    }
    assert_eq!(
        submit(&mut m, pauser, MatchCommand::Match(MatchAction::Pause)),
        Err(SubmitError::Order(RejectReason::NotReady))
    );
}
