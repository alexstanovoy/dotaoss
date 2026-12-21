//! Reading DEFLATE (RFC 1951): the format, and the decoder of a server's compressed stream.
//!
//! The bytes are a stranger's, so the decoder is total: whatever they are, they give output or
//! [`Status::Broken`], in memory fixed up front and in time linear in what is read and written.
//! `tools/panic_audit` holds the code linked into a release to reaching no panic.

/// How far back a match may reach.
pub(crate) const WINDOW: usize = 1 << 15;
/// The longest match.
pub(crate) const LONGEST_MATCH: usize = 258;
/// The longest code of a symbol.
pub(crate) const MAX_CODE_BITS: usize = 15;

/// Symbols of a block's main code: the 256 bytes, the end of the block, and the match lengths.
pub(crate) const LITERAL_SYMBOLS: usize = 286;
pub(crate) const END_OF_BLOCK: usize = 256;
pub(crate) const FIRST_LENGTH_SYMBOL: usize = 257;
/// The last length symbol stands for [`LONGEST_MATCH`] alone, outside the scheme of [`span`].
pub(crate) const LONGEST_MATCH_SYMBOL: usize = 285;
pub(crate) const DISTANCE_SYMBOLS: usize = 30;

/// A block that brings its own two codes writes their lengths with a third one, whose own lengths
/// come in this order.
pub(crate) const LENGTH_CODE_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Top bits below the leading one that a length symbol tells apart, and a distance symbol.
pub(crate) const LENGTH_KEPT_BITS: u32 = 2;
pub(crate) const DISTANCE_KEPT_BITS: u32 = 1;

/// The least number a length or distance symbol stands for, counted from the least of its kind,
/// and how many extra bits are added to it.
pub(crate) fn span(symbol: usize, kept_bits: u32) -> (usize, u32) {
    let extra_bits = symbol.unbounded_shr(kept_bits).saturating_sub(1);
    let base = symbol.saturating_sub(extra_bits.unbounded_shl(kept_bits));
    let extra_bits = u32::try_from(extra_bits).unwrap_or(u32::MAX);
    (base.unbounded_shl(extra_bits), extra_bits)
}

/// What one call of [`Inflater::inflate`] did.
pub(crate) struct Step {
    pub consumed: usize,
    pub written: usize,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// The output is full: go on with the rest of the input.
    Full,
    /// The input ran out where a sender flushes: between two blocks, on a whole byte.
    Flushed,
    /// The input is no DEFLATE, or a stream that ends. Every later call says so too.
    Broken,
}

enum Block {
    /// The next bits are a block's first.
    Header,
    /// Bytes left of a block stored as it is.
    Stored(usize),
    /// Symbols of the format's fixed codes, up to the end of the block.
    Fixed,
    /// Symbols of the codes the block brought.
    Dynamic,
    Broken,
}

/// The decoder of one stream, which goes on from one input to the next.
pub(crate) struct Inflater {
    recent: Recent,
    block: Block,
    /// Whether the block says it is the last.
    last: bool,
    /// The codes brought last.
    literals: Codes<SYMBOL_SLOTS>,
    distances: Codes<SYMBOL_SLOTS>,
    /// The bits read of a byte whose others are not, lowest first, and how many.
    buffer: u64,
    held: u32,
}

impl Inflater {
    pub(crate) fn new() -> Self {
        Self {
            recent: Recent {
                window: Box::new([0; WINDOW]),
                at: 0,
                reach: 0,
                copy: (0, 0),
            },
            block: Block::Header,
            last: false,
            literals: Codes::NONE,
            distances: Codes::NONE,
            buffer: 0,
            held: 0,
        }
    }

    /// Unpacks as much of `input` as `output` has room for.
    pub(crate) fn inflate(&mut self, input: &[u8], output: &mut [u8]) -> Step {
        let mut bits = Bits {
            input,
            at: 0,
            buffer: self.buffer,
            held: self.held,
        };
        let mut output = Output {
            bytes: output,
            written: 0,
        };
        let status = self.blocks(&mut bits, &mut output).unwrap_or_else(|| {
            self.block = Block::Broken;
            Status::Broken
        });
        bits.unread();
        self.buffer = bits.buffer;
        self.held = bits.held;
        Step {
            consumed: bits.at,
            written: output.written,
            status,
        }
    }

