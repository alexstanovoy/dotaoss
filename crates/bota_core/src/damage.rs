//! How a blow turns into health lost: the outgoing amplification, armor and
//! magic resistance, and how much a pool can give.

use bota_proto::{DamageKind, Fixed};

use crate::rules;

/// Orthogonal Dota 2 damage flags (`DOTA_DAMAGE_FLAG_*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamageFlags(pub u16);

impl DamageFlags {
    pub const NONE: Self = Self(0);
    pub const HPLOSS: Self = Self(1 << 0);
    pub const REFLECTION: Self = Self(1 << 1);
    pub const NO_SPELL_AMPLIFICATION: Self = Self(1 << 2);
    pub const NO_SPELL_LIFESTEAL: Self = Self(1 << 3);
    pub const NON_LETHAL: Self = Self(1 << 4);
    pub const IGNORES_BARRIERS: Self = Self(1 << 5);
    pub const HEALTH_COST: Self = Self(1 << 6);
    pub const NO_LIFESTEAL: Self = Self(1 << 7);
    pub const HITS_DISRUPTED: Self = Self(1 << 8);
    /// Suppresses Blink Dagger and breakable consumable cancellation (`DOTA_DAMAGE_FLAG_NO_CANCEL`).
    pub const NO_CANCEL: Self = Self(1 << 9);
    /// Bypasses incoming damage amplification on the target (e.g. non-lethal ability health costs).
    pub const IGNORE_INCOMING_AMP: Self = Self(1 << 10);
    /// Marks an attack empowered by Earthshaker's Enchant Totem for Slugger kill attribution.
    pub const ENCHANT_TOTEM: Self = Self(1 << 11);

    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Damage after the outgoing amplification captured when the blow was made.
#[inline]
pub fn amplify(amount: i32, bp: i32) -> i32 {
    if bp == rules::NOMINAL_BP {
        return amount;
    }
    saturate(i64::from(amount) * i64::from(bp) / i64::from(rules::NOMINAL_BP))
}

/// A wide intermediate narrowed to `i32`, saturating at its ends.
#[inline]
fn saturate(wide: i64) -> i32 {
    wide.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// A hit-count pool releases only the health it has left, preserving 1 hp when spared.
#[inline]
pub fn bite_share(hp: Fixed, share: Fixed, spared: bool) -> Fixed {
    let floor = if spared { Fixed::ONE } else { Fixed::ZERO };
    share.min(hp.max(floor) - floor)
}

/// Health `taken` comes off `hp` as: at most one past what is left, or down to
/// 1 hp and no further when `spared`.
#[inline]
pub fn bite(hp: Fixed, taken: i32, spared: bool) -> i32 {
    if spared {
        taken.min((hp.max(Fixed::ONE) - Fixed::ONE).to_int())
    } else {
        taken.min(hp.to_int().max(0) + 1)
    }
}

/// The basis points of resistance a shown [`Fixed`] fraction stands for: the
/// inverse of `Fixed::from_ratio(bp, NOMINAL_BP)`, which a unit's view applies.
#[inline]
pub const fn magic_resist_bp(shown: Fixed) -> i32 {
    let raw = shown.raw as i64;
    let scale = 1i64 << Fixed::FRAC_BITS;
    let nominal = rules::NOMINAL_BP as i64;
    let magnitude = (raw.abs() * nominal + scale - 1) / scale;
    (if raw < 0 { -magnitude } else { magnitude }) as i32
}

/// Damage after armor or magic resistance.
#[inline]
pub fn mitigate(amount: i32, kind: DamageKind, armor: Fixed, magic_resist_bp: i32) -> i32 {
    let (numerator, denominator) = mitigation_ratio(kind, armor, magic_resist_bp);
    saturate(i64::from(amount) * numerator / denominator)
}

/// Nonnegative Q32.16 damage. Its whole part spans the range of a positive hit packet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Damage(i64);

impl Damage {
    pub const ZERO: Self = Self(0);
    const SCALE: i64 = Fixed::ONE.raw as i64;
    const MAX_RAW: i64 = i32::MAX as i64 * Self::SCALE;

    pub fn whole(amount: i32) -> Self {
        Self(i64::from(amount.max(0)) * Self::SCALE)
    }

    pub fn fixed(amount: Fixed) -> Self {
        Self(i64::from(amount.raw.max(0)))
    }

    pub fn from_parts(whole: i32, fraction: u16) -> Self {
        Self((i64::from(whole.max(0)) * Self::SCALE + i64::from(fraction)).min(Self::MAX_RAW))
    }

    pub fn parts(self) -> (i32, u16) {
        (self.floor(), (self.0 % Self::SCALE) as u16)
    }

    pub fn floor(self) -> i32 {
        (self.0 / Self::SCALE) as i32
    }

    pub fn ceil(self) -> i32 {
        ((self.0 + Self::SCALE - 1) / Self::SCALE) as i32
    }

    pub fn health(self) -> Fixed {
        Fixed {
            raw: saturate(self.0),
        }
    }

    pub fn saturating_add(self, other: Self) -> Self {
        Self((self.0 + other.0).min(Self::MAX_RAW))
    }

    pub fn subtract(self, other: Self) -> Self {
        Self((self.0 - other.0).max(0))
    }

    pub fn ratio(self, numerator: i64, denominator: i64) -> Self {
        assert!(denominator > 0);
        let numerator = numerator.max(0);
        if numerator == denominator {
            return self;
        }
        if let Some(product) = self.0.checked_mul(numerator) {
            return Self((product / denominator).min(Self::MAX_RAW));
        }
        let raw = i128::from(self.0) * i128::from(numerator) / i128::from(denominator);
        Self(raw.min(i128::from(Self::MAX_RAW)) as i64)
    }

    pub fn percent(self, percent: i32) -> Self {
        self.ratio(i64::from(percent), 100)
    }

    pub fn basis_points(self, bp: i32) -> Self {
        self.ratio(i64::from(bp), i64::from(rules::NOMINAL_BP))
    }

    /// Pays the part of a damage budget between two points of its schedule.
    /// Contiguous parts conserve the complete fixed-point budget.
    pub fn slice(self, start: i64, end: i64, total: i64) -> Self {
        self.ratio(end, total).subtract(self.ratio(start, total))
    }

    pub fn mitigate(self, kind: DamageKind, armor: Fixed, magic_resist_bp: i32) -> Self {
        let (numerator, denominator) = mitigation_ratio(kind, armor, magic_resist_bp);
        self.ratio(numerator, denominator)
    }

    /// Settles physical damage against armor that carries a remainder below the
    /// display's fixed-point precision. `subunits` counts parts of one raw fixed unit.
    pub fn mitigate_physical(self, armor: i64, subunits: i64) -> Self {
        let (numerator, denominator) = physical_ratio(armor, subunits);
        self.ratio(numerator, denominator)
    }

    /// Keeps the share of this amount that survived proportional reductions.
    pub fn remaining_share(self, left: Self, before: Self) -> Self {
        if before == Self::ZERO {
            return Self::ZERO;
        }
        self.ratio(left.0, before.0)
    }
}

fn mitigation_ratio(kind: DamageKind, armor: Fixed, magic_resist_bp: i32) -> (i64, i64) {
    match kind {
        DamageKind::Physical => physical_ratio(i64::from(armor.raw), 1),
        DamageKind::Magical => {
            let let_through = (i64::from(rules::NOMINAL_BP) - i64::from(magic_resist_bp)).max(0);
            (let_through, i64::from(rules::NOMINAL_BP))
        }
        DamageKind::Pure => (1, 1),
    }
}

fn physical_ratio(armor: i64, subunits: i64) -> (i64, i64) {
    // Dota's curve: 1 / (1 + 0.06 a) above zero, 2 - 1 / (1 + 0.06 |a|) below it.
    let unit = 100 * i64::from(Fixed::ONE.raw) * subunits;
    let scaled = i64::from(rules::ARMOR_SCALE) * armor.abs();
    let denominator = unit + scaled;
    let numerator = if armor < 0 {
        denominator + scaled
    } else {
        unit
    };
    (numerator, denominator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_resistance_gives_back_its_basis_points() {
        for bp in -rules::NOMINAL_BP..=rules::NOMINAL_BP {
            let shown = Fixed::from_ratio(bp, rules::NOMINAL_BP);
            assert_eq!(magic_resist_bp(shown), bp);
        }
    }
}
