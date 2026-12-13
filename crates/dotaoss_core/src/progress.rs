//! Progress inside an action, counted in beats.

use crate::rules;
use dotaoss_proto::{Fixed, GameSpan, TickRate, Ticks};

/// Beats in one tick of animation at [`rules::BASE_ATTACK_SPEED`].
pub const BEATS_PER_TICK: u32 = 1000;

// One beat is a thousandth of a tick, so every millisecond holds exactly Hz beats.
const _: () = assert!(BEATS_PER_TICK == 1000);

pub const fn beats_at(span: GameSpan, rate: TickRate) -> u64 {
    span.millis() as u64 * rate.per_second() as u64
}

/// Beats a span of milliseconds lasts.
#[inline]
pub const fn beats(ms: u32) -> u32 {
    let wide = beats_at(GameSpan::from_millis(ms), TickRate::DOTA);
    if wide > u32::MAX as u64 {
        u32::MAX
    } else {
        wide as u32
    }
}

/// Beats one tick adds to an attack at a speed, clamped to
/// `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED`. [`rules::BASE_ATTACK_SPEED`] adds
/// [`BEATS_PER_TICK`]; a fraction of attack speed adds its share, rounded down.
#[inline]
pub const fn attack_gain(attack_speed: Fixed) -> u32 {
    attack_gain_raw(clamped_raw(
        attack_speed,
        Fixed::from_int(rules::MAX_ATTACK_SPEED).raw,
    ))
}

/// Beats one tick adds when an ability removes the attack-speed limit.
pub const fn attack_gain_uncapped(attack_speed: Fixed) -> u32 {
    attack_gain_raw(clamped_raw(attack_speed, i32::MAX))
}

const fn attack_gain_raw(speed: i64) -> u32 {
    (BEATS_PER_TICK as i64 * speed / ((rules::BASE_ATTACK_SPEED as i64) << Fixed::FRAC_BITS)) as u32
}

/// An attack speed clamped to `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED`, as its raw fixed-point
/// value.
const fn clamped_raw(attack_speed: Fixed, cap: i32) -> i64 {
    let least = Fixed::from_int(rules::MIN_ATTACK_SPEED).raw;
    let raw = if attack_speed.raw < least {
        least
    } else if attack_speed.raw > cap {
        cap
    } else {
        attack_speed.raw
    };
    raw as i64
}

/// The attack speed the server times a viewed unit's attacks with: the whole number its view
/// shows and the fraction it carries beside it.
pub const fn exact_attack_speed(unit: &dotaoss_proto::UnitView) -> Fixed {
    Fixed {
        raw: (unit.attack_speed << Fixed::FRAC_BITS) | unit.attack_speed_fraction as i32,
    }
}

/// The overshoot past a mark, which the next phase starts at. Absent while
/// the mark is not reached.
#[inline]
pub const fn cross(progress: u32, mark: u32) -> Option<u32> {
    progress.checked_sub(mark)
}

/// Ticks left of an animation phase `ms` long once `progress` beats of it are
/// done, at an attack speed: at least one while it is not over.
#[inline]
pub const fn phase_ticks_left(ms: u32, progress: u32, attack_speed: Fixed) -> u32 {
    match phase_ticks_left_at(
        GameSpan::from_millis(ms),
        progress,
        attack_speed,
        TickRate::DOTA,
    ) {
        Some(ticks) => ticks.count(),
        None => u32::MAX,
    }
}

pub const fn phase_ticks_left_at(
    span: GameSpan,
    progress: u32,
    speed: Fixed,
    rate: TickRate,
) -> Option<Ticks> {
    let left = beats_at(span, rate).saturating_sub(progress as u64);
    let ticks = left.div_ceil(attack_gain(speed) as u64);
    if ticks > u32::MAX as u64 {
        return None;
    }
    Some(Ticks::new(if ticks == 0 { 1 } else { ticks as u32 }))
}

/// Milliseconds of an attack animation at its current speed, clamped as the cycle is.
/// Shared by simulation projections and clients displaying the same duration.
pub fn attack_duration(ms: u32, attack_speed: Fixed) -> u32 {
    let base = (rules::BASE_ATTACK_SPEED as i64) << Fixed::FRAC_BITS;
    (i64::from(ms) * base / clamped_raw(attack_speed, Fixed::from_int(rules::MAX_ATTACK_SPEED).raw))
        as u32
}