    /// None when the input is broken, as in everything below.
    fn blocks(&mut self, bits: &mut Bits, output: &mut Output) -> Option<Status> {
        loop {
            let ended = match self.block {
                Block::Header if bits.is_empty() => return Some(Status::Flushed),
                Block::Header => {
                    self.block = self.header(bits)?;
                    continue;
                }
                Block::Stored(left) => self.stored(left, bits, output)?,
                Block::Fixed => {
                    self.recent
                        .read_symbols(&FIXED_LITERALS, &FIXED_DISTANCES, bits, output)?
                }
                Block::Dynamic => {
                    self.recent
                        .read_symbols(&self.literals, &self.distances, bits, output)?
                }
                Block::Broken => return None,
            };
            if !ended {
                return Some(Status::Full);
            }
            if self.last {
                return None; // a connection's stream goes on as long as it does
            }
            self.block = Block::Header;
        }
    }

    fn header(&mut self, bits: &mut Bits) -> Option<Block> {
        self.last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.align();
                let length = bits.take(16)?;
                let complement = bits.take(16)?;
                (length ^ complement == 0xffff).then_some(Block::Stored(length))
            }
            1 => Some(Block::Fixed),
            2 => {
                self.read_codes(bits)?;
                Some(Block::Dynamic)
            }
            _ => None,
        }
    }

    /// Reads the two codes of a block that brings its own.
    fn read_codes(&mut self, bits: &mut Bits) -> Option<()> {
        let literals = bits.take(5)?.saturating_add(FIRST_LENGTH_SYMBOL);
        let distances = bits.take(5)?.saturating_add(1);
        let length_codes = bits.take(4)?.saturating_add(4);
        if literals > LITERAL_SYMBOLS || distances > DISTANCE_SYMBOLS {
            return None;
        }
        let mut lengths = [0; LENGTH_CODE_ORDER.len()];
        for &symbol in LENGTH_CODE_ORDER.iter().take(length_codes) {
            *lengths.get_mut(symbol)? = u8::try_from(bits.take(3)?).ok()?;
        }
        let mut length_code = Codes::<LENGTH_SLOTS>::NONE;
        length_code.set(&lengths)?;

        let mut lengths = [0; LITERAL_SYMBOLS + DISTANCE_SYMBOLS];
        let mut unread = lengths.get_mut(..literals.saturating_add(distances))?;
        let mut previous = None;
        while !unread.is_empty() {
            let symbol = length_code.read(bits)?;
            let (length, repeats) = match symbol {
                16 => (previous?, bits.take(2)?.saturating_add(3)),
                17 => (0, bits.take(3)?.saturating_add(3)),
                18 => (0, bits.take(7)?.saturating_add(11)),
                _ => (u8::try_from(symbol).ok()?, 1),
            };
            let (run, rest) = unread.split_at_mut_checked(repeats)?;
            run.fill(length);
            previous = Some(length);
            unread = rest;
        }
        let (literal_lengths, rest) = lengths.split_at_checked(literals)?;
        if literal_lengths.get(END_OF_BLOCK) == Some(&0) {
            return None;
        }
        self.literals.set(literal_lengths)?;
        self.distances.set(rest.get(..distances)?)
    }

    /// Copies a stored block; false when the output filled up first.
    fn stored(&mut self, mut left: usize, bits: &mut Bits, output: &mut Output) -> Option<bool> {
        while left > 0 {
            if output.is_full() {
                self.block = Block::Stored(left);
                return Some(false);
            }
            self.recent.write(u8::try_from(bits.take(8)?).ok()?, output);
            left = left.saturating_sub(1);
        }
        Some(true)
    }
}

