//! What a log keeps, and what it says when it is damaged.

use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use crate::tools::{Random, world};
use crate::world::{World, WorldCodec};
use dotaoss_delta_stream::log::{
    CHUNK_TICKS, ChunkEntry, Finished, MAX_CHUNK_BYTES, MAX_CHUNKS, MAX_STATE_BYTES, Place,
};
use dotaoss_delta_stream::varint::write_u64;
use dotaoss_delta_stream::{
    Codec, Delta, FrameLimits, LogConfig, LogEnds, LogError, LogEvent, LogReader, LogWriter,
    Progress, Step, StreamError, Trailer, Written,
};

type Writer = LogWriter<WorldCodec, Vec<u8>>;
pub type LogOf<R> = LogReader<WorldCodec, R>;

pub fn writer(config: LogConfig) -> Writer {
    LogWriter::new(WorldCodec, Vec::new(), b"header", config).expect("there is room")
}

/// That what was given to a writer is in the log.
pub fn record(written: Result<Written, StreamError>) {
    assert_ne!(written.expect("it can be written"), Written::Full);
}

pub fn written(ticks: u32, state: impl Fn(u32) -> Arc<World>) -> Vec<u8> {
    let mut writer = writer(LogConfig::default());
    for tick in 0..ticks {
        record(writer.push(tick, state(tick)));
    }
    writer.finish(None).expect("it ends").output
}

pub fn open(bytes: &[u8]) -> Result<LogOf<Cursor<&[u8]>>, LogError> {
    LogReader::open(WorldCodec, Cursor::new(bytes), FrameLimits::default())
}

/// Everything up to the end or the next error.
pub fn read<R: Read + Seek>(reader: &mut LogOf<R>) -> (Vec<LogEvent<World>>, Result<(), LogError>) {
    let mut events = Vec::new();
    for _ in 0..1_000_000 {
        match reader.poll(&mut events) {
            Ok(Progress::More) => {}
            Ok(Progress::End) => return (events, Ok(())),
            Err(error) => return (events, Err(error)),
        }
    }
    panic!("it goes on without end, after {} events", events.len());
}

pub fn states(events: &[LogEvent<World>]) -> Vec<Arc<World>> {
    let state = |event: &LogEvent<World>| match event {
        LogEvent::State(shown) => {
            assert_eq!(shown.tick, shown.state.tick);
            Some(Arc::clone(&shown.state))
        }
        LogEvent::Sideband { .. } => None,
    };
    events.iter().filter_map(state).collect()
}

pub fn told(events: &[LogEvent<World>]) -> Vec<String> {
    let tell = |event: &LogEvent<World>| match event {
        LogEvent::State(shown) => format!("state {}", shown.tick),
        LogEvent::Sideband { tick, tag, bytes } => {
            format!("{} {tag} at {tick}", String::from_utf8_lossy(bytes))
        }
    };
    events.iter().map(tell).collect()
}

/// A world of ticks that do not pack.
pub fn noisy(tick: u32) -> Arc<World> {
    let mut noisy = (*world(tick)).clone();
    noisy.blob = Random(u64::from(tick)).bytes(3_000);
    Arc::new(noisy)
}

/// Worlds that stand still now and then, and pause.
fn eventful(ticks: u32) -> Vec<(u32, Arc<World>)> {
    let mut all: Vec<(u32, Arc<World>)> = Vec::new();
    for tick in 0..ticks {
        let still = tick % 200 > 150;
        let state = match all.last() {
            Some((_, last)) if still => Arc::new(WorldCodec.advance(last, 1)),
            _ => world(tick),
        };
        all.push((tick, state));
        if tick % 333 == 332 {
            for countdown in (1..=5).rev() {
                let mut paused = (*all[all.len() - 1].1).clone();
                paused.countdown = countdown;
                paused.events.clear();
                all.push((tick, Arc::new(paused)));
            }
        }
    }
    all
}

#[test]
fn a_log_gives_back_every_state_in_chunks_of_thirty_seconds() {
    let bytes = written(2_000, world);
    let mut reader = open(&bytes).unwrap();
    let starts: Vec<u32> = reader
        .chunks()
        .iter()
        .map(|chunk| chunk.first_tick)
        .collect();
    assert_eq!(starts, [0, CHUNK_TICKS, 2 * CHUNK_TICKS]);
    assert_eq!(
        (reader.first_tick(), reader.last_tick()),
        (Some(0), Some(1_999))
    );
    assert!(reader.is_finished());
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    let states = states(&events);
    assert_eq!(states.len(), 2_000);
    assert!(
        states
            .iter()
            .zip(0..)
            .all(|(state, tick)| **state == *world(tick))
    );
}

