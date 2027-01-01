//! What a reader makes of a log that is damaged, was cut short, or was made up.

use crate::log::{numbers, open, read, record, states, told, with_index, writer, written};
use crate::tools::{Random, world};
use dotaoss_delta_stream::log::{ChunkEntry, Place};
use dotaoss_delta_stream::{LogConfig, LogError, StreamError};

/// Flips each bit of the chunks of a log: what is told then is the same as before, or ends in an error.
fn no_flipped_bit_is_silent(whole: &[u8]) {
    let mut reader = open(whole).expect("a good log");
    let chunks = reader.chunks().to_vec();
    let (truth, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    let truth = told(&truth);
    for chunk in chunks {
        let start = chunk.offset as usize;
        for at in start..start + chunk.bytes as usize {
            for bit in 0..8 {
                let mut bytes = whole.to_vec();
                bytes[at] ^= 1 << bit;
                let (events, end) = read(&mut open(&bytes).expect("the index is good"));
                if end.is_ok() {
                    assert_eq!(told(&events), truth, "bit {bit} of byte {at}");
                }
            }
        }
    }
}

/// Before a match there is no state, and a log may end there.
#[test]
fn a_flipped_bit_among_sidebands_alone_is_an_error() {
    let mut random = Random(3);
    let mut aside = writer(LogConfig::default());
    for tick in 0..20 {
        record(aside.sideband(tick, 1, &random.bytes(20)));
    }
    no_flipped_bit_is_silent(&aside.finish(None).expect("it ends").output);
}

/// The bytes of a log in front of its index, and its chunks.
fn without_index(whole: &[u8]) -> (&[u8], Vec<ChunkEntry>) {
    let chunks = open(whole).expect("a good log").chunks().to_vec();
    let end = chunks
        .last()
        .map(|last| last.offset + u64::from(last.bytes))
        .expect("a chunk");
    (&whole[..end as usize], chunks)
}

/// A log of ticks in one chunk.
fn single(ticks: std::ops::Range<u32>) -> Vec<u8> {
    let mut single = writer(LogConfig {
        chunk_ticks: u32::MAX,
        ..LogConfig::default()
    });
    for tick in ticks {
        record(single.push(tick, world(tick)));
    }
    single.finish(None).expect("it ends").output
}

fn ticks_of(whole: &[u8]) -> (Vec<u32>, Result<(), LogError>) {
    let (events, end) = read(&mut open(whole).expect("its parts are good"));
    (
        states(&events).iter().map(|state| state.tick).collect(),
        end,
    )
}

/// Each chunk is good in itself, and the index covers them exactly.
#[test]
fn a_tick_that_belongs_to_the_next_chunk_is_refused_before_it_is_told() {
    let (first, second) = (single(0..40), single(20..30));
    let (body, one) = without_index(&first);
    let (_, two) = without_index(&second);
    let start = two[0].offset as usize;
    let body = [body, &second[start..start + two[0].bytes as usize]].concat();
    let lengths = [one[0].bytes, two[0].bytes].map(u64::from);
    let finished = with_index(&body, &numbers([2, 0, lengths[0], 20, lengths[1], 39]));
    for log in [finished, body] {
        let (ticks, end) = ticks_of(&log);
        assert_eq!(ticks, Vec::from_iter(0..=20));
        let place = Place::Chunk { chunk: 0, tick: 20 };
        let cause = StreamError::TickWentBack { last: 21, next: 20 };
        assert_eq!(end, Err(LogError { place, cause }));
        // From the chunk that the tick belongs to, it is there.
        let mut reader = open(&log).unwrap();
        reader.skip_chunk();
        let (events, _) = read(&mut reader);
        assert_eq!(states(&events).len(), 10);
    }
}

#[test]
fn a_last_tick_that_is_not_that_of_the_last_record_is_an_error_and_never_told() {
    let whole = written(1_000, world);
    let (body, chunks) = without_index(&whole);
    let lengths = [chunks[0].bytes, chunks[1].bytes].map(u64::from);
    for (claimed, told) in [(950, 951), (998, 999), (1_000, 1_000), (5_000_000, 1_000)] {
        let index = numbers([2, 0, lengths[0], 900, lengths[1], claimed]);
        let log = with_index(body, &index);
        let (ticks, end) = ticks_of(&log);
        assert_eq!(ticks, Vec::from_iter(0..told), "{claimed}");
        let Place::Chunk { chunk: 1, .. } = end.unwrap_err().place else {
            panic!("{end:?}");
        };
        // No state is made up for a tick that the log never had.
        let mut reader = open(&log).unwrap();
        reader.seek(u32::MAX);
        let (events, end) = read(&mut reader);
        assert!(end.is_err());
        assert!(states(&events).iter().all(|state| state.tick < told));
    }
    let index = numbers([2, 0, lengths[0], 900, lengths[1], 999]);
    assert_eq!(ticks_of(&with_index(body, &index)).1, Ok(()));
}

#[test]
fn an_index_of_no_chunks_names_no_tick() {
    let empty = writer(LogConfig::default()).finish(None).unwrap().output;
    let header = &empty[..22];
    assert!(open(&with_index(header, &numbers([0, 0]))).is_ok());
    let refused = open(&with_index(header, &numbers([0, 7]))).err();
    let (place, cause) = (Place::Index, StreamError::OutOfRange);
    assert_eq!(refused, Some(LogError { place, cause }));
}