/// The bytes written last, which matches copy.
struct Recent {
    window: Box<[u8; WINDOW]>,
    /// Where in the window the next byte goes.
    at: usize,
    /// How far back the bytes written so far reach.
    reach: usize,
    /// The match being copied: the bytes left of it, and how far back they are.
    copy: (usize, usize),
}

impl Recent {
    /// Reads symbols of the main code and the distances' up to the end of the block; false when the
    /// output filled up first.
    fn read_symbols(
        &mut self,
        literals: &Codes<SYMBOL_SLOTS>,
        distances: &Codes<SYMBOL_SLOTS>,
        bits: &mut Bits,
        output: &mut Output,
    ) -> Option<bool> {
        while self.finish_match(output) && !output.is_full() {
            let symbol = literals.read(bits)?;
            if let Ok(literal) = u8::try_from(symbol) {
                self.write(literal, output);
                continue;
            }
            let length = match symbol {
                END_OF_BLOCK => return Some(true),
                LONGEST_MATCH_SYMBOL => LONGEST_MATCH,
                LITERAL_SYMBOLS.. => return None,
                _ => {
                    let symbol = symbol.saturating_sub(FIRST_LENGTH_SYMBOL);
                    bits.take_span(symbol, LENGTH_KEPT_BITS)?.saturating_add(3)
                }
            };
            let symbol = distances.read(bits)?;
            if symbol >= DISTANCE_SYMBOLS {
                return None;
            }
            let distance = bits
                .take_span(symbol, DISTANCE_KEPT_BITS)?
                .saturating_add(1);
            if distance > self.reach {
                return None;
            }
            self.copy = (length, distance);
        }
        Some(false)
    }

    /// Copies what is left of the match read last; false when the output filled up first.
    fn finish_match(&mut self, output: &mut Output) -> bool {
        let (mut left, distance) = self.copy;
        while left > 0 && !output.is_full() {
            let from = self.at.wrapping_sub(distance) % WINDOW;
            let byte = self.window.get(from).copied().unwrap_or_default();
            self.write(byte, output);
            left = left.saturating_sub(1);
        }
        self.copy = (left, distance);
        left == 0
    }

    fn write(&mut self, byte: u8, output: &mut Output) {
        if let Some(slot) = self.window.get_mut(self.at % WINDOW) {
            *slot = byte;
        }
        self.at = self.at.wrapping_add(1) % WINDOW;
        self.reach = self.reach.saturating_add(1).min(WINDOW);
        output.write(byte);
    }
}

struct Output<'a> {
    bytes: &'a mut [u8],
    written: usize,
}

impl Output<'_> {
    fn is_full(&self) -> bool {
        self.written >= self.bytes.len()
    }

    fn write(&mut self, byte: u8) {
        if let Some(slot) = self.bytes.get_mut(self.written) {
            *slot = byte;
            self.written = self.written.saturating_add(1);
        }
    }
}

/// The input as bits, a byte's lowest first.
struct Bits<'a> {
    input: &'a [u8],
    at: usize,
    buffer: u64,
    held: u32,
}

impl Bits<'_> {
    /// Holds more than 56 bits, or all that is left.
    fn fill(&mut self) {
        while self.held <= 56
            && let Some(&byte) = self.input.get(self.at)
        {
            self.buffer |= u64::from(byte).unbounded_shl(self.held);
            self.held = self.held.saturating_add(8);
            self.at = self.at.saturating_add(1);
        }
    }

    /// The next `count` bits, sixteen at most, as a number.
    fn take(&mut self, count: u32) -> Option<usize> {
        if self.held < count {
            self.fill();
        }
        let number = self.peek(count);
        self.skip(count)?;
        number
    }

    /// The next `count` bits as [`Bits::take`] gives them, zeros where fewer are held.
    fn peek(&self, count: u32) -> Option<usize> {
        usize::try_from(self.buffer & !u64::MAX.unbounded_shl(count)).ok()
    }

    /// The number a length or distance symbol and the extra bits behind it stand for.
    fn take_span(&mut self, symbol: usize, kept_bits: u32) -> Option<usize> {
        let (base, extra_bits) = span(symbol, kept_bits);
        Some(base.saturating_add(self.take(extra_bits)?))
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        self.held = self.held.checked_sub(count)?;
        self.buffer = self.buffer.unbounded_shr(count);
        Some(())
    }

    fn is_empty(&self) -> bool {
        self.held == 0 && self.at >= self.input.len()
    }

    /// Goes on at the next whole byte.
    fn align(&mut self) {
        let rest = self.held % 8;
        self.buffer = self.buffer.unbounded_shr(rest);
        self.held = self.held.saturating_sub(rest);
    }

    /// Gives back the whole bytes held.
    fn unread(&mut self) {
        let rest = self.held % 8;
        let bytes = self.held.saturating_sub(rest).unbounded_shr(3);
        self.at = self.at.saturating_sub(usize::try_from(bytes).unwrap_or(0));
        self.buffer &= !u64::MAX.unbounded_shl(rest);
        self.held = rest;
    }
}

