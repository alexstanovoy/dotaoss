//! What a recording tells of the lobby it began in. Dota 7.42a (build 7029) replays hold the whole
//! hero selection: each ban and pick on the tick it was made, and the strategy time that follows.

use std::time::Duration;

use dotaoss_core::{CM_DRAFT_ORDER, DOTA_ID, DraftAction as CmRuleAction};
use dotaoss_proto::{
    AbilityDraftSnapshot, Audience, Body, CaptainsModeState, ClientMsg, DraftAction, HeroId,
    LobbySlot, PickPhase, PlayerId, ReplayRecord, Role, RulePreset, ServerMsg, SlotId, Team,
};
use dotaoss_testkit::host::{MemoryHost, ServerOpts, drain_replies, extract_welcome, send_msg};

use crate::{TICK, connect_and_hello, decode_replay_records, make_lockstep, opts, say};

/// Longer than the server waits between two broadcasts of its lobby, so that no step of a draft
/// is folded into the next one.
const STEP: Duration = Duration::from_millis(100);

/// One thing the opening of a recording tells.
enum Told {
    Lobby(Vec<LobbySlot>, PickPhase),
    Line(String),
}

fn seat(host: &mut MemoryHost, name: &str) -> (PlayerId, SlotId) {
    let peer = connect_and_hello(host, Role::Bot, name, None);
    let (slot, _) = extract_welcome(&drain_replies(host, peer)).expect("welcome");
    (peer, slot.expect("a seat"))
}

fn step(host: &mut MemoryHost, peer: PlayerId, action: DraftAction) {
    send_msg(host, peer, &ClientMsg::Draft(action));
    assert!(host.advance(STEP).expect("the lobby goes on").is_none());
}

/// Lets the lobby close, and the match begin.
fn begin(host: &mut MemoryHost, peers: &[PlayerId]) {
    for _ in 0..10 {
        assert!(host.advance(STEP).expect("the lobby closes").is_none());
        let begun = peers.iter().fold(false, |begun, &peer| {
            begun
                | drain_replies(host, peer)
                    .iter()
                    .any(|message| matches!(message, ServerMsg::MatchStart { .. }))
        });
        if begun {
            return;
        }
    }
    panic!("the match does not begin");
}

