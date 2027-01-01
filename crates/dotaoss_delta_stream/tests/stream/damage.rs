//! What a reader makes of a log that is damaged, was cut short, or was made up.

use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;

use crate::log::{noisy, numbers, open, read, record, states, told, with_index, writer, written};
use crate::tools::{Random, world};
use crate::world::{World, WorldCodec};
use dotaoss_delta_stream::log::{ChunkEntry, MAX_CHUNKS, Place};
use dotaoss_delta_stream::{FrameLimits, LogConfig, LogError, LogReader, StreamError};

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

/// Ten chunks of thirty seconds as they are on the disk when the process ends before the index is written.
fn unfinished() -> (Vec<u8>, Vec<ChunkEntry>) {
    let whole = written(9_000, world);
    let (body, chunks) = without_index(&whole);
    assert_eq!(chunks.len(), 10);
    (body.to_vec(), chunks)
}

/// All states of a log, past every error, and the errors.
fn states_past_damage(log: &[u8]) -> (Vec<Arc<World>>, Vec<LogError>) {
    let mut reader = open(log).expect("something is readable");
    let (mut all, mut errors) = (Vec::new(), Vec::new());
    loop {
        let (events, end) = read(&mut reader);
        all.extend(states(&events));
        match end {
            Ok(()) => return (all, errors),
            Err(error) => errors.push(error),
        }
        reader.skip_chunk();
    }
}

/// The ticks of the states, each of which must be the one that was written.
fn read_past_damage(log: &[u8]) -> (Vec<u32>, Vec<LogError>) {
    let (states, errors) = states_past_damage(log);
    assert!(states.iter().all(|state| **state == *world(state.tick)));
    (states.iter().map(|state| state.tick).collect(), errors)
}

/// What is lost by one damaged chunk is that chunk, and it is told once. The same is told of a log that has its index.
fn costs_one_chunk(damage: impl Fn(&mut [u8]), name: &str) {
    let whole = written(9_000, world);
    let (body, chunks) = without_index(&whole);
    let start = chunks[2].offset as usize;
    let end = start + chunks[2].bytes as usize;
    let wanted: Vec<u32> = (0..1_800).chain(2_700..9_000).collect();
    let mut told = Vec::new();
    for log in [&whole, body] {
        let mut log = log.to_vec();
        damage(&mut log[start..end]);
        let (ticks, errors) = read_past_damage(&log);
        assert!(ticks == wanted, "{name}: {} states", ticks.len());
        assert_eq!(errors.len(), 1, "{name}: {errors:?}");
        told.push(errors[0]);
        // Whoever seeks a tick that is lost is told so, and is not given another state for it.
        let mut reader = open(&log).expect("the rest is good");
        for sought in [1_801, 2_000, 2_699] {
            reader.seek(sought);
            let (events, end) = read(&mut reader);
            assert_eq!(states(&events), [], "{name}: tick {sought}");
            assert_eq!(end, Err(errors[0]), "{name}: tick {sought}");
        }
        for sought in [0, 1_799, 2_700, 8_999, 20_000] {
            reader.seek(sought);
            let (events, _) = read(&mut reader);
            let first = states(&events).first().map(|state| state.tick);
            assert_eq!(first, Some(sought.min(8_999)), "{name}");
        }
    }
    assert_eq!(told[0], told[1], "{name}");
}

#[test]
fn a_damaged_magic_word_of_a_chunk_costs_that_chunk_alone() {
    for bit in 0..32 {
        costs_one_chunk(|chunk| chunk[bit / 8] ^= 1 << (bit % 8), "magic");
    }
}

#[test]
fn a_damaged_first_tick_of_a_chunk_costs_that_chunk_alone() {
    for bit in 0..32 {
        let name = format!("bit {bit} of the first tick");
        costs_one_chunk(|chunk| chunk[4 + bit / 8] ^= 1 << (bit % 8), &name);
    }
}

#[test]
fn a_damaged_flag_of_a_chunk_costs_that_chunk_alone() {
    for bit in 0..32 {
        costs_one_chunk(|chunk| chunk[8 + bit / 8] ^= 1 << (bit % 8), "flags");
    }
}