#[test]
fn the_layout_of_a_log_is_what_its_documentation_says() {
    let mut writer = writer(LogConfig {
        trailer_reserve: 100,
        ..LogConfig::default()
    });
    assert_eq!(writer.push(7, world(7)), Ok(Written::StartsChunk));
    assert_eq!(writer.push(8, world(8)), Ok(Written::Recorded));
    let trailer = Trailer {
        tag: *b"test.end",
        bytes: b"the end".to_vec(),
    };
    let finished = writer.finish(Some(&trailer)).unwrap();
    let bytes = finished.output;
    assert_eq!(finished.bytes, bytes.len() as u64);
    assert!(!finished.truncated && !finished.trailer_left_out);
    assert_eq!(&bytes[..16], b"DSTREAM1\x01\0\0\0\x06\0\0\0");
    assert_eq!(&bytes[16..22], b"header");
    assert_eq!(&bytes[22..34], b"DSCH\x07\0\0\0\0\0\0\0");
    assert_eq!(&bytes[34..38], [0x28, 0xB5, 0x2F, 0xFD]);
    assert!(bytes.ends_with(b"the endtest.end\x07\0\0\0DSTRAIL1"));
    let index = bytes.len() - 27;
    assert_eq!(&bytes[index - 8..index], b"DSINDEX1");
    let ends = LogEnds::read(&mut Cursor::new(&bytes)).unwrap();
    assert_eq!(ends.user_header, b"header");
    assert_eq!(ends.trailer.as_ref(), Some(&trailer));
    assert_eq!(open(&bytes).unwrap().ends(), &ends);
}

#[test]
fn a_step_past_the_limit_starts_a_chunk_and_loses_nothing() {
    let large = |tick: u32| {
        let mut state = (*world(tick)).clone();
        if tick == 100 {
            state.blob = Random(3).bytes(70_000);
        }
        Arc::new(state)
    };
    let bytes = written(200, large);
    let mut reader = open(&bytes).unwrap();
    let starts: Vec<u32> = reader
        .chunks()
        .iter()
        .map(|chunk| chunk.first_tick)
        .collect();
    // The step that takes the blob away again is a small one.
    assert_eq!(starts, [0, 100]);
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    assert!(
        states(&events)
            .iter()
            .zip(0..200)
            .all(|(state, tick)| *state == large(tick))
    );
    assert_eq!(states(&events).len(), 200);
}

