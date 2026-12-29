//! Replay seek destinations reported by the stock Dota client.

#[cfg(feature = "viewer")]
use std::collections::VecDeque;
#[cfg(feature = "viewer")]
use std::fs::File;
#[cfg(feature = "viewer")]
use std::io::{self, Read};
#[cfg(feature = "viewer")]
use std::path::Path;

#[cfg(feature = "viewer")]
use dotaoss_replay::limits::MAX_META_BYTES;
#[cfg(feature = "viewer")]
use dotaoss_replay::writer::ReplayWriter;
use serde::Deserialize;
#[cfg(feature = "viewer")]
use sha2::{Digest, Sha256};

#[cfg(feature = "viewer")]
use crate::ConvertError;

/// Observed seek destinations for a specific `.dem` / `.dem.zst` input stream.
///
/// Always present in [`crate::ConvertOptions`] so feature unification across a workspace cannot
/// break struct literals; parsing and SHA-256 verification require the `viewer` feature.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(not(feature = "viewer"), allow(dead_code))]
pub struct DotaHighlightReceipt {
    schema: u16,
    source_sha256: String,
    demo_ticks: Vec<u32>,
}

#[cfg(feature = "viewer")]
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
#[cfg(feature = "viewer")]
pub(crate) struct HighlightInput<R> {
    reader: io::Take<R>,
    digest: Sha256,
    count: u64,
    limit: u64,
}

#[cfg(feature = "viewer")]
impl<R: Read> HighlightInput<R> {
    pub(crate) fn new(reader: R, limit: u64) -> Self {
        Self {
            reader: reader.take(limit.saturating_add(1)),
            digest: Sha256::new(),
            count: 0,
            limit,
        }
    }

    pub(crate) fn count(&self) -> u64 {
        self.count
    }

    pub(crate) fn limit(&self) -> u64 {
        self.limit
    }

    pub(crate) fn exceeded(&self) -> bool {
        self.count > self.limit
    }

    pub(crate) fn verify(mut self, receipt: &DotaHighlightReceipt) -> Result<u64, ConvertError> {
        let copy_res = io::copy(&mut self, &mut io::sink());
        if self.count > self.limit {
            return Err(ConvertError::InputTooLarge {
                size: self.count,
                limit: self.limit,
            });
        }
        copy_res.map_err(|source| ConvertError::Io {
            path: "<reader>".into(),
            source,
        })?;
        let actual = hex_digest(&self.digest.finalize());
        if !actual.eq_ignore_ascii_case(&receipt.source_sha256) {
            return Err(ConvertError::Highlights(format!(
                "the receipt names SHA-256 {}, input is {actual}",
                receipt.source_sha256
            )));
        }
        Ok(self.count)
    }
}

#[cfg(feature = "viewer")]
fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(feature = "viewer")]
impl<R: Read> Read for HighlightInput<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(bytes)?;
        self.digest.update(&bytes[..count]);
        self.count += count as u64;
        if self.count > self.limit {
            return Err(io::Error::other("input exceeds max_input_bytes"));
        }
        Ok(count)
    }
}

/// Uses the latest emitted snapshot at or before the witnessed demo seek.
#[cfg(feature = "viewer")]
pub(crate) struct HighlightIndex {
    pending: VecDeque<u32>,
    previous_tick: Option<u32>,
}

#[cfg(feature = "viewer")]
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

    /// Maps any remaining receipt demo ticks after the final emitted snapshot to that last
    /// snapshot so trailing highlights before `DEM_Stop` are preserved.
    pub(crate) fn finish(&mut self, writer: &mut ReplayWriter) {
        let Some(last) = self.previous_tick else {
            self.pending.clear();
            return;
        };
        while let Some(raw) = self.pending.pop_front() {
            writer.record_dota_highlight(last, raw);
        }
    }
}

#[cfg(all(test, feature = "viewer"))]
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
