//! In-process tick input for a Lua team.

use bota_client_core::{ClientSession, SharedTeamView};
use bota_proto::{ServerMsg, SlotId};

use super::{LuaTeam, TeamTurn};
use crate::BindingError;

/// One seat's messages around the shared snapshot, in stream order.
pub struct LocalSeatTick {
    pub slot: SlotId,
    /// Order rejections and chat, before the snapshot.
    pub before: Vec<ServerMsg>,
    /// Workshop observations, the tick's events, and, when the match ends, its result.
    pub after: Vec<ServerMsg>,
}

impl LocalSeatTick {
    fn fits(&self, view: &SharedTeamView, session: &ClientSession) -> bool {
        let after = match self.after.as_slice() {
            [ServerMsg::WorkshopCastability(workshop), rest @ ..]
                if workshop.tick == view.tick() && workshop.team == view.team() =>
            {
                rest
            }
            after => after,
        };
        session.team() == view.team()
            && session.slot() == Some(self.slot)
            && self.before.iter().all(|message| {
                matches!(
                    message,
                    ServerMsg::OrderRejected { .. }
                        | ServerMsg::Heard(_)
                        | ServerMsg::SayRefused { .. }
                )
            })
            && matches!(
                after,
                [ServerMsg::Events { tick, .. }]
                    | [ServerMsg::Events { tick, .. }, ServerMsg::MatchOver { .. }]
                    if *tick == view.tick()
            )
    }

    fn fold(self, view: &SharedTeamView, session: &mut ClientSession) -> Result<(), BindingError> {
        let fail = |error| BindingError::Session {
            slot: self.slot,
            error,
        };
        for message in self.before {
            session
                .ingest(message, &mut ())
                .map_err(|error| fail(error.into()))?;
        }
        session.ingest_shared_team_view(view).map_err(fail)?;
        for message in self.after {
            session
                .ingest(message, &mut ())
                .map_err(|error| fail(error.into()))?;
        }
        Ok(())
    }
}

impl LuaTeam {
    #[cfg(feature = "local-arena")]
    pub(crate) fn new_arena(
        team: bota_proto::Team,
        seats: &[super::BotSeat],
        limits: luagee::Limits,
        initialization_fuel: u64,
        keys: luagee::Keys,
    ) -> Result<Self, BindingError> {
        if initialization_fuel > super::MAX_INITIALIZATION_FUEL {
            return Err(BindingError::Configuration(
                "script initialization fuel exceeds host limit",
            ));
        }
        Self::build(team, seats, limits, initialization_fuel, keys, false, true)
    }

    #[cfg(feature = "local-arena")]
    pub(crate) fn arena_fuel(&self) -> (u64, u64) {
        (self.tick_fuel_spent(), self.arena_fuel_exhaustions)
    }

    #[cfg(feature = "local-arena")]
    pub(crate) fn arena_fuel_by_class(&self) -> super::FuelExhaustionsByClass {
        self.arena_fuel_by_class
    }

    #[cfg(feature = "local-arena")]
    pub(super) fn record_arena_fuel_failure(&mut self, class: Option<super::FuelBudgetClass>) {
        if let Some(class) = class {
            self.arena_fuel_exhaustions += 1;
            self.arena_fuel_by_class.record(class);
        }
    }

    /// Folds one in-process tick for this team's seats, then runs the team using the first
    /// session, as the lockstep transport host does when all seats saw the same tick.
    /// Sessions and messages are in the same order and must cover the configured Lua seats.
    /// A fatal session error can leave the team's sessions partially folded.
    pub fn think_local_tick(
        &mut self,
        view: &SharedTeamView,
        sessions: &mut [ClientSession],
        messages: Vec<LocalSeatTick>,
    ) -> Result<TeamTurn, BindingError> {
        self.fold_local_tick(view, sessions, messages)?;
        self.think(&sessions[0])
    }