#[test]
fn damage_within_a_chunk_is_an_error_with_its_place_and_the_next_chunk_reads_on() {
    let mut bytes = written(2_000, world);
    let chunk = open(&bytes).unwrap().chunks()[1];
    let middle = (chunk.offset + u64::from(chunk.bytes) / 2) as usize;
    for byte in &mut bytes[middle..middle + 40] {
        *byte ^= 0xFF;
    }
    let mut reader = open(&bytes).unwrap();
    let (before, end) = read(&mut reader);
    let error = end.unwrap_err();
    let Place::Chunk { chunk: 1, tick } = error.place else {
        panic!("{error}");
    };
    let good = states(&before);
    assert!((900..1_800).contains(&tick) && good.len() >= 900);
    let again = reader.poll(&mut Vec::new());
    assert_eq!(again, Err(error), "it stays until the caller decides");
    reader.skip_chunk();
    let (after, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    assert_eq!(states(&after).first().map(|state| state.tick), Some(1_800));
    assert_eq!(states(&after).len(), 200);
}

/// A packer that was told nothing wrong unpacks a changed literal without a word. In an event it is gone by the next tick,
/// so that no hash of a later state can show it.
#[test]
fn a_flipped_bit_is_noticed_before_ninety_wrong_ticks_are_told() {
    let whole = written(900, world);
    let chunk = open(&whole).unwrap().chunks()[0];
    let body = chunk.offset as usize + 12..chunk.offset as usize + chunk.bytes as usize;
    let mut silent = 0;
    for at in body.step_by(23) {
        let mut bytes = whole.clone();
        bytes[at] ^= 1 << (at % 8);
        let mut reader = open(&bytes).unwrap();
        let (events, end) = read(&mut reader);
        let wrong = states(&events)
            .iter()
            .filter(|state| ***state != *world(state.tick))
            .count();
        match end {
            Ok(()) => assert_eq!((wrong, events.len()), (0, 900), "byte {at}"),
            Err(error) => {
                assert!(wrong < 90, "byte {at}: {wrong} wrong states");
                assert!(
                    matches!(error.place, Place::Chunk { chunk: 0, .. }),
                    "{error}"
                );
                silent += usize::from(error.cause == StreamError::WrongHash);
            }
        }
    }
    assert!(silent > 0, "the hash alone finds some of it");
}

pub fn with_index(body: &[u8], index: &[u8]) -> Vec<u8> {
    let mut bytes = body.to_vec();
    bytes.extend_from_slice(index);
    bytes.extend_from_slice(&(index.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"DSINDEX1");
    bytes
}

pub fn numbers(numbers: impl IntoIterator<Item = u64>) -> Vec<u8> {
    let mut out = Vec::new();
    for number in numbers {
        write_u64(&mut out, number);
    }
    out
}

/// An entry holds no place, so that two cannot name one chunk; what is left is that they do not add up.
#[test]
fn an_index_that_does_not_cover_the_chunks_exactly_is_refused() {
    let bytes = written(2_000, world);
    let chunks = open(&bytes).unwrap().chunks().to_vec();
    let [first, second, third] = chunks[..] else {
        panic!("{chunks:?}");
    };
    let end = third.offset + u64::from(third.bytes);
    let body = &bytes[..end as usize];
    let refused = |index: Vec<u8>| {
        let error = open(&with_index(body, &index))
            .err()
            .expect("it is refused");
        assert_eq!(error.place, Place::Index);
        error.cause
    };
    let length = |chunk: ChunkEntry| u64::from(chunk.bytes);
    let good = [
        3,
        0,
        length(first),
        900,
        length(second),
        900,
        length(third),
        1_999,
    ];
    assert!(open(&with_index(body, &numbers(good))).is_ok());
    let aliased = |count: u64| {
        let entries = (0..count).flat_map(|_| [1, length(first)]);
        numbers([count].into_iter().chain(entries).chain([count]))
    };
    assert_eq!(refused(aliased(60_000)), StreamError::TooLarge("the index"));
    let too_many = MAX_CHUNKS as u64 + 1;
    assert_eq!(
        refused(aliased(too_many)),
        StreamError::TooLarge("the number of chunks")
    );
    assert_eq!(refused(aliased(1_000)), StreamError::Gap);
    let twice = [2, 0, length(first), 0, length(first), 1_999];
    assert_eq!(refused(numbers(twice)), StreamError::Gap);
    let too_long = [1, 0, end, 1_999];
    assert_eq!(refused(numbers(too_long)), StreamError::Gap);
    let empty = [2, 0, 0, 0, end - first.offset, 1_999];
    assert_eq!(refused(numbers(empty)), StreamError::OutOfRange);
    let ends_early = [
        3,
        0,
        length(first),
        900,
        length(second),
        900,
        length(third),
        1_799,
    ];
    assert_eq!(refused(numbers(ends_early)), StreamError::OutOfRange);
    let mut tailed = numbers(good);
    tailed.push(0);
    assert_eq!(refused(tailed), StreamError::Trailing);
}

#[test]
fn an_index_that_names_another_tick_than_the_chunk_is_found_when_the_chunk_is_read() {
    let bytes = written(2_000, world);
    let chunks = open(&bytes).unwrap().chunks().to_vec();
    let end = chunks
        .last()
        .map(|last| last.offset + u64::from(last.bytes));
    let length = |nth: usize| u64::from(chunks[nth].bytes);
    let shifted = [3, 0, length(0), 901, length(1), 899, length(2), 1_999];
    let bytes = with_index(&bytes[..end.unwrap() as usize], &numbers(shifted));
    let error = read(&mut open(&bytes).unwrap()).1.unwrap_err();
    assert_eq!(error.cause, StreamError::Gap);
    assert!(matches!(error.place, Place::Chunk { chunk: 1, .. }));
}

fn capped(cap: u64, flush_every: Option<u32>, trailer: u32) -> Finished<Vec<u8>> {
    let mut writer = writer(LogConfig {
        max_file_bytes: cap,
        trailer_reserve: trailer,
        chunk_ticks: 100,
        ..LogConfig::default()
    });
    for tick in 0..400 {
        let pushed = writer.push(tick, noisy(tick)).expect("it can be told");
        if flush_every.is_some_and(|every| tick % every == 0) {
            writer.flush().expect("it can be written");
        }
        if pushed == Written::Full {
            assert_eq!(writer.push(tick + 1, noisy(tick + 1)), Ok(Written::Full));
            break;
        }
    }
    let trailer = Trailer {
        tag: *b"test.end",
        bytes: Random(9).bytes(trailer as usize),
    };
    writer.finish(Some(&trailer)).expect("it ends")
}

/// What the packer holds back counts, with or without flushes.
#[test]
fn the_file_never_passes_its_cap_and_is_whole_up_to_it() {
    // One more state of 3,000 bytes, and what the cap has to fear for it and for the end of its chunk.
    let room = 3_500;
    std::thread::scope(|scope| {
        for (flush_every, trailer) in [(None, 0), (Some(30), 900), (Some(1), 0), (None, 20_000)] {
            scope.spawn(move || {
                for cap in (300_000..320_000).step_by(1_709).chain([1_000_000]) {
                    let finished = capped(cap, flush_every, trailer);
                    let length = finished.output.len() as u64;
                    assert_eq!(length, finished.bytes);
                    assert!(length <= cap, "{} bytes over {cap}", length - cap);
                    assert!(
                        length + room > cap,
                        "{} bytes are left of {cap}",
                        cap - length
                    );
                    assert!(finished.truncated && !finished.trailer_left_out);
                    let mut reader = open(&finished.output).unwrap();
                    let (events, end) = read(&mut reader);
                    assert_eq!(end, Ok(()));
                    let states = states(&events);
                    assert_eq!(states.last().map(|state| state.tick), reader.last_tick());
                    assert!(states.iter().all(|state| **state == *noisy(state.tick)));
                }
            });
        }
    });
}

#[test]
fn a_cap_too_small_for_an_empty_log_is_refused_and_a_trailer_past_its_reserve_left_out() {
    let config = |max_file_bytes| LogConfig {
        max_file_bytes,
        ..LogConfig::default()
    };
    let refused = LogWriter::new(WorldCodec, Vec::new(), b"", config(57)).err();
    assert_eq!(refused, Some(StreamError::TooLarge("an empty log")));
    let smallest = LogWriter::new(WorldCodec, Vec::new(), b"", config(58)).unwrap();
    assert!(smallest.finish(None).unwrap().bytes <= 58);
    let trailer = Trailer {
        tag: *b"test.end",
        bytes: vec![1],
    };
    let finished = writer(config(1_000)).finish(Some(&trailer)).unwrap();
    assert!(finished.trailer_left_out);
    let reader = open(&finished.output).unwrap();
    assert_eq!((reader.chunks(), reader.last_tick()), (&[][..], None));
}

#[test]
fn seek_hands_over_the_sidebands_of_its_chunk_in_order_and_then_the_state() {
    let mut writer = writer(LogConfig::default());
    for tick in 0..2_000 {
        if [100, 950, 1_000, 1_400, 1_500].contains(&tick) {
            record(writer.sideband(tick, 8, b"before"));
        }
        record(writer.push(tick, world(tick)));
        if [950, 1_400].contains(&tick) {
            record(writer.sideband(tick, 9, b"after"));
        }
    }
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = open(&bytes).unwrap();
    reader.seek(1_400);
    let events = told(&read(&mut reader).0);
    assert_eq!(
        events[..8],
        [
            "before 8 at 950",
            "after 9 at 950",
            "before 8 at 1000",
            "before 8 at 1400",
            "state 1400",
            "after 9 at 1400",
            "state 1401",
            "state 1402"
        ]
    );
    assert_eq!(events.last().map(String::as_str), Some("state 1999"));
}

/// The states of a tick that a reader gets from a seek on.
fn sought(reader: &mut LogOf<Cursor<&[u8]>>, tick: u32) -> Arc<World> {
    reader.seek(tick);
    let mut events = Vec::new();
    loop {
        let progress = reader.poll(&mut events).expect("a good log");
        if let Some(first) = states(&events).first() {
            return Arc::clone(first);
        }
        assert_eq!(progress, Progress::More, "tick {tick} was not found");
    }
}

#[test]
fn a_seek_gives_what_playing_up_to_the_tick_gives() {
    let all = eventful(2_000);
    let mut writer = writer(LogConfig::default());
    for (tick, state) in &all {
        record(writer.push(*tick, Arc::clone(state)));
    }
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = open(&bytes).unwrap();
    for target in (0..2_000)
        .step_by(13)
        .chain([899, 900, 901, 331, 332, 333, 1_999])
    {
        let (_, truth) = all.iter().find(|(tick, _)| *tick == target).unwrap();
        assert_eq!(sought(&mut reader, target), *truth, "tick {target}");
    }
    assert_eq!(sought(&mut reader, 5_000).tick, 1_999);
    // From anywhere it reads on as it would have.
    reader.seek(1_234);
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    for state in states(&events) {
        assert!(
            all.iter().any(|(_, truth)| *truth == state),
            "tick {}",
            state.tick
        );
    }
}

#[test]
fn a_seek_before_the_log_starts_it() {
    let mut writer = writer(LogConfig::default());
    record(writer.push(500, world(500)));
    let bytes = writer.finish(None).unwrap().output;
    assert_eq!(sought(&mut open(&bytes).unwrap(), 3).tick, 500);
}

#[test]
fn what_is_told_before_the_first_state_stands_in_the_first_chunk() {
    let mut writer = writer(LogConfig::default());
    assert_eq!(writer.sideband(5, 1, b"lobby"), Ok(Written::StartsChunk));
    assert_eq!(writer.push(6, world(6)), Ok(Written::Recorded));
    let late = writer.sideband(5, 1, b"late");
    assert_eq!(late, Err(StreamError::TickWentBack { last: 6, next: 5 }));
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = open(&bytes).unwrap();
    assert_eq!(told(&read(&mut reader).0), ["lobby 1 at 5", "state 6"]);
}

/// A process can end at any byte. What was flushed a second before is there.
#[test]
fn a_log_cut_at_any_byte_gives_back_what_is_whole_and_right() {
    let mut writer = writer(LogConfig {
        chunk_ticks: 100,
        ..LogConfig::default()
    });
    let mut flushed = Vec::new();
    for tick in 0..250 {
        record(writer.push(tick, world(tick)));
        if tick % 30 == 29 {
            writer.flush().unwrap();
            flushed.push((writer.bytes(), tick));
        }
    }
    let whole = writer.finish(None).unwrap().output;
    let chunks = open(&whole).unwrap().chunks().to_vec();
    let end_of_chunks = chunks
        .last()
        .map(|last| last.offset + u64::from(last.bytes))
        .unwrap();
    let cuts: Vec<usize> = (22..whole.len()).step_by(7).collect();
    std::thread::scope(|scope| {
        for part in cuts.chunks(cuts.len().div_ceil(8)) {
            let (flushed, chunks, whole) = (&flushed, &chunks, &whole);
            scope.spawn(move || {
                for &cut in part {
                    let mut reader = open(&whole[..cut]).unwrap();
                    assert!(!reader.is_finished());
                    let (events, end) = read(&mut reader);
                    assert_eq!(end, Ok(()), "cut at {cut}");
                    let states = states(&events);
                    assert!(
                        states
                            .iter()
                            .zip(0..)
                            .all(|(state, tick)| **state == *world(tick))
                    );
                    let last = states.last().map(|state| state.tick);
                    assert_eq!(last, reader.last_tick(), "cut at {cut}");
                    let safe = flushed.iter().rfind(|(bytes, _)| *bytes <= cut as u64);
                    assert!(
                        last >= safe.map(|(_, tick)| *tick),
                        "cut at {cut}: {last:?}"
                    );
                    if cut as u64 >= end_of_chunks {
                        assert_eq!(reader.chunks(), chunks);
                    }
                }
            });
        }
    });
}

/// After a loss of power the end of a file may be anything. The chunks before it are there, and of the last one what was flushed,
/// if the damage starts behind that. What is no end of a writing is told.
#[test]
fn a_log_that_was_never_finished_and_ends_in_damage_is_read_up_to_it() {
    let mut writer = writer(LogConfig {
        chunk_ticks: 100,
        ..LogConfig::default()
    });
    let mut flushed = 0;
    for tick in 0..250 {
        record(writer.push(tick, world(tick)));
        writer.flush().unwrap();
        if tick == 229 {
            flushed = writer.bytes() as usize;
        }
    }
    let whole = writer.finish(None).unwrap().output;
    for damage in [vec![0; 1 << 20], vec![0xFF; 300], Random(1).bytes(300)] {
        for start in [flushed, flushed + 5] {
            let bytes = [&whole[..start], &damage].concat();
            let mut reader = open(&bytes).unwrap();
            assert!(!reader.is_finished());
            let (events, end) = read(&mut reader);
            let states = states(&events);
            assert!(
                states
                    .iter()
                    .zip(0..)
                    .all(|(state, tick)| **state == *world(tick))
            );
            if start == flushed {
                assert_eq!(states.len(), 230);
            }
            assert!(states.len() >= 200);
            match end {
                // Random bytes can look like the start of a large block.
                Ok(()) => {
                    assert_eq!(damage, Random(1).bytes(300));
                    assert_eq!(states.len(), 230);
                }
                Err(error) => assert!(
                    matches!(error.place, Place::Chunk { chunk: 2, .. }),
                    "{error}"
                ),
            }
        }
    }
}

#[test]
fn a_chunk_whose_header_names_another_tick_than_its_first_record_is_refused() {
    let whole = written(1_000, world);
    let chunks = open(&whole).unwrap().chunks().to_vec();
    let [first, second] = chunks[..] else {
        panic!("{chunks:?}");
    };
    let (start, end) = (
        second.offset as usize,
        second.offset + u64::from(second.bytes),
    );
    for wrong in [899u32, 901] {
        let mut body = whole[..end as usize].to_vec();
        body[start + 4..start + 8].copy_from_slice(&wrong.to_le_bytes());
        let index = [
            2,
            0,
            u64::from(first.bytes),
            u64::from(wrong),
            u64::from(second.bytes),
            999,
        ];
        // An index names a tick that both must have. Without one the record is believed, which a hash covers.
        for (bytes, tick) in [(with_index(&body, &numbers(index)), wrong), (body, 900)] {
            let (events, end) = read(&mut open(&bytes).unwrap());
            assert_eq!(states(&events).len(), 900);
            let place = Place::Chunk { chunk: 1, tick };
            let cause = StreamError::Gap;
            assert_eq!(end, Err(LogError { place, cause }));
        }
    }
}

/// Reads as little as it is allowed to in each call, and says now and then that it has nothing yet.
struct Slow<'a> {
    bytes: Cursor<&'a [u8]>,
    random: Random,
    calls: usize,
    /// Whether the log is open, before which it must not block.
    playing: bool,
}

impl Read for Slow<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        if self.playing {
            match self.random.below(10) {
                0 => return Err(io::ErrorKind::WouldBlock.into()),
                1 => return Err(io::ErrorKind::Interrupted.into()),
                _ => {}
            }
        }
        let most = room.len().min(1 + self.random.below(200) as usize);
        self.bytes.read(&mut room[..most])
    }
}

