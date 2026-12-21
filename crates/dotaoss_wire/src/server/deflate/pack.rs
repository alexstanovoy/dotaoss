//! Writing DEFLATE (RFC 1951): the packer of a connection's compressed stream.
//!
//! What it packs carries names and orders players chose, so it is as total as the reading side:
//! `tools/panic_audit` holds the code linked into a release to reaching no panic.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::unpack::inflate::{
    DISTANCE_KEPT_BITS, DISTANCE_SYMBOLS, END_OF_BLOCK, FIRST_LENGTH_SYMBOL, LENGTH_CODE_ORDER,
    LENGTH_KEPT_BITS, LITERAL_SYMBOLS, LONGEST_MATCH, LONGEST_MATCH_SYMBOL, MAX_CODE_BITS, WINDOW,
};

const SHORTEST_MATCH: usize = 3;
/// Earlier places that may begin a match tried at each byte. A match's snapshots pack as small as
/// with zlib's level six, in some twenty microseconds a tick.
const PROBES: usize = 128;
const HASH_BITS: u32 = 15;

/// The packer of one stream. Each call's output unpacks to all of its input, and matches reach back
/// into the inputs before it.
pub(super) struct Packer {
    /// The last 64 KiB: the block being packed and the window before it, a position being a byte's
    /// place here.
    recent: Box<[u8; 1 << 16]>,
    at: u16,
    /// How far back the bytes packed so far reach.
    reach: usize,
    /// By hash, the last position whose three bytes have it, and by position (within the window)
    /// the one before it with the same hash.
    last: Box<[u16; 1 << HASH_BITS]>,
    before: Box<[u16; WINDOW]>,
    /// The block's symbols of the main code, and the distances of its matches.
    literals: Vec<Part>,
    distances: Vec<Part>,
}

impl Packer {
    pub(super) fn new() -> Self {
        Self {
            recent: Box::new([0; 1 << 16]),
            at: 0,
            reach: 0,
            last: Box::new([0; 1 << HASH_BITS]),
            before: Box::new([0; WINDOW]),
            literals: Vec::new(),
            distances: Vec::new(),
        }
    }

    /// Packs `plain` and flushes.
    pub(super) fn pack(&mut self, plain: &[u8]) -> Vec<u8> {
        let mut bits = BitWriter::default();
        for block in plain.chunks(WINDOW) {
            self.find_matches(block);
            self.write_block(&mut bits);
        }
        // The flush: an empty stored block, which ends on a whole byte.
        bits.write(0b000, 3);
        bits.align();
        bits.write(0xffff_0000, 32);
        bits.bytes
    }

    fn find_matches(&mut self, block: &[u8]) {
        let mut position = self.at;
        for &byte in block {
            if let Some(slot) = self.recent.get_mut(usize::from(position)) {
                *slot = byte;
            }
            position = position.wrapping_add(1);
        }
        self.literals.clear();
        self.distances.clear();
        let mut left = block.len();
        while left > 0 {
            let packed = if let Some((length, distance)) = self.longest_match(left) {
                self.literals.push(Part::length(length));
                self.distances.push(Part::distance(distance));
                length
            } else {
                self.literals.push(Part::new(self.byte(self.at).into()));
                1
            };
            for _ in 0..packed {
                self.advance(left);
                left = left.saturating_sub(1);
            }
        }
        self.literals.push(Part::new(END_OF_BLOCK));
    }

    /// The longest match for the bytes from here on, `left` of them in the block: its length and
    /// how far back it is.
    fn longest_match(&self, left: usize) -> Option<(usize, usize)> {
        let most = left.min(LONGEST_MATCH);
        if most < SHORTEST_MATCH {
            return None;
        }
        let mut found = None;
        let mut longest = SHORTEST_MATCH.saturating_sub(1);
        let mut nearest: usize = 0;
        let mut position = self.last.get(self.hash()).copied()?;
        for _ in 0..PROBES {
            let distance = usize::from(self.at.wrapping_sub(position));
            // Each place is farther back than the one before it: another one was overwritten since.
            if distance <= nearest || distance > self.reach {
                break;
            }
            nearest = distance;
            let length = self.common_length(position, longest, most);
            if length > longest {
                longest = length;
                found = Some((length, distance));
            }
            if longest == most {
                break;
            }
            position = self.before.get(usize::from(position) % WINDOW).copied()?;
        }
        found
    }