    pub(crate) fn fold_local_tick(
        &self,
        view: &SharedTeamView,
        sessions: &mut [ClientSession],
        messages: Vec<LocalSeatTick>,
    ) -> Result<(), BindingError> {
        let state = self.state.borrow();
        let fits =
            view.team() == state.team
                && !sessions.is_empty()
                && sessions.len() == state.seats.len()
                && sessions.len() == messages.len()
                && messages.iter().zip(sessions.iter()).enumerate().all(
                    |(index, (input, session))| {
                        !messages[..index]
                            .iter()
                            .any(|earlier| earlier.slot == input.slot)
                            && state.seats.iter().any(|bot| bot.slot == input.slot)
                            && input.fits(view, session)
                    },
                );
        drop(state);
        if !fits {
            return Err(BindingError::Configuration(
                "local tick does not match the Lua team's seats",
            ));
        }
        for (input, session) in messages.into_iter().zip(&mut *sessions) {
            input.fold(view, session)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use bota_client_core::{
        ClientSession, IssuedOrder, MatchStatic, SessionOptions, SharedTeamView,
    };
    use bota_proto::{
        HeroId, ItemSlot, LEN_PREFIX, MapId, Order, ServerMsg, SlotId, Target, Team, WorldView,
        decode_payload, encode_frame_to_vec,
    };
    use bota_server::local::LocalMessage;

    use super::LocalSeatTick;
    use crate::{BotSeat, Limits, LuaTeam, ScriptKind, TeamTurn};

    use crate::test_support as support;

    fn host(team: Team, seats: &[ClientSession]) -> LuaTeam {
        let bots: Vec<_> = seats
            .iter()
            .map(|session| BotSeat {
                slot: session.slot().unwrap(),
                hero: session.own_player().unwrap().hero,
            })
            .collect();
        let mut lua = LuaTeam::new(team, &bots, Limits::DEFAULT, support::DEFAULT_KEYS).unwrap();
        for bot in bots {
            lua.add_script(
                bot.slot,
                ScriptKind::Takeover,
                "=local_tick",
                b"
                function Think()
                    local bot = GetBot()
                    if bot:GetHealth() > 0 then bot:Action_ClearActions(true) end
                end
            ",
            )
            .unwrap();
        }
        lua
    }

    fn sessions(opening: Vec<Vec<ServerMsg>>) -> Vec<ClientSession> {
        let ServerMsg::MatchStart { info } = &opening[0][0] else {
            panic!("match start")
        };
        let statics = MatchStatic::new(info).unwrap();
        opening
            .into_iter()
            .enumerate()
            .map(|(index, stream)| {
                let mut session = ClientSession::seat(
                    statics.clone(),
                    SlotId(index as u8),
                    None,
                    SessionOptions::default(),
                )
                .unwrap();
                support::fold(&mut session, stream.into_iter().skip(1).map(over_wire));
                session
            })
            .collect()
    }

    fn over_wire(msg: ServerMsg) -> ServerMsg {
        let bytes = encode_frame_to_vec(&msg).unwrap();
        decode_payload(&bytes[LEN_PREFIX..]).unwrap()
    }

    fn local_frame(
        streams: &mut [Vec<LocalMessage>],
        seats: &[ClientSession],
    ) -> (SharedTeamView, Vec<LocalSeatTick>, Weak<WorldView>) {
        let mut frame = None::<Arc<WorldView>>;
        let mut messages = Vec::new();
        for (stream, seat) in streams.iter_mut().zip(seats) {
            let slot = seat.slot().unwrap();
            let mut before = Vec::new();
            let mut after = Vec::new();
            let mut seen_snapshot = false;
            for message in std::mem::take(stream) {
                match message {
                    LocalMessage::Snapshot(view) => {
                        assert!(!seen_snapshot);
                        if let Some(frame) = &frame {
                            assert!(Arc::ptr_eq(frame, &view));
                        } else {
                            frame = Some(view);
                        }
                        seen_snapshot = true;
                    }
                    other if seen_snapshot => after.push(other.into_wire()),
                    other => before.push(other.into_wire()),
                }
            }
            assert!(seen_snapshot);
            messages.push(LocalSeatTick {
                slot,
                before,
                after,
            });
        }
        let frame = frame.unwrap();
        let weak = Arc::downgrade(&frame);
        (
            SharedTeamView::new(seats[0].statics(), frame).unwrap(),
            messages,
            weak,
        )
    }

    fn assert_turns(local: TeamTurn, wire: TeamTurn) {
        assert_eq!(local.failure_count(), 0, "{:?}", local.failures);
        assert_eq!(wire.failure_count(), 0, "{:?}", wire.failures);
        assert_eq!(local.hook_activity, wire.hook_activity);
        assert_eq!(local.bots.len(), wire.bots.len());
        for (local, wire) in local.bots.into_iter().zip(wire.bots) {
            assert_eq!(
                (local.slot, local.orders, local.chat),
                (wire.slot, wire.orders, wire.chat)
            );
        }
    }

    #[test]
    fn local_lua_hosts_match_wire_teams_and_release_old_views() {
        let heroes = [
            HeroId::PUDGE,
            HeroId::AXE,
            HeroId::LINA,
            HeroId::SVEN,
            HeroId::MIRANA,
            HeroId::SHADOW_FIEND,
            HeroId::URSA,
            HeroId::JUGGERNAUT,
            HeroId::ANTIMAGE,
            HeroId::DROW_RANGER,
        ];
        let teams = [Team::Radiant, Team::Dire];
        let picks: Vec<_> = heroes
            .into_iter()
            .enumerate()
            .map(|(seat, hero)| (teams[seat / 5], hero))
            .collect();
        let (mut game, opening) = support::opening_heroes(&picks, vec![], MapId(0));
        let mut reference = game.clone();
        let mut local = sessions(opening);
        let mut wire = local.clone();
        let mut local_lua =
            teams.map(|team| host(team, &local[5 * (team == Team::Dire) as usize..][..5]));
        let mut wire_lua =
            teams.map(|team| host(team, &wire[5 * (team == Team::Dire) as usize..][..5]));
        let mut history = Vec::new();
        for step in 0..8 {
            let order = (step == 0).then(|| {
                let order = IssuedOrder::hero(Order::Use {
                    slot: ItemSlot(0),
                    target: Target::None,
                });
                let issued = local[1].issue(order).unwrap();
                assert_eq!(issued, wire[1].issue(order).unwrap());
                issued
            });
            let mut orders = [&[][..]; 10];
            orders[1] = order.as_slice();
            let mut streams = game.step_shared(&orders, &[]).unwrap().streams;
            for (wire, stream) in wire.iter_mut().zip(reference.step(&orders).unwrap()) {
                support::fold(wire, stream.into_iter().map(over_wire));
            }
            for side in 0..2 {
                let range = side * 5..(side + 1) * 5;
                let block = &mut local[range.clone()];
                let (view, messages, weak) = local_frame(&mut streams[range.clone()], block);
                assert_eq!(view.team(), teams[side]);
                assert_eq!(weak.strong_count(), 1);
                let turn = local_lua[side]
                    .think_local_tick(&view, block, messages)
                    .unwrap();
                assert_turns(turn, wire_lua[side].think(&wire[range.start]).unwrap());
                assert_eq!(&*block, &wire[range]);
                drop(view);
                assert_eq!(weak.strong_count(), 5);
                history.push((step, weak));
            }
            assert_eq!(local[0].item_use_refusals(), [None; 2]);
            assert!(local[1].item_use_refusals()[0].is_some());
            assert_eq!(local[5].item_use_refusals(), [None; 2]);
            assert!(
                history
                    .iter()
                    .all(|(at, view)| view.strong_count() == if *at + 1 < step { 0 } else { 5 })
            );
        }
    }
}