impl Seek for Slow<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(to)
    }
}

struct Shared<'a>(&'a std::cell::RefCell<Slow<'a>>);

impl Read for Shared<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().read(room)
    }
}

impl Seek for Shared<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.borrow_mut().seek(to)
    }
}

/// A page reads between two pictures.
#[test]
fn each_call_does_a_bounded_part_of_the_work_however_slow_the_source_is() {
    let bytes = written(1_200, noisy);
    let source = std::cell::RefCell::new(Slow {
        bytes: Cursor::new(&bytes),
        random: Random(5),
        calls: 0,
        playing: false,
    });
    let mut reader = LogReader::open(WorldCodec, Shared(&source), FrameLimits::default()).unwrap();
    source.borrow_mut().playing = true;
    let (mut events, mut polls) = (Vec::new(), 0);
    loop {
        let (had, called) = (events.len(), source.borrow().calls);
        let progress = reader.poll(&mut events).unwrap();
        polls += 1;
        assert!(events.len() - had <= 64);
        assert!(
            source.borrow().calls - called <= 128 + 12,
            "with the header of a chunk"
        );
        if progress == Progress::End {
            break;
        }
    }
    assert!(polls > 1_200 / 64);
    let states = states(&events);
    assert!(
        states
            .iter()
            .zip(0..)
            .all(|(state, tick)| **state == *noisy(tick))
    );
    assert_eq!(states.len(), 1_200);
}