    /// How many bytes from `position` on are those from here on, up to `most`; zero when no more
    /// than `beaten`, seen by the first byte past it.
    fn common_length(&self, position: u16, beaten: usize, most: usize) -> usize {
        let same = |offset: u16| {
            self.byte(position.wrapping_add(offset)) == self.byte(self.at.wrapping_add(offset))
        };
        if !u16::try_from(beaten).is_ok_and(same) {
            return 0;
        }
        (0..u16::MAX)
            .take(most)
            .take_while(|&offset| same(offset))
            .count()
    }

    /// Goes past the next byte, one of `left` in the block.
    fn advance(&mut self, left: usize) {
        if left >= SHORTEST_MATCH {
            let hash = self.hash();
            if let Some(last) = self.last.get_mut(hash)
                && let Some(before) = self.before.get_mut(usize::from(self.at) % WINDOW)
            {
                *before = std::mem::replace(last, self.at);
            }
        }
        self.at = self.at.wrapping_add(1);
        self.reach = self.reach.saturating_add(1).min(WINDOW);
    }

    fn hash(&self) -> usize {
        let [first, second, third] =
            [0, 1, 2].map(|offset| self.byte(self.at.wrapping_add(offset)));
        let bytes = u32::from_le_bytes([first, second, third, 0]);
        let hash = bytes
            .wrapping_mul(0x9e37_79b1)
            .unbounded_shr(32 - HASH_BITS);
        usize::try_from(hash).unwrap_or(0)
    }

    fn byte(&self, position: u16) -> u8 {
        self.recent
            .get(usize::from(position))
            .copied()
            .unwrap_or_default()
    }

    /// Writes the block with codes of its own or the format's fixed ones, whichever is shorter.
    fn write_block(&self, bits: &mut BitWriter) {
        let literals = Code::<LITERAL_SYMBOLS>::fitting(&self.literals, MAX_CODE_BITS);
        let distances = Code::<DISTANCE_SYMBOLS>::fitting(&self.distances, MAX_CODE_BITS);
        let header = Header::new(&literals.lengths, &distances.lengths);
        let own_size = header
            .size()
            .saturating_add(literals.size(&self.literals))
            .saturating_add(distances.size(&self.distances));

        let fixed_literals = Code::new(fixed_literal_lengths());
        let fixed_distances = Code::new([5; DISTANCE_SYMBOLS]);
        let fixed_size = fixed_literals
            .size(&self.literals)
            .saturating_add(fixed_distances.size(&self.distances));

        if fixed_size <= own_size {
            bits.write(0b010, 3);
            self.write_symbols(&fixed_literals, &fixed_distances, bits);
        } else {
            bits.write(0b100, 3);
            header.write(bits);
            self.write_symbols(&literals, &distances, bits);
        }
    }

    fn write_symbols<const N: usize>(
        &self,
        literals: &Code<N>,
        distances: &Code<DISTANCE_SYMBOLS>,
        bits: &mut BitWriter,
    ) {
        let mut distance_parts = self.distances.iter();
        for part in &self.literals {
            literals.write(part, bits);
            if usize::from(part.symbol) >= FIRST_LENGTH_SYMBOL
                && let Some(distance) = distance_parts.next()
            {
                distances.write(distance, bits);
            }
        }
    }
}

/// The main code of a block that brings none; its distances take five bits each.
fn fixed_literal_lengths() -> [u8; 288] {
    std::array::from_fn(|symbol| match symbol {
        144..=255 => 9,
        256..=279 => 7,
        _ => 8,
    })
}

/// A symbol, and the extra bits that follow its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    symbol: u16,
    extra: u16,
    extra_bits: u8,
}

impl Part {
    fn new(symbol: usize) -> Self {
        Self::with_extra(symbol, 0, 0)
    }

    fn with_extra(symbol: usize, extra: usize, extra_bits: u32) -> Self {
        Self {
            symbol: u16::try_from(symbol).unwrap_or(0),
            extra: u16::try_from(extra).unwrap_or(0),
            extra_bits: u8::try_from(extra_bits).unwrap_or(0),
        }
    }

