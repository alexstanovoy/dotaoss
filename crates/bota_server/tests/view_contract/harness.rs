use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_client_core::{AckPolicy, ClientSession, MatchStatic, SessionOptions};
use bota_core::{Catalogue, DOTA_ID, rules_for};
use bota_proto::{
    AbilitySlot, Cheat, EntityId, EventKind, HeroId, MapId, Order, OutgoingOrder, Pick,
    RejectReason, RulePreset, ServerMsg, SlotId, Team, TickMode, WorldView, encode_frame_to_vec,
};
use bota_server::game::{MatchConfig, OrderDelay};
use bota_server::local::LocalMatch;

pub const MAP0: MapId = DOTA_ID;

pub fn config_for(map: MapId, picks: Vec<Pick>, cheats: bool) -> MatchConfig {
    config_preset(map, RulePreset::Default, picks, cheats)
}

pub fn config_solo_mid(picks: Vec<Pick>, cheats: bool) -> MatchConfig {
    config_preset(DOTA_ID, RulePreset::SoloMid, picks, cheats)
}

pub fn config_preset(
    map: MapId,
    preset: RulePreset,
    picks: Vec<Pick>,
    cheats: bool,
) -> MatchConfig {
    MatchConfig {
        match_id: 9001,
        master_key: [0x5A; 32],
        stream: 9001,
        picks,
        map,
        rules: rules_for(map, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
    }
}

pub fn pick(slot: u8, team: Team, hero: HeroId) -> Pick {
    Pick {
        slot: SlotId(slot),
        team,
        hero,
    }
}

pub struct ContractHarness {
    pub local: LocalMatch,
    pub sessions: Vec<ClientSession>,
    pub spectator: ClientSession,
    /// Every event each seat was told, with the tick of its batch, in the order told.
    pub told: Vec<Vec<(u32, EventKind)>>,
    seq: Vec<u32>,
}

impl ContractHarness {
    pub fn new(cfg: MatchConfig) -> Self {
        Self::start(cfg, false)
    }

    pub fn new_recorded(cfg: MatchConfig) -> Self {
        Self::start(cfg, true)
    }

    fn start(cfg: MatchConfig, recorded: bool) -> Self {
        let info = cfg.info();
        let statics = MatchStatic::new(&info).expect("valid match statics");
        let opts = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let sessions = cfg
            .picks
            .iter()
            .map(|p| {
                ClientSession::seat(statics.clone(), p.slot, Some(p.hero), opts)
                    .expect("seat session")
            })
            .collect();
        let spectator = ClientSession::spectator(statics, opts);
        let delays = vec![OrderDelay::NONE; cfg.picks.len()];
        let seat_count = cfg.picks.len();
        let (local, initial) = if recorded {
            LocalMatch::new_recorded(&cfg, &delays)
        } else {
            LocalMatch::new(&cfg, &delays)
        }
        .expect("local match");
        let mut harness = Self {
            local,
            sessions,
            spectator,
            told: vec![Vec::new(); seat_count],
            seq: vec![1; seat_count],
        };
        harness.ingest_streams(initial, false);
        harness
    }

    pub fn step_orders(&mut self, seat_orders: &[(usize, Option<EntityId>, Order)]) {
        let seat_count = self.local.seat_count();
        let mut per_seat: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); seat_count];
        let seen = self.local.tick();
        for &(seat, unit, order) in seat_orders {
            let seq = self.seq[seat];
            self.seq[seat] += 1;
            per_seat[seat].push(OutgoingOrder {
                seq,
                unit,
                order,
                queue: false,
                seen,
            });
        }
        let slices: Vec<&[OutgoingOrder]> = per_seat.iter().map(Vec::as_slice).collect();
        let streams = self.local.step(&slices).expect("step local match");
        self.ingest_streams(streams, true);
    }

    pub fn step_idle(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step_orders(&[]);
        }
    }

    pub fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.step_orders(&[(seat, None, Order::Cheat { cheat })]);
    }

    pub fn learn_slots(&mut self, seat: usize, slots: &[u8]) {
        for &slot in slots {
            self.step_orders(&[(
                seat,
                None,
                Order::Learn {
                    slot: AbilitySlot(slot),
                },
            )]);
        }
    }

    pub fn handle_of(&self, seat: usize, entity: bota_server::game::Entity) -> Option<EntityId> {
        self.local.handle_of(seat, entity)
    }

    pub fn seat_view(&self, seat: usize) -> &WorldView {
        self.sessions[seat].current().expect("seat snapshot")
    }

    pub fn seat_snapshot_bytes(&self, seat: usize) -> Vec<u8> {
        let msg = ServerMsg::Snapshot {
            view: self.seat_view(seat).clone(),
        };
        encode_frame_to_vec(&msg).expect("encode snapshot")
    }

    fn translate_id(&self, seat: usize, id: EntityId) -> EntityId {
        self.local
            .entity_named(seat, id)
            .map(bota_server::game::wire_id)
            .unwrap_or(EntityId {
                idx: u32::MAX,
                generation: 0,
            })
    }

    pub fn assert_order_parity(
        &self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Verdict {
        self.parity(seat, unit, order, false)
            .0
            .unwrap_or_else(|contradiction| panic!("{contradiction}"))
    }

    /// The client's verdict on an order given or queued, and the server's admission of it; the
    /// verdict is an error when it contradicts the admission: Legal for an order the server
    /// refuses, Illegal for one it admits.
    pub fn parity(
        &self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> (Result<Verdict, String>, Result<(), RejectReason>) {
        let view = self.seat_view(seat);
        let slot = SlotId(seat as u8);
        let player = view.player(slot).expect("seat player view");
        let ctx = OrderContext::new(
            view,
            player,
            self.local.world().map,
            self.local.world().rules,
            self.local.world().catalogue,
            self.local.world().cheats,
        );
        let verdict = ctx.check(unit, order, queue);
        let admitted = self.server_admission_queued(seat, unit, order, queue);
        let contradiction = match verdict {
            Verdict::Legal if admitted.is_err() => Some("Verdict::Legal but server rejected"),
            Verdict::Illegal(_) if admitted.is_ok() => Some("Verdict::Illegal but server accepted"),
            _ => None,
        };
        let verdict = contradiction.map_or(Ok(verdict), |said| {
            Err(format!(
                "seat {seat} order {order:?} queued {queue} was {verdict:?}: {said}: {admitted:?}"
            ))
        });
        (verdict, admitted)
    }

    /// What the server's admission says of a seat's order named in that seat's handles.
    pub fn server_admission(
        &self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Result<(), RejectReason> {
        self.server_admission_queued(seat, unit, order, false)
    }

    fn server_admission_queued(
        &self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Result<(), RejectReason> {
        let sim_unit = unit.map(|id| self.translate_id(seat, id));
        let mut sim_order = order;
        sim_order.visit_ids(&mut |id| *id = self.translate_id(seat, *id));
        self.local
            .world()
            .check_order(SlotId(seat as u8), sim_unit, &sim_order, queue)
    }

    /// As [`Self::assert_order_parity`], and the verdict is the server's own answer: never
    /// Unknown, and Illegal for the very reason the server refuses it.
    pub fn assert_exact_parity(&self, seat: usize, order: Order) -> Verdict {
        self.assert_exact_parity_for(seat, None, order)
    }

    /// [`Self::assert_exact_parity`] for an order to one of the seat's units.
    pub fn assert_exact_parity_for(
        &self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Verdict {
        let verdict = self.assert_order_parity(seat, unit, order);
        let admitted = self.server_admission(seat, unit, order);
        assert_eq!(
            verdict,
            Verdict::from(admitted),
            "seat {seat} unit {unit:?} order {order:?}: client {verdict:?}, server {admitted:?}"
        );
        verdict
    }

    fn ingest_streams(&mut self, streams: Vec<Vec<ServerMsg>>, include_spectator: bool) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for msg in stream {
                if matches!(msg, ServerMsg::MatchStart { .. }) {
                    continue;
                }
                if let ServerMsg::Events { tick, events } = &msg {
                    self.told[seat].extend(events.iter().map(|event| (*tick, event.clone())));
                }
                self.sessions[seat]
                    .ingest(msg, &mut ())
                    .unwrap_or_else(|err| panic!("seat {seat} session rejected view: {err}"));
            }
        }
        if include_spectator {
            let full = ServerMsg::Snapshot {
                view: self.local.world().view_full(),
            };
            self.spectator
                .ingest(full, &mut ())
                .unwrap_or_else(|err| panic!("spectator session rejected view: {err}"));
        }
    }
}
