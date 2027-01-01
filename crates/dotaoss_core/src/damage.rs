//! How a blow turns into health lost: the outgoing amplification, armor and
//! magic resistance, and how much a pool can give.

use dotaoss_proto::{DamageKind, Fixed};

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

/// Which of its dealer's amplifications a blow takes. Percentages are in basis points, where
/// 10_000 is nominal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmpRule {
    /// The spell amplification its dealer has as the blow lands: Dota 7.42a (build 7029) reads it
    /// for each blow, a missile's at its impact and a burn's at every beat. A dead hero still
    /// amplifies; a dealer gone from the world does not.
    #[default]
    Live,
    /// The outgoing share of an attack, which its swing carries, and what rides or splashes off
    /// it with it: an illusion's missile lands at the illusion's share after the illusion is gone.
    Attack(i32),
    /// The outgoing share of an attack that deals magic, which takes the spell amplification its
    /// dealer has as it lands besides. A Kaya dropped or picked up while a shot of Pierce the Veil
    /// flies changes what the shot deals.
    MagicalAttack(i32),
}

/// Whether a spell's targeting or effect reaches a unit under Debuff Immunity:
/// non-couriers remain reachable, while spell-immune couriers require `pierces`.
#[inline]
pub const fn spell_reaches_immunity(
    pierces: crate::Pierces,
    target_kind: Option<dotaoss_proto::UnitKind>,
    spell_immune: bool,
) -> bool {
    !spell_immune
        || !matches!(target_kind, Some(dotaoss_proto::UnitKind::Courier))
        || pierces.reaches(target_kind)
}

/// Whether spell damage of `damage_kind` lands on a unit under Debuff Immunity:
/// Physical and Magical spell damage pass through Debuff Immunity on non-couriers,
/// while Pure spell damage and spell-immune couriers require `pierces`.
#[inline]
pub const fn spell_damage_reaches(
    pierces: crate::Pierces,
    target_kind: Option<dotaoss_proto::UnitKind>,
    spell_immune: bool,
    damage_kind: DamageKind,
) -> bool {
    spell_reaches_immunity(pierces, target_kind, spell_immune)
        && (!spell_immune
            || !matches!(damage_kind, DamageKind::Pure)
            || pierces.reaches(target_kind))
}

/// Damage after an outgoing amplification.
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

/// Magic resistance as a share of the magic damage kept out, exact far below a basis point: Dota
/// 7.42a (build 7029) lets `0.75 × (1 - INT / 600)` through, 72.625 % at 19 intelligence, and 800
/// magic damage takes 581 health of it. Below zero, magic damage lands amplified.
///
/// Resistances compose by what they let through ([`both`](Self::both)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct MagicResist(i64);

impl MagicResist {
    /// The binary places of the share. Rounded to the nearest of them, a share gives a whole
    /// product back whole for any blow up to 2^14 points.
    const PLACES: u32 = 30;
    const WHOLE: i64 = 1 << Self::PLACES;
    const LEAST: Self = Self::basis_points(rules::MIN_MAGIC_RESIST_BP);

    /// Keeps nothing out.
    pub const NONE: Self = Self(0);
    /// Keeps everything out.
    pub const FULL: Self = Self(Self::WHOLE);

    pub const fn basis_points(bp: i32) -> Self {
        Self(nearest(
            bp as i128 * Self::WHOLE as i128,
            rules::NOMINAL_BP as i128,
        ))
    }

    /// What intelligence is worth: every fraction of it pays.
    pub const fn of_intelligence(intelligence: Fixed) -> Self {
        Self(nearest(
            (intelligence.raw as i128) << (Self::PLACES - Fixed::FRAC_BITS),
            rules::INTELLIGENCE_PER_MAGIC_RESIST as i128,
        ))
    }

