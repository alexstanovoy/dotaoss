//! Arbitrary `ServerMsg` sequences fed through `Seat::ingest` into `ClientSession`,
//! exercising seated and spectator ingestion, `MatchStart`-driven `MatchStatic` construction,
//! `SeatIdentity` tracking, zero-alloc `shop::Buyer`, and `ReadySeat::{check, issue}` with
//! arbitrary `seen` ticks without panicking.
#![no_main]

use core::hint::black_box;

use dotaoss_client_sdk::shop::Buyer;
use dotaoss_client_sdk::{AckPolicy, ClientSession, IssuedOrder, Seat, Seated, SessionOptions};
use dotaoss_proto::{
    ItemId, MapPos, NavTarget, Order, PlayerId, SeatOrder, ServerMsg, SlotId, Tick, TickMode, Vec2,
    decode_payload,
};
use libfuzzer_sys::fuzz_target;

fn probe(session: &mut ClientSession, salt: u8) {
    black_box(session.seat_identity(SlotId::of::<0>()));
    black_box(session.seat_identity(SlotId::of::<1>()));
    black_box(session.seat_identity(SlotId::UNOWNED));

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
        && let Some(buyer) = Buyer::for_view(
            view,
            SlotId::new(salt & 1).expect("slot"),
            session.statics(),
        )
    {
        for item in items {
            black_box(buyer.quote(item));
        }
    }
    if let Ok(mut seat) = session.seated() {
        let cmd = match salt & 3 {
            0 => IssuedOrder::hero(Order::Move {
                target: NavTarget::None,
            }),
            1 => IssuedOrder::hero(Order::Buy {
                item: ItemId::TANGO,
            }),
            2 => IssuedOrder::seat(SeatOrder::Glyph),
            _ => IssuedOrder::seat(SeatOrder::Scan {
                at: MapPos::clamped(Vec2::ZERO),
            }),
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
        1 => AckPolicy::OnTick,
        _ => AckPolicy::Never,
    };
    let options = SessionOptions {
        ack,
        ..SessionOptions::default()
    };
    let mut seat = if mode & 1 == 0 {
        Seat::watching(options)
    } else {
        let tick_mode = if mode & 2 != 0 {
            TickMode::Realtime
        } else {
            TickMode::Lockstep
        };
        Seat::new(
            Seated {
                player: PlayerId(1),
                slot: SlotId::new((mode >> 4) & 0x0f).unwrap_or(SlotId::UNOWNED),
                tick_rate: 30,
                mode: tick_mode,
                hero: None,
                rejoin: None,
            },
            options,
        )
    };

    for (index, frame) in dotaoss_fuzz::frames(rest).enumerate() {
        let Ok(msg) = decode_payload::<ServerMsg>(frame) else {
            continue;
        };
        let failed = seat.ingest(msg, &mut ()).is_err();
        black_box(seat.seat_identity(SlotId::of::<0>()));
        black_box(seat.seat_identity(SlotId::of::<1>()));
        if let Some(session) = seat.session_mut() {
            probe(session, mode.wrapping_add(index as u8));
        }
        if failed {
            break;
        }
    }
});
