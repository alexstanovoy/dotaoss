//! Re-executes recorded seat views without sockets, deadlines or a game simulation.
use crate::{BotSeat, Keys, LuaTeam, ModuleBank, TeamTurn};
use bota_client_core::{ClientSession, Ingested, MatchStatic, ReplayPlayer, SessionOptions};
use bota_proto::{AbortReason, MatchInfo, ServerMsg, SlotId, Team};
use std::io;
#[derive(Default)]
pub struct RefeedOutcome {
    pub statistics: crate::statistics::RunStatistics,
    pub winner: Option<Team>,
    pub aborted: Option<AbortReason>,
    pub seats: usize,
    pub ticks: u32,
    pub orders: u64,
}
struct Refeed {
    session: Option<ClientSession>,
    host: Option<LuaTeam>,
    modules: Option<ModuleBank>,
    slot: SlotId,
    startup: Option<Startup>,
    last: Option<u32>,
    outcome: RefeedOutcome,
    draft_frames: Vec<ServerMsg>,
}
enum Startup {
    Seat(Keys, super::HeroSelection),
    FixedTeam(Keys),
    Team(Box<super::NativeConfig>),
}
impl Startup {
    fn config(self, info: &MatchInfo, pick: &bota_proto::Pick) -> super::NativeConfig {
        match self {
            Startup::Seat(keys, selection) => {
                let mut config = super::NativeConfig::new(
                    pick.team,
                    vec![BotSeat {
                        slot: pick.slot,
                        hero: pick.hero,
                    }],
                    keys,
                );
                config.hero_selection = selection;
                config
            }
            Startup::FixedTeam(keys) => {
                let seats = info
                    .picks
                    .iter()
                    .filter(|row| row.team == pick.team)
                    .map(|row| BotSeat {
                        slot: row.slot,
                        hero: row.hero,
                    })
                    .collect();
                let mut config = super::NativeConfig::new(pick.team, seats, keys);
                config.hero_selection = super::HeroSelection::Fixed;
                config
            }
            Startup::Team(config) => *config,
        }
    }
}

/// Reads this build's recorded filtered seat views through the existing bounded replay reader.
/// Fogless recordings cannot reconstruct the facts a seat originally knew and are refused.
pub fn refeed(
    player: ReplayPlayer,
    slot: SlotId,
    modules: ModuleBank,
    keys: Keys,
    selection: super::HeroSelection,
    orders: impl FnMut(u32, &TeamTurn),
) -> io::Result<RefeedOutcome> {
    run(
        player,
        slot,
        modules,
        Startup::Seat(keys, selection),
        orders,
    )
}

/// Re-executes a team using the recorded view of its deciding seat and the original startup config.
/// The recording supplies the seat's observations and its local request ledger only.
pub fn refeed_team(
    player: ReplayPlayer,
    slot: SlotId,
    modules: ModuleBank,
    config: super::NativeConfig,
    orders: impl FnMut(u32, &TeamTurn),
) -> io::Result<RefeedOutcome> {
    run(
        player,
        slot,
        modules,
        Startup::Team(Box::new(config)),
        orders,
    )
}

/// Starts all the recorded seat's teammates on the heroes in the public match start.
pub fn refeed_fixed_team(
    player: ReplayPlayer,
    slot: SlotId,
    modules: ModuleBank,
    keys: Keys,
    orders: impl FnMut(u32, &TeamTurn),
) -> io::Result<RefeedOutcome> {
    run(player, slot, modules, Startup::FixedTeam(keys), orders)
}

