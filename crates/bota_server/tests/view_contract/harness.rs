use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_client_core::{AckPolicy, ClientSession, MatchStatic, SessionOptions};
use bota_core::{Catalogue, map_of};
use bota_proto::{
    AbilitySlot, Cheat, EntityId, HeroId, MapId, Order, OutgoingOrder, Pick, ServerMsg, SlotId,
    Team, TickMode, WorldView, encode_frame_to_vec,
};
use bota_server::game::{MatchConfig, OrderDelay};
use bota_server::local::LocalMatch;

pub const MAP0: MapId = MapId(0);
pub const MAP2: MapId = MapId(2);

pub fn config_for(map: MapId, picks: Vec<Pick>, cheats: bool) -> MatchConfig {
    let def = map_of(map);
    MatchConfig {
        match_id: 9001,
        master_key: [0x5A; 32],
        stream: 9001,
        picks,
        map,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        starting_gold_lost: Vec::new(),
        objectives: def.default_objectives,
        runes: def.default_runes,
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
    seq: Vec<u32>,
}

impl ContractHarness {
    pub fn new(cfg: MatchConfig) -> Self {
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
        let (local, initial) = LocalMatch::new(&cfg, &delays).expect("local match");
        let mut harness = Self {
            local,
            sessions,
            spectator,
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
        let view = self.seat_view(seat);
        let slot = SlotId(seat as u8);
        let player = view.player(slot).expect("seat player view");
        let ctx = OrderContext::new(
            view,
            player,
            self.local.world().map,
            self.local.world().catalogue,
            self.local.world().cheats,
        );
        let verdict = ctx.check(unit, order, false);
        let sim_unit = unit.map(|id| self.translate_id(seat, id));
        let mut sim_order = order;
        sim_order.visit_ids(&mut |id| *id = self.translate_id(seat, *id));
        let admitted = self
            .local
            .world()
            .validate_order(slot, sim_unit, &sim_order);
        match verdict {
            Verdict::Legal => assert!(
                admitted.is_ok(),
                "seat {seat} order {order:?} was Verdict::Legal but server rejected: {admitted:?}"
            ),
            Verdict::Illegal(reason) => assert!(
                admitted.is_err(),
                "seat {seat} order {order:?} was Verdict::Illegal({reason:?}) but server accepted"
            ),
            Verdict::Unknown(_) => {}
        }
        verdict
    }

    fn ingest_streams(&mut self, streams: Vec<Vec<ServerMsg>>, include_spectator: bool) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for msg in stream {
                if matches!(msg, ServerMsg::MatchStart { .. }) {
                    continue;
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
