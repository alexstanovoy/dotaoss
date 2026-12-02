use std::{
    io,
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{Builder, Scope},
};

use bota_client_core::{ClientSession, MatchStatic, SessionOptions, SharedTeamView};
use bota_proto::{Line, OutgoingOrder, Pick, ServerMsg, Team, WorldView};
use bota_server::local::LocalMessage;

use super::{Result, TEAMS, binding, draft::Pack, options::Options};
use crate::{LocalSeatTick, LuaTeam, native::WORKER_STACK_SIZE, statistics::cpu_now};

pub(super) struct Input {
    pub streams: Vec<Vec<LocalMessage>>,
    pub terminal: bool,
}

#[derive(Default)]
pub(super) struct SeatOrders {
    pub orders: Vec<OutgoingOrder>,
    pub lines: Vec<Line>,
}

#[derive(Default)]
pub(super) struct Reply {
    pub retired: Option<Arc<WorldView>>,
    pub seats: Vec<SeatOrders>,
    pub fuel: u64,
    pub exhaustions: u64,
    pub exhaustions_by_class: crate::FuelExhaustionsByClass,
    pub failures: u64,
    pub rejections: u64,
    pub cpu_ns: u64,
}

pub(super) struct TeamHost {
    lua: LuaTeam,
    sessions: Vec<ClientSession>,
}

impl TeamHost {
    fn new(
        team: Team,
        pack: Pack,
        picks: &[Pick],
        statics: Arc<MatchStatic>,
        options: &Options,
    ) -> Result<Self> {
        let sessions = picks
            .iter()
            .filter(|pick| pick.team == team)
            .map(|pick| {
                ClientSession::seat(
                    statics.clone(),
                    pick.slot,
                    Some(pick.hero),
                    SessionOptions::default(),
                )
            })
            .collect::<std::result::Result<_, _>>()?;
        let lua = pack.gameplay(options)?;
        Ok(Self { lua, sessions })
    }