    /// The two added up: what adds to a base resistance before anything composes with it.
    #[must_use]
    pub const fn plus(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// `percent` percent of it.
    #[must_use]
    pub const fn scaled(self, percent: i32) -> Self {
        Self(nearest(self.0 as i128 * percent as i128, 100))
    }

    /// The two as one: of what the first lets through, the second lets its share through.
    #[must_use]
    pub const fn both(self, other: Self) -> Self {
        let through = nearest(
            self.through() as i128 * other.through() as i128,
            Self::WHOLE as i128,
        );
        let both = Self(Self::WHOLE - through);
        if both.0 < Self::LEAST.0 {
            Self::LEAST
        } else {
            both
        }
    }

    const fn through(self) -> i64 {
        if self.0 > Self::WHOLE {
            0
        } else {
            Self::WHOLE - self.0
        }
    }

    /// The share as a view tells it, cut to [`Fixed`]. Rounding here first keeps a share that a
    /// [`Fixed`] holds exactly from being cut a unit short.
    pub const fn shown(self) -> Fixed {
        const FINER: u32 = MagicResist::PLACES - Fixed::FRAC_BITS;
        // Less than the 1/625 a basis point can fall short of the next step of a [`Fixed`].
        const ROUNDING: i64 = 1 << (FINER - 11);
        let magnitude = (self.0.abs() + ROUNDING) >> FINER;
        Fixed {
            raw: (if self.0 < 0 { -magnitude } else { magnitude }) as i32,
        }
    }

    /// The nearest whole basis points.
    pub const fn to_basis_points(self) -> i32 {
        nearest(
            self.0 as i128 * rules::NOMINAL_BP as i128,
            Self::WHOLE as i128,
        ) as i32
    }
}

/// `numerator / denominator` to the nearest whole, halves away from zero.
const fn nearest(numerator: i128, denominator: i128) -> i64 {
    let half = if numerator < 0 {
        -(denominator / 2)
    } else {
        denominator / 2
    };
    ((numerator + half) / denominator) as i64
}

/// Damage after armor or magic resistance: a blow with no effect of its own on a defender, through
/// the same stages as every blow the server settles ([`Packet::mitigate`]). A negative amount
/// mirrors a positive one.
#[inline]
pub fn mitigate(amount: i32, kind: DamageKind, armor: Fixed, magic_resist_bp: i32) -> i32 {
    let defender = Defender::new(armor, MagicResist::basis_points(magic_resist_bp));
    let magnitude = Packet::new(Damage::whole(amount.saturating_abs()), kind)
        .mitigate(defender, &Effects::new(), Soaked::nothing_of)
        .mitigated
        .floor();
    if amount < 0 { -magnitude } else { magnitude }
}

/// Where an effect acts on a blow, in Dota's order.
///
/// Dota 7.42a (build 7029) spends the barriers before what the target takes off a blow: of 1000
/// pure damage an Aphotic Shield absorbs 210, and Enrage lets a fifth of the other 790 through.
///
/// [`Packet::mitigate`] settles the stages up to [`Stage::FlatBlockPost`]. Barriers, redirection
/// and payment change pools, so the world commits them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// What the dealer adds to any blow of its.
    Amplify,
    /// The flat blocks before armor or magic resistance.
    FlatBlockPre,
    /// Armor or magic resistance, then what changes the blow before a barrier meets it: Stone
    /// Gaze, Retribution and the weakness Counter Helix lays on Axe's attacker.
    Resist,
    /// The barriers.
    Barrier,
    /// The target's incoming percentages.
    IncomingPct,
    /// The flat blocks after them.
    FlatBlockPost,
    /// What takes the blow elsewhere instead of the health.
    Redirect,
    /// The health that pays what is left.
    Pay,
}

/// What steps in between a settled blow and the health it would take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interceptor {
    /// Borrowed Time turns what the blow attempted into healing.
    BorrowedTime,
    /// False Promise keeps what the blow takes until the promise settles.
    FalsePromise,
    /// Aeon Disk stops an enemy player's blow at the health it goes off at.
    AeonDisk,
    /// Fowl Play leaves its bearer a point instead of a death.
    FowlPlay,
    /// The barrier Objurgation raises on its own takes the whole blow.
    Objurgation,
    /// Fling Me carries a share over to the partner.
    FlingShare,
}