/// Slots for the next bits of a block's symbols, and for those of the lengths in its header, whose
/// codes have seven bits at most.
const SYMBOL_SLOTS: usize = 1 << 10;
const LENGTH_SLOTS: usize = 1 << 7;

/// The codes of a block that brings none. Such a block may take ten bits, and a frame hold millions
/// of them, so none makes its codes anew: the compiler has made them.
static FIXED_LITERALS: Codes<SYMBOL_SLOTS> = {
    let mut codes = Codes::NONE;
    let mut next_bits = 0_u16;
    let mut unset: &mut [u16] = &mut codes.lookup;
    while let [entry, others @ ..] = unset {
        let code = next_bits.reverse_bits();
        let (seven, eight, nine) = (code >> 9, code >> 8, code >> 7);
        let (symbol, length) = if seven <= 0b001_0111 {
            (256 + seven, 7)
        } else if eight <= 0b1011_1111 {
            (eight - 0b0011_0000, 8)
        } else if eight <= 0b1100_0111 {
            (280 + eight - 0b1100_0000, 8)
        } else {
            (144 + nine - 0b1_1001_0000, 9)
        };
        *entry = symbol * 16 + length;
        next_bits += 1;
        unset = others;
    }
    codes
};
static FIXED_DISTANCES: Codes<SYMBOL_SLOTS> = {
    let mut codes = Codes::NONE;
    let mut next_bits = 0_u16;
    let mut unset: &mut [u16] = &mut codes.lookup;
    while let [entry, others @ ..] = unset {
        let five = next_bits.reverse_bits() >> 11;
        *entry = five * 16 + 5;
        next_bits += 1;
        unset = others;
    }
    codes
};

/// A canonical Huffman code. The next bits are looked up, as many as tell `SLOTS` slots apart; a
/// longer code is found bit by bit.
struct Codes<const SLOTS: usize> {
    /// By the next bits, the symbol they begin with times sixteen plus the length of its code; zero
    /// where that is longer, or no code.
    lookup: [u16; SLOTS],
    /// How many codes have each length.
    counts: [u16; MAX_CODE_BITS + 1],
    /// The symbols in the order of their codes.
    symbols: [u16; 288],
    /// How often [`Codes::set`] made them.
    #[cfg(test)]
    times_made: usize,
}

impl<const SLOTS: usize> Codes<SLOTS> {
    const LOOKUP_BITS: u32 = {
        assert!(SLOTS.is_power_of_two());
        SLOTS.ilog2()
    };

    const NONE: Self = Self {
        lookup: [0; SLOTS],
        counts: [0; MAX_CODE_BITS + 1],
        symbols: [0; 288],
        #[cfg(test)]
        times_made: 0,
    };

