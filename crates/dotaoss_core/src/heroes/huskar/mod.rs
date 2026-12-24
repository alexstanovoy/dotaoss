//! Huskar (`npc_dota_hero_huskar`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/huskar_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_huskar.rs"));

const fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << (128 - n.leading_zeros()).div_ceil(2);
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Berserker's Blood nonlinear bonus scale in basis points (`0..=10_000`), matching Dota 7.42a's
/// `clamp(missing / denom, 0, 1)^1.85` (`r^(37/20)`) using deterministic Q24 integer arithmetic.
pub const fn berserkers_blood_scale_bp(missing_raw: i64, denom_raw: i64) -> i64 {
    const Q: u32 = 24;
    const ONE: u128 = 1u128 << Q;
    if missing_raw <= 0 || denom_raw <= 0 {
        return 0;
    }
    if missing_raw >= denom_raw {
        return 10_000;
    }
    let m = missing_raw as u128;
    let d = denom_raw as u128;
    let r = (m * ONE + d / 2) / d;
    if r == 0 {
        return 0;
    }
    if r >= ONE {
        return 10_000;
    }
    // y = r^(1/20) = ((r^(1/2))^(1/2))^(1/5) in Q24.
    let s1 = isqrt_u128(r << Q);
    let s2 = isqrt_u128(s1 << Q);
    let target = s2 << (Q * 4);
    let mut y = ONE;
    loop {
        let y2 = y * y;
        let y4 = y2 * y2;
        let next = (4 * y + target / y4) / 5;
        if next >= y {
            break;
        }
        y = next;
    }
    if y < ONE {
        let y_lo = y * y * y * y * y;
        let yp = y + 1;
        let y_hi = yp * yp * yp * yp * yp;
        if y_hi.saturating_sub(target) < target.saturating_sub(y_lo) {
            y = yp;
        }
    }
    // r^(37/20) = r * y^17 in Q24.
    let mut p = y;
    p = (p * p + (ONE >> 1)) >> Q; // y^2
    p = (p * p + (ONE >> 1)) >> Q; // y^4
    p = (p * p + (ONE >> 1)) >> Q; // y^8
    p = (p * p + (ONE >> 1)) >> Q; // y^16
    let y17 = (p * y + (ONE >> 1)) >> Q;
    let scale = (r * y17 + (ONE >> 1)) >> Q;
    let bp = ((scale * 10_000 + (ONE >> 1)) >> Q) as i64;
    if bp > 10_000 { 10_000 } else { bp }
}

#[cfg(test)]
mod formula_tests {
    use super::berserkers_blood_scale_bp;

    #[test]
    fn berserkers_blood_matches_power_185_curve() {
        assert_eq!(berserkers_blood_scale_bp(0, 900), 0);
        assert_eq!(berserkers_blood_scale_bp(900, 900), 10_000);
        assert_eq!(berserkers_blood_scale_bp(1200, 900), 10_000);
        // 75% HP with 10% threshold: ratio = 25/90 = 5/18 -> (5/18)^1.85 = 0.093502 -> 935 bp.
        assert_eq!(berserkers_blood_scale_bp(25, 90), 935);
        // 50% HP with 10% threshold: ratio = 50/90 = 5/9 -> (5/9)^1.85 = 0.337083 -> 3371 bp.
        assert_eq!(berserkers_blood_scale_bp(50, 90), 3371);
        // 25% HP with 10% threshold: ratio = 75/90 = 5/6 -> (5/6)^1.85 = 0.713701 -> 7137 bp.
        assert_eq!(berserkers_blood_scale_bp(75, 90), 7137);
    }
}