    fn turn(&mut self, input: Input) -> Result<Reply> {
        let began = cpu_now();
        let retired = self.sessions[0].previous_arc().cloned();
        let (view, messages, rejections) = self.frame(input.streams)?;
        if input.terminal {
            self.lua
                .fold_local_tick(&view, &mut self.sessions, messages)
                .map_err(binding)?;
            return Ok(Reply {
                retired,
                rejections,
                ..Reply::default()
            });
        }
        let (_, before) = self.lua.arena_fuel();
        let before_by_class = self.lua.arena_fuel_by_class();
        let turn = self
            .lua
            .think_local_tick(&view, &mut self.sessions, messages)
            .map_err(binding)?;
        let (fuel, total) = self.lua.arena_fuel();
        let exhaustions_by_class = self
            .lua
            .arena_fuel_by_class()
            .saturating_sub(before_by_class);
        let failures = turn.failure_count();
        let seats = self
            .sessions
            .iter_mut()
            .zip(turn.bots)
            .map(|(session, bot)| {
                if session.slot() != Some(bot.slot) {
                    return Err("Lua orders do not match slot order".into());
                }
                let mut orders = Vec::new();
                for order in bot.orders {
                    if crate::native::delivery(session, order) == crate::native::Delivery::Send {
                        orders.push(session.issue(order)?);
                    }
                }
                if session.end_turn() != Some(view.tick()) {
                    return Err("local session did not acknowledge its turn".into());
                }
                Ok(SeatOrders {
                    orders,
                    lines: bot.chat,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Reply {
            retired,
            seats,
            fuel,
            exhaustions: total - before,
            exhaustions_by_class,
            failures,
            rejections,
            cpu_ns: cpu_now() - began,
        })
    }

    fn frame(
        &self,
        streams: Vec<Vec<LocalMessage>>,
    ) -> Result<(SharedTeamView, Vec<LocalSeatTick>, u64)> {
        if streams.len() != self.sessions.len() {
            return Err("local streams do not cover the Lua seats".into());
        }
        let mut snapshot: Option<Arc<WorldView>> = None;
        let mut messages = Vec::with_capacity(streams.len());
        let mut rejections = 0;
        for (session, stream) in self.sessions.iter().zip(streams) {
            let mut seen = false;
            let mut before = Vec::new();
            let mut after = Vec::new();
            for message in stream {
                match message {
                    LocalMessage::Snapshot(view) => {
                        if seen
                            || snapshot
                                .as_ref()
                                .is_some_and(|first| !Arc::ptr_eq(first, &view))
                        {
                            return Err("local team seats received different snapshots".into());
                        }
                        snapshot.get_or_insert(view);
                        seen = true;
                    }
                    other if seen => after.push(other.into_wire()),
                    other => {
                        let message = other.into_wire();
                        rejections += u64::from(matches!(message, ServerMsg::OrderRejected { .. }));
                        before.push(message);
                    }
                }
            }
            if !seen {
                return Err("local seat stream ended without a snapshot".into());
            }
            messages.push(LocalSeatTick {
                slot: session.slot().expect("seated client"),
                before,
                after,
            });
        }
        let view = snapshot.ok_or("local team has no snapshot")?;
        Ok((
            SharedTeamView::new(self.sessions[0].statics(), view)?,
            messages,
            rejections,
        ))
    }
}

pub(super) enum Teams {
    Sequential(Box<[TeamHost; 2]>),
    Parallel([Worker; 2]),
}

impl Teams {
    pub fn new<'scope>(
        scope: &'scope Scope<'scope, '_>,
        options: &'scope Options,
        packs: [Pack; 2],
        picks: &'scope [Pick],
        statics: Arc<MatchStatic>,
    ) -> Result<Self> {
        let [radiant, dire] = packs;
        let create =
            |side, pack, statics| move || TeamHost::new(side, pack, picks, statics, options);
        let radiant = create(TEAMS[0], radiant, statics.clone());
        let dire = create(TEAMS[1], dire, statics);
        if options.parallel {
            let workers = [
                Worker::spawn(scope, "lua-radiant", radiant)?,
                Worker::spawn(scope, "lua-dire", dire)?,
            ];
            for worker in &workers {
                worker.ready.recv()??;
            }
            Ok(Self::Parallel(workers))
        } else {
            Ok(Self::Sequential(Box::new([radiant()?, dire()?])))
        }
    }

    pub fn turn(&mut self, inputs: [Input; 2]) -> Result<[Reply; 2]> {
        let [radiant, dire] = inputs;
        match self {
            Self::Sequential(hosts) => {
                let [radiant_host, dire_host] = hosts.as_mut();
                Ok([radiant_host.turn(radiant)?, dire_host.turn(dire)?])
            }
            Self::Parallel([radiant_worker, dire_worker]) => {
                radiant_worker.input.send(radiant).map_err(|_| closed())?;
                dire_worker.input.send(dire).map_err(|_| closed())?;
                Ok([radiant_worker.reply.recv()??, dire_worker.reply.recv()??])
            }
        }
    }
}

pub(super) struct Worker {
    input: SyncSender<Input>,
    reply: Receiver<Result<Reply>>,
    ready: Receiver<Result<()>>,
}

impl Worker {
    fn spawn<'scope>(
        scope: &'scope Scope<'scope, '_>,
        name: &str,
        create: impl FnOnce() -> Result<TeamHost> + Send + 'scope,
    ) -> Result<Self> {
        let (input, requests) = sync_channel::<Input>(1);
        let (response, reply) = sync_channel(1);
        let (started, ready) = sync_channel(1);
        Builder::new()
            .name(name.to_owned())
            .stack_size(WORKER_STACK_SIZE)
            .spawn_scoped(scope, move || {
                let mut host = match create() {
                    Ok(host) => host,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                if started.send(Ok(())).is_err() {
                    return;
                }
                for request in requests {
                    let result = host.turn(request);
                    let failed = result.is_err();
                    if response.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self {
            input,
            reply,
            ready,
        })
    }
}

fn closed() -> io::Error {
    io::Error::other("a Lua team worker closed its input")
}