#[test]
fn a_damaged_zstandard_header_of_a_chunk_costs_that_chunk_alone() {
    for bit in 0..32 {
        costs_one_chunk(
            |chunk| chunk[12 + bit / 8] ^= 1 << (bit % 8),
            "the magic of Zstandard",
        );
    }
}

/// Where the headers of the blocks of a chunk are.
fn block_headers(log: &[u8], chunk: ChunkEntry) -> Vec<usize> {
    let end = chunk.offset as usize + chunk.bytes as usize;
    // Behind the header of the chunk and that of the Zstandard frame.
    let mut at = chunk.offset as usize + 12 + 6;
    let mut headers = Vec::new();
    while at < end {
        headers.push(at);
        let header = u32::from_le_bytes([log[at], log[at + 1], log[at + 2], 0]);
        assert_ne!(header >> 1 & 3, 1, "no block here is one byte repeated");
        at += 3 + (header >> 3) as usize;
    }
    assert_eq!(at, end);
    headers
}

/// Zstandard has a header of three bytes for each block. What becomes of a damaged one depends on the bit: it may look like the
/// end of the chunk, or lead into the next one.
#[test]
fn a_damaged_block_header_costs_no_more_without_an_index_than_with_one() {
    let mut log = writer(LogConfig {
        chunk_ticks: 100,
        ..LogConfig::default()
    });
    for tick in 0..500 {
        record(log.push(tick, noisy(tick)));
    }
    let whole = log.finish(None).unwrap().output;
    let (body, chunks) = without_index(&whole);
    let headers = block_headers(body, chunks[2]);
    assert!(headers.len() > 2, "{} blocks", headers.len());
    for (header, bit) in headers
        .iter()
        .flat_map(|at| (0..24).map(move |bit| (at, bit)))
    {
        let damaged = |log: &[u8]| {
            let mut log = log.to_vec();
            log[header + bit / 8] ^= 1 << (bit % 8);
            states_past_damage(&log)
        };
        let (states, errors) = damaged(body);
        let good = states.iter().filter(|state| ***state == *noisy(state.tick));
        let (inside, others): (Vec<_>, _) = good.partition(|state| state.tick / 100 == 2);
        assert_eq!(others.len(), 400, "bit {bit} at {header}");
        // What a block comes to may be wrong as well, up to the next hash.
        assert!(states.len() < 400 + inside.len() + 90);
        assert_eq!(errors.len(), 1, "bit {bit} at {header}");
        assert_eq!((states, errors), damaged(&whole), "bit {bit} at {header}");
    }
}

#[test]
fn damage_costs_one_chunk_wherever_it_is_and_however_often_it_comes() {
    let (body, chunks) = unfinished();
    // Two in a row are one damage.
    let cases: [(&[usize], usize); 5] = [
        (&[0], 1),
        (&[9], 1),
        (&[2, 5], 2),
        (&[3, 4], 1),
        (&[0, 1, 8, 9], 2),
    ];
    for (lost, errors) in cases {
        let mut log = body.clone();
        for chunk in lost {
            log[chunks[*chunk].offset as usize] ^= 1;
        }
        let (ticks, told) = read_past_damage(&log);
        let wanted = (0..9_000).filter(|tick| !lost.contains(&(*tick as usize / 900)));
        assert_eq!(ticks, Vec::from_iter(wanted), "{lost:?}");
        assert_eq!(told.len(), errors, "{lost:?}");
    }
}

type Damage<'a> = &'a dyn Fn(&mut [u8]);