/// An output that fails after some bytes.
struct Failing(usize);

impl Write for Failing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(io::ErrorKind::StorageFull)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_output_that_fails_is_told_and_the_log_stays_closed() {
    let config = LogConfig::default();
    let mut writer = LogWriter::new(WorldCodec, Failing(20_000), b"", config).unwrap();
    let error = (0..1_000)
        .find_map(|tick| {
            let pushed = writer.push(tick, noisy(tick));
            pushed
                .and_then(|_| writer.flush())
                .err()
                .map(|error| (tick, error))
        })
        .expect("the disk is full");
    assert_eq!(error.1, StreamError::Io(io::ErrorKind::StorageFull));
    let unchanged = Arc::new(WorldCodec.advance(&noisy(error.0), 0));
    assert_eq!(writer.push(error.0, unchanged), Err(StreamError::Closed));
    let later = writer.push(error.0 + 1, noisy(error.0 + 1));
    assert_eq!(later, Err(StreamError::Closed));
    let aside = writer.sideband(error.0 + 1, 1, b"aside");
    assert_eq!(aside, Err(StreamError::Closed));
    assert_eq!(writer.finish(None).err(), Some(StreamError::Closed));
}

#[test]
fn a_header_that_is_not_a_logs_is_refused_by_what_is_wrong_in_it() {
    let good = written(3, world);
    for (at, value, cause) in [
        (0, b'X', StreamError::Magic),
        (8, 2, StreamError::Version(2)),
        (9, 1, StreamError::Reserved),
        (13, 0xFF, StreamError::Truncated),
        (14, 1, StreamError::TooLarge("the user header")),
    ] {
        let mut bytes = good.clone();
        bytes[at] = value;
        let place = Place::Header;
        assert_eq!(
            open(&bytes).err(),
            Some(LogError { place, cause }),
            "byte {at}"
        );
    }
    let place = Place::Header;
    let cause = StreamError::Truncated;
    assert_eq!(open(&good[..15]).err(), Some(LogError { place, cause }));
}

