//! Arbitrary `ServerMsg` sequences fed directly into an initialized `ClientSession::ingest`,
//! exercising seated and spectator ingestion, `SeatIdentity` tracking, zero-alloc `shop::Buyer`,
//! and `ReadySeat::{check, issue}` with arbitrary `seen` ticks without panicking.
#![no_main]

use core::hint::black_box;
use std::sync::{Arc, OnceLock};

use dotaoss_client::shop::Buyer;
use dotaoss_client::{AckPolicy, ClientSession, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_core::{Catalogue, rules_for};
use dotaoss_proto::{
    HeroId, ItemId, MapId, MatchInfo, MatchRules, ObjectiveSet, Order, Pick, RulePreset, RuneSet,
    ServerMsg, SlotId, Target, Team, Tick, TickMode, Vec2, decode_payload,
};
use libfuzzer_sys::fuzz_target;

fn statics(cheats: bool) -> Arc<MatchStatic> {
    static PLAIN: OnceLock<Arc<MatchStatic>> = OnceLock::new();
    static CHEATS: OnceLock<Arc<MatchStatic>> = OnceLock::new();
    let cell = if cheats { &CHEATS } else { &PLAIN };
    Arc::clone(cell.get_or_init(|| {
        let mut rules = rules_for(MapId(0), RulePreset::SoloMid);
        rules.pregame_ticks = 0;
        rules.shop_range = 200;
        rules.objectives = ObjectiveSet::NONE;
        rules.runes = RuneSet::NONE;
        let info = MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::PUDGE,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ],
            shop: Vec::new(),
            fountains: [Vec2::from_ints(2200, 2600), Vec2::from_ints(15_500, 15_500)],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats,
            catalogue: Catalogue::FULL.prefix(),
            rules: MatchRules { ..rules },
        };
        MatchStatic::new(&info).expect("valid fuzz match info")
    }))
}

fn probe(session: &mut ClientSession, salt: u8) {
    black_box(session.seat_identity(SlotId(0)));
    black_box(session.seat_identity(SlotId(1)));
    black_box(session.seat_identity(SlotId(255)));

    let items = [
        ItemId::BOOTS,
        ItemId::POWER_TREADS,
        ItemId::BLINK_DAGGER,
        ItemId::OBSERVER_WARD,
        ItemId(u16::MAX),
    ];
    if let Some(buyer) = Buyer::of(session) {
        for item in items {
            black_box(buyer.quote(item));
        }
    }
    if let Some(view) = session.current()
        && let Some(buyer) = Buyer::for_view(view, SlotId(salt & 1), session.statics())
    {
        for item in items {
            black_box(buyer.quote(item));
        }
    }
    if let Ok(mut seat) = session.seated() {
        let cmd = match salt & 3 {
            0 => IssuedOrder::hero(Order::Move {
                target: Target::None,
            }),
            1 => IssuedOrder::hero(Order::Buy {
                item: ItemId::TANGO,
            }),
            2 => IssuedOrder::hero(Order::Glyph),
            _ => IssuedOrder::hero(Order::Scan { at: Vec2::ZERO }),
        };
        black_box(seat.check(&cmd).is_ok());
        let latest = seat.latest().index();
        let seen = match (salt >> 2) & 3 {
            0 => Tick::new(latest),
            1 => Tick::new(latest.saturating_sub(u32::from(salt >> 4))),
            2 => Tick::new(latest.saturating_add(1)),
            _ => Tick::new(latest.saturating_sub(64)),
        };
        black_box(seat.issue(cmd, seen, |_| Ok::<_, ()>(())).is_ok());
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let ack = match (mode >> 2) & 3 {
        0 => AckPolicy::AfterTurn,
        1 => AckPolicy::OnSnapshot,
        _ => AckPolicy::Never,
    };
    let options = SessionOptions {
        ack,
        ..SessionOptions::default()
    };
    let statics = statics(mode & 16 != 0);
    let mut session = if mode & 1 == 0 {
        ClientSession::spectator(statics, options)
    } else {
        let hero = (mode & 2 != 0).then_some(HeroId::PUDGE);
        ClientSession::seat(statics, SlotId(0), hero, options).expect("slot 0 is in roster")
    };

    for (index, frame) in dotaoss_fuzz::frames(rest).enumerate() {
        let Ok(msg) = decode_payload::<ServerMsg>(frame) else {
            continue;
        };
        let failed = session.ingest(msg, &mut ()).is_err();
        probe(&mut session, mode.wrapping_add(index as u8));
        if failed {
            break;
        }
    }
});