/// Where nothing is left to tell where a chunk began, the one before it does not end as it should.
#[test]
fn a_destroyed_header_is_told_at_the_end_of_the_chunk_before_it() {
    let (body, chunks) = unfinished();
    let header = chunks[2].offset as usize;
    let block = |log: &mut [u8]| log[header + 19..header + 60].fill(0xFF);
    let late_tick_and_block = |log: &mut [u8]| {
        log[header + 7] ^= 0x40;
        block(log);
    };
    // Earlier than the chunk before, which is not the one to go.
    let early_tick_and_block = |log: &mut [u8]| {
        log[header + 4..header + 8].copy_from_slice(&776u32.to_le_bytes());
        block(log);
    };
    let all = |log: &mut [u8]| log[header..header + 300].fill(0);
    let damages: [Damage; 3] = [&late_tick_and_block, &early_tick_and_block, &all];
    for damage in damages {
        let mut log = body.clone();
        damage(&mut log);
        let (ticks, errors) = read_past_damage(&log);
        assert_eq!(ticks, Vec::from_iter((0..1_800).chain(2_700..9_000)));
        let place = Place::Chunk {
            chunk: 1,
            tick: 1_799,
        };
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].place, place);
        let mut reader = open(&log).unwrap();
        reader.seek(2_000);
        let (events, end) = read(&mut reader);
        assert_eq!((states(&events), end), (vec![], Err(errors[0])));
    }
    // Nor does a log whose first chunk is gone start later than it did, without a word.
    let mut log = body;
    log[22..322].fill(0);
    let (ticks, errors) = read_past_damage(&log);
    assert_eq!(ticks, Vec::from_iter(900..9_000));
    assert_eq!(errors.len(), 1);
}

/// The record is asked where the header is in doubt, but it may be the one that is damaged.
#[test]
fn a_first_record_that_names_an_impossible_tick_costs_its_chunk_alone() {
    let logs = [0..10, 40_000..40_010, 2_000..2_010].map(single);
    let mut log = Vec::new();
    for whole in &logs {
        let (body, chunks) = without_index(whole);
        let start = if log.is_empty() {
            0
        } else {
            chunks[0].offset as usize
        };
        log.extend_from_slice(&body[start..]);
    }
    let second = without_index(&logs[0]).0.len();
    log[second + 4..second + 8].copy_from_slice(&1_500u32.to_le_bytes());
    let (ticks, errors) = read_past_damage(&log);
    assert_eq!(ticks, Vec::from_iter((0..10).chain(2_000..2_010)));
    let place = Place::Chunk {
        chunk: 1,
        tick: 1_500,
    };
    let cause = StreamError::Gap;
    assert_eq!(errors, [LogError { place, cause }]);
}

#[test]
fn what_stands_behind_the_last_chunk_and_is_no_index_is_an_error() {
    let whole = written(1_000, world);
    let (body, _) = without_index(&whole);
    let index = &whole[body.len()..];
    let mut wrong_index = index.to_vec();
    wrong_index[2] ^= 1;
    let mut wrong_tail = index.to_vec();
    *wrong_tail.last_mut().unwrap() ^= 1;
    let damages = [
        &[0; 5_000][..],
        &[0xFF; 300],
        &Random(7).bytes(70_000),
        b"DSCH\0\0\0\0\x01",
        b"DSCX",
        &wrong_index[..8],
        &wrong_tail,
        &[index, &vec![0; 3 << 20]].concat(),
    ];
    for damage in damages {
        let log = [body, damage].concat();
        let mut reader = open(&log).unwrap();
        assert_eq!(reader.last_tick(), Some(999));
        reader.seek(999);
        let (events, end) = read(&mut reader);
        assert_eq!(states(&events), [world(999)]);
        assert!(end.is_err(), "{:?}", &damage[..damage.len().min(20)]);
        let (ticks, errors) = read_past_damage(&log);
        assert_eq!((ticks.len(), errors.len()), (1_000, 1));
    }
    // What a writer leaves that was stopped is none.
    let trailer = [index, b"the start of a trailer"].concat();
    for end in [
        &b""[..],
        b"D",
        b"DSCH\0\xFF\xFF\0\0\0\0",
        &index[..1],
        index,
        &trailer,
    ] {
        let log = [body, end].concat();
        assert_eq!(read_past_damage(&log).1, [], "{end:?}");
    }
}

/// The last chunk alone may end before its time, for nobody can tell what was not written from what is gone.
#[test]
fn a_flipped_bit_in_a_log_without_an_index_is_an_error_or_does_no_harm() {
    let mut small = writer(LogConfig {
        chunk_ticks: 5,
        ..LogConfig::default()
    });
    for tick in 0..20 {
        record(small.sideband(tick, 1, b"aside"));
        record(small.push(tick, world(tick)));
    }
    let whole = small.finish(None).unwrap().output;
    let (body, chunks) = without_index(&whole);
    let tell = |log: &[u8]| {
        let mut reader = open(log).expect("something is readable");
        let (mut events, mut errors) = (Vec::new(), 0);
        loop {
            let (more, end) = read(&mut reader);
            events.extend(told(&more));
            match end {
                Ok(()) => return (events, errors),
                Err(_) => errors += 1,
            }
            reader.skip_chunk();
        }
    };
    let (truth, _) = tell(body);
    let last = chunks.last().unwrap().offset as usize;
    for at in chunks[0].offset as usize..body.len() {
        for bit in 0..8 {
            let mut log = body.to_vec();
            log[at] ^= 1 << bit;
            let (events, errors) = tell(&log);
            let fine = errors > 0 || events == truth || at >= last && truth.starts_with(&events);
            assert!(fine, "bit {bit} of byte {at}");
            assert!(errors <= 2, "bit {bit} of byte {at}: {errors} errors");
        }
    }
}