    /// Becomes the code whose symbols have these lengths, zero for a symbol without one. None when
    /// no code has them, or when it would leave bits without a meaning: only a lone symbol of one
    /// bit may, and a code without symbols (the distances of a block with hardly a match).
    fn set(&mut self, lengths: &[u8]) -> Option<()> {
        #[cfg(test)]
        {
            self.times_made += 1;
        }
        self.counts = [0; MAX_CODE_BITS + 1];
        for &length in lengths.iter().filter(|&&length| length > 0) {
            let count = self.counts.get_mut(usize::from(length))?;
            *count = count.saturating_add(1);
        }
        let mut unused = 1_usize;
        for &count in self.counts.iter().skip(1) {
            unused = unused.saturating_mul(2).checked_sub(count.into())?;
        }

        let mut symbols = 0_u16;
        let mut places = self.counts.map(|count| {
            let first = symbols;
            symbols = symbols.saturating_add(count);
            first
        });
        if unused > 0 && self.counts.get(1) != Some(&symbols) {
            return None;
        }
        for (symbol, &length) in (0..u16::MAX)
            .zip(lengths)
            .filter(|&(_, &length)| length > 0)
        {
            let place = places.get_mut(usize::from(length))?;
            *self.symbols.get_mut(usize::from(*place))? = symbol;
            *place = place.saturating_add(1);
        }
        self.fill_lookup()
    }

    /// Goes from length to length. One bit more tells twice as many slots apart: both halves have
    /// the codes so far, and each code of the new length takes one slot of those left.
    fn fill_lookup(&mut self) -> Option<()> {
        let mut symbols = self.symbols.iter();
        let mut code = 0_u16;
        let mut filled = 1_usize;
        *self.lookup.first_mut()? = 0;
        for (length, &count) in (0..u16::MAX).zip(&self.counts).skip(1) {
            let (half, other_half) = self.lookup.split_at_mut_checked(filled)?;
            if other_half.is_empty() {
                break; // the rest are too long to be looked up
            }
            for (slot, entry) in other_half.iter_mut().zip(half) {
                *slot = *entry;
            }
            filled = filled.saturating_mul(2);
            code = code.wrapping_mul(2);
            let other_bits = u16::BITS.saturating_sub(length.into());
            for symbol in symbols.by_ref().take(count.into()) {
                // The first bit of a code is its highest, but the lowest of the next bits.
                let next_bits = code.reverse_bits().unbounded_shr(other_bits);
                *self.lookup.get_mut(usize::from(next_bits))? = symbol.wrapping_mul(16) | length;
                code = code.wrapping_add(1);
            }
        }
        Some(())
    }

    /// Reads one symbol.
    fn read(&self, bits: &mut Bits) -> Option<usize> {
        if bits.held < u16::BITS {
            bits.fill();
        }
        match self.lookup.get(bits.peek(Self::LOOKUP_BITS)?)? {
            0 => self.read_long(bits),
            entry => {
                bits.skip(u32::from(entry % 16))?;
                Some(usize::from(entry.unbounded_shr(4)))
            }
        }
    }

    /// Reads a symbol whose code is too long to be looked up: the codes of a length follow each
    /// other, and those of the next go on after them.
    fn read_long(&self, bits: &mut Bits) -> Option<usize> {
        let (mut code, mut first, mut place) = (0_usize, 0_usize, 0_usize);
        for &count in self.counts.iter().skip(1) {
            code = code.wrapping_mul(2) | bits.take(1)?;
            first = first.wrapping_mul(2);
            let count = usize::from(count);
            if let Some(offset) = code.checked_sub(first).filter(|&offset| offset < count) {
                let symbol = self.symbols.get(place.saturating_add(offset))?;
                return Some(usize::from(*symbol));
            }
            first = first.saturating_add(count);
            place = place.saturating_add(count);
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dotaoss_proto::MAX_PAYLOAD_LEN;
    use miniz_oxide::deflate::core::{
        CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
    };
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush};

    /// Bytes that look random and are the same in every run.
    pub(crate) fn noise(seed: u32, length: usize) -> Vec<u8> {
        let mut state = seed;
        std::iter::repeat_with(|| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_le_bytes()[3]
        })
        .take(length)
        .collect()
    }