/// Every interceptor at the stage it acts in, in the order Dota asks them.
///
/// Aeon Disk is asked about a redirected blow too, by the health it leaves (Dota 7.42a, build 7029).
/// Under a False Promise, which keeps the whole blow, 600 set it off at 60 % of the health and 1500
/// at full health do not; under Borrowed Time it goes off where the heal ends below its threshold.
pub const INTERCEPTORS: [(Stage, Interceptor); 6] = [
    (Stage::Redirect, Interceptor::BorrowedTime),
    (Stage::Redirect, Interceptor::FalsePromise),
    (Stage::Pay, Interceptor::AeonDisk),
    (Stage::Pay, Interceptor::FowlPlay),
    (Stage::Pay, Interceptor::Objurgation),
    (Stage::Pay, Interceptor::FlingShare),
];

const _: () = {
    let mut at = 1;
    while at < INTERCEPTORS.len() {
        assert!(
            INTERCEPTORS[at - 1].0 as u8 <= INTERCEPTORS[at].0 as u8,
            "an interceptor stands after a later stage"
        );
        at += 1;
    }
};

/// What one effect does to the damage that reaches its stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Keeps `numerator / denominator` of it.
    Scale { numerator: i64, denominator: i64 },
    /// Takes a fixed amount off it.
    Block(Damage),
}

impl Step {
    pub const NULLIFY: Self = Self::Scale {
        numerator: 0,
        denominator: 1,
    };

    pub const fn percent(percent: i32) -> Self {
        Self::Scale {
            numerator: percent as i64,
            denominator: 100,
        }
    }

    pub const fn basis_points(bp: i32) -> Self {
        Self::Scale {
            numerator: bp as i64,
            denominator: rules::NOMINAL_BP as i64,
        }
    }

    pub fn apply(self, damage: Damage) -> Damage {
        match self {
            Self::Scale {
                numerator,
                denominator,
            } => damage.ratio(numerator, denominator),
            Self::Block(amount) => damage.subtract(amount),
        }
    }
}

/// One effect on a blow and the stage it declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    pub stage: Stage,
    pub step: Step,
}

/// The effects acting on one blow, at most [`Effects::CAPACITY`]: within a stage they act in the
/// order they were added.
#[derive(Clone, Debug)]
pub struct Effects {
    items: [Effect; Self::CAPACITY],
    len: usize,
}

impl Default for Effects {
    fn default() -> Self {
        Self::new()
    }
}

impl Effects {
    /// More than every effect one blow can meet (the server adds at most 23): each source adds
    /// at most one.
    pub const CAPACITY: usize = 32;

    pub const fn new() -> Self {
        Self {
            items: [Effect {
                stage: Stage::Pay,
                step: Step::NULLIFY,
            }; Self::CAPACITY],
            len: 0,
        }
    }

    /// Adds an effect that settles in [`Packet::mitigate`].
    ///
    /// # Panics
    /// When the stage is one the world commits, or past the capacity: both are programming errors.
    pub fn push(&mut self, stage: Stage, step: Step) {
        assert!(
            !matches!(stage, Stage::Barrier | Stage::Redirect | Stage::Pay),
            "{stage:?} is committed by the world"
        );
        assert!(
            self.len < Self::CAPACITY,
            "more than {} effects",
            Self::CAPACITY
        );
        self.items[self.len] = Effect { stage, step };
        self.len += 1;
    }

    pub fn iter(&self) -> impl Iterator<Item = &Effect> {
        self.items[..self.len].iter()
    }

    fn at(&self, stage: Stage) -> impl Iterator<Item = Step> + '_ {
        self.iter()
            .filter(move |effect| effect.stage == stage)
            .map(|effect| effect.step)
    }
}

/// What the defender resists a blow with: armor in `1 / armor_subunits` of a raw fixed unit, and
/// magic resistance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defender {
    pub armor: i64,
    pub armor_subunits: i64,
    pub magic_resist: MagicResist,
}

impl Defender {
    /// A defender that resists nothing: a blow whose resistance was settled before.
    pub const BARE: Self = Self {
        armor: 0,
        armor_subunits: 1,
        magic_resist: MagicResist::NONE,
    };