/// Counts the bytes that are read of it.
struct Counting<'a> {
    bytes: Cursor<&'a [u8]>,
    read: &'a Cell<usize>,
}

impl Read for Counting<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let read = self.bytes.read(room)?;
        self.read.set(self.read.get() + read);
        Ok(read)
    }
}

impl Seek for Counting<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(to)
    }
}

/// How many times as much as the whole log is read to open it.
fn readings(log: &[u8]) -> usize {
    let read = Cell::new(0);
    let source = Counting {
        bytes: Cursor::new(log),
        read: &read,
    };
    let reader = LogReader::open(WorldCodec, source, FrameLimits::default());
    assert!(reader.is_ok());
    read.get() / log.len()
}

#[test]
fn a_log_full_of_damage_is_not_read_over_and_over() {
    let chunks = (0..3_000u32).map(|nth| {
        let mut chunk = bomb(nth);
        chunk[0] ^= (nth % 2) as u8;
        chunk
    });
    let log = [
        &b"DSTREAM1\x01\0\0\0\0\0\0\0"[..],
        &chunks.collect::<Vec<_>>().concat(),
    ]
    .concat();
    let readings = readings(&log);
    assert!(readings < 10, "{readings} times");
}

/// Each of these chunks jumps over those behind it into the same small blocks, and none of them comes to an end.
#[test]
fn chunks_that_lead_through_the_same_blocks_are_not_all_followed() {
    const CHUNKS: usize = 3_000;
    const CHUNK_BYTES: usize = 12 + 6 + 3;
    let block = |kind: u32, size: usize| (((size as u32) << 3) | (kind << 1)).to_le_bytes();
    let mut log = b"DSTREAM1\x01\0\0\0\0\0\0\0".to_vec();
    for nth in 1..=CHUNKS {
        log.extend(b"DSCH\0\0\0\0\0\0\0\0");
        log.extend([0x28, 0xB5, 0x2F, 0xFD, 0, 7 << 3]);
        log.extend(&block(0, (CHUNKS - nth) * CHUNK_BYTES + 1)[..3]);
    }
    log.push(0);
    for _ in 0..200_000 {
        log.extend(block(1, 1));
    }
    log.extend([0xFF; 3]);
    let readings = readings(&log);
    assert!(readings < 30, "{readings} times");
    assert!(read(&mut open(&log).unwrap()).1.is_err());
}

/// A chunk of less than two hundred bytes that unpacks to four megabytes, and not to one whole record.
fn bomb(first_tick: u32) -> Vec<u8> {
    let block = |kind: u32, size: u32, last: bool| {
        let header = size << 3 | kind << 1 | u32::from(last);
        header.to_le_bytes()[..3].to_vec()
    };
    let length = numbers([4 << 20]);
    let mut chunk = [&b"DSCH"[..], &first_tick.to_le_bytes(), &[0; 4]].concat();
    chunk.extend([0x28, 0xB5, 0x2F, 0xFD, 0, 7 << 3]);
    chunk.extend(block(0, length.len() as u32, false));
    chunk.extend(length);
    for nth in 0..32 {
        let last = nth == 31;
        chunk.extend(block(1, (128 << 10) - u32::from(last), last));
        chunk.push(0);
    }
    chunk
}