    /// `number` as [`span`](crate::unpack::inflate::span) reads it, its symbol counted from `first`.
    fn split(number: usize, kept_bits: u32, first: usize) -> Self {
        let extra_bits = number
            .checked_ilog2()
            .unwrap_or(0)
            .saturating_sub(kept_bits);
        let symbol = usize::try_from(extra_bits)
            .unwrap_or(0)
            .unbounded_shl(kept_bits)
            .saturating_add(number.unbounded_shr(extra_bits));
        let extra = number & !usize::MAX.unbounded_shl(extra_bits);
        Self::with_extra(first.saturating_add(symbol), extra, extra_bits)
    }

    fn length(length: usize) -> Self {
        if length == LONGEST_MATCH {
            return Self::new(LONGEST_MATCH_SYMBOL);
        }
        let number = length.saturating_sub(SHORTEST_MATCH);
        Self::split(number, LENGTH_KEPT_BITS, FIRST_LENGTH_SYMBOL)
    }

    fn distance(distance: usize) -> Self {
        Self::split(distance.saturating_sub(1), DISTANCE_KEPT_BITS, 0)
    }
}

/// A canonical Huffman code of `N` symbols.
struct Code<const N: usize> {
    /// The length of each symbol's code, zero for a symbol without one.
    lengths: [u8; N],
    /// Each symbol's code, its first bit lowest.
    codes: [u16; N],
}

impl<const N: usize> Code<N> {
    fn new(lengths: [u8; N]) -> Self {
        let mut counts = [0_u16; MAX_CODE_BITS + 1];
        for &length in lengths.iter().filter(|&&length| length > 0) {
            if let Some(count) = counts.get_mut(usize::from(length)) {
                *count = count.saturating_add(1);
            }
        }
        let mut code = 0_u16;
        let mut next = counts.map(|count| {
            code = code.wrapping_mul(2);
            let first = code;
            code = code.wrapping_add(count);
            first
        });
        let codes = lengths.map(|length| {
            let Some(next) = next.get_mut(usize::from(length)) else {
                return 0;
            };
            let code = *next;
            *next = next.wrapping_add(1);
            code.reverse_bits()
                .unbounded_shr(u16::BITS.saturating_sub(length.into()))
        });
        Self { lengths, codes }
    }

    /// The code that writes `parts` shortest, none of its codes longer than `longest` bits.
    fn fitting(parts: &[Part], longest: usize) -> Self {
        let mut counts = [0_u32; N];
        for part in parts {
            if let Some(count) = counts.get_mut(usize::from(part.symbol)) {
                *count = count.saturating_add(1);
            }
        }
        loop {
            let lengths = huffman_lengths(&counts);
            if lengths.iter().all(|&length| usize::from(length) <= longest) {
                return Self::new(lengths);
            }
            // Counts closer together make a flatter tree, the flattest once all are one.
            for count in counts.iter_mut().filter(|count| **count > 0) {
                *count = count.unbounded_shr(2).saturating_add(1);
            }
        }
    }

    /// The bits `parts` take.
    fn size(&self, parts: &[Part]) -> usize {
        parts.iter().fold(0, |size, part| {
            let length = self
                .lengths
                .get(usize::from(part.symbol))
                .copied()
                .unwrap_or(0);
            size.saturating_add(length.into())
                .saturating_add(part.extra_bits.into())
        })
    }

    fn write(&self, part: &Part, bits: &mut BitWriter) {
        let symbol = usize::from(part.symbol);
        if let (Some(&code), Some(&length)) = (self.codes.get(symbol), self.lengths.get(symbol)) {
            bits.write(code.into(), length.into());
            bits.write(part.extra.into(), part.extra_bits.into());
        }
    }
}

