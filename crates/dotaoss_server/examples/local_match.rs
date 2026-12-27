//! A bot written against `dotaoss_client_sdk`, playing a lockstep match
//! inside this process: two Shadow Fiends, each walking to the middle of the
//! map and fighting there, until the match ends.
//!
//! ```text
//! cargo run --release -p dotaoss_server --example local_match
//! cargo run --release -p dotaoss_server --example local_match -- --replay match.drp
//! cargo run --release -p dotaoss_server --example local_match -- --runes all
//! ```
//!
//! With `--replay FILE` the match is also written as a replay, the one a
//! server records of the same match, for a viewer to open. With `--runes
//! LIST` (`all`, or kinds by name, as the server takes them) the match
//! spawns those runes; the map's own default is none.

use dotaoss_client_sdk::{
    AckPolicy, ClientSession, Ingested, IssuedOrder, MatchStatic, SessionOptions,
};
use dotaoss_core::{DOTA_ID, map_of, rules_for};
use dotaoss_proto::{
    AttackTarget, HeroId, Order, OutgoingOrder, Pick, ReplayRecord, RulePreset, ServerMsg, SlotId,
    Team, TickMode, Vec2,
};
use dotaoss_server::replay::ReplayWriter;
use dotaoss_server::{MatchConfig, OrderDelay, local::LocalMatch};
use dotaoss_world::LocalMatchKits as _;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut replay = None;
    let mut runes = None;
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--replay", Some(path)) => replay = Some(path),
            ("--runes", Some(list)) => match dotaoss_proto::RuneSet::parse(&list) {
                Ok(set) => runes = Some(set),
                Err(reason) => {
                    eprintln!("--runes: {reason}");
                    std::process::exit(2);
                }
            },
            _ => {
                eprintln!("usage: local_match [--replay FILE] [--runes LIST]");
                std::process::exit(2);
            }
        }
    }
    let pick = |slot, team| Pick {
        slot: SlotId::new(slot).expect("slot"),
        team,
        hero: HeroId::SHADOW_FIEND,
    };
    let mut rules = rules_for(DOTA_ID, RulePreset::SoloMid);
    if let Some(runes) = runes {
        rules.runes = runes;
    }
    let cfg = MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 1,
        master_key: [7; 32],
        stream: 1,
        picks: vec![pick(0, Team::Radiant), pick(1, Team::Dire)],
        map: DOTA_ID,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        rules,
        catalogue: dotaoss_core::Catalogue::FULL,
    };
    let map = map_of(cfg.map);
    let [a, b] = map.fountains;
    let middle = Vec2::from_ints(
        (a.x.to_int() + b.x.to_int()) / 2,
        (a.y.to_int() + b.y.to_int()) / 2,
    );
    let (mut local, opening) = if replay.is_some() {
        LocalMatch::new_recorded(&cfg, &[OrderDelay::NONE])
    } else {
        LocalMatch::new(&cfg, &[OrderDelay::NONE])
    }
    .expect("a valid match");
    let mut writer = replay.map(|path| {
        let mut writer = ReplayWriter::create(path.as_ref(), None).expect("a replay file to write");
        writer.set_rules_identity(dotaoss_world::SIM_FINGERPRINT);
        writer.record(&ReplayRecord::Msg(opening[0][0].clone()));
        writer
    });
    let mut sessions = sessions(&opening);
    let mut pending = opening;
    loop {
        // Fold what each seat was sent, then decide at most one order per seat:
        // the example's heroes need no more.
        let mut winner = None;
        let mut orders = Vec::new();
        for (session, stream) in sessions.iter_mut().zip(pending) {
            for message in stream {
                if let ServerMsg::MatchStart { .. } = message {
                    continue; // the session was built from it
                }
                if let Ingested::Over { winner: won, .. } =
                    session.ingest(message, &mut ()).expect("folds")
                {
                    winner = Some(won);
                }
            }
            let Some(view) = session.current() else {
                orders.push(None);
                continue;
            };
            // Walk to the middle of the map between the fountains, fighting what
            // is met on the way. The order stands until the hero dies, so it is
            // given again every twenty seconds: a hero that fell and came back
            // walks again.
            let order = IssuedOrder::hero(Order::Attack {
                target: AttackTarget::Pos(middle),
            });
            let due = (view.tick.index() <= 1 || view.tick.index() % 600 == 1)
                && session.own_hero().is_some();
            let sent = due.then(|| {
                let mut seat = session.seated().expect("a snapshot was seen");
                let seen = seat.latest();
                let mut outgoing = None;
                seat.issue(order, seen, |sent| {
                    outgoing = Some(sent.clone());
                    Ok::<_, core::convert::Infallible>(())
                })
                .expect("attack move is legal");
                outgoing.expect("enqueued")
            });
            orders.push(sent);
        }
        if let Some(writer) = writer.as_mut() {
            local
                .take_records()
                .iter()
                .for_each(|record| writer.record(record));
        }
        if let Some(winner) = winner {
            println!("tick {}: match over, winner {winner:?}", local.tick());
            writer.into_iter().for_each(|writer| {
                writer.finish();
            });
            return;
        }
        let given: Vec<&[OutgoingOrder]> = orders.iter().map(Option::as_slice).collect();
        pending = local.step(&given).expect("a step");
    }
}

/// One session per seat, built from its stream's `MatchStart`, to fold what
/// that seat is sent, in order.
fn sessions(opening: &[Vec<ServerMsg>]) -> Vec<ClientSession> {
    let mut sessions = Vec::new();
    for (slot, stream) in opening.iter().enumerate() {
        let ServerMsg::MatchStart { info } = &stream[0] else {
            unreachable!("a stream starts with MatchStart");
        };
        // The caller steps the match itself, so nothing is acknowledged.
        let options = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let statics = MatchStatic::new(info).expect("valid terms");
        let session = ClientSession::seat(
            statics,
            SlotId::new(slot as u8).expect("slot"),
            Some(HeroId::SHADOW_FIEND),
            options,
        )
        .expect("a seat");
        sessions.push(session);
    }
    sessions
}