    pub const fn new(armor: Fixed, magic_resist: MagicResist) -> Self {
        Self {
            armor: armor.raw as i64,
            armor_subunits: 1,
            magic_resist,
        }
    }

    fn resist(self, damage: Damage, kind: DamageKind) -> Damage {
        match kind {
            DamageKind::Physical => damage.mitigate_physical(self.armor, self.armor_subunits),
            DamageKind::Magical => damage.resisted(self.magic_resist),
            DamageKind::Pure => damage,
        }
    }
}

/// A blow as its dealer made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    pub amount: Damage,
    pub kind: DamageKind,
}

/// What the target's barriers make of the damage that meets them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Soaked {
    /// What they took.
    pub absorbed: Damage,
    /// What they hand on to the stages after them.
    pub left: Damage,
}

impl Soaked {
    /// Damage no barrier meets.
    pub const fn nothing_of(damage: Damage) -> Self {
        Self {
            absorbed: Damage::ZERO,
            left: damage,
        }
    }
}

/// What became of a blow before barriers meet it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreBarrier {
    /// After the dealer's amplification: what the blow attempts, and what a redirection takes.
    pub attempted: Damage,
    /// After the flat blocks before resistance and armor or resistance: what the barriers meet.
    pub resisted: Damage,
}

/// What became of a blow, up to the redirections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// After the dealer's amplification: what the blow attempts, and what a redirection takes.
    pub attempted: Damage,
    /// After the flat blocks before resistance and armor or resistance: what the barriers meet.
    pub resisted: Damage,
    /// What the barriers absorbed.
    pub absorbed: Damage,
    /// What the barriers left, after the incoming percentages and the flat blocks after them.
    pub mitigated: Damage,
}

impl Packet {
    pub const fn new(amount: Damage, kind: DamageKind) -> Self {
        Self { amount, kind }
    }

    /// The damage that reaches `stage`, before that stage acts.
    ///
    /// # Panics
    /// Past the barriers: what reaches those stages depends on what the barriers absorb.
    #[must_use]
    pub fn before(self, stage: Stage, defender: Defender, effects: &Effects) -> Damage {
        assert!(
            stage <= Stage::Barrier,
            "{stage:?} comes after the barriers"
        );
        Self::RESISTED
            .into_iter()
            .take_while(|&at| at < stage)
            .fold(self.amount, |damage, at| {
                self.settle(at, damage, defender, effects)
            })
    }

    /// Settles the stages up to the barriers (`Amplify`, `FlatBlockPre`, `Resist`).
    #[must_use]
    pub fn before_barriers(self, defender: Defender, effects: &Effects) -> PreBarrier {
        let settle = |damage, at| self.settle(at, damage, defender, effects);
        let attempted = settle(self.amount, Stage::Amplify);
        let resisted = settle(settle(attempted, Stage::FlatBlockPre), Stage::Resist);
        PreBarrier {
            attempted,
            resisted,
        }
    }

    /// Settles the stages after the barriers (`IncomingPct`, `FlatBlockPost`) on what barriers left.
    #[must_use]
    pub fn after_barriers(
        self,
        pre: PreBarrier,
        soaked: Soaked,
        defender: Defender,
        effects: &Effects,
    ) -> Outcome {
        let settle = |damage, at| self.settle(at, damage, defender, effects);
        Outcome {
            attempted: pre.attempted,
            resisted: pre.resisted,
            absorbed: soaked.absorbed,
            mitigated: settle(
                settle(soaked.left, Stage::IncomingPct),
                Stage::FlatBlockPost,
            ),
        }
    }

    /// Settles the blow's stages up to the redirections, each effect at its own stage.
    /// `meet_barriers` spends the target's barriers on the damage that meets them.
    #[must_use]
    pub fn mitigate(
        self,
        defender: Defender,
        effects: &Effects,
        meet_barriers: impl FnOnce(Damage) -> Soaked,
    ) -> Outcome {
        let pre = self.before_barriers(defender, effects);
        let soaked = meet_barriers(pre.resisted);
        self.after_barriers(pre, soaked, defender, effects)
    }

    /// The stages before the barriers, in order.
    const RESISTED: [Stage; 3] = [Stage::Amplify, Stage::FlatBlockPre, Stage::Resist];

