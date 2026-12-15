//! Joined-seat driver for one team. Only this feature performs wire I/O.
pub mod lobby;
mod seat;
pub use seat::{Outcome, PauseResponse, PlayError, TurnStream, play_seat};
#[cfg(not(target_arch = "wasm32"))]
pub use seat::{play_at, play_link};
use crate::{
    Bot, BotRng, BotSession, Commands, Turn,
    orders::{Delivery, delivery},
};
use dotaoss_client::{IssuedOrder, Seated, Transport};
use dotaoss_proto::{AbortReason, ClientMsg, Order, ServerMsg, Target};
use std::io;

#[derive(Debug, Default)]
pub struct Played {
    pub outcomes: Vec<Outcome>,
    pub orders_sent: u64,
    pub aborted: Option<AbortReason>,
    pub last_tick: Option<u32>,
}
struct Connection<T> {
    transport: T,
    stream: TurnStream,
    outcome: Option<Outcome>,
}

/// Play a lossless stream with one connection per controlled seat.
pub fn play<T: Transport>(
    connections: Vec<(T, Seated)>,
    bot: &mut dyn Bot,
    seed: u64,
) -> io::Result<Played> {
    let mut rng = BotRng::new(seed);
    let mut expected = None;
    drive(connections, &[], None, |sessions, commands| {
        let tick = sessions[0].current().expect("completed tick").tick;
        if expected.is_some_and(|next| next != tick) {
            return Err(io::Error::other("repeated or missing bot turn"));
        }
        expected = tick.checked_add(1);
        let turn = Turn {
            tick,
            sessions,
            rng: &mut rng,
        };
        turn.validate(bot.seats(), commands)
            .map_err(io::Error::other)?;
        bot.think(turn, commands).map_err(io::Error::other)?;
        if commands.seats() != bot.seats() {
            return Err(io::Error::other("bot changed its seats"));
        }
        Ok(false)
    })
}