    /// Inputs of every kind of block: none, literals only, near and far matches, no match at all.
    pub(crate) fn samples() -> Vec<Vec<u8>> {
        let words = b"the quick brown fox jumps over the lazy dog; the dog sleeps. ";
        let snapshot: Vec<u8> = noise(7, 700).iter().map(|byte| byte % 13).collect();
        let mut samples = vec![
            vec![],
            b"a".to_vec(),
            b"ab".to_vec(),
            vec![0; 3],
            vec![9; 100_000],
        ];
        samples.push(words.iter().copied().cycle().take(5_000).collect());
        samples.push([snapshot.clone(), noise(8, 40_000), snapshot].concat());
        samples.push(noise(9, 70_000));
        samples.extend([257, 258, 259, 260, WINDOW - 1, WINDOW, WINDOW + 1].map(|n| vec![5; n]));
        samples
    }

    /// Everything `part` unpacks to, `room` bytes at a time; none when it is broken.
    pub(crate) fn unpack(inflater: &mut Inflater, part: &[u8], room: usize) -> Option<Vec<u8>> {
        let (mut plain, mut used, mut output) = (Vec::new(), 0, vec![0; room]);
        loop {
            let step = inflater.inflate(&part[used..], &mut output);
            used += step.consumed;
            plain.extend_from_slice(&output[..step.written]);
            match step.status {
                Status::Full => assert_eq!(step.written, room),
                Status::Flushed => {
                    assert_eq!(used, part.len());
                    return Some(plain);
                }
                Status::Broken => return None,
            }
        }
    }

    /// One flushed part of another implementation's stream.
    fn miniz_part(compressor: &mut CompressorOxide, plain: &[u8]) -> Vec<u8> {
        let mut part = vec![0; plain.len() + 1024];
        let (status, used, written) = compress(compressor, plain, &mut part, TDEFLFlush::Sync);
        assert_eq!((status, used), (TDEFLStatus::Okay, plain.len()));
        part.truncate(written);
        part
    }

    #[test]
    fn another_implementations_stream_unpacks_at_every_level_and_room() {
        for level in 0..=10 {
            for room in [1, 257, 16 * 1024] {
                let flags = create_comp_flags_from_zip_params(level, -15, 0);
                let mut compressor = CompressorOxide::new(flags);
                let mut inflater = Inflater::new();
                for plain in samples() {
                    let part = miniz_part(&mut compressor, &plain);
                    let unpacked = unpack(&mut inflater, &part, room);
                    assert!(
                        unpacked.as_ref() == Some(&plain),
                        "level {level}, room {room}"
                    );
                }
            }
        }
    }

    /// The bits, first one first, as bytes.
    fn bits(text: &str) -> Vec<u8> {
        let bits: Vec<u8> = text
            .bytes()
            .filter(|byte| *byte != b' ')
            .map(|b| b - b'0')
            .collect();
        bits.chunks(8)
            .map(|byte| byte.iter().rev().fold(0, |all, bit| all * 2 + bit))
            .collect()
    }

    /// A whole part: the bits, and the empty stored block of a flush.
    fn flushed(text: &str) -> Vec<u8> {
        let mut part = bits(&format!("{text} 0 00"));
        part.extend([0, 0, 0xff, 0xff]);
        part
    }

    /// An empty block with its own codes, which writes so many lengths for each: one bit for the end
    /// of the block, zero for all the rest.
    fn empty_block(literals: usize, distances: usize) -> String {
        let five_bits = |number: usize| -> String {
            (0..5)
                .map(|bit| char::from(b'0' + (number >> bit & 1) as u8))
                .collect()
        };
        // The lengths are written with three symbols: "0" for a run of zeros, "10" for a zero and
        // "11" for one bit.
        let length_code = format!("000 000 100 010 {} 010", "000".repeat(13));
        let main_code = format!("0 1111111 0 1101011 11 {}", "10".repeat(literals - 257));
        format!(
            "0 01 {} {} 0111 {length_code} {main_code} {} 0",
            five_bits(literals - 257),
            five_bits(distances - 1),
            "10".repeat(distances)
        )
    }