    fn settle(self, stage: Stage, damage: Damage, defender: Defender, effects: &Effects) -> Damage {
        let damage = if stage == Stage::Resist {
            defender.resist(damage, self.kind)
        } else {
            damage
        };
        effects
            .at(stage)
            .fold(damage, |damage, step| step.apply(damage))
    }
}

/// Nonnegative Q32.16 damage. Its whole part spans the range of a positive hit packet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Damage(i64);

/// Whole points; below zero is none.
impl From<i32> for Damage {
    fn from(amount: i32) -> Self {
        Self::whole(amount)
    }
}

/// Points and their fraction; below zero is none.
impl From<Fixed> for Damage {
    fn from(amount: Fixed) -> Self {
        Self::fixed(amount)
    }
}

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
        match kind {
            DamageKind::Physical => self.mitigate_physical(i64::from(armor.raw), 1),
            DamageKind::Magical => self.resisted(MagicResist::basis_points(magic_resist_bp)),
            DamageKind::Pure => self,
        }
    }

    /// What a magic resistance lets through, to the nearest unit: a whole product stays whole.
    pub fn resisted(self, magic_resist: MagicResist) -> Self {
        let through = i128::from(self.0) * i128::from(magic_resist.through());
        let raw = nearest(through, i128::from(MagicResist::WHOLE));
        Self(raw.min(Self::MAX_RAW))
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

    fn magical(amount: i32) -> Packet {
        Packet::new(Damage::whole(amount), DamageKind::Magical)
    }

    #[test]
    fn each_effect_acts_at_its_stage_whatever_order_it_was_added_in() {
        let defender = Defender::new(Fixed::ZERO, MagicResist::basis_points(3065));
        let mut effects = Effects::new();
        effects.push(Stage::IncomingPct, Step::percent(50));
        effects.push(Stage::FlatBlockPre, Step::Block(Damage::whole(120)));
        effects.push(Stage::Amplify, Step::percent(200));
        let outcome = magical(200).mitigate(defender, &effects, Soaked::nothing_of);
        assert_eq!(outcome.attempted, Damage::whole(400));
        // (400 - 120) × (1 - 0.3065) = 194.18, then halved.
        assert_eq!(outcome.resisted.floor(), 194);
        assert_eq!(outcome.mitigated.floor(), 97);
    }

    fn barrier_of(capacity: i32) -> impl FnOnce(Damage) -> Soaked {
        move |damage| {
            let absorbed = damage.min(Damage::whole(capacity));
            Soaked {
                absorbed,
                left: damage.subtract(absorbed),
            }
        }
    }

    #[test]
    fn barriers_absorb_before_the_percentages_and_the_flat_block_after_them() {
        let mut effects = Effects::new();
        effects.push(Stage::IncomingPct, Step::percent(20));
        effects.push(Stage::FlatBlockPost, Step::Block(Damage::whole(26)));
        let outcome = magical(1000).mitigate(Defender::BARE, &effects, barrier_of(210));
        assert_eq!(outcome.resisted, Damage::whole(1000));
        assert_eq!(outcome.absorbed, Damage::whole(210));
        // (1000 - 210) × 0.2 = 158, then 26 blocked.
        assert_eq!(outcome.mitigated, Damage::whole(132));
    }

    #[test]
    fn a_percentage_at_the_resistance_stage_raises_what_the_barriers_meet() {
        let mut effects = Effects::new();
        effects.push(Stage::Resist, Step::percent(150));
        let defender = Defender::new(Fixed::ZERO, MagicResist::basis_points(5000));
        let outcome = magical(400).mitigate(defender, &effects, barrier_of(210));
        assert_eq!(outcome.resisted, Damage::whole(300));
        assert_eq!(outcome.mitigated, Damage::whole(90));
    }

    #[test]
    fn damage_before_a_stage_leaves_that_stage_out() {
        let mut effects = Effects::new();
        effects.push(Stage::FlatBlockPre, Step::Block(Damage::whole(120)));
        let defender = Defender::new(Fixed::ZERO, MagicResist::basis_points(5000));
        let before = magical(400).before(Stage::Resist, defender, &effects);
        assert_eq!(before, Damage::whole(280));
    }

    #[test]
    fn whole_mitigation_mirrors_a_negative_amount() {
        assert_eq!(mitigate(100, DamageKind::Magical, Fixed::ZERO, 2500), 75);
        assert_eq!(mitigate(-100, DamageKind::Magical, Fixed::ZERO, 2500), -75);
    }

    #[test]
    fn resistance_finer_than_a_basis_point_gives_a_whole_product_back_whole() {
        let of = |intelligence| {
            MagicResist::basis_points(2500)
                .plus(MagicResist::of_intelligence(Fixed::from_int(intelligence)))
        };
        // 19 intelligence let 72.625 % through and 23 let 72.125 %.
        assert_eq!(Damage::whole(800).resisted(of(19)), Damage::whole(581));
        assert_eq!(Damage::whole(800).resisted(of(23)), Damage::whole(577));
        // 60 % more leave 0.72625 × 0.4 of it.
        let immune = of(19).both(MagicResist::basis_points(6000));
        assert_eq!(Damage::whole(2000).resisted(immune), Damage::whole(581));
    }

    #[test]
    fn resistances_compose_by_what_they_let_through_down_to_the_least() {
        let bp = MagicResist::basis_points;
        assert_eq!(bp(2500).both(bp(2000)).to_basis_points(), 4000);
        assert_eq!(bp(2500).both(bp(-4000)).to_basis_points(), -500);
        assert_eq!(bp(2500).both(MagicResist::FULL), MagicResist::FULL);
        assert_eq!(bp(2500).both(MagicResist::NONE), bp(2500));
        let least = bp(rules::MIN_MAGIC_RESIST_BP);
        assert_eq!(least.both(least), least);
    }

    #[test]
    fn a_shown_resistance_is_its_basis_points_cut_once() {
        for bp in -rules::NOMINAL_BP..=rules::NOMINAL_BP {
            let held = MagicResist::basis_points(bp);
            assert_eq!(held.to_basis_points(), bp);
            assert_eq!(held.shown(), Fixed::from_ratio(bp, rules::NOMINAL_BP));
        }
    }

    #[test]
    fn the_shown_resistance_gives_back_its_basis_points() {
        for bp in -rules::NOMINAL_BP..=rules::NOMINAL_BP {
            let shown = Fixed::from_ratio(bp, rules::NOMINAL_BP);
            assert_eq!(magic_resist_bp(shown), bp);
        }
    }

    #[test]
    fn spell_damage_reach_blocks_only_nonpiercing_pure_and_spell_immune_couriers() {
        use crate::Pierces;
        use dotaoss_proto::UnitKind;

        for kind in [DamageKind::Physical, DamageKind::Magical, DamageKind::Pure] {
            assert!(spell_damage_reaches(
                Pierces::No,
                Some(UnitKind::Hero),
                false,
                kind
            ));
            assert!(spell_damage_reaches(
                Pierces::Yes,
                Some(UnitKind::Hero),
                true,
                kind
            ));
            assert!(spell_damage_reaches(
                Pierces::Yes,
                Some(UnitKind::Courier),
                true,
                kind
            ));
            assert!(!spell_damage_reaches(
                Pierces::No,
                Some(UnitKind::Courier),
                true,
                kind
            ));
            assert!(!spell_damage_reaches(
                Pierces::NotCouriers,
                Some(UnitKind::Courier),
                true,
                kind
            ));
        }
        assert!(spell_damage_reaches(
            Pierces::No,
            Some(UnitKind::Hero),
            true,
            DamageKind::Physical
        ));
        assert!(spell_damage_reaches(
            Pierces::No,
            Some(UnitKind::Hero),
            true,
            DamageKind::Magical
        ));
        assert!(!spell_damage_reaches(
            Pierces::No,
            Some(UnitKind::Hero),
            true,
            DamageKind::Pure
        ));
        assert!(spell_damage_reaches(
            Pierces::NotCouriers,
            Some(UnitKind::Hero),
            true,
            DamageKind::Pure
        ));
    }
}
