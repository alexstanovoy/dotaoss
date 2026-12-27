//! The casts of Invoker's ten invoked spells. What they leave running is ticked in
//! `invoker_ticks`.

/// Forged Spirits a cast keeps at most (`extra_spirit_count_*` tops out at three).
pub const MAX_FORGED_SPIRITS: usize = 3;