/// Ends the match by leaving it alone, and reads what its recording tells before the match starts.
fn opening(mut host: MemoryHost, peers: &[PlayerId]) -> Vec<Told> {
    for &peer in peers {
        host.rst(peer);
    }
    assert!(host.advance(Duration::ZERO).expect("the end").is_some());
    let recorded = decode_replay_records(&host.take_replay().expect("a recording").replay);
    let start = recorded
        .iter()
        .position(|record| matches!(record, ReplayRecord::Msg(ServerMsg::MatchStart { .. })))
        .expect("the match is in its recording");
    recorded
        .into_iter()
        .take(start)
        .filter_map(|record| match record {
            ReplayRecord::Msg(ServerMsg::LobbyState { slots, pick, .. }) => {
                Some(Told::Lobby(slots, *pick))
            }
            ReplayRecord::Heard(heard) => match heard.line.body {
                Body::Text(text) => Some(Told::Line(text)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn recorded_opts(seed: u64) -> ServerOpts {
    let mut opts = make_lockstep(opts(seed));
    opts.empty_after = Some(Duration::ZERO);
    opts
}

/// The heroes the seats hold, by seat.
fn heroes(slots: &[LobbySlot]) -> Vec<Option<HeroId>> {
    slots.iter().map(|slot| slot.hero).collect()
}

/// The distinct answers of `read` over the lobby states told, in order.
fn course<T: PartialEq>(
    told: &[Told],
    read: impl Fn(&[LobbySlot], &PickPhase) -> Option<T>,
) -> Vec<T> {
    let mut course: Vec<T> = told
        .iter()
        .filter_map(|told| match told {
            Told::Lobby(slots, pick) => read(slots, pick),
            Told::Line(_) => None,
        })
        .collect();
    course.dedup();
    course
}

#[test]
#[ignore = "pv3 RED: Dota 7.42a (7029) replays hold every pick of the hero selection as it is made; \
            dotaoss records nothing of the lobby before the match starts"]
fn a_recording_tells_each_pick_of_the_lobby_in_order() {
    let mut host = MemoryHost::new_recorded(recorded_opts(611)).expect("host");
    let (first, _) = seat(&mut host, "first");
    let (second, _) = seat(&mut host, "second");
    step(&mut host, first, DraftAction::PickHero(HeroId::AXE));
    step(&mut host, second, DraftAction::PickHero(HeroId::PUDGE));
    for peer in [first, second] {
        send_msg(
            &mut host,
            peer,
            &ClientMsg::Draft(DraftAction::SetReady(true)),
        );
    }
    begin(&mut host, &[first, second]);

    let told = opening(host, &[first, second]);

    let picked = course(&told, |slots, _| {
        let heroes = heroes(slots);
        heroes.iter().any(Option::is_some).then_some(heroes)
    });
    assert_eq!(
        picked,
        [
            vec![Some(HeroId::AXE), None],
            vec![Some(HeroId::AXE), Some(HeroId::PUDGE)],
        ]
    );
}

#[test]
#[ignore = "pv3 RED: a Dota 7.42a (7029) replay holds what is said during the hero selection among \
            its picks; a dotaoss recording has the line alone, with no pick on either side of it"]
fn a_line_said_in_the_lobby_stands_between_the_picks_around_it() {
    let mut host = MemoryHost::new_recorded(recorded_opts(612)).expect("host");
    let (first, _) = seat(&mut host, "first");
    let (second, _) = seat(&mut host, "second");
    step(&mut host, first, DraftAction::PickHero(HeroId::AXE));
    send_msg(&mut host, second, &say(Audience::All, "an Axe, really"));
    step(&mut host, second, DraftAction::PickHero(HeroId::PUDGE));
    for peer in [first, second] {
        send_msg(
            &mut host,
            peer,
            &ClientMsg::Draft(DraftAction::SetReady(true)),
        );
    }
    begin(&mut host, &[first, second]);

    let told = opening(host, &[first, second]);

    let line = told
        .iter()
        .position(|told| matches!(told, Told::Line(text) if text == "an Axe, really"))
        .expect("the line is recorded");
    let picked = |told: &[Told]| {
        course(told, |slots, _| {
            Some(heroes(slots).iter().flatten().count())
        })
        .last()
        .copied()
    };
    assert_eq!(
        [picked(&told[..line]), picked(&told[line..])],
        [Some(1), Some(2)]
    );
}

#[test]
#[ignore = "pv3 RED: a Dota 7.42a (7029) replay shows the strategy time between the last pick and \
            the match; a dotaoss recording has no trace of it"]
fn a_recording_tells_of_the_strategy_time() {
    let mut options = recorded_opts(613);
    options.tactical_time = Duration::from_secs(30);
    let mut host = MemoryHost::new_recorded(options).expect("host");
    // A match of bots alone has no strategy time.
    let human = connect_and_hello(&mut host, Role::Player, "human", None);
    let (bot, _) = seat(&mut host, "bot");
    for (peer, hero) in [(human, HeroId::AXE), (bot, HeroId::PUDGE)] {
        step(&mut host, peer, DraftAction::PickHero(hero));
        step(&mut host, peer, DraftAction::SetReady(true));
    }
    let mut live = Vec::new();
    for _ in 0..40 {
        assert!(host.advance(Duration::from_secs(1)).expect("on").is_none());
        let _ = drain_replies(&mut host, bot);
        for message in drain_replies(&mut host, human) {
            match message {
                ServerMsg::LobbyState { pick, .. } => {
                    live.push(matches!(*pick, PickPhase::Tactical { .. }));
                }
                ServerMsg::Ping => {
                    let _ = send_msg(&mut host, human, &ClientMsg::Pong);
                }
                _ => {}
            }
        }
        send_msg(&mut host, bot, &ClientMsg::Pong);
    }
    assert!(live.contains(&true), "the seats were in the strategy time");

    let told = opening(host, &[human, bot]);

    let strategy = course(&told, |_, pick| {
        Some(matches!(pick, PickPhase::Tactical { .. }))
    });
    assert_eq!(strategy.last(), Some(&true));
}

/// The bans and picks of a Captains Mode draft, in the order they were made, and by which side.
fn captains_course(told: &[Told]) -> Vec<(CmRuleAction, Team, HeroId)> {
    let states = course(told, |_, pick| match pick {
        PickPhase::CaptainsMode(state) => Some(CaptainsModeState::clone(state)),
        _ => None,
    });
    let mut made = Vec::new();
    let mut seen = [0; 3];
    for state in &states {
        let lists = [&state.bans, &state.radiant_picks, &state.dire_picks];
        for (index, list) in lists.into_iter().enumerate() {
            for &hero in list.iter().skip(seen[index]) {
                let turn = CM_DRAFT_ORDER[made.len()];
                let side = match index {
                    0 => turn.side.team(state.first_pick),
                    1 => Team::Radiant,
                    _ => Team::Dire,
                };
                made.push((turn.action, side, hero));
            }
            seen[index] = list.len();
        }
    }
    made
}

#[test]
#[ignore = "pv3 RED: a Dota 7.42a (7029) replay of Captains Mode holds its fourteen bans and ten \
            picks in the order the captains made them; a dotaoss recording has none"]
fn a_recording_of_captains_mode_tells_every_ban_and_pick_in_order() {
    let mut options = recorded_opts(614);
    options.map = DOTA_ID;
    options.rules = RulePreset::CaptainsMode;
    options.players = 10;
    options.same_heroes = false;
    let mut host = MemoryHost::new_recorded(options).expect("host");
    let seats: Vec<_> = (0..10)
        .map(|index| seat(&mut host, &format!("seat{index}")))
        .collect();
    assert!(host.advance(STEP).expect("the draft opens").is_none());
    let first_pick = drain_replies(&mut host, seats[0].0)
        .into_iter()
        .find_map(|message| match message {
            ServerMsg::LobbyState { pick, .. } => match *pick {
                PickPhase::CaptainsMode(state) => Some(state.first_pick),
                _ => None,
            },
            _ => None,
        })
        .expect("the draft is open");
    let captains = [seats[0], seats[1]];
    for (peer, slot) in captains {
        step(
            &mut host,
            peer,
            DraftAction::SetCaptain(slot.seat().expect("a seat")),
        );
    }
    let mut made = Vec::new();
    for (index, turn) in CM_DRAFT_ORDER.iter().enumerate() {
        let side = turn.side.team(first_pick);
        let (captain, _) = captains[usize::from(side == Team::Dire)];
        let hero = HeroId(index as u16);
        step(
            &mut host,
            captain,
            match turn.action {
                CmRuleAction::Ban(_) => DraftAction::Ban(hero),
                CmRuleAction::Pick(_) => DraftAction::Draft(hero),
            },
        );
        made.push((turn.action, side, hero));
    }
    for (side, first_seat) in [(Team::Radiant, 0), (Team::Dire, 1)] {
        let pool = made
            .iter()
            .filter(|(action, team, _)| *team == side && matches!(action, CmRuleAction::Pick(_)));
        for (index, (_, _, hero)) in pool.enumerate() {
            let (peer, _) = seats[first_seat + 2 * index];
            send_msg(
                &mut host,
                peer,
                &ClientMsg::Draft(DraftAction::PickHero(*hero)),
            );
        }
    }
    let peers: Vec<_> = seats.iter().map(|(peer, _)| *peer).collect();
    begin(&mut host, &peers);

    let told = opening(host, &peers);

    assert_eq!(captains_course(&told), made);
}

/// How many heroes and abilities of the pool are taken.
fn taken(snapshot: &AbilityDraftSnapshot) -> usize {
    let heroes = snapshot.pool.heroes.iter().map(|slot| slot.taken_by);
    let abilities = snapshot.pool.abilities.iter().map(|slot| slot.taken_by);
    heroes.chain(abilities).flatten().count()
}

#[test]
#[ignore = "pv3 RED: a Dota 7.42a replay of Ability Draft holds which player took which ability, \
            turn by turn; a dotaoss recording has none of the turns"]
fn a_recording_of_an_ability_draft_tells_every_turn_of_it() {
    let mut options = recorded_opts(615);
    options.ability_draft = true;
    options.same_heroes = false;
    options.players = 10;
    let mut host = MemoryHost::new_recorded(options).expect("host");
    let peers: Vec<_> = (0..10)
        .map(|index| seat(&mut host, &format!("seat{index}")).0)
        .collect();
    let mut live: Vec<usize> = Vec::new();
    let mut started = false;
    // Every turn runs out: the server takes something for the seat, once in seven seconds.
    for _ in 0..500 {
        assert!(host.advance(Duration::from_secs(1)).expect("on").is_none());
        for &peer in &peers {
            for message in drain_replies(&mut host, peer) {
                match message {
                    ServerMsg::LobbyState { pick, .. } => {
                        if let PickPhase::AbilityDraft(snapshot) = *pick {
                            live.push(taken(&snapshot));
                        }
                    }
                    ServerMsg::MatchStart { .. } => started = true,
                    ServerMsg::Ping => {
                        let _ = send_msg(&mut host, peer, &ClientMsg::Pong);
                    }
                    _ => {}
                }
            }
        }
        if started {
            break;
        }
    }
    assert!(started, "the draft ends");
    assert!(host.advance(TICK).expect("the first tick").is_none());
    live.dedup();
    assert!(live.len() > 40, "the seats saw the turns: {live:?}");

    let told = opening(host, &peers);

    let recorded = course(&told, |_, pick| match pick {
        PickPhase::AbilityDraft(snapshot) => Some(taken(snapshot)),
        _ => None,
    });
    let turns: Vec<usize> = (0..=*live.iter().max().expect("turns")).collect();
    assert_eq!(recorded, turns);
}
