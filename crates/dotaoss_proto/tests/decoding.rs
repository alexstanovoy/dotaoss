//! A frame is decoded into one message and nothing else, and a hostile frame of the largest size
//! makes a reader allocate little more than the frame itself.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use dotaoss_proto::{
    ClientMsg, CodecError, EventKind, FrameReader, FullRecord, Kit, MAX_DECODED_BYTES,
    MAX_PAYLOAD_LEN, ServerMsg, Tick, Vec2, WorldView, decode_payload, encode_frame_to_vec,
};

thread_local! {
    /// The bytes this thread has allocated less those it has freed, and the
    /// most that was since the last reset. The threads of the test harness and
    /// the other tests allocate, too, whenever they get to run.
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

fn count(change: isize) {
    LIVE.set(LIVE.get() + change);
    PEAK.set(PEAK.get().max(LIVE.get()));
}

// SAFETY: forwards every call to the system allocator and only counts the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        count(layout.size().cast_signed());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(-layout.size().cast_signed());
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        count(new_size.cast_signed() - layout.size().cast_signed());
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// What `read` allocated at its peak beyond what was live when it began.
fn peak_of<T>(read: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.get();
    PEAK.set(before);
    let out = read();
    let peak = PEAK.get() - before;
    (
        out,
        usize::try_from(peak).expect("the peak starts at what is live"),
    )
}

fn varint(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

/// A `Kit` whose item list claims `claimed` slots and holds that many empty ones: a byte each on
/// the wire and an `Option<ItemView>` each in memory.
fn kit_of_empty_slots(claimed: usize) -> Vec<u8> {
    let mut payload = vec![0]; // no abilities
    payload.extend(varint(claimed));
    payload.resize(payload.len() + claimed, 0); // each slot None
    payload.push(0); // no town portal
    payload.push(0); // no eligible sale slots
    payload.push(0); // normal respawn
    payload.push(0); // no equipped neutral artifact
    payload.push(0); // max_hp = 0
    payload.push(0); // max_mana = 0
    payload.push(0); // no death recap
    payload
}

#[test]
fn a_frame_of_the_largest_size_allocates_little_more_than_itself_whatever_it_claims() {
    let payload = kit_of_empty_slots(MAX_PAYLOAD_LEN - 14);
    assert!(payload.len() <= MAX_PAYLOAD_LEN);
    let (read, peak) = peak_of(|| decode_payload::<Kit>(&payload).map(drop));
    assert_eq!(read, Err(CodecError::Malformed), "items");
    assert!(
        peak <= 64 * 1024,
        "items: {peak} bytes allocated reading it"
    );
}

/// The largest legal event collection, with the unchanged decoded-memory ceiling.
#[test]
fn the_most_events_a_frame_holds_are_read_within_the_decoded_bound() {
    let event = EventKind::TreeGrew { at: Vec2::ZERO };
    let events = vec![event.clone(); dotaoss_proto::MAX_EVENTS_PER_BATCH];
    let payload = postcard::to_allocvec(&ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(1),
        view: WorldView::default(),
        events,
    })))
    .expect("a payload");
    assert!(payload.len() <= MAX_PAYLOAD_LEN, "{}", payload.len());
    let (read, peak) = peak_of(|| decode_payload::<ServerMsg>(&payload));
    assert!(
        matches!(&read, Ok(ServerMsg::Spectate(record)) if record.events.len() == dotaoss_proto::MAX_EVENTS_PER_BATCH)
    );
    assert!(
        peak <= MAX_DECODED_BYTES,
        "{peak} bytes to read {} of them",
        payload.len()
    );
    drop(read);
    // This formerly fit the minimum-size wire bound, but exceeds the new
    // memory-based count limit. Refuse it explicitly without dropping entries.
    let events = vec![event; (MAX_PAYLOAD_LEN - 64) / 3];
    let payload = postcard::to_allocvec(&ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(1),
        view: WorldView::default(),
        events,
    })))
    .unwrap();
    assert!(payload.len() <= MAX_PAYLOAD_LEN);
    let (read, peak) = peak_of(|| decode_payload::<ServerMsg>(&payload));
    assert_eq!(read, Err(CodecError::Malformed));
    assert!(
        peak <= MAX_DECODED_BYTES,
        "{peak} bytes while rejecting an oversized collection"
    );
}

#[test]
fn a_collection_at_its_bound_is_read_and_one_past_it_is_not() {
    let most = dotaoss_proto::HERO_ITEM_SLOTS;
    assert!(decode_payload::<Kit>(&kit_of_empty_slots(most)).is_ok());
    assert_eq!(
        decode_payload::<Kit>(&kit_of_empty_slots(most + 1)),
        Err(CodecError::Malformed)
    );
}

#[test]
fn a_frame_has_one_encoding_so_bytes_after_the_message_are_refused() {
    let frame = encode_frame_to_vec(&ServerMsg::Ping).expect("a frame");
    let payload = &frame[dotaoss_proto::LEN_PREFIX..];
    assert!(matches!(
        decode_payload::<ServerMsg>(payload),
        Ok(ServerMsg::Ping)
    ));
    let mut padded = payload.to_vec();
    padded.push(0);
    assert_eq!(
        decode_payload::<ServerMsg>(&padded),
        Err(CodecError::Malformed)
    );

    let mut stream = FrameReader::new();
    let mut longer = frame.clone();
    longer.push(0);
    let length = (payload.len() + 1) as u32;
    longer[..dotaoss_proto::LEN_PREFIX].copy_from_slice(&length.to_le_bytes());
    stream.push(&longer).expect("push");
    assert_eq!(
        stream.next_message::<ServerMsg>(),
        Err(CodecError::Malformed)
    );

    let hello = ClientMsg::hello(dotaoss_proto::Role::Bot, "bot", None);
    let mut payload = postcard::to_allocvec(&hello).expect("a payload");
    payload.extend_from_slice(&[1, 2, 3]);
    assert_eq!(
        decode_payload::<ClientMsg>(&payload),
        Err(CodecError::Malformed)
    );
}

