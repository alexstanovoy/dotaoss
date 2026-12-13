//! Replay seek destinations reported by the stock Dota client.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use dotaoss_replay::limits::MAX_META_BYTES;
use dotaoss_replay::writer::ReplayWriter;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::ConvertError;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DotaHighlightReceipt {
    schema: u16,
    source_sha256: String,
    demo_ticks: Vec<u32>,
}

impl DotaHighlightReceipt {
    pub fn open(path: &Path) -> Result<Self, ConvertError> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_META_BYTES as u64 + 1).read_to_end(&mut bytes))
            .map_err(|source| ConvertError::Io {
                path: path.display().to_string(),
                source,
            })?;
        if bytes.len() > MAX_META_BYTES {
            return Err(ConvertError::Highlights(
                "the receipt exceeds the metadata size limit".into(),
            ));
        }
        let mut receipt: Self = serde_json::from_slice(&bytes)
            .map_err(|error| ConvertError::Highlights(error.to_string()))?;
        if receipt.schema != 1 {
            return Err(ConvertError::Highlights(format!(
                "schema {}, expected 1",
                receipt.schema
            )));
        }
        if receipt.source_sha256.len() != 64
            || !receipt.source_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(ConvertError::Highlights(
                "the source SHA-256 must be 64 hexadecimal digits".into(),
            ));
        }
        receipt.demo_ticks.sort_unstable();
        receipt.demo_ticks.dedup();
        Ok(receipt)
    }
}

/// Checks the original bytes, including their compression, while the converter reads them.
pub(crate) struct HighlightInput<R> {
    reader: io::Take<R>,
    digest: Sha256,
    count: u64,
    limit: u64,
}

impl<R: Read> HighlightInput<R> {
    pub(crate) fn new(reader: R, limit: u64) -> Self {
        Self {
            reader: reader.take(limit.saturating_add(1)),
            digest: Sha256::new(),
            count: 0,
            limit,
        }
    }

    pub(crate) fn verify(mut self, receipt: &DotaHighlightReceipt) -> Result<(), ConvertError> {
        io::copy(&mut self, &mut io::sink()).map_err(|source| ConvertError::Io {
            path: "<reader>".into(),
            source,
        })?;
        if self.count > self.limit {
            return Err(ConvertError::InputTooLarge {
                size: self.count,
                limit: self.limit,
            });
        }
        let actual = hex_digest(&self.digest.finalize());
        if !actual.eq_ignore_ascii_case(&receipt.source_sha256) {
            return Err(ConvertError::Highlights(format!(
                "the receipt names SHA-256 {}, input is {actual}",
                receipt.source_sha256
            )));
        }
        Ok(())
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl<R: Read> Read for HighlightInput<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(bytes)?;
        self.digest.update(&bytes[..count]);
        self.count += count as u64;
        Ok(count)
    }
}

/// Uses the latest emitted snapshot at or before the witnessed demo seek.
pub(crate) struct HighlightIndex {
    pending: VecDeque<u32>,
    previous_tick: Option<u32>,
}

impl HighlightIndex {
    pub(crate) fn new(receipt: Option<&DotaHighlightReceipt>) -> Self {
        Self {
            pending: receipt
                .into_iter()
                .flat_map(|receipt| receipt.demo_ticks.iter().copied())
                .collect(),
            previous_tick: None,
        }
    }

    pub(crate) fn snapshot(&mut self, demo_tick: u32, tick: u32, writer: &mut ReplayWriter) {
        while let Some(raw) = self
            .pending
            .front()
            .copied()
            .filter(|&raw| raw <= demo_tick)
        {
            self.pending.pop_front();
            let target = if raw == demo_tick {
                Some(tick)
            } else {
                self.previous_tick
            };
            if let Some(target) = target {
                writer.record_dota_highlight(target, raw);
            }
        }
        self.previous_tick = Some(tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(bytes: &[u8]) -> DotaHighlightReceipt {
        DotaHighlightReceipt {
            schema: 1,
            source_sha256: hex_digest(&Sha256::digest(bytes)),
            demo_ticks: vec![1234],
        }
    }

    #[test]
    fn checking_an_observed_highlight_includes_the_unread_tail() {
        let source = b"source bytes";
        let mut input = HighlightInput::new(&source[..], 64);
        let mut prefix = [0; 6];
        input.read_exact(&mut prefix).unwrap();
        input.verify(&receipt(source)).unwrap();
    }

    #[test]
    fn a_different_demo_cannot_take_the_receipts_timestamps() {
        let input = HighlightInput::new(&b"other demo"[..], 64);
        assert!(matches!(
            input.verify(&receipt(b"observed demo")),
            Err(ConvertError::Highlights(_))
        ));
    }
}