    #[test]
    fn what_is_no_deflate_is_refused_and_so_is_everything_after_it() {
        // Each is refused for one fault: these differ from some of them only in having none.
        let fine = [
            ("an empty fixed block", flushed("0 10 0000000"), vec![]),
            (
                "a stored byte",
                vec![0, 1, 0, 0xfe, 0xff, 7, 0, 0, 0, 0xff, 0xff],
                vec![7],
            ),
            (
                "a match of the first byte",
                flushed("0 10 00110000 0000001 00000 0000000"),
                vec![0; 4],
            ),
            (
                "length symbol 285",
                flushed("0 10 00110000 11000101 00000 0000000"),
                vec![0; 259],
            ),
            ("the fewest lengths", flushed(&empty_block(257, 1)), vec![]),
            ("the most lengths", flushed(&empty_block(286, 30)), vec![]),
        ];
        for (what, part, plain) in fine {
            assert_eq!(
                unpack(&mut Inflater::new(), &part, 64),
                Some(plain),
                "{what}"
            );
        }
        let own_codes = "0 01 00000 00000 0111"; // 257 literals, 1 distance, 18 length codes
        let cases = [
            ("a reserved kind of block", flushed("0 11 0000000")),
            (
                "a stored length and its complement that differ",
                vec![0, 1, 0, 0, 0, 7, 0, 0, 0, 0xff, 0xff],
            ),
            ("a stored block cut short", vec![0, 2, 0, 0xfd, 0xff, 7]),
            ("a header cut short", bits("0 01 00000")),
            ("a code cut short", bits("0 10 00")),
            (
                "a match before the first byte",
                flushed("0 10 0000001 00000 0000000"),
            ),
            (
                "length symbol 286",
                flushed("0 10 00110000 11000110 000000 00000 0000000"),
            ),
            (
                "length symbol 287",
                flushed("0 10 00110000 11000111 000000 00000 0000000"),
            ),
            (
                "distance symbol 30",
                flushed("0 10 00110000 0000001 11110 00000000000000 0000000"),
            ),
            ("287 literals", flushed(&empty_block(287, 1))),
            ("31 distances", flushed(&empty_block(257, 31))),
            (
                "a length code with no code",
                flushed(&format!("{own_codes} {}", "000".repeat(18))),
            ),
            (
                "too many codes of one bit",
                flushed(&format!("{own_codes} {}", "100".repeat(18))),
            ),
            (
                "codes that leave bits unused",
                flushed(&format!("{own_codes} 010 {} 010", "000".repeat(16))),
            ),
        ];
        for (what, input) in cases {
            let mut inflater = Inflater::new();
            assert_eq!(unpack(&mut inflater, &input, 64), None, "{what}");
            assert_eq!(
                unpack(&mut inflater, &flushed(""), 64),
                None,
                "after {what}"
            );
        }
        assert_eq!(unpack(&mut Inflater::new(), &flushed(""), 64), Some(vec![]));
    }

    /// An empty block with the fixed codes takes ten bits, so a frame holds over three million:
    /// making their codes for each would keep the reader busy for seconds.
    #[test]
    fn a_frame_full_of_empty_blocks_with_the_fixed_codes_makes_no_code() {
        let mut inflater = Inflater::new();
        let four_blocks = bits(&"0 10 0000000".repeat(4));
        let frame = four_blocks.repeat(MAX_PAYLOAD_LEN / four_blocks.len());
        assert_eq!(unpack(&mut inflater, &frame, 64), Some(vec![]));
        let times_made =
            |inflater: &Inflater| (inflater.literals.times_made, inflater.distances.times_made);
        assert_eq!(times_made(&inflater), (0, 0));

        let own_codes = flushed(&empty_block(257, 1));
        assert_eq!(unpack(&mut inflater, &own_codes, 64), Some(vec![]));
        assert_eq!(times_made(&inflater), (1, 1));
    }

    #[test]
    fn the_fixed_codes_are_those_their_lengths_make() {
        let made = |lengths: &[u8]| {
            let mut codes = Codes::<SYMBOL_SLOTS>::NONE;
            codes.set(lengths).unwrap();
            codes.lookup
        };
        let literals = [vec![8; 144], vec![9; 112], vec![7; 24], vec![8; 8]].concat();
        assert_eq!(FIXED_LITERALS.lookup, made(&literals));
        assert_eq!(FIXED_DISTANCES.lookup, made(&[5; 32]));
    }

