//! Bounds on the metadata file: everything a reader of one holds is bounded by these, and a
//! writer stops at them.

/// Most bytes of a metadata file, as Dota's `.meta` is held to a megabyte.
pub const MAX_META_BYTES: usize = 1024 * 1024;
/// Most bytes of one record's payload.
pub const MAX_RECORD_BYTES: usize = 64 * 1024;
/// Bytes a file may go past [`MAX_META_BYTES`] by: room for its end and final records.
pub const END_RESERVE_BYTES: usize = 32 * 1024;
/// Most game minutes sampled: six hours.
pub const MAX_MINUTES: u32 = 360;
/// Most entries in one record's list of values.
pub const MAX_LIST: usize = 64;
/// Most hero bodies and buildings the recorder follows.
pub const MAX_TRACKED: usize = 65_536;

/// Reference workload for sizing the fixed file caps. The caps do not change with playback pace.
pub const MAX_REPLAY_TICKS: u64 = dotaoss_proto::TickRate::DOTA
    .ticks(dotaoss_proto::GameSpan::from_millis(
        dotaoss_core::rules::DOTA_PREGAME.millis()
            + MAX_MINUTES * dotaoss_core::rules::MINUTE.millis(),
    ))
    .count() as u64;

/// Unpacked bytes budgeted per tick of a full-map 5v5 replay: one full `WorldView` snapshot
/// (~15–20 KiB for 10 heroes, 3 lanes of creeps, neutrals, structures, runes, wards and trees)
/// plus `Events` and `Orders` frames.
pub const REPLAY_BYTES_PER_TICK_BUDGET: u64 = 24 * 1024;

/// Typical Zstandard level-3 compression ratio observed on server replays, used to size the
/// default compressed file cap against the unpacked match budget.
pub const REPLAY_COMPRESSION_RATIO: u64 = 87;

/// Default unpacked stream cap of `dotaoss_server --replay`, in bytes:
/// `MAX_REPLAY_TICKS * REPLAY_BYTES_PER_TICK_BUDGET = 650_700 * 24_576 = 15_991_603_200` bytes
/// (~14.89 GiB), rounded up to 16 GiB (`17_179_869_184` bytes) for match setup, chat and peak
/// teamfight ticks.
pub const DEFAULT_REPLAY_MAX_UNPACKED_BYTES: u64 = 16 << 30;

/// Default compressed file size cap of `dotaoss_server --replay`, in MiB:
/// `16 GiB / 87 ≈ 188.3 MiB` plus ~1.03 MiB trailer reserve = ~189.4 MiB, rounded up to 256 MiB
/// so a full 6-hour 5v5 match fits with headroom while keeping every recorded replay bounded by
/// default.
pub const DEFAULT_REPLAY_MAX_MIB: u32 = 256;

/// Default compressed file size cap of `dotaoss_server --replay`, in bytes.
pub const DEFAULT_REPLAY_MAX_BYTES: u64 = (DEFAULT_REPLAY_MAX_MIB as u64) << 20;

const _: () = {
    assert!(DEFAULT_REPLAY_MAX_UNPACKED_BYTES >= MAX_REPLAY_TICKS * REPLAY_BYTES_PER_TICK_BUDGET);
    assert!(
        DEFAULT_REPLAY_MAX_BYTES
            >= DEFAULT_REPLAY_MAX_UNPACKED_BYTES / REPLAY_COMPRESSION_RATIO
                + (MAX_META_BYTES + END_RESERVE_BYTES + crate::trailer::OVERHEAD) as u64
    );
};
