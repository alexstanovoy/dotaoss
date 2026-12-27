use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::{IssuedOrder, MatchStatic, Seated, SessionOptions, Transport};
use dotaoss_lua::native::{NativeConfig, NativeTeam, play_team};
use dotaoss_lua::{BotSeat, Limits, ModuleBank};
use dotaoss_proto::{
    ClientMsg, HeroId, Order, OutgoingOrder, PlayerId, ServerMsg, SlotId, Team, TickMode, Vec2,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

struct LocalTransport {
    local: dotaoss_world::local::LocalMatch,
    queue: VecDeque<ServerMsg>,
    opponent: BotSession,
    pending: Vec<OutgoingOrder>,
    sent: Arc<Mutex<Vec<Order>>>,
}
impl Transport for LocalTransport {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        Ok(self.queue.pop_front())
    }
    fn send(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        match message {
            ClientMsg::Order {
                seq,
                unit,
                order,
                seen: Some(seen),
                queue,
                layout,
            } => {
                self.sent.lock().expect("trace").push(*order);
                self.pending.push(OutgoingOrder {
                    seq: *seq,
                    order: dotaoss_proto::RecordedOrder::Unit {
                        unit: *unit,
                        order: *order,
                        queue: *queue,
                    },
                    seen: *seen,
                    layout: *layout,
                });
            }
            ClientMsg::SeatOrder {
                seq,
                order,
                seen: Some(seen),
            } => {
                self.pending.push(OutgoingOrder {
                    seq: *seq,
                    order: dotaoss_proto::RecordedOrder::Seat(*order),
                    seen: *seen,
                    layout: None,
                });
            }
            ClientMsg::Ack { .. } => {
                if self
                    .queue
                    .iter()
                    .any(|message| matches!(message, ServerMsg::MatchOver { .. }))
                {
                    return Ok(());
                }
                let order = support::issue(
                    &mut self.opponent,
                    IssuedOrder::hero(Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(9216, 9216)),
                    }),
                );
                let streams = self.local.step(&[&self.pending, &[order]]).expect("step");
                self.pending.clear();
                for (index, stream) in streams.into_iter().enumerate() {
                    if index == 0 {
                        self.queue.extend(stream);
                    } else {
                        support::fold(&mut self.opponent, stream);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
#[test]
fn process_driver_folds_real_streams_and_sends_orders_and_acknowledgements_to_match_end() {
    let (transport, seated, _) = fixture();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .insert("bots/bot_nevermore", include_bytes!("../scripts/duel.lua"))
        .expect("source");
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.think_timeout = std::time::Duration::from_secs(10);
    let mut worker = NativeTeam::new(config, modules).expect("worker");
    let result = play_team(vec![(transport, seated)], &mut worker).expect("driver");
    assert_eq!(result.outcomes.len(), 1);
    assert!(result.orders_sent > 0);
    assert_eq!(result.hook_activity.initializations, 1);
    assert!(result.hook_activity.scripted > 0);
    assert_eq!(result.hook_activity.native, 0);
    assert_eq!(worker.deadline_ticks(), 0);
    assert_eq!(result.script_failures, 0);
    assert!(!result.retired);
}

fn fixture() -> (LocalTransport, Seated, Arc<Mutex<Vec<Order>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (local, mut streams) = support::opening(&[Team::Radiant, Team::Dire]);
    let ServerMsg::MatchStart { info } = &streams[1][0] else {
        panic!("start")
    };
    let mut opponent = BotSession::seat(
        MatchStatic::new(info).expect("statics"),
        SlotId::of::<1>(),
        Some(HeroId::SHADOW_FIEND),
        SessionOptions::default(),
    )
    .expect("session");
    support::fold(&mut opponent, streams[1].iter().skip(1).cloned());
    let transport = LocalTransport {
        local,
        queue: std::mem::take(&mut streams[0]).into(),
        opponent,
        pending: Vec::new(),
        sent: sent.clone(),
    };
    let seated = Seated {
        player: PlayerId(1),
        slot: SlotId::of::<0>(),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        hero: Some(HeroId::SHADOW_FIEND),
        rejoin: None,
    };
    (transport, seated, sent)
}

#[test]
fn a_retired_team_stands_through_ordinary_stop_orders() {
    let (transport, seated, sent) = fixture();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .insert(
            "bots/bot_nevermore",
            b"function Think() GetBot():Action_AttackMove(Vector(0,0,0)) end",
        )
        .expect("source");
    let config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    )
    .with_live_deadline(std::time::Duration::ZERO);
    let mut worker = NativeTeam::new(config, modules).expect("worker");
    let result = play_team(vec![(transport, seated)], &mut worker).expect("driver");
    assert!(result.retired);
    let sent = sent.lock().expect("trace");
    assert!(!sent.is_empty(), "retirement sends ordinary stop orders");
    assert!(
        sent.iter().all(|order| matches!(
            order,
            Order::Move {
                target: dotaoss_proto::NavTarget::None
            }
        )),
        "late script orders are never committed"
    );
}

#[test]
fn process_driver_counts_all_team_hook_errors_while_reporting_the_first() {
    let (transport, seated, _) = fixture();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules
        .insert("bots/bot_nevermore", include_bytes!("../scripts/duel.lua"))
        .expect("takeover");
    modules.insert("bots/team_desires",b"local frame=0 local function fail(name) if frame==1 then error(name) end end function TeamThink() frame=frame+1 fail('first team error') end function UpdatePushLaneDesires() fail('push error') end function UpdateDefendLaneDesires() fail('defend error') end function UpdateFarmLaneDesires() fail('farm error') end function UpdateRoamDesire() fail('roam error') end function UpdateRoshanDesire() fail('roshan error') end").expect("team source");
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.think_timeout = std::time::Duration::from_secs(10);
    let mut worker = NativeTeam::new(config, modules).expect("worker");
    let result = play_team(vec![(transport, seated)], &mut worker).expect("driver");
    assert_eq!(result.hook_activity.suppressed_team_errors, 5);
    assert_eq!(
        result.script_failures, 6,
        "all six first-frame team errors must reach match accounting"
    );
    assert_eq!(worker.deadline_ticks(), 0);
    assert!(!result.retired);
}

/// A play call reports the failures of its own turns, as every other outcome field: one of an
/// earlier think on the same team stays in the team's lifetime count only.
#[test]
fn a_play_call_counts_only_the_script_failures_of_its_own_turns() {
    let (transport, seated, _) = fixture();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    let source = [
        include_bytes!("../scripts/duel.lua").as_slice(),
        b"\nlocal duel, failed = Think, false\n\
          function Think() if not failed then failed = true error('once', 0) end return duel() end\n",
    ]
    .concat();
    modules
        .insert("bots/bot_nevermore", &source)
        .expect("source");
    let mut config = NativeConfig::new(
        Team::Radiant,
        vec![BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        support::DEFAULT_KEYS,
    );
    config.think_timeout = std::time::Duration::from_secs(10);
    config.statistics = true;
    let mut worker = NativeTeam::new(config, modules).expect("worker");
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let earlier = worker.think(&sessions[0]).expect("an earlier think");
    assert_eq!(earlier.failures.len(), 1);
    let result = play_team(vec![(transport, seated)], &mut worker).expect("driver");
    assert!(result.hook_activity.scripted > 0);
    assert_eq!(result.script_failures, 0, "this call's turns ran clean");
    assert_eq!(worker.failures().accepted, 1);
    assert_eq!(worker.statistics().expect("measured").script_failures, 1);
}

#[test]
fn a_mixed_match_team_is_rejected_before_any_controller_or_orders() {
    struct Opening(VecDeque<ServerMsg>);
    impl Transport for Opening {
        fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
            Ok(self.0.pop_front())
        }
        fn send(&mut self, _: &ClientMsg) -> std::io::Result<()> {
            panic!("a mixed team must never acknowledge or issue commands")
        }
    }

    let (_, streams) = support::opening(&[Team::Radiant, Team::Radiant, Team::Dire]);
    let connections = streams
        .into_iter()
        .take(2)
        .enumerate()
        .map(|(index, mut stream)| {
            let ServerMsg::MatchStart { info } = &mut stream[0] else {
                panic!("match terms")
            };
            info.match_id += index as u64;
            let seat = Seated {
                player: PlayerId(index as u32 + 1),
                slot: SlotId::new(index as u8).expect("slot"),
                tick_rate: info.tick_rate,
                mode: info.mode,
                hero: Some(HeroId::SHADOW_FIEND),
                rejoin: None,
            };
            (Opening(stream.into()), seat)
        })
        .collect();
    let err = dotaoss_bot_sdk::play::drive(connections, &[], None, |_, _| panic!("mixed matches"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "connections belong to different teams or matches"
    );
}