/// The lengths of the shortest code for symbols that come up `counts` times each.
fn huffman_lengths<const N: usize>(counts: &[u32; N]) -> [u8; N] {
    // The leaves of the tree are the symbols; each node that joins two is numbered after them.
    const MOST_NODES: usize = 2 * LITERAL_SYMBOLS;
    const { assert!(2 * N <= MOST_NODES) };
    let mut parents = [0_usize; MOST_NODES];
    let mut unjoined: BinaryHeap<_> = (0..N)
        .zip(counts)
        .filter(|&(_, &count)| count > 0)
        .map(|(symbol, &count)| Reverse((count, symbol)))
        .collect();
    let lone = unjoined.len() == 1;
    let mut nodes = N;
    while let Some(Reverse((rarest, left))) = unjoined.pop()
        && let Some(Reverse((rarer, right))) = unjoined.pop()
    {
        for child in [left, right] {
            if let Some(parent) = parents.get_mut(child) {
                *parent = nodes;
            }
        }
        unjoined.push(Reverse((rarest.saturating_add(rarer), nodes)));
        nodes = nodes.saturating_add(1);
    }
    // From the root, the last node, down: a node's parent comes after it.
    let mut depths = [0_u8; MOST_NODES];
    let depth_below = |depths: &[u8; MOST_NODES], node: usize| {
        let parent = parents.get(node).copied().unwrap_or(0);
        depths.get(parent).copied().unwrap_or(0).saturating_add(1)
    };
    for node in (N..nodes.saturating_sub(1)).rev() {
        let depth = depth_below(&depths, node);
        if let Some(slot) = depths.get_mut(node) {
            *slot = depth;
        }
    }
    let mut symbols = 0..N;
    counts.map(|count| match symbols.next() {
        Some(_) if count > 0 && lone => 1,
        Some(symbol) if count > 0 => depth_below(&depths, symbol),
        _ => 0,
    })
}

/// How a block brings its own codes: their lengths, runs of one length shortened, in a code of
/// their own.
struct Header {
    literals: usize,
    distances: usize,
    runs: Vec<Part>,
    code: Code<{ LENGTH_CODE_ORDER.len() }>,
    /// How many of the lengths of that code are written.
    lengths: usize,
}

impl Header {
    fn new(literals: &[u8; LITERAL_SYMBOLS], distances: &[u8; DISTANCE_SYMBOLS]) -> Self {
        let used = |lengths: &[u8]| {
            let last = lengths.iter().rposition(|&length| length > 0);
            last.map_or(0, |last| last.saturating_add(1))
        };
        let written_literals = used(literals).max(FIRST_LENGTH_SYMBOL);
        let written_distances = used(distances).max(1);
        let lengths = literals.iter().take(written_literals);
        let runs = runs(
            lengths
                .chain(distances.iter().take(written_distances))
                .copied(),
        );
        let code = Code::fitting(&runs, 7);
        let ordered =
            LENGTH_CODE_ORDER.map(|symbol| code.lengths.get(symbol).copied().unwrap_or(0));
        Self {
            literals: written_literals,
            distances: written_distances,
            lengths: used(&ordered).max(4),
            runs,
            code,
        }
    }

    fn size(&self) -> usize {
        let lengths = self.lengths.saturating_mul(3);
        self.code
            .size(&self.runs)
            .saturating_add(lengths)
            .saturating_add(14)
    }

    fn write(&self, bits: &mut BitWriter) {
        let counted_from =
            |number: usize, least| u32::try_from(number.saturating_sub(least)).unwrap_or(0);
        bits.write(counted_from(self.literals, FIRST_LENGTH_SYMBOL), 5);
        bits.write(counted_from(self.distances, 1), 5);
        bits.write(counted_from(self.lengths, 4), 4);
        for &symbol in LENGTH_CODE_ORDER.iter().take(self.lengths) {
            let length = self.code.lengths.get(symbol).copied().unwrap_or(0);
            bits.write(length.into(), 3);
        }
        for part in &self.runs {
            self.code.write(part, bits);
        }
    }
}

/// `lengths` as symbols of the length code: a length, or a repetition of the last one or of zero.
fn runs(lengths: impl Iterator<Item = u8>) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut lengths = lengths.peekable();
    while let Some(length) = lengths.next() {
        let most = if length == 0 { 138 } else { 7 };
        let mut run = 1_usize;
        while run < most && lengths.next_if_eq(&length).is_some() {
            run = run.saturating_add(1);
        }
        let single = Part::new(length.into());
        match (length, run) {
            (0, 11..) => parts.push(Part::with_extra(18, run.saturating_sub(11), 7)),
            (0, 3..) => parts.push(Part::with_extra(17, run.saturating_sub(3), 3)),
            (_, 4..) => parts.extend([single, Part::with_extra(16, run.saturating_sub(4), 2)]),
            _ => parts.extend((0..run).map(|_| single)),
        }
    }
    parts
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    /// Bits of a word not written yet, first one lowest, and how many.
    buffer: u64,
    held: u32,
}