/// In a pause ticks stand still, and the chunk is not to grow without end.
#[test]
fn a_chunk_that_is_full_before_its_time_is_followed_by_another() {
    let mut writer = writer(LogConfig {
        limits: FrameLimits {
            max_delta_bytes: 1 << 20,
            ..FrameLimits::default()
        },
        ..LogConfig::default()
    });
    let states: Vec<_> = (0..20u32)
        .map(|nth| {
            let mut state = (*world(1)).clone();
            state.countdown = nth;
            state.blob = Random(u64::from(nth)).bytes(1 << 19);
            Arc::new(state)
        })
        .collect();
    for state in &states {
        record(writer.push(1, Arc::clone(state)));
    }
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = open(&bytes).unwrap();
    assert_eq!(reader.chunks().len(), 2);
    let (events, _) = read(&mut reader);
    // The reader's own limit on a step is the usual one, so it tells that they do not agree.
    assert!(events.len() < states.len());
    let limits = FrameLimits {
        max_delta_bytes: 1 << 20,
        ..FrameLimits::default()
    };
    let mut reader = LogReader::open(WorldCodec, Cursor::new(&bytes), limits).unwrap();
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    assert_eq!(self::states(&events), states);
}

#[test]
fn a_log_holds_no_more_chunks_than_a_reader_takes() {
    let mut writer = writer(LogConfig {
        chunk_ticks: 1,
        level: 1,
        ..LogConfig::default()
    });
    let still = |tick| {
        Arc::new(World {
            tick,
            ..World::default()
        })
    };
    let first_refused = (0..).find(|tick| writer.push(*tick, still(*tick)) == Ok(Written::Full));
    assert_eq!(first_refused, Some(MAX_CHUNKS as u32));
    let bytes = writer.finish(None).unwrap().output;
    assert_eq!(open(&bytes).unwrap().chunks().len(), MAX_CHUNKS);
}