#[test]
fn a_full_frame_of_paid_events_fits_the_same_decoded_memory_budget() {
    use dotaoss_proto::{EntityId, GoldWhy, Payment, SlotId, Team};
    let event = EventKind::Paid {
        to: SlotId::of::<0>(),
        team: Team::Radiant,
        payment: Payment::Gold {
            amount: 49,
            gross: 49,
            why: GoldWhy::FlagbearerBonus,
        },
        from: Some(EntityId::new(1, 1)),
    };
    let size = postcard::to_allocvec(&event)
        .expect("an encoded payment")
        .len();
    let count = ((MAX_PAYLOAD_LEN - 64) / size).min(dotaoss_proto::MAX_EVENTS_PER_BATCH);
    let events = vec![event; count];
    let payload = postcard::to_allocvec(&ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(1),
        view: WorldView::default(),
        events,
    })))
    .expect("a payload");
    assert!(payload.len() <= MAX_PAYLOAD_LEN);
    let (read, peak) = peak_of(|| decode_payload::<ServerMsg>(&payload));
    assert!(matches!(read, Ok(ServerMsg::Spectate(_))));
    assert!(
        peak <= MAX_DECODED_BYTES,
        "{peak} decoded bytes for a full paid-event frame"
    );
}

#[test]
fn unknown_later_fact_variant_fails_decode_so_minor_bumps_are_mandatory() {
    let view = WorldView {
        tick: Tick::new(7),
        ..WorldView::default()
    };
    let mut raw = postcard::to_allocvec(&view).expect("encode");
    assert_eq!(raw.pop(), Some(0), "empty later vec ends with length 0");
    raw.extend([1, 1]); // one fact of unknown variant index 1
    assert_eq!(
        decode_payload::<WorldView>(&raw),
        Err(CodecError::Malformed)
    );
    raw.pop();
    raw.push(0); // variant 0 (LaterFact::Reserved) decodes cleanly
    let decoded = decode_payload::<WorldView>(&raw).expect("reserved variant decodes");
    assert_eq!(decoded.later, vec![dotaoss_proto::LaterFact::Reserved]);
}

#[test]
fn warmed_player_clone_from_makes_zero_allocations() {
    use dotaoss_proto::{
        AbilityId, AbilityView, Aim, DeathRecap, HeroId, Inflictor, ItemId, NeutralEnchantmentView,
        NeutralOfferView, OwnPlayerView, PlayerView, RecapAttacker, RecapEntry, RecapKiller,
        RecapRow, SlotId, Team, Ticks,
    };

    let make_player = |own: OwnPlayerView| PlayerView {
        slot: SlotId::of::<0>(),
        team: Team::Radiant,
        hero: HeroId::PUDGE,
        unit: None,
        level: 1,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: None,
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: Some(own),
    };
    let offers = (1..=4u8)
        .map(|tier| NeutralOfferView {
            tier,
            artifacts: vec![ItemId(1); 4],
            enchantments: vec![
                NeutralEnchantmentView {
                    item: ItemId(2),
                    level: 1,
                };
                4
            ],
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let kit = Kit {
        abilities: vec![
            AbilityView {
                id: AbilityId::ROT,
                level: Some(1),
                max_level: 4,
                aim: Aim::Own,
                passive: false,
                on: false,
                own: None,
            };
            6
        ],
        items: vec![None; 9],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 1000,
        max_mana: 400,
        recap: Some(DeathRecap {
            fell_at: Tick::new(900),
            killer: RecapKiller {
                attacker: RecapAttacker::Hero(HeroId::AXE),
                player: Some(SlotId::of::<1>()),
                level: 10,
            },
            rows: vec![RecapRow {
                attacker: RecapAttacker::Hero(HeroId::AXE),
                attack: 120,
                entries: vec![RecapEntry {
                    source: Inflictor::Ability(AbilityId::ROT),
                    damage: 250,
                }],
                total: 370,
            }],
            physical: 120,
            magical: 250,
            pure: 0,
            total: 370,
        }),
    };
    for (name, own) in [
        (
            "plain",
            OwnPlayerView {
                stash: Some(vec![None; 6]),
                ..Default::default()
            },
        ),
        (
            "neutral offers",
            OwnPlayerView {
                stash: Some(vec![None; 6]),
                neutral_offers: offers,
                ..Default::default()
            },
        ),
        (
            "dead hero kit with recap",
            OwnPlayerView {
                stash: Some(vec![None; 6]),
                kit: Some(kit),
                ..Default::default()
            },
        ),
    ] {
        let src = make_player(own);
        let mut dst = src.clone();
        dst.clone_from(&src);
        ALLOCS.set(0);
        dst.clone_from(&src);
        assert_eq!(
            ALLOCS.get(),
            0,
            "clone_from on warmed PlayerView ({name}) must allocate 0 times"
        );
        assert_eq!(dst, src);
    }
}