/// Each of them is whole, so that none of them is the one that was being written. To take the last one away and look at the next is
/// to unpack them all.
#[test]
fn whole_chunks_without_a_record_are_damage_and_none_is_taken_away() {
    let header = b"DSTREAM1\x01\0\0\0\0\0\0\0";
    for ticks in [0, 1, 900] {
        let chunks =
            (0..MAX_CHUNKS as u32).map(|nth| bomb(nth * nth % 7 * ticks + nth * ticks * 9));
        let log = [header.to_vec(), chunks.collect::<Vec<_>>().concat()].concat();
        let mut reader = open(&log).unwrap();
        assert_eq!(reader.chunks().len(), MAX_CHUNKS);
        let (events, end) = read(&mut reader);
        assert!(events.is_empty());
        let place = Place::Chunk { chunk: 0, tick: 0 };
        let cause = StreamError::Truncated;
        assert_eq!(end, Err(LogError { place, cause }));
    }
    // An empty chunk at the end of a good log is one as well.
    let (body, _) = unfinished();
    let empty = b"DSCH\x28\x23\0\0\0\0\0\0\x28\xB5\x2F\xFD\0\x38\x01\0\0";
    let (ticks, errors) = read_past_damage(&[&body[..], empty].concat());
    assert_eq!((ticks.len(), errors.len()), (9_000, 1));
    // The start of one is where the writing ended.
    for cut in 1..empty.len() {
        let log = [&body[..], &empty[..cut]].concat();
        let (ticks, errors) = read_past_damage(&log);
        assert_eq!((ticks.len(), errors), (9_000, vec![]), "{cut} bytes");
    }
}

/// Counts read calls of a source.
struct CountingCalls<'a> {
    bytes: Cursor<&'a [u8]>,
    calls: &'a Cell<usize>,
}

impl Read for CountingCalls<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        self.calls.set(self.calls.get() + 1);
        self.bytes.read(room)
    }
}

impl Seek for CountingCalls<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(to)
    }
}

/// A block that is refused by the decoder still costs work, so it must count against the recovery budget.
#[test]
fn refused_blocks_count_against_the_recovery_budget() {
    let header = b"DSTREAM1\x01\0\0\0\0\0\0\0";
    // A 9-byte compressed block that declares many sequences and fails decoding.
    let refused_body = [0u8, 255, 0xFF, 0xFF, 0x54, 0, 0, 0, 1];
    let block_header = (((refused_body.len() as u32) << 3) | (2 << 1) | 1).to_le_bytes();
    let mut log = header.to_vec();
    for nth in 0..MAX_CHUNKS as u32 {
        let tick = nth + (nth % 2);
        log.extend(b"DSCH");
        log.extend(tick.to_le_bytes());
        log.extend([0; 4]);
        log.extend([0x28, 0xB5, 0x2F, 0xFD, 0, 7 << 3]);
        log.extend(&block_header[..3]);
        log.extend(refused_body);
    }
    let calls = Cell::new(0);
    let source = CountingCalls {
        bytes: Cursor::new(&log),
        calls: &calls,
    };
    let reader = LogReader::open(WorldCodec, source, FrameLimits::default()).expect("opens");
    assert_eq!(reader.chunks().len(), MAX_CHUNKS);
    // Sequential scan (~60 reads) plus at most one chunk's budget (~128 refused blocks).
    assert!(calls.get() < 1_000, "{} read calls", calls.get());
}

/// When writing stopped inside the index, every chunk before it is whole and must not be searched for planted headers.
#[test]
fn a_log_cut_in_its_index_does_not_search_inside_its_last_chunk() {
    let fake = single(950..960);
    let (fake_body, fake_chunks) = without_index(&fake);
    let planted = &fake_body[fake_chunks[0].offset as usize..];
    let mut random = Random(11);
    let blob = [random.bytes(40_000), planted.to_vec(), random.bytes(40_000)].concat();
    let mut log = writer(LogConfig::default());
    for tick in 0..1_500u32 {
        let wrote = log.push(tick, world(tick)).unwrap();
        if wrote == dotaoss_delta_stream::Written::StartsChunk {
            record(log.sideband(tick, 1, &blob));
        }
    }
    let whole = log.finish(None).unwrap().output;
    for cut in [1usize, 5, 9, 12] {
        let (ticks, errors) = read_past_damage(&whole[..whole.len() - cut]);
        assert_eq!(ticks.len(), 1_500, "cut -{cut}");
        assert!(errors.is_empty(), "cut -{cut}: {errors:?}");
    }
}