fn run(
    mut player: ReplayPlayer,
    slot: SlotId,
    modules: ModuleBank,
    startup: Startup,
    mut orders: impl FnMut(u32, &TeamTurn),
) -> io::Result<RefeedOutcome> {
    player.require_current_wire()?;
    let mut run = Refeed {
        session: None,
        host: None,
        modules: Some(modules),
        slot,
        startup: Some(startup),
        last: None,
        outcome: Default::default(),
        draft_frames: Vec::new(),
    };
    while !player.finished() {
        player.advance_ticks(f64::from(u32::MAX));
        for message in player.poll(0.0) {
            run.ingest(message, &mut orders)?;
        }
        if let Some(error) = player.error() {
            return Err(io::Error::other(error.to_string()));
        }
    }
    if run.last.is_none() {
        return Err(io::Error::other(
            "recording contains no complete seat turns",
        ));
    }
    Ok(run.outcome)
}
impl Refeed {
    fn start(&mut self, info: &MatchInfo) -> io::Result<()> {
        if self.session.is_some() {
            return Err(io::Error::other("repeated match start"));
        }
        let pick = info
            .picks
            .iter()
            .find(|pick| pick.slot == self.slot)
            .ok_or_else(|| io::Error::other("recording has no selected seat"))?;
        self.session = Some(
            ClientSession::seat(
                MatchStatic::new(info).map_err(failed)?,
                self.slot,
                Some(pick.hero),
                SessionOptions::default(),
            )
            .map_err(failed)?,
        );
        let mut config = self.startup.take().expect("first start").config(info, pick);
        if config.team != pick.team || !config.seats.iter().any(|seat| seat.slot == self.slot) {
            return Err(io::Error::other(
                "the recorded seat does not belong to the Lua team",
            ));
        }
        config.statistics = true;
        let draft = if self.draft_frames.is_empty() {
            None
        } else {
            for seat in &mut config.seats {
                seat.hero = info
                    .picks
                    .iter()
                    .find(|row| row.slot == seat.slot && row.team == pick.team)
                    .ok_or_else(|| {
                        io::Error::other("recorded draft seat is absent from match start")
                    })?
                    .hero;
            }
            config.seats.sort_unstable_by_key(|seat| seat.slot.0);
            Some(super::worker::DraftReplay::new(
                info.map,
                std::mem::take(&mut self.draft_frames),
            ))
        };
        let modules = self.modules.take().expect("first start");
        let (host, seats) = if let Some(draft) = draft {
            super::worker::build_recorded(config, modules, &draft)
        } else {
            super::worker::build(config, modules, None)
        }
        .map_err(failed)?;
        if seats.iter().any(|seat| {
            !info.picks.iter().any(|recorded| {
                recorded.slot == seat.slot
                    && recorded.team == pick.team
                    && recorded.hero == seat.hero
            })
        }) {
            return Err(io::Error::other(
                "script selection differs from recorded seat",
            ));
        }
        self.outcome.seats = seats.len();
        self.host = Some(host);
        Ok(())
    }
    fn ingest(
        &mut self,
        message: ServerMsg,
        orders: &mut impl FnMut(u32, &TeamTurn),
    ) -> io::Result<()> {
        if self.session.is_none() && matches!(message, ServerMsg::LobbyState { .. }) {
            if self.draft_frames.len() >= super::lobby::MAX_FRAMES as usize {
                return Err(io::Error::other(
                    "recording exceeds the Lua draft frame limit",
                ));
            }
            self.draft_frames.push(message);
            return Ok(());
        }
        if let ServerMsg::MatchStart { info } = &message {
            return self.start(info);
        }
        if let ServerMsg::Snapshot { view } = &message
            && view.viewer != self.session.as_ref().map(ClientSession::team)
        {
            return Err(io::Error::other(
                "re-feed requires recorded filtered seat views; fogless replay is not a seat recording",
            ));
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| io::Error::other("recording needs match start before views"))?;
        match session.ingest(message, &mut ()).map_err(failed)? {
            Ingested::TickComplete { tick, .. } if self.last != Some(tick) => {
                self.think(tick, orders)?
            }
            Ingested::Over { winner, .. } => self.outcome.winner = Some(winner),
            Ingested::Aborted { reason, .. } => self.outcome.aborted = Some(reason),
            _ => {}
        }
        Ok(())
    }
    fn think(&mut self, tick: u32, orders: &mut impl FnMut(u32, &TeamTurn)) -> io::Result<()> {
        self.last = Some(tick);
        let session = self.session.as_mut().expect("started session");
        let began = crate::statistics::cpu_now();
        let snapshot = crate::state::Snapshot::capture(session).map_err(failed)?;
        let capture = crate::statistics::cpu_now().saturating_sub(began);
        let host = self.host.as_mut().expect("started host");
        let mut turn =
            super::worker::guarded_call(|| host.think_snapshot(snapshot)).map_err(failed)?;
        if let Some(data) = &mut turn.statistics {
            data.capture_ns = capture;
        }
        super::worker::record_turn(
            &mut self.outcome.statistics,
            &turn,
            super::worker::Verdict::Accepted,
        );
        self.outcome.ticks = tick;
        self.outcome.orders = self.outcome.orders.saturating_add(
            turn.bots
                .iter()
                .map(|bot| bot.orders.len() as u64)
                .sum::<u64>(),
        );
        // Keep the same local request ledger and predictions as the live sender.
        for issued in turn
            .bots
            .iter()
            .filter(|bot| bot.slot == self.slot)
            .flat_map(|bot| &bot.orders)
        {
            let missing_body = session.own_hero().is_none()
                && issued.unit.is_none()
                && bota_core::order_needs_body(issued.order);
            if !missing_body && !session.ledger().repeats(*issued) {
                session.issue(*issued).map_err(failed)?;
            }
        }
        orders(tick, &turn);
        session.end_turn();
        Ok(())
    }
}
fn failed(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