    #[test]
    fn a_code_is_read_whether_it_is_looked_up_or_longer() {
        // One code of every length and a second one of the longest: ones, then a zero.
        let lengths: Vec<u8> = (1..=15).chain([15]).collect();
        let mut codes = Codes::<SYMBOL_SLOTS>::NONE;
        codes.set(&lengths).unwrap();
        for symbol in 0..16 {
            let code = format!(
                "{}{}",
                "1".repeat(symbol),
                if symbol < 15 { "0" } else { "" }
            );
            let input = bits(&code);
            let mut bits = Bits {
                input: &input,
                at: 0,
                buffer: 0,
                held: 0,
            };
            assert_eq!(codes.read(&mut bits), Some(symbol), "{code}");
            assert_eq!(bits.at * 8 - bits.held as usize, code.len());
        }
    }

    #[test]
    fn a_lone_distance_takes_one_bit_and_no_more() {
        // The lengths of the main code are written with three symbols: "0" is one bit, "10" two,
        // and "11" a run of zeros. It has two codes, for a zero byte and the end of the block.
        let block = |distance: &str| {
            let length_code = format!("000 000 010 {} 010 000 100", "000".repeat(12));
            let main_code = "0 11 1111111 11 0101011 0";
            let codes = format!("0 01 00000 00000 0111 {length_code} {main_code} {distance}");
            unpack(
                &mut Inflater::new(),
                &flushed(&format!("{codes} 0 0 1")),
                64,
            )
        };
        assert_eq!(block("0"), Some(vec![0, 0]));
        assert_eq!(block("10"), None);
    }

    #[test]
    fn a_stream_that_ends_is_refused_with_its_bytes_delivered() {
        let last_block = miniz_oxide::deflate::compress_to_vec(b"the end", 6);
        let mut output = [0; 64];
        let step = Inflater::new().inflate(&last_block, &mut output);
        assert_eq!(step.status, Status::Broken);
        assert_eq!(&output[..step.written], b"the end");
    }

    #[test]
    fn a_part_cut_anywhere_is_refused_or_a_beginning_of_the_whole() {
        let plain = samples().concat();
        let whole = miniz_part(
            &mut CompressorOxide::new(create_comp_flags_from_zip_params(6, -15, 0)),
            &plain[..9_000],
        );
        for cut in 0..whole.len() {
            if let Some(unpacked) = unpack(&mut Inflater::new(), &whole[..cut], 1024) {
                assert!(plain.starts_with(&unpacked), "cut at {cut}");
            }
        }
    }

    /// Damaged streams reach states no packer does: whatever unpacks must be what another
    /// implementation makes of the same bytes.
    #[test]
    fn a_damaged_part_is_refused_or_read_as_another_implementation_reads_it() {
        let flags = create_comp_flags_from_zip_params(6, -15, 0);
        let mut unpacked = 0;
        for seed in 0..4_000 {
            let plain: Vec<u8> = noise(seed, 400).iter().map(|byte| byte % 5).collect();
            let mut part = miniz_part(&mut CompressorOxide::new(flags), &plain);
            let damage = noise(!seed, 3);
            let at = usize::from(damage[0]) % part.len();
            part[at] ^= damage[1] | 1;
            let Some(ours) = unpack(&mut Inflater::new(), &part, 4096) else {
                continue;
            };
            let mut state = InflateState::new_boxed(DataFormat::Raw);
            let mut theirs = vec![0; ours.len() + 1];
            let result = inflate(&mut state, &part, &mut theirs, MZFlush::None);
            assert!(result.status.is_ok(), "seed {seed}: {result:?}");
            assert_eq!(theirs[..result.bytes_written], ours, "seed {seed}");
            unpacked += 1;
        }
        assert!(
            unpacked > 100,
            "only {unpacked} damaged parts unpacked: nothing was compared"
        );
    }
}