/// A deadline host may retire its controller. Returning true stops its bodies.
pub fn drive<T: Transport>(
    connections: Vec<(T, Seated)>,
    draft_frames: &[ServerMsg],
    recording: Option<&mut dyn io::Write>,
    mut decide: impl FnMut(&[&BotSession], &mut Commands) -> io::Result<bool>,
) -> io::Result<Played> {
    if connections.is_empty() || connections.len() > dotaoss_proto::limits::MAX_SEATS / 2 {
        return Err(io::Error::other(crate::CommandError::InvalidSeatSet));
    }
    let mut seats: Vec<_> = connections.iter().map(|(_, seat)| seat.slot).collect();
    seats.sort_unstable();
    let mut commands = Commands::for_seats(&seats).map_err(io::Error::other)?;
    let mut recording = recording.map(Recording::new);
    if let Some(writer) = recording.as_mut() {
        writer.write_preamble()?;
        for frame in draft_frames {
            writer.record(&dotaoss_proto::ReplayRecord::Msg(frame.clone()))?;
        }
    }
    let mut connections: Vec<_> = connections
        .into_iter()
        .map(|(transport, seated)| Connection {
            transport,
            stream: TurnStream::new(seated),
            outcome: None,
        })
        .collect();
    let mut result = Played::default();
    let mut last = None;
    let mut retired = false;
    for _ in 0..u32::MAX {
        for (index, connection) in connections.iter_mut().enumerate() {
            if connection.outcome.is_none() {
                let aborted = if index == 0 {
                    collect_tick(connection, &mut recording)?
                } else {
                    collect_tick(connection, &mut None)?
                };
                if let Some(reason) = aborted {
                    result.aborted = Some(reason);
                    return Ok(result);
                }
            }
        }
        if connections
            .iter()
            .all(|connection| connection.outcome.is_some())
        {
            result.outcomes = connections
                .into_iter()
                .map(|connection| connection.outcome.expect("all seats ended"))
                .collect();
            return Ok(result);
        }
        if connections
            .iter()
            .any(|connection| connection.outcome.is_some())
        {
            continue;
        }
        let match_id = connections[0].stream.match_id();
        if match_id.is_none()
            || connections
                .iter()
                .any(|seat| seat.stream.match_id() != match_id)
        {
            return Err(io::Error::other(
                "connections belong to different teams or matches",
            ));
        }
        let mut sessions = connections
            .iter()
            .map(|connection| {
                connection
                    .stream
                    .session()
                    .ok_or_else(|| io::Error::other("tick without a session"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let first = sessions[0];
        // Match terms and seat ownership are immutable after the initial MatchStart.
        if last.is_none()
            && sessions.iter().any(|session| {
                session.team() != first.team() || session.statics() != first.statics()
            })
        {
            return Err(io::Error::other(
                "connections belong to different teams or matches",
            ));
        }
        let tick = sessions
            .iter()
            .filter_map(|session| session.current().map(|view| view.tick))
            .max()
            .ok_or_else(|| io::Error::other("missing bot snapshot"))?;
        result.last_tick = Some(tick);
        commands.clear();
        if last.is_none_or(|last| tick > last) {
            last = Some(tick);
            sessions.sort_unstable_by_key(|session| session.slot());
            retired = decide(&sessions, &mut commands)?;
            if commands.seats() != seats {
                return Err(io::Error::other("bot changed its seats"));
            }
        }
        for connection in &mut connections {
            send_turn(connection, &commands, &mut result, retired)?;
        }
    }
    Err(io::Error::other("match exceeded the protocol tick range"))
}

fn send_turn<T: Transport>(
    connection: &mut Connection<T>,
    commands: &Commands,
    result: &mut Played,
    retired: bool,
) -> io::Result<()> {
    let session = connection.stream.session_mut().expect("a complete tick");
    let mut refused = if retired {
        stand(&mut connection.transport, session, result)?
    } else {
        0
    };
    let slot = session.slot().expect("joined seat");
    let mut unsent = 0;
    for (_, line) in commands.lines().filter(|(seat, _)| *seat == slot) {
        connection.transport.send(&ClientMsg::Say(line.clone()))?;
    }
    for (_, &order) in commands.iter().filter(|(seat, _)| *seat == slot) {
        match delivery(session, order) {
            Delivery::Send => {}
            Delivery::Bodiless => {
                unsent += 1;
                continue;
            }
            Delivery::Repeat => continue,
        }
        let mut seat = session
            .seated()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let seen = seat.latest();
        match seat.issue(order, seen, |outgoing| {
            connection.transport.send(&outgoing.message())
        }) {
            Ok(_) => result.orders_sent += 1,
            Err(dotaoss_client::SubmitError::Issue(dotaoss_client::IssueError::Refused(_))) => {
                refused = refused.saturating_add(1);
                continue;
            }
            Err(dotaoss_client::SubmitError::Issue(dotaoss_client::IssueError::TooManyPending)) => {
                break;
            }
            Err(dotaoss_client::SubmitError::Enqueue(err)) => return Err(err),
            Err(dotaoss_client::SubmitError::Issue(err)) => {
                return Err(io::Error::other(err.to_string()));
            }
        }
    }
    if let Some(tick) = session.end_turn() {
        connection.transport.send(&ClientMsg::Ack { tick })?;
    }
    connection.stream.withheld(unsent);
    connection.stream.refused(refused);
    Ok(())
}

fn collect_tick<T: Transport>(
    connection: &mut Connection<T>,
    recording: &mut Option<Recording<'_>>,
) -> io::Result<Option<AbortReason>> {
    let next = connection.stream.receive(
        &mut connection.transport,
        &mut (),
        PauseResponse::Wait,
        |message| {
            if let Some(writer) = recording.as_mut() {
                writer.record(&dotaoss_proto::ReplayRecord::Msg(message.clone()))?;
            }
            Ok(())
        },
    );
    match next {
        Ok(outcome) => {
            connection.outcome = outcome;
            Ok(None)
        }
        Err(PlayError::Aborted(reason)) => Ok(Some(reason)),
        Err(PlayError::Closed) => Err(io::Error::other("server closed before match end")),
        Err(PlayError::Io(error)) => Err(error),
        Err(PlayError::Session(error)) => Err(io::Error::other(error.to_string())),
        Err(PlayError::Observer(never)) => match never {},
    }
}

// Retirement is a host decision, so it uses only ordinary stop orders for the controlled bodies.
fn stand(
    transport: &mut impl Transport,
    session: &mut BotSession,
    result: &mut Played,
) -> io::Result<u32> {
    let stop = Order::Move {
        target: Target::None,
    };
    let hero = session.own_hero().map(|_| IssuedOrder::hero(stop));
    let courier = session
        .own_courier()
        .map(|unit| IssuedOrder::courier(unit.id, stop));
    let mut refused = 0u32;
    for order in [hero, courier].into_iter().flatten() {
        if session.ledger().repeats(order) {
            continue;
        }
        let mut seat = session
            .seated()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let seen = seat.latest();
        match seat.issue(order, seen, |outgoing| transport.send(&outgoing.message())) {
            Ok(_) => result.orders_sent += 1,
            Err(dotaoss_client::SubmitError::Issue(dotaoss_client::IssueError::Refused(_))) => {
                refused = refused.saturating_add(1);
                continue;
            }
            Err(dotaoss_client::SubmitError::Issue(dotaoss_client::IssueError::TooManyPending)) => {
                break;
            }
            Err(dotaoss_client::SubmitError::Enqueue(err)) => return Err(err),
            Err(dotaoss_client::SubmitError::Issue(err)) => {
                return Err(io::Error::other(err.to_string()));
            }
        }
    }
    Ok(refused)
}

const MAX_RECORDING_BYTES: u64 = 1 << 30;
const MAX_RECORDING_FRAMES: u64 = 1 << 20;
struct Recording<'a> {
    writer: &'a mut dyn io::Write,
    bytes: u64,
    frames: u64,
    max_bytes: u64,
    max_frames: u64,
}
impl<'a> Recording<'a> {
    fn new(writer: &'a mut dyn io::Write) -> Self {
        Self {
            writer,
            bytes: 0,
            frames: 0,
            max_bytes: MAX_RECORDING_BYTES,
            max_frames: MAX_RECORDING_FRAMES,
        }
    }
    fn write_preamble(&mut self) -> io::Result<()> {
        let preamble = dotaoss_proto::encode_preamble(
            dotaoss_proto::REPLAY_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        );
        let bytes = self
            .bytes
            .checked_add(preamble.len() as u64)
            .filter(|&bytes| bytes <= self.max_bytes)
            .ok_or_else(|| {
                io::Error::other("recording byte cap reached; recording was not published")
            })?;
        self.writer.write_all(&preamble)?;
        self.bytes = bytes;
        Ok(())
    }
    fn record(&mut self, record: &dotaoss_proto::ReplayRecord) -> io::Result<()> {
        if self.frames >= self.max_frames {
            return Err(io::Error::other(
                "recording frame cap reached; recording was not published",
            ));
        }
        let frame = dotaoss_proto::encode_frame_to_vec(record).map_err(io::Error::other)?;
        let bytes = self
            .bytes
            .checked_add(frame.len() as u64)
            .filter(|&bytes| bytes <= self.max_bytes)
            .ok_or_else(|| {
                io::Error::other("recording byte cap reached; recording was not published")
            })?;
        self.writer.write_all(&frame)?;
        self.bytes = bytes;
        self.frames += 1;
        Ok(())
    }
}
#[cfg(test)]
mod recording_tests {
    use super::*;
    #[test]
    fn recording_limits_stop_before_writing_an_excess_frame_or_byte() {
        let record = dotaoss_proto::ReplayRecord::Msg(ServerMsg::Ping);
        for byte_cap in [false, true] {
            let mut bytes = Vec::new();
            let size = {
                let mut writer = Recording::new(&mut bytes);
                if byte_cap {
                    writer.max_bytes =
                        dotaoss_proto::encode_frame_to_vec(&record).unwrap().len() as u64;
                } else {
                    writer.max_frames = 1;
                }
                writer.record(&record).unwrap();
                let size = writer.bytes;
                let error = writer.record(&record).unwrap_err();
                assert!(error.to_string().contains(if byte_cap {
                    "byte cap"
                } else {
                    "frame cap"
                }));
                assert_eq!(writer.frames, 1);
                assert_eq!(writer.bytes, size);
                size
            };
            assert_eq!(bytes.len() as u64, size);
        }
    }

    #[test]
    fn drive_survives_locally_refused_order_and_plays_to_completion() {
        use dotaoss_proto::{
            Angle, Attributes, EntityId, Fixed, HeroId, ItemSlot, MapId, MatchInfo, MatchRules,
            MatchStats, ObjectiveSet, Pick, PlayerId, PlayerView, RulePreset, RuneSet, SlotId,
            StatusFlags, Team, TickMode, UnitKind, UnitView, Vec2, WorldView,
        };
        use std::collections::VecDeque;

        struct Scripted {
            inbound: VecDeque<ServerMsg>,
            outbound: Vec<ClientMsg>,
        }
        impl Transport for Scripted {
            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                Ok(self.inbound.pop_front())
            }
            fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
                self.outbound.push(msg.clone());
                Ok(())
            }
        }

        let info = MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), RulePreset::SoloMid)
            },
        };
        let hero_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let hero = UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: hero_id,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            pos: Vec2::from_ints(500, 500),
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(305),
            attack_damage: 45,
            attack_damage_min: 45,
            attack_damage_max: 51,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(525),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::from_int(3),
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::SHADOW_FIEND),
            owner: Some(SlotId(0)),
            level: 1,
            abilities: Vec::new(),
            items: vec![None; dotaoss_proto::limits::HERO_ITEM_SLOTS],
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        };
        let player = PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
            unit: Some(hero_id),
            level: 1,
            xp: 0,
            gold: Some(600),
            stash: Some(vec![None; dotaoss_core::rules::STASH_SLOTS]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        };
        let view = WorldView {
            tick: 1,
            viewer: Some(Team::Radiant),
            units: vec![hero],
            players: vec![player],
            ..Default::default()
        };
        let transport = Scripted {
            inbound: VecDeque::from([
                ServerMsg::MatchStart { info },
                ServerMsg::Snapshot { view },
                ServerMsg::Events {
                    tick: 1,
                    events: Vec::new(),
                },
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: 1,
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId(0),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(HeroId::SHADOW_FIEND),
            rejoin: None,
        };
        let played = drive(
            vec![(transport, seated)],
            &[],
            None,
            |_sessions, commands| {
                commands
                    .push(
                        SlotId(0),
                        IssuedOrder::hero(Order::Use {
                            slot: ItemSlot(0),
                            target: Target::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                commands
                    .push(
                        SlotId(0),
                        IssuedOrder::hero(Order::Move {
                            target: Target::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                Ok(false)
            },
        )
        .expect("refused order must not abort drive");
        assert_eq!(played.outcomes.len(), 1);
        assert_eq!(played.outcomes[0].winner, Team::Radiant);
        assert_eq!(played.outcomes[0].rejections, 1);
        assert_eq!(played.orders_sent, 1);
    }
}
