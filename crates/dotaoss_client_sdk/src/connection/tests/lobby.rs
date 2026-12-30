use std::cell::Cell;
use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use crate::{
    LobbyEvent, LobbyLink, LobbyTiming, TimedTransport, Transport, join_seat, wait_for_start,
};
use dotaoss_proto::{
    CaptainsModePhase, CaptainsModeState, ClientMsg, DraftAction, GameSpan, HeroId, LobbySlot,
    Pick, PickPhase, PlayerId, Role, SeatKey, ServerMsg, SlotId, Team, TickMode,
};

struct Script<'a> {
    clock: &'a Cell<Duration>,
    input: VecDeque<(Duration, ServerMsg)>,
    sent: Vec<ClientMsg>,
}

impl<'a> Script<'a> {
    fn new(clock: &'a Cell<Duration>, id: u8) -> Self {
        let welcome = ServerMsg::Welcome {
            player_id: PlayerId(u32::from(id) + 1),
            slot: Some(SlotId::new(id).expect("script seat slot fits")),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            rejoin: SeatKey([0; 32]),
        };
        Self {
            clock,
            input: [(Duration::ZERO, welcome)].into(),
            sent: vec![],
        }
    }
}

impl Transport for Script<'_> {
    fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        Ok(self.input.pop_front().map(|(_, msg)| msg))
    }
    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        self.sent.push(msg.clone());
        Ok(())
    }
}

impl TimedTransport for Script<'_> {
    fn recv_timeout(&mut self, wait: Duration) -> io::Result<Option<ServerMsg>> {
        let due = self.clock.get() + wait;
        if let Some(&(at, _)) = self.input.front()
            && at <= due
        {
            self.clock.set(at);
            return self.recv();
        }
        self.clock.set(due);
        Ok(None)
    }
}

fn lobby(pick: PickPhase) -> ServerMsg {
    ServerMsg::LobbyState {
        slots: (0..2)
            .map(|n| LobbySlot {
                slot: SlotId::new(n).expect("lobby slot fits"),
                team: Team::Radiant,
                name: "seat".into(),
                role: Some(Role::Bot),
                hero: None,
                ready: false,
            })
            .collect(),
        heroes: vec![HeroId::PUDGE, HeroId::SHADOW_FIEND],
        same_heroes: false,
        pick: Box::new(pick),
    }
}

fn cm() -> PickPhase {
    PickPhase::CaptainsMode(Box::new(CaptainsModeState {
        phase: CaptainsModePhase::CaptainPick,
        first_pick: Team::Radiant,
        radiant_captain: None,
        dire_captain: None,
        bans: vec![],
        radiant_picks: vec![],
        dire_picks: vec![],
        phase_left: GameSpan::from_millis(2000),
        radiant_reserve: GameSpan::ZERO,
        dire_reserve: GameSpan::ZERO,
    }))
}