/// A state of exactly so many bytes.
fn of_bytes(tick: u32, bytes: usize) -> Arc<World> {
    let length = |state: &World| {
        let mut encoded = Vec::new();
        WorldCodec
            .encode_snapshot(state, &mut encoded)
            .expect("any world can be told");
        encoded.len()
    };
    let mut state = (*world(tick)).clone();
    state.blob = vec![7; bytes - length(&state)];
    assert_eq!(length(&state), bytes);
    Arc::new(state)
}

#[test]
fn limits_that_a_chunk_has_no_room_for_are_refused_and_the_largest_ones_read_back() {
    let new = |max_snapshot_bytes, max_delta_bytes| {
        let limits = FrameLimits {
            max_snapshot_bytes,
            max_delta_bytes,
        };
        let config = LogConfig {
            limits,
            ..LogConfig::default()
        };
        (LogWriter::new(WorldCodec, Vec::new(), b"", config), limits)
    };
    for (snapshot, delta, what) in [
        (MAX_STATE_BYTES + 1, 1_000, "the largest snapshot"),
        (1_000, MAX_STATE_BYTES + 1, "the largest step"),
        (64 << 20, 1 << 20, "the largest snapshot"),
    ] {
        let refused = new(snapshot, delta).0.err();
        assert_eq!(refused, Some(StreamError::TooLarge(what)));
    }
    let (writer, limits) = new(MAX_STATE_BYTES, 1_000);
    let mut writer = writer.unwrap();
    // As many sidebands as a chunk takes before its first state starts another one.
    let mut aside = 0;
    while aside < MAX_CHUNK_BYTES / 2 - 2_000 {
        record(writer.sideband(0, 1, &[1; 1_000]));
        aside += 1_010;
    }
    let largest = of_bytes(1, MAX_STATE_BYTES);
    assert_eq!(writer.push(1, Arc::clone(&largest)), Ok(Written::Recorded));
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = LogReader::open(WorldCodec, Cursor::new(&bytes[..]), limits).unwrap();
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    assert_eq!(states(&events), [largest]);
}

