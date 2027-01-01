//! Numbers on the wire: seven bits to a byte, the lowest first, always in their shortest form.

use crate::StreamError;

/// Most bytes of a `u32`.
pub const MAX_U32_BYTES: usize = 5;
/// Most bytes of a `u64`.
pub const MAX_U64_BYTES: usize = 10;

pub fn write_u64(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let [low, ..] = value.to_le_bytes();
        value >>= 7;
        if value == 0 {
            return out.push(low);
        }
        out.push(low | 0x80);
    }
}

pub fn write_u32(out: &mut Vec<u8>, value: u32) {
    write_u64(out, u64::from(value));
}

/// Takes one field after the other from the front of some bytes, and refuses all that [`write_u64`] would not have written.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// How many bytes are left.
    pub const fn left(&self) -> usize {
        self.bytes.len()
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], StreamError> {
        let (head, rest) = self
            .bytes
            .split_first_chunk::<N>()
            .ok_or(StreamError::Truncated)?;
        self.bytes = rest;
        Ok(*head)
    }

    pub fn byte(&mut self) -> Result<u8, StreamError> {
        let [byte] = self.array()?;
        Ok(byte)
    }

    pub fn bytes(&mut self, length: usize) -> Result<&'a [u8], StreamError> {
        let (head, rest) = self
            .bytes
            .split_at_checked(length)
            .ok_or(StreamError::Truncated)?;
        self.bytes = rest;
        Ok(head)
    }

    /// Everything that is left.
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.bytes)
    }

    pub fn u64(&mut self) -> Result<u64, StreamError> {
        self.number(u64::BITS)
    }

    pub fn u32(&mut self) -> Result<u32, StreamError> {
        u32::try_from(self.number(u32::BITS)?).map_err(|_| StreamError::OutOfRange)
    }

    pub fn u16(&mut self) -> Result<u16, StreamError> {
        u16::try_from(self.number(u16::BITS)?).map_err(|_| StreamError::OutOfRange)
    }

    /// A length, of at most `limit`; `what` names it in the error.
    pub fn length(&mut self, limit: usize, what: &'static str) -> Result<usize, StreamError> {
        match usize::try_from(self.u64()?) {
            Ok(length) if length <= limit => Ok(length),
            _ => Err(StreamError::TooLarge(what)),
        }
    }

    /// That nothing is left.
    pub fn end(&self) -> Result<(), StreamError> {
        match self.bytes {
            [] => Ok(()),
            _ => Err(StreamError::Trailing),
        }
    }

    fn number(&mut self, bits: u32) -> Result<u64, StreamError> {
        let mut value = 0u64;
        let mut shift = 0u32;
        while shift < bits {
            let byte = self.byte()?;
            let part = u64::from(byte & 0x7F);
            let placed = part.wrapping_shl(shift);
            if placed.wrapping_shr(shift) != part {
                return Err(StreamError::OutOfRange);
            }
            value |= placed;
            if byte < 0x80 {
                return match byte {
                    0 if shift > 0 => Err(StreamError::Overlong),
                    _ => Ok(value),
                };
            }
            shift = shift.saturating_add(7);
        }
        Err(StreamError::OutOfRange)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        write_u64(&mut out, value);
        out
    }

    #[test]
    fn every_number_is_read_back_from_its_shortest_form() {
        for shift in 0..64 {
            for value in [1u64 << shift, (1 << shift) - 1, u64::MAX >> shift] {
                let bytes = written(value);
                let mut reader = Reader::new(&bytes);
                assert_eq!(reader.u64(), Ok(value));
                assert_eq!(reader.end(), Ok(()));
            }
        }
        assert_eq!(written(u64::MAX).len(), MAX_U64_BYTES);
        assert_eq!(written(u64::from(u32::MAX)).len(), MAX_U32_BYTES);
    }

    #[test]
    fn a_number_with_a_useless_last_byte_is_overlong() {
        for bytes in [&[0x80, 0][..], &[0x85, 0x80, 0], &[0xFF, 0]] {
            assert_eq!(Reader::new(bytes).u64(), Err(StreamError::Overlong));
        }
    }

    #[test]
    fn a_number_past_its_type_is_out_of_range() {
        let mut past_u64 = vec![0xFF; 9];
        past_u64.push(0x02);
        assert_eq!(Reader::new(&past_u64).u64(), Err(StreamError::OutOfRange));
        let endless = [0xFF; 11];
        assert_eq!(Reader::new(&endless).u64(), Err(StreamError::OutOfRange));
        assert_eq!(Reader::new(&endless).u32(), Err(StreamError::OutOfRange));
        let past_u32 = written(1 << 32);
        assert_eq!(Reader::new(&past_u32).u32(), Err(StreamError::OutOfRange));
        let past_u16 = written(1 << 16);
        assert_eq!(Reader::new(&past_u16).u16(), Err(StreamError::OutOfRange));
    }

    #[test]
    fn a_number_cut_short_is_truncated() {
        assert_eq!(Reader::new(&[0x80]).u64(), Err(StreamError::Truncated));
        assert_eq!(Reader::new(&[]).u64(), Err(StreamError::Truncated));
    }
}