#[test]
fn a_draft_uses_the_injected_deadline_and_caps_the_last_frame_wait() {
    let timing = LobbyTiming {
        timeout: Duration::from_millis(100),
        captains_timeout: Duration::from_millis(180),
        ability_draft_timeout: Duration::from_millis(220),
        ..Default::default()
    };
    let ad = PickPhase::AbilityDraft(Box::new(dotaoss_proto::AbilityDraftSnapshot {
        pool: dotaoss_proto::AbilityDraftPool::default(),
        seats: Vec::new(),
        round: 1,
        turn: 1,
        active_slot: Some(SlotId::of::<0>()),
        left: GameSpan::from_millis(7_000),
    }));
    for (pick, limit, frames) in [
        (PickPhase::Waiting, timing.timeout, 2),
        (cm(), timing.captains_timeout, 3),
        (ad, timing.ability_draft_timeout, 4),
    ] {
        let clock = Cell::new(Duration::ZERO);
        let mut link = Script::new(&clock, 0);
        let seat = join_seat(&mut link, Role::Bot, "one", None).unwrap();
        assert!(matches!(link.sent.as_slice(), [ClientMsg::Hello { .. }]));
        link.input.push_back((Duration::ZERO, lobby(pick.clone())));
        let mut decisions = Vec::new();
        let error = wait_for_start(
            &mut [(link, seat)],
            timing,
            || clock.get(),
            |event, lobby, _| {
                assert_eq!(lobby.pick, pick);
                if event == LobbyEvent::Frame {
                    decisions.push(clock.get());
                }
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(error.to_string(), "timed out waiting for match start");
        assert_eq!(clock.get(), limit);
        assert_eq!(
            decisions,
            (0..frames)
                .map(|index| Duration::from_millis(67 * index))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn joined_seats_each_receive_one_start_before_their_own_next_message() {
    let clock = Cell::new(Duration::ZERO);
    let mut connections = Vec::new();
    let mut info = super::weight::empty_match_info();
    info.picks = [HeroId::PUDGE, HeroId::SHADOW_FIEND]
        .into_iter()
        .enumerate()
        .map(|(n, hero)| Pick {
            slot: SlotId::new(n as u8).expect("pick slot fits"),
            team: Team::Radiant,
            hero,
        })
        .collect();
    let start = ServerMsg::MatchStart {
        info: Box::new(info.clone()),
    };
    for id in 0..2 {
        let mut link = Script::new(&clock, id);
        let seat = join_seat(&mut link, Role::Bot, "seat", None).unwrap();
        if id == 0 {
            link.input.push_back((Duration::ZERO, lobby(cm())));
        }
        link.input
            .push_back((Duration::from_millis(15), start.clone()));
        link.input.push_back((
            Duration::from_millis(16),
            ServerMsg::Echo { id: u32::from(id) },
        ));
        connections.push((link, seat));
    }
    let mut events = Vec::new();
    let received = wait_for_start(
        &mut connections,
        LobbyTiming::default(),
        || clock.get(),
        |event, lobby, links| {
            events.push(event);
            if event == LobbyEvent::Frame && lobby.cm_state().is_some() {
                links[1].0.send(&ClientMsg::Draft(DraftAction::SetCaptain(
                    dotaoss_proto::SeatSlot::of::<1>(),
                )))?;
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(events, [LobbyEvent::Updated, LobbyEvent::Frame]);
    assert_eq!(
        connections[1].0.sent.last(),
        Some(&ClientMsg::Draft(DraftAction::SetCaptain(
            dotaoss_proto::SeatSlot::of::<1>()
        )))
    );
    assert_eq!(received, info);
    for (mut transport, seat) in LobbyLink::resume(connections, received) {
        assert_eq!(transport.recv().unwrap(), Some(start.clone()));
        assert_eq!(
            transport.recv().unwrap(),
            Some(ServerMsg::Echo {
                id: u32::from(seat.slot.index())
            })
        );
        assert_eq!(transport.recv().unwrap(), None);
    }
}

#[test]
fn refusal_ends_the_draft_before_a_decision() {
    let clock = Cell::new(Duration::ZERO);
    let mut link = Script::new(&clock, 0);
    let seat = join_seat(&mut link, Role::Bot, "one", None).unwrap();
    link.input.push_back((
        Duration::ZERO,
        ServerMsg::Refused {
            reason: dotaoss_proto::RejectReason::NotAdmitted,
        },
    ));
    let err = wait_for_start(
        &mut [(link, seat)],
        LobbyTiming::default(),
        || clock.get(),
        |_, _, _| Ok(()),
    )
    .unwrap_err();
    assert_eq!(err.to_string(), "lobby refused seat: NotAdmitted");
}

#[test]
fn a_repeat_lobby_does_not_buy_more_time() {
    let clock = Cell::new(Duration::ZERO);
    let mut link = Script::new(&clock, 0);
    let seat = join_seat(&mut link, Role::Bot, "one", None).unwrap();
    for ms in [0, 20, 40, 60, 80, 100] {
        link.input
            .push_back((Duration::from_millis(ms), lobby(PickPhase::Waiting)));
    }
    let mut updates = 0;
    let error = wait_for_start(
        &mut [(link, seat)],
        LobbyTiming {
            timeout: Duration::from_millis(100),
            ..Default::default()
        },
        || clock.get(),
        |event, _, _| {
            if event == LobbyEvent::Updated {
                updates += 1;
            }
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(updates, 5);
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(clock.get(), Duration::from_millis(100));
}

#[test]
fn lobby_timing_derives_deadlines_and_frame_cadence_from_match_rules() {
    let default = LobbyTiming::default();
    let grace = crate::DEFAULT_IO_TIMEOUT * 3;
    let expected_standard = Duration::from_secs(
        dotaoss_core::rules::PICK_SECS
            + dotaoss_core::rules::PICK_PENALTY_SECS
            + dotaoss_core::rules::TACTICAL_SECS,
    ) + grace;
    let expected_cm_steps_ms: u64 = dotaoss_core::CM_DRAFT_ORDER
        .iter()
        .map(|step| u64::from(step.base_ms))
        .sum();
    let expected_cm_draft = Duration::from_millis(
        u64::from(dotaoss_core::CM_INTRO_MS)
            + u64::from(dotaoss_core::CM_CAPTAIN_PICK_MS)
            + expected_cm_steps_ms
            + 2 * u64::from(dotaoss_core::CM_RESERVE_MS)
            + u64::from(dotaoss_core::CM_HERO_ASSIGN_MS),
    );
    let expected_cm = expected_cm_draft
        + Duration::from_secs(dotaoss_core::rules::CAPTAINS_MODE_TACTICAL_SECS)
        + grace;

    assert_eq!(crate::captains_mode_draft_duration(), expected_cm_draft);
    assert_eq!(default.timeout, expected_standard);
    assert_eq!(default.captains_timeout, expected_cm);
    assert_eq!(default.frame, Duration::from_millis(67));
    assert_eq!(
        LobbyTiming::for_tick_rate(dotaoss_proto::TickRate::new(20).unwrap()).frame,
        Duration::from_millis(100)
    );
    assert_eq!(
        LobbyTiming::for_tick_rate(dotaoss_proto::TickRate::new(60).unwrap()).frame,
        Duration::from_millis(34)
    );
}

#[test]
fn captains_mode_lobby_timing_accommodates_full_draft_and_sixty_second_strategy() {
    let clock = Cell::new(Duration::ZERO);
    let mut link = Script::new(&clock, 0);
    let seat = join_seat(&mut link, Role::Bot, "one", None).unwrap();
    let mut info = super::weight::empty_match_info();
    info.picks = vec![Pick {
        slot: SlotId::of::<0>(),
        team: Team::Radiant,
        hero: HeroId::PUDGE,
    }];
    let full_draft_and_strategy = crate::captains_mode_draft_duration() + Duration::from_secs(60);
    assert_eq!(full_draft_and_strategy, Duration::from_secs(980 + 60));

    link.input.push_back((Duration::ZERO, lobby(cm())));
    link.input.push_back((
        full_draft_and_strategy,
        ServerMsg::MatchStart {
            info: Box::new(info.clone()),
        },
    ));

    let received = wait_for_start(
        &mut [(link, seat)],
        LobbyTiming::default(),
        || clock.get(),
        |_, _, _| Ok(()),
    )
    .expect("full 980s Captains Mode draft + 60s tactical phase must not time out");
    assert_eq!(received, info);
    assert_eq!(clock.get(), full_draft_and_strategy);
}
