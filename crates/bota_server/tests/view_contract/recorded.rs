//! A recorded three-seat local match, followed as its seats' sessions and its team replays see
//! it: Shadow Fiend on the Radiant, Axe and Lina on the Dire, stepped with no orders while a
//! test arranges the world by hand.

use bota_client_core::{AckPolicy, ClientSession, MatchStatic, SessionOptions};
use bota_proto::{
    Cheat, EntityId, EventKind, FrameReader, HeroId, Order, OutgoingOrder, ReplayRecord, ServerMsg,
    SlotId, Team, WorldView, encode_frame_to_vec,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, OrderDelay};
use bota_server::local::LocalMatch;

use crate::harness::{MAP0, config_for, pick};

pub const SEATS: usize = 3;

pub struct Recorded {
    pub local: LocalMatch,
    match_start: ServerMsg,
    /// The Radiant seat's session, which refuses a view that does not hold together.
    pub radiant_session: ClientSession,
    /// The latest snapshot each seat was sent.
    pub views: Vec<WorldView>,
    /// Health the events told the Radiant hero lost, since the match began.
    pub taken: i32,
}

impl Recorded {
    pub fn new() -> Self {
        let picks = vec![
            pick(0, Team::Radiant, HeroId::SHADOW_FIEND),
            pick(1, Team::Dire, HeroId::AXE),
            pick(2, Team::Dire, HeroId::LINA),
        ];
        let mut config = config_for(MAP0, picks, true);
        config.master_key = [9; 32];
        let statics = MatchStatic::new(&config.info()).expect("valid match statics");
        let options = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let radiant_session =
            ClientSession::seat(statics, SlotId(0), Some(HeroId::SHADOW_FIEND), options)
                .expect("a seat session");
        let delays = vec![OrderDelay::NONE; SEATS];
        let (local, opening) = LocalMatch::new_recorded(&config, &delays).expect("a local match");
        let match_start = opening[0]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .expect("the opening tells the match start")
            .clone();
        let mut recorded = Self {
            local,
            match_start,
            radiant_session,
            views: vec![WorldView::default(); SEATS],
            taken: 0,
        };
        recorded.take_in(opening);
        recorded.cheat(Cheat::CreepSpawning { on: false });
        recorded
    }

    fn take_in(&mut self, streams: Vec<Vec<ServerMsg>>) {
        let victim = self.hero_handle(0);
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                if matches!(message, ServerMsg::MatchStart { .. }) {
                    continue;
                }
                if let ServerMsg::Snapshot { view } = &message {
                    self.views[seat] = view.clone();
                }
                if let (0, ServerMsg::Events { events, .. }) = (seat, &message) {
                    for event in events {
                        if let EventKind::Damaged { target, amount, .. } = event
                            && Some(*target) == victim
                        {
                            self.taken += amount;
                        }
                    }
                }
                if seat == 0 {
                    self.radiant_session
                        .ingest(message, &mut ())
                        .unwrap_or_else(|err| panic!("the Radiant session refused it: {err}"));
                }
            }
        }
    }

    fn hero_handle(&self, seat: usize) -> Option<EntityId> {
        self.local
            .hero_of(seat)
            .and_then(|hero| self.local.handle_of(seat, hero))
    }

    /// Steps the match once with no order.
    pub fn step(&mut self) {
        let none: Vec<&[OutgoingOrder]> = vec![&[]; SEATS];
        let streams = self.local.step(&none).expect("the match steps");
        self.take_in(streams);
    }

    /// Steps the match once with one order of one seat for its hero.
    pub fn order(&mut self, seat: usize, order: Order) {
        let tick = self.local.tick();
        let outgoing = [OutgoingOrder {
            seq: tick + 1,
            unit: None,
            order,
            queue: false,
            seen: tick,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; SEATS];
        orders[seat] = &outgoing;
        let streams = self.local.step(&orders).expect("the match steps");
        self.take_in(streams);
    }

    pub fn cheat(&mut self, cheat: Cheat) {
        self.order(0, Order::Cheat { cheat });
    }

    pub fn hero(&self, seat: usize) -> Entity {
        self.local.hero_of(seat).expect("the seat's hero stands")
    }

    /// The latest snapshot the Radiant session folded.
    pub fn radiant_view(&self) -> WorldView {
        self.radiant_session.current().expect("a snapshot").clone()
    }

    /// Stands the hero of `seat` where the Radiant hero stands, so that the two see each other.
    pub fn stand_beside_the_radiant_hero(&mut self, seat: usize) {
        let (guest, host) = (self.hero(seat), self.hero(0));
        let at = self
            .local
            .world()
            .transform
            .get(host)
            .expect("it stands")
            .pos;
        let beside = at + bota_proto::Vec2::from_ints(150, 0);
        self.local
            .world_mut()
            .transform
            .get_mut(guest)
            .expect("it stands")
            .pos = beside;
        self.step();
    }

    /// Every snapshot the recorded match holds, as a team replay of each side projects it,
    /// after the trip through the file's frames; consumes the records kept so far.
    pub fn team_replays(&mut self) -> [Vec<WorldView>; 2] {
        let mut projectors = [Team::Radiant, Team::Dire].map(|team| {
            let mut projector = TeamProjector::new(team);
            projector
                .project_record(&ReplayRecord::Msg(self.match_start.clone()))
                .expect("projected the match start");
            projector
        });
        let mut told = [Vec::new(), Vec::new()];
        let mut reader = FrameReader::new();
        for record in self.local.take_records() {
            let ReplayRecord::Msg(ServerMsg::Snapshot { .. }) = &record else {
                continue;
            };
            reader.push(&encode_frame_to_vec(&record).expect("record encoded"));
            let Some(ReplayRecord::Msg(message)) = reader.next_message().expect("record decoded")
            else {
                panic!("a recorded snapshot");
            };
            for (projector, views) in projectors.iter_mut().zip(&mut told) {
                let record = ReplayRecord::Msg(message.clone());
                if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
                    views.push(view);
                }
            }
        }
        told
    }
}

/// A snapshot as it comes off the wire.
pub fn through_the_wire(view: &WorldView) -> WorldView {
    let frame = encode_frame_to_vec(&ServerMsg::Snapshot { view: view.clone() }).expect("encode");
    let mut reader = FrameReader::new();
    reader.push(&frame);
    match reader.next_message::<ServerMsg>() {
        Ok(Some(ServerMsg::Snapshot { view })) => view,
        other => panic!("a snapshot comes back, not {other:?}"),
    }
}

/// The player of `seat` in a view.
pub fn player_of(view: &WorldView, seat: usize) -> &bota_proto::PlayerView {
    view.player(SlotId(seat as u8)).expect("the roster")
}

/// The bag of the first hero of a kind a view shows.
pub fn items_of(view: &WorldView, hero: HeroId) -> Vec<Option<bota_proto::ItemView>> {
    view.units
        .iter()
        .find(|unit| unit.hero == Some(hero))
        .unwrap_or_else(|| panic!("the view shows a {hero:?}"))
        .items
        .clone()
}