#[test]
fn a_step_larger_than_any_whole_state_reads_back() {
    let limits = FrameLimits {
        max_snapshot_bytes: 1_000,
        max_delta_bytes: 100_000,
    };
    let mut writer = writer(LogConfig {
        limits,
        ..LogConfig::default()
    });
    let all = [of_bytes(0, 500), of_bytes(1, 50_000)];
    for (tick, state) in (0..).zip(&all) {
        record(writer.push(tick, Arc::clone(state)));
    }
    let bytes = writer.finish(None).unwrap().output;
    let mut reader = LogReader::open(WorldCodec, Cursor::new(&bytes[..]), limits).unwrap();
    let (events, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    assert_eq!(states(&events), all);
}

/// Cannot tell one tick as a whole, and so has no hash for it either.
struct Refusing(u32);

impl Codec for Refusing {
    type State = World;
    const TWO_STEP: bool = true;

    fn encode_snapshot(&self, state: &World, out: &mut Vec<u8>) -> Result<(), StreamError> {
        if state.tick == self.0 {
            return Err(StreamError::Codec("not this tick"));
        }
        WorldCodec.encode_snapshot(state, out)
    }

    fn decode_snapshot(&self, bytes: &[u8]) -> Result<World, StreamError> {
        WorldCodec.decode_snapshot(bytes)
    }

    fn encode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        next: &World,
        step: Step,
        out: &mut Vec<u8>,
    ) -> Result<Delta, StreamError> {
        WorldCodec.encode_delta(older, previous, next, step, out)
    }

    fn decode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        step: Step,
        bytes: &[u8],
    ) -> Result<World, StreamError> {
        WorldCodec.decode_delta(older, previous, step, bytes)
    }

    fn advance(&self, state: &World, ticks: u32) -> World {
        WorldCodec.advance(state, ticks)
    }
}

/// Of a state that came as a step nobody knows whether it can be told as a whole, until its chunk ends.
#[test]
fn a_state_without_a_hash_at_the_end_of_a_chunk_does_not_keep_the_log_from_going_on() {
    for (refused, lost) in [(5, None), (6, Some(6)), (9, None)] {
        let config = LogConfig {
            chunk_ticks: 6,
            ..LogConfig::default()
        };
        let mut writer = LogWriter::new(Refusing(refused), Vec::new(), b"", config).unwrap();
        for tick in 0..10 {
            let pushed = writer.push(tick, world(tick));
            if lost == Some(tick) {
                assert_eq!(pushed, Err(StreamError::Codec("not this tick")));
            } else {
                record(pushed);
            }
        }
        let bytes = writer.finish(None).unwrap().output;
        let (events, end) = read(&mut open(&bytes).unwrap());
        assert_eq!(end, Ok(()), "tick {refused}");
        let ticks: Vec<u32> = states(&events).iter().map(|state| state.tick).collect();
        let wanted: Vec<u32> = (0..10).filter(|tick| lost != Some(*tick)).collect();
        assert_eq!(ticks, wanted);
    }
}