impl BitWriter {
    /// Writes a number of `count` bits, 32 at most, its lowest first.
    fn write(&mut self, number: u32, count: u32) {
        self.buffer |= u64::from(number).unbounded_shl(self.held);
        self.held = self.held.saturating_add(count);
        if self.held >= 32 {
            let [first, second, third, fourth, ..] = self.buffer.to_le_bytes();
            self.bytes
                .extend_from_slice(&[first, second, third, fourth]);
            self.buffer = self.buffer.unbounded_shr(32);
            self.held = self.held.saturating_sub(32);
        }
    }

    /// Fills the last byte up.
    fn align(&mut self) {
        while self.held > 0 {
            let [byte, ..] = self.buffer.to_le_bytes();
            self.bytes.push(byte);
            self.buffer = self.buffer.unbounded_shr(8);
            self.held = self.held.saturating_sub(8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unpack::inflate::tests::{noise, samples, unpack};
    use crate::unpack::inflate::{Inflater, span};
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush};

    #[test]
    fn this_crate_and_another_implementation_unpack_what_is_packed() {
        let mut packer = Packer::new();
        let mut inflater = Inflater::new();
        let mut other = InflateState::new_boxed(DataFormat::Raw);
        // Twice, so that matches reach into the inputs before.
        for (index, plain) in samples().into_iter().chain(samples()).enumerate() {
            let part = packer.pack(&plain);
            let ours = unpack(&mut inflater, &part, 1000);
            assert!(ours.as_ref() == Some(&plain), "sample {index}");
            let mut theirs = vec![0; plain.len() + 1];
            let (mut used, mut written) = (0, 0);
            while used < part.len() || written < plain.len() {
                let result = inflate(
                    &mut other,
                    &part[used..],
                    &mut theirs[written..],
                    MZFlush::None,
                );
                result
                    .status
                    .expect("a stream another implementation reads");
                used += result.bytes_consumed;
                written += result.bytes_written;
            }
            assert!(theirs[..written] == plain, "sample {index}");
        }
    }

    #[test]
    fn every_length_and_distance_is_read_as_it_was_written() {
        let read = |part: Part, first: usize, kept_bits| {
            let (base, extra_bits) = span(usize::from(part.symbol) - first, kept_bits);
            assert_eq!(extra_bits, u32::from(part.extra_bits));
            assert!(u32::from(part.extra) < 1 << extra_bits);
            base + usize::from(part.extra)
        };
        for length in SHORTEST_MATCH..LONGEST_MATCH {
            let part = Part::length(length);
            assert!(usize::from(part.symbol) < LONGEST_MATCH_SYMBOL);
            assert_eq!(
                read(part, FIRST_LENGTH_SYMBOL, LENGTH_KEPT_BITS) + 3,
                length
            );
        }
        assert_eq!(Part::length(LONGEST_MATCH), Part::new(LONGEST_MATCH_SYMBOL));
        for distance in 1..=WINDOW {
            let part = Part::distance(distance);
            assert!(usize::from(part.symbol) < DISTANCE_SYMBOLS);
            assert_eq!(read(part, 0, DISTANCE_KEPT_BITS) + 1, distance);
        }
    }

    /// Counts that grow like Fibonacci's numbers make the deepest tree there is.
    #[test]
    fn codes_stay_within_their_longest_length_and_leave_no_bits_unused() {
        let mut counts = (1_usize, 1_usize);
        let parts: Vec<Part> = (0..19)
            .flat_map(|symbol| {
                counts = (counts.1, counts.0 + counts.1);
                vec![Part::new(symbol); counts.0]
            })
            .collect();
        for longest in [5, 7, MAX_CODE_BITS] {
            let code = Code::<19>::fitting(&parts, longest);
            let used: u32 = code.lengths.iter().map(|&length| 1 << (15 - length)).sum();
            assert_eq!(used, 1 << 15, "longest {longest}: {:?}", code.lengths);
            assert!(
                code.lengths
                    .iter()
                    .all(|&length| usize::from(length) <= longest)
            );
        }
    }

    #[test]
    fn a_snapshot_like_the_last_one_packs_into_a_few_bytes() {
        let mut snapshot = noise(3, 4_000);
        let mut packer = Packer::new();
        let first = packer.pack(&snapshot).len();
        assert!(
            first > 4_000 && first < 4_200,
            "noise packs into {first} bytes"
        );
        for at in [10, 2_000, 3_900] {
            snapshot[at] ^= 1;
        }
        let second = packer.pack(&snapshot).len();
        assert!(second < 100, "three changed bytes pack into {second}");
    }
}
