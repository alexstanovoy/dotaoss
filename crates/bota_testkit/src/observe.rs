//! Unified non-macro observation and assertion API for `bota_testkit`.
//!
//! All assertions run with **exact determinism** inside `bota`, while transparently recording
//! typed [`AssertionIr`] entries (and optional [`DotaBugRef`] annotations) when
//! `BOTA_EXPORT_VSCRIPT=<dir>` is enabled. Dota-specific physical noise tolerances are applied
//! solely by the VScript compiler in emitted `.lua`, never inside deterministic `bota` checks.
//!
//! ```ignore
//! s.observe(axe).hp.assert_eq(380);
//! s.observe(axe).hexed.assert_true();
//! s.observe(axe).move_speed.assert_eq(Fixed::from_int(315));
//! s.observe(axe).ability(AbilityId::CULLING_BLADE).cooldown.assert_eq(Duration::ZERO);
//! (hp_before - hp_after).assert_eq(200);
//! s.observe(axe).phased.expect_dota_bug("dota-742a-troll-battle-trance-phased", "Battle Trance phased").assert_true();
//! ```

use core::fmt;
use core::ops::{RangeInclusive, Sub};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, StatusFlags, Vec2};

use crate::server::TestServer;
use crate::vscript::catalog::{
    ability_key, damage_kind_to_ir, effect_key, item_key, status_flag_from_bit,
};
use crate::vscript::ir::{
    AssertionKind, DamageKindIr, DotaBugRef, StatusFlagKind, UnsupportedReason,
};
use crate::vscript::recorder::{ActorRecId, ScenarioRecorder};
use crate::{ActorRef, Checkpoint, IntoActor, IntoInflictor, IntoItem, dist_units};

/// Kind of observable property wrapped by [`Observed`].
#[derive(Clone, Debug)]
pub(crate) enum PropKind {
    Hp {
        checkpoint_label: Option<String>,
    },
    HealthFraction,
    MaxHp,
    HpDelta {
        from_checkpoint: String,
        negated: bool,
    },
    Mana,
    MaxMana,
    Alive,
    Armor,
    MoveSpeed,
    Pos,
    AttackDamage,
    Status(StatusFlagKind),
    RawStatus(u32),
    Effect(String),
    AbilityLevel(String),
    AbilityCooldown(String),
    AbilityCharges(String),
    ItemHas(String),
    ItemCooldown(String),
    ItemCharges(String),
    DamageTaken {
        window: Option<String>,
        damage_kind: Option<DamageKindIr>,
        inflictor: Option<String>,
    },
    Plain(&'static str),
}

impl PropKind {
    fn label(&self) -> String {
        match self {
            Self::Hp { .. } => "hp".into(),
            Self::HealthFraction => "health_fraction".into(),
            Self::MaxHp => "max_hp".into(),
            Self::HpDelta { .. } => "hp_delta".into(),
            Self::Mana => "mana".into(),
            Self::MaxMana => "max_mana".into(),
            Self::Alive => "alive".into(),
            Self::Armor => "armor".into(),
            Self::MoveSpeed => "move_speed".into(),
            Self::Pos => "pos".into(),
            Self::AttackDamage => "attack_damage".into(),
            Self::Status(f) => format!("status.{f:?}"),
            Self::RawStatus(bits) => format!("status(0x{bits:x})"),
            Self::Effect(k) => format!("effect.{k}"),
            Self::AbilityLevel(k) => format!("ability_level.{k}"),
            Self::AbilityCooldown(k) => format!("ability_cd.{k}"),
            Self::AbilityCharges(k) => format!("ability_charges.{k}"),
            Self::ItemHas(k) => format!("has_item.{k}"),
            Self::ItemCooldown(k) => format!("item_cd.{k}"),
            Self::ItemCharges(k) => format!("item_charges.{k}"),
            Self::DamageTaken { inflictor, .. } => match inflictor {
                Some(k) => format!("damage_taken.{k}"),
                None => "damage_taken".into(),
            },
            Self::Plain(s) => (*s).into(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct OwnedRecCtx {
    pub(crate) recorder: Rc<RefCell<ScenarioRecorder>>,
    pub(crate) suppress: Rc<Cell<u32>>,
}

impl OwnedRecCtx {
    fn active(&self) -> bool {
        self.suppress.get() == 0
    }
}

#[derive(Clone)]
pub(crate) struct ObservedMeta {
    pub(crate) actor: ActorRecId,
    pub(crate) prop: PropKind,
    pub(crate) tick: u32,
    pub(crate) rec: Option<OwnedRecCtx>,
    pub(crate) dota_bug: Option<DotaBugRef>,
}

/// An observed value from a [`TestServer`] snapshot, supporting fluent non-macro assertions
/// (`assert_eq`, `assert_near`, `assert_in`, `assert_true`, `assert_false`, `Sub` deltas) and
/// automatic VScript assertion lowering when `BOTA_EXPORT_VSCRIPT` is set.
///
/// `Observed<T>` does not hold a borrow on [`TestServer`], so snapshots like
/// `let hp_before = s.observe(pudge).hp;` can be held cleanly across `&mut s` steps and
/// subtracted afterwards: `(hp_before - s.observe(pudge).hp).assert_eq(220);`.
#[derive(Clone)]
pub struct Observed<T> {
    value: T,
    meta: Option<ObservedMeta>,
}

impl<T: fmt::Debug> fmt::Debug for Observed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Observed")
            .field("value", &self.value)
            .finish()
    }
}

impl<T> Observed<T> {
    pub(crate) fn new(value: T, meta: Option<ObservedMeta>) -> Self {
        Self { value, meta }
    }

    /// Creates a plain observed value without recording metadata.
    #[must_use]
    pub const fn plain(value: T) -> Self {
        Self { value, meta: None }
    }

    fn note_raw_read(&self) {
        if let Some(meta) = &self.meta
            && let Some(ctx) = &meta.rec
            && ctx.active()
        {
            ctx.recorder
                .borrow_mut()
                .note_raw_read(format!("raw {}", meta.prop.label()));
        }
    }

    /// Returns the underlying value by copy.
    #[must_use]
    pub fn value(&self) -> T
    where
        T: Copy,
    {
        self.note_raw_read();
        self.value
    }

    /// Consumes the wrapper and returns the underlying value.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.note_raw_read();
        self.value
    }

    pub(crate) fn hp_checkpoint_label(&self) -> Option<String> {
        match self.meta.as_ref()?.prop.clone() {
            PropKind::Hp { checkpoint_label } => checkpoint_label,
            _ => None,
        }
    }

    /// Tags this specific observation as asserting an intended rule where Valve's Dota 7.42a
    /// client/server currently has a known bug.
    ///
    /// - In `bota` (`cargo test`), the assertion runs normally and MUST PASS.
    /// - In live Dota 7.42a (`vscript_oracle.py`), failure is classified as `xfail` (confirmed
    ///   bug) and passing is flagged as `xpass`.
    #[must_use]
    pub fn expect_dota_bug(mut self, id: impl Into<String>, reason: impl Into<String>) -> Self {
        if let Some(meta) = &mut self.meta {
            meta.dota_bug = Some(DotaBugRef::new(id, reason));
        }
        self
    }

    fn prop_label(&self) -> String {
        self.meta
            .as_ref()
            .map_or_else(|| "value".into(), |m| m.prop.label())
    }

    /// Records the Dota form of an assertion, or, when it has none, marks the export unsupported:
    /// an assertion the oracle cannot check must never pass there silently.
    fn record_lowered(&self, lowered: Option<AssertionKind>, op: &str) {
        let Some(meta) = &self.meta else {
            return;
        };
        let Some(ctx) = &meta.rec else {
            return;
        };
        if !ctx.active() {
            return;
        }
        let Ok(mut rec) = ctx.recorder.try_borrow_mut() else {
            return;
        };
        match lowered {
            Some(kind) => {
                rec.record_explicit_assertion(meta.tick, meta.actor, kind, meta.dota_bug.clone());
            }
            None => rec.mark_unsupported(UnsupportedReason::Other(format!(
                "`{}.{op}` has no Dota check",
                meta.prop.label()
            ))),
        }
    }
}

thread_local! {
    static SOFT_FAILURES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// `BOTA_EXPORT_VSCRIPT_SOFT=1` keeps a test running past a failed assertion, so that a red
/// test's export carries every later step and assertion for the live-Dota oracle; the test
/// still fails, when its [`TestServer`] drops, naming the first failed assertion.
fn soft_assertions() -> bool {
    static SOFT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SOFT.get_or_init(|| {
        std::env::var_os("BOTA_EXPORT_VSCRIPT_SOFT").is_some_and(|v| !v.is_empty() && v != "0")
    })
}

#[track_caller]
fn verdict(holds: bool, message: impl FnOnce() -> String) {
    if holds {
        return;
    }
    let message = message();
    if soft_assertions() {
        let at = core::panic::Location::caller();
        eprintln!("bota_testkit: SOFT FAIL at {at}: {message}");
        SOFT_FAILURES.with(|failures| failures.borrow_mut().push(format!("{at}: {message}")));
        return;
    }
    panic!("{message}");
}

/// The assertions that failed in soft mode since the last call, in order.
pub(crate) fn take_soft_failures() -> Vec<String> {
    SOFT_FAILURES.with(|failures| std::mem::take(&mut *failures.borrow_mut()))
}

// --- Sub support for exact delta observations, e.g. `(hp_before - hp_after).assert_eq(200)` ---

impl Sub for Observed<i32> {
    type Output = Observed<i32>;

    fn sub(self, rhs: Self) -> Self::Output {
        let delta = self.value.saturating_sub(rhs.value);
        let meta = match (self.meta, rhs.meta) {
            (
                Some(ObservedMeta {
                    actor: a1,
                    prop:
                        PropKind::Hp {
                            checkpoint_label: Some(cp1),
                        },
                    rec: r1,
                    dota_bug: b1,
                    ..
                }),
                Some(ObservedMeta {
                    actor: a2,
                    prop: PropKind::Hp { .. },
                    tick: t2,
                    rec: r2,
                    dota_bug: b2,
                }),
            ) if a1 == a2 => Some(ObservedMeta {
                actor: a1,
                prop: PropKind::HpDelta {
                    from_checkpoint: cp1,
                    negated: true,
                },
                tick: t2,
                rec: r2.or(r1),
                dota_bug: b1.or(b2),
            }),
            (
                Some(ObservedMeta {
                    actor: a1,
                    prop: PropKind::Hp { .. },
                    tick: t1,
                    rec: r1,
                    dota_bug: b1,
                }),
                Some(ObservedMeta {
                    actor: a2,
                    prop:
                        PropKind::Hp {
                            checkpoint_label: Some(cp2),
                        },
                    rec: r2,
                    dota_bug: b2,
                    ..
                }),
            ) if a1 == a2 => Some(ObservedMeta {
                actor: a1,
                prop: PropKind::HpDelta {
                    from_checkpoint: cp2,
                    negated: false,
                },
                tick: t1,
                rec: r1.or(r2),
                dota_bug: b1.or(b2),
            }),
            (m1, m2) => m1.or(m2).map(|mut m| {
                m.prop = PropKind::Plain("delta");
                m
            }),
        };
        Observed { value: delta, meta }
    }
}

impl Sub for Observed<Fixed> {
    type Output = Observed<Fixed>;

    fn sub(self, rhs: Self) -> Self::Output {
        let meta = self.meta.or(rhs.meta).map(|mut m| {
            m.prop = PropKind::Plain("fixed_delta");
            m
        });
        Observed {
            value: self.value - rhs.value,
            meta,
        }
    }
}

// --- Public Assert* Traits ---

/// Exact equality / inequality assertions on an [`Observed`] value.
pub trait AssertEq<Rhs = Self> {
    #[track_caller]
    fn assert_eq(&self, expected: Rhs);
    #[track_caller]
    fn assert_ne(&self, unexpected: Rhs);
}

/// Ordered comparisons and inclusive range checks on an [`Observed`] value.
pub trait AssertOrd<Rhs = Self> {
    #[track_caller]
    fn assert_lt(&self, bound: Rhs);
    #[track_caller]
    fn assert_le(&self, bound: Rhs);
    #[track_caller]
    fn assert_gt(&self, bound: Rhs);
    #[track_caller]
    fn assert_ge(&self, bound: Rhs);
    #[track_caller]
    fn assert_in(&self, range: RangeInclusive<Rhs>);
}

/// Numeric proximity check on an [`Observed`] value (`|actual - expected| <= tol`).
pub trait AssertNum<Val, Tol = Val> {
    #[track_caller]
    fn assert_near(&self, expected: Val, tol: Tol);
}

/// Boolean truth assertions on an [`Observed<bool>`].
pub trait AssertBool {
    #[track_caller]
    fn assert_true(&self);
    #[track_caller]
    fn assert_false(&self);
}

/// 2D world position proximity check on an [`Observed<Vec2>`].
pub trait AssertPos {
    #[track_caller]
    fn assert_near(&self, target: Vec2, radius: Fixed);
}

// --- Lowering helpers from Observed properties to AssertionKind ---

/// Up to 18432 map units: the coarsest f32 step is 2^-9, or 2^-10 at Dota's centred origin.
pub(crate) const POSITION_ROUNDING: f64 = 1.0 / 512.0;

fn lower_i32_eq(prop: &PropKind, expected: i32) -> Option<AssertionKind> {
    match prop {
        PropKind::MaxHp | PropKind::MaxMana => lower_i32_range(prop, expected, expected),
        PropKind::Hp { .. } => Some(AssertionKind::HpEq { expected }),
        PropKind::HpDelta {
            from_checkpoint,
            negated,
        } => Some(AssertionKind::HpDeltaEq {
            from_checkpoint: from_checkpoint.clone(),
            expected: if *negated { -expected } else { expected },
        }),
        PropKind::Mana => Some(AssertionKind::ManaEq { expected }),
        PropKind::AttackDamage => Some(AssertionKind::AttackDamageEq { expected }),
        PropKind::DamageTaken {
            window,
            damage_kind,
            inflictor,
        } => Some(AssertionKind::DamageTakenEq {
            window: window.clone(),
            damage_kind: *damage_kind,
            inflictor: inflictor.clone(),
            expected,
        }),
        _ => None,
    }
}

fn lower_i32_range(prop: &PropKind, lo: i32, hi: i32) -> Option<AssertionKind> {
    match prop {
        PropKind::MaxHp => Some(AssertionKind::MaxHpRange { min: lo, max: hi }),
        PropKind::MaxMana => Some(AssertionKind::MaxManaRange { min: lo, max: hi }),
        PropKind::Hp { .. } => Some(AssertionKind::HpRange { min: lo, max: hi }),
        PropKind::HpDelta {
            from_checkpoint,
            negated,
        } => {
            let (min, max) = if *negated { (-hi, -lo) } else { (lo, hi) };
            Some(AssertionKind::HpDeltaRange {
                from_checkpoint: from_checkpoint.clone(),
                min,
                max,
            })
        }
        PropKind::Mana => Some(AssertionKind::ManaRange { min: lo, max: hi }),
        PropKind::AttackDamage => Some(AssertionKind::AttackDamageRange { min: lo, max: hi }),
        PropKind::DamageTaken {
            window,
            damage_kind,
            inflictor,
        } => Some(AssertionKind::DamageTakenRange {
            window: window.clone(),
            damage_kind: *damage_kind,
            inflictor: inflictor.clone(),
            min: lo,
            max: hi,
        }),
        _ => None,
    }
}

fn lower_i32_near(prop: &PropKind, expected: i32, tol: i32) -> Option<AssertionKind> {
    match prop {
        PropKind::Hp { .. } => Some(AssertionKind::HpNear { expected, tol }),
        PropKind::Mana => Some(AssertionKind::ManaNear { expected, tol }),
        _ => lower_i32_range(
            prop,
            expected.saturating_sub(tol),
            expected.saturating_add(tol),
        ),
    }
}

#[allow(
    clippy::float_arithmetic,
    reason = "exact Q16.16 Fixed -> f64 conversion for VScript IR assertions"
)]
fn fixed_to_f64(value: Fixed) -> f64 {
    f64::from(value.raw) / f64::from(1u32 << Fixed::FRAC_BITS)
}

fn lower_fixed_eq(prop: &PropKind, expected: Fixed) -> Option<AssertionKind> {
    match prop {
        PropKind::HealthFraction => Some(AssertionKind::HealthFractionNear {
            expected: fixed_to_f64(expected),
            tol: 0.0,
        }),
        PropKind::Armor => Some(AssertionKind::ArmorEq {
            expected: fixed_to_f64(expected),
        }),
        PropKind::MoveSpeed => Some(AssertionKind::MoveSpeedEq {
            expected: fixed_to_f64(expected),
        }),
        _ => None,
    }
}

fn lower_fixed_near(prop: &PropKind, expected: Fixed, tol: Fixed) -> Option<AssertionKind> {
    match prop {
        PropKind::HealthFraction => Some(AssertionKind::HealthFractionNear {
            expected: fixed_to_f64(expected),
            tol: fixed_to_f64(tol),
        }),
        PropKind::Armor => Some(AssertionKind::ArmorNear {
            expected: fixed_to_f64(expected),
            tol: fixed_to_f64(tol),
        }),
        PropKind::MoveSpeed => Some(AssertionKind::MoveSpeedNear {
            expected: fixed_to_f64(expected),
            tol: fixed_to_f64(tol),
        }),
        _ => None,
    }
}

#[allow(
    clippy::float_arithmetic,
    reason = "the half-step centre of two Q16.16 endpoints fits exactly in f64"
)]
fn lower_fixed_range(prop: &PropKind, lo: Fixed, hi: Fixed) -> Option<AssertionKind> {
    match prop {
        PropKind::HealthFraction => {
            let (lo, hi) = (fixed_to_f64(lo), fixed_to_f64(hi));
            Some(AssertionKind::HealthFractionNear {
                expected: (lo + hi) / 2.0,
                tol: (hi - lo) / 2.0,
            })
        }
        PropKind::Armor => Some(AssertionKind::ArmorRange {
            min: fixed_to_f64(lo),
            max: fixed_to_f64(hi),
        }),
        PropKind::MoveSpeed => Some(AssertionKind::MoveSpeedRange {
            min: fixed_to_f64(lo),
            max: fixed_to_f64(hi),
        }),
        _ => None,
    }
}

fn lower_bool_eq(prop: &PropKind, expected: bool) -> Option<AssertionKind> {
    match prop {
        PropKind::Alive => Some(AssertionKind::Alive { expected }),
        PropKind::Status(flag) => Some(AssertionKind::StatusFlag {
            flag: *flag,
            expected,
        }),
        PropKind::Effect(key) => Some(AssertionKind::HasEffect {
            effect_key: key.clone(),
            expected,
        }),
        PropKind::ItemHas(key) => Some(AssertionKind::HasItem {
            item_key: key.clone(),
            expected,
        }),
        _ => None,
    }
}

fn lower_u8_eq(prop: &PropKind, expected: u8) -> Option<AssertionKind> {
    match prop {
        PropKind::AbilityLevel(k) => Some(AssertionKind::AbilityLevelEq {
            ability_key: k.clone(),
            expected,
        }),
        PropKind::AbilityCharges(k) => Some(AssertionKind::AbilityChargesEq {
            ability_key: k.clone(),
            expected,
        }),
        PropKind::ItemCharges(k) => Some(AssertionKind::ItemChargesEq {
            item_key: k.clone(),
            expected,
        }),
        _ => None,
    }
}

fn lower_dur_eq(prop: &PropKind, expected: Duration) -> Option<AssertionKind> {
    match prop {
        PropKind::AbilityCooldown(k) => Some(AssertionKind::AbilityCooldownEq {
            ability_key: k.clone(),
            expected: expected.as_secs_f64(),
        }),
        PropKind::ItemCooldown(k) => Some(AssertionKind::ItemCooldownEq {
            item_key: k.clone(),
            expected: expected.as_secs_f64(),
        }),
        _ => None,
    }
}

/// Upper bound standing in for "no upper bound" in a duration range lowered to Dota.
const DURATION_CEILING: Duration = Duration::from_secs(1_000_000);

#[allow(
    clippy::float_arithmetic,
    reason = "an inclusive duration range lowered to its centre and half width in seconds"
)]
fn lower_dur_range(prop: &PropKind, lo: Duration, hi: Duration) -> Option<AssertionKind> {
    let (lo, hi) = (lo.as_secs_f64(), hi.as_secs_f64());
    let (expected, tol) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
    match prop {
        PropKind::AbilityCooldown(k) => Some(AssertionKind::AbilityCooldownNear {
            ability_key: k.clone(),
            expected,
            tol,
        }),
        PropKind::ItemCooldown(k) => Some(AssertionKind::ItemCooldownNear {
            item_key: k.clone(),
            expected,
            tol,
        }),
        _ => None,
    }
}

fn lower_dur_near(prop: &PropKind, expected: Duration, tol: Duration) -> Option<AssertionKind> {
    match prop {
        PropKind::AbilityCooldown(k) => Some(AssertionKind::AbilityCooldownNear {
            ability_key: k.clone(),
            expected: expected.as_secs_f64(),
            tol: tol.as_secs_f64(),
        }),
        PropKind::ItemCooldown(k) => Some(AssertionKind::ItemCooldownNear {
            item_key: k.clone(),
            expected: expected.as_secs_f64(),
            tol: tol.as_secs_f64(),
        }),
        _ => None,
    }
}

// --- Trait Implementations for Observed<'_, i32> ---

impl AssertEq<i32> for Observed<i32> {
    #[track_caller]
    fn assert_eq(&self, expected: i32) {
        self.assert_value(expected, None, lower_i32_eq);
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: i32) {
        self.record_lowered(None, "assert_ne");
        verdict(self.value != unexpected, || {
            format!(
                "bota_testkit: {} expected != {unexpected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<i32> for Observed<i32> {
    #[track_caller]
    fn assert_lt(&self, bound: i32) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, i32::MIN / 2, bound.saturating_sub(1))),
            "assert_lt",
        );
        verdict(self.value < bound, || {
            format!(
                "bota_testkit: {} expected < {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_le(&self, bound: i32) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, i32::MIN / 2, bound)),
            "assert_le",
        );
        verdict(self.value <= bound, || {
            format!(
                "bota_testkit: {} expected <= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_gt(&self, bound: i32) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, bound.saturating_add(1), i32::MAX / 2)),
            "assert_gt",
        );
        verdict(self.value > bound, || {
            format!(
                "bota_testkit: {} expected > {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ge(&self, bound: i32) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, bound, i32::MAX / 2)),
            "assert_ge",
        );
        verdict(self.value >= bound, || {
            format!(
                "bota_testkit: {} expected >= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_in(&self, range: RangeInclusive<i32>) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, *range.start(), *range.end())),
            "assert_in",
        );
        verdict(range.contains(&self.value), || {
            format!(
                "bota_testkit: {} expected in {}..={}, got {}",
                self.prop_label(),
                range.start(),
                range.end(),
                self.value,
            )
        });
    }
}

impl AssertNum<i32, i32> for Observed<i32> {
    #[track_caller]
    fn assert_near(&self, expected: i32, tol: i32) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_near(&m.prop, expected, tol.abs())),
            "assert_near",
        );
        let diff = (i64::from(self.value) - i64::from(expected)).abs();
        verdict(diff <= i64::from(tol.abs()), || {
            format!(
                "bota_testkit: {} expected {expected} +/- {tol}, got {} (diff={diff})",
                self.prop_label(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, u8> ---

impl AssertEq<u8> for Observed<u8> {
    #[track_caller]
    fn assert_eq(&self, expected: u8) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_u8_eq(&m.prop, expected)),
            "assert_eq",
        );
        verdict(self.value == expected, || {
            format!(
                "bota_testkit: {} expected == {expected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: u8) {
        self.record_lowered(None, "assert_ne");
        verdict(self.value != unexpected, || {
            format!(
                "bota_testkit: {} expected != {unexpected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<u8> for Observed<u8> {
    #[track_caller]
    fn assert_lt(&self, bound: u8) {
        self.record_lowered(None, "assert_lt");
        verdict(self.value < bound, || {
            format!(
                "bota_testkit: {} expected < {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: u8) {
        self.record_lowered(None, "assert_le");
        verdict(self.value <= bound, || {
            format!(
                "bota_testkit: {} expected <= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: u8) {
        self.record_lowered(None, "assert_gt");
        verdict(self.value > bound, || {
            format!(
                "bota_testkit: {} expected > {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: u8) {
        self.record_lowered(None, "assert_ge");
        verdict(self.value >= bound, || {
            format!(
                "bota_testkit: {} expected >= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: RangeInclusive<u8>) {
        self.record_lowered(None, "assert_in");
        verdict(range.contains(&self.value), || {
            format!(
                "bota_testkit: {} expected in {:?}, got {}",
                self.prop_label(),
                range,
                self.value,
            )
        });
    }
}

// --- Observed<'_, bool> ---

impl AssertEq<bool> for Observed<bool> {
    #[track_caller]
    fn assert_eq(&self, expected: bool) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_bool_eq(&m.prop, expected)),
            "assert_eq",
        );
        verdict(self.value == expected, || {
            format!(
                "bota_testkit: {} expected == {expected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: bool) {
        <Self as AssertEq<bool>>::assert_eq(self, !unexpected);
    }
}

impl AssertBool for Observed<bool> {
    #[track_caller]
    fn assert_true(&self) {
        <Self as AssertEq<bool>>::assert_eq(self, true);
    }

    #[track_caller]
    fn assert_false(&self) {
        <Self as AssertEq<bool>>::assert_eq(self, false);
    }
}

// --- Observed<'_, Fixed> ---

impl AssertEq<Fixed> for Observed<Fixed> {
    #[track_caller]
    fn assert_eq(&self, expected: Fixed) {
        self.assert_value(expected, None, lower_fixed_eq);
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: Fixed) {
        self.record_lowered(None, "assert_ne");
        verdict(self.value != unexpected, || {
            format!(
                "bota_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<Fixed> for Observed<Fixed> {
    #[track_caller]
    fn assert_lt(&self, bound: Fixed) {
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_fixed_range(
                    &m.prop,
                    Fixed::MIN,
                    Fixed {
                        raw: bound.raw.saturating_sub(1),
                    },
                )
            }),
            "assert_lt",
        );
        verdict(self.value < bound, || {
            format!(
                "bota_testkit: {} expected < {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: Fixed) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, Fixed::MIN, bound)),
            "assert_le",
        );
        verdict(self.value <= bound, || {
            format!(
                "bota_testkit: {} expected <= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: Fixed) {
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_fixed_range(
                    &m.prop,
                    Fixed {
                        raw: bound.raw.saturating_add(1),
                    },
                    Fixed::MAX,
                )
            }),
            "assert_gt",
        );
        verdict(self.value > bound, || {
            format!(
                "bota_testkit: {} expected > {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: Fixed) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, bound, Fixed::MAX)),
            "assert_ge",
        );
        verdict(self.value >= bound, || {
            format!(
                "bota_testkit: {} expected >= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: RangeInclusive<Fixed>) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, *range.start(), *range.end())),
            "assert_in",
        );
        verdict(range.contains(&self.value), || {
            format!(
                "bota_testkit: {} expected in {:?}, got {:?}",
                self.prop_label(),
                range,
                self.value,
            )
        });
    }
}

impl AssertNum<Fixed, Fixed> for Observed<Fixed> {
    #[track_caller]
    fn assert_near(&self, expected: Fixed, tol: Fixed) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_near(&m.prop, expected, tol)),
            "assert_near",
        );
        let diff = (i64::from(self.value.raw) - i64::from(expected.raw)).abs();
        let bound = i64::from(tol.raw).abs();
        verdict(diff <= bound, || {
            format!(
                "bota_testkit: {} expected {expected:?} +/- {tol:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, Duration> ---

impl AssertEq<Duration> for Observed<Duration> {
    #[track_caller]
    fn assert_eq(&self, expected: Duration) {
        self.assert_value(expected, None, lower_dur_eq);
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: Duration) {
        self.record_lowered(None, "assert_ne");
        verdict(self.value != unexpected, || {
            format!(
                "bota_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<Duration> for Observed<Duration> {
    #[track_caller]
    fn assert_lt(&self, bound: Duration) {
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_dur_range(
                    &m.prop,
                    Duration::ZERO,
                    bound.saturating_sub(Duration::from_nanos(1)),
                )
            }),
            "assert_lt",
        );
        verdict(self.value < bound, || {
            format!(
                "bota_testkit: {} expected < {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: Duration) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, Duration::ZERO, bound)),
            "assert_le",
        );
        verdict(self.value <= bound, || {
            format!(
                "bota_testkit: {} expected <= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: Duration) {
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_dur_range(
                    &m.prop,
                    bound.saturating_add(Duration::from_nanos(1)),
                    DURATION_CEILING,
                )
            }),
            "assert_gt",
        );
        verdict(self.value > bound, || {
            format!(
                "bota_testkit: {} expected > {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: Duration) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, bound, DURATION_CEILING)),
            "assert_ge",
        );
        verdict(self.value >= bound, || {
            format!(
                "bota_testkit: {} expected >= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: RangeInclusive<Duration>) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, *range.start(), *range.end())),
            "assert_in",
        );
        verdict(range.contains(&self.value), || {
            format!(
                "bota_testkit: {} expected in {:?}, got {:?}",
                self.prop_label(),
                range,
                self.value,
            )
        });
    }
}

impl AssertNum<Duration, Duration> for Observed<Duration> {
    #[track_caller]
    fn assert_near(&self, expected: Duration, tol: Duration) {
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_near(&m.prop, expected, tol)),
            "assert_near",
        );
        let diff = self.value.abs_diff(expected);
        verdict(diff <= tol, || {
            format!(
                "bota_testkit: {} expected {expected:?} +/- {tol:?}, got {:?} (diff={diff:?})",
                self.prop_label(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, Vec2> ---

impl AssertEq<Vec2> for Observed<Vec2> {
    #[track_caller]
    fn assert_eq(&self, expected: Vec2) {
        self.record_lowered(
            Some(AssertionKind::PosNear {
                x: f64::from(expected.x.to_f32()),
                y: f64::from(expected.y.to_f32()),
                tol: POSITION_ROUNDING,
            }),
            "assert_eq",
        );
        verdict(self.value == expected, || {
            format!(
                "bota_testkit: {} expected == {expected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: Vec2) {
        self.record_lowered(None, "assert_ne");
        verdict(self.value != unexpected, || {
            format!(
                "bota_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertPos for Observed<Vec2> {
    #[track_caller]
    fn assert_near(&self, target: Vec2, radius: Fixed) {
        self.record_lowered(
            Some(AssertionKind::PosNear {
                x: f64::from(target.x.to_f32()),
                y: f64::from(target.y.to_f32()),
                tol: f64::from(radius.to_f32()),
            }),
            "assert_near",
        );
        verdict(self.value.within(target, radius), || {
            format!(
                "bota_testkit: {} expected within {:?}u of {target:?}, got {:?} (dist={}u)",
                self.prop_label(),
                radius,
                self.value,
                dist_units(self.value, target),
            )
        });
    }
}

// --- Inherent forwarding methods so callers need zero extra trait imports ---

impl<T> Observed<T>
where
    Self: AssertEq<T>,
{
    #[track_caller]
    pub fn assert_eq(&self, expected: T) {
        <Self as AssertEq<T>>::assert_eq(self, expected);
    }

    #[track_caller]
    pub fn assert_ne(&self, unexpected: T) {
        <Self as AssertEq<T>>::assert_ne(self, unexpected);
    }
}

impl<T> Observed<T>
where
    Self: AssertOrd<T>,
{
    #[track_caller]
    pub fn assert_lt(&self, bound: T) {
        <Self as AssertOrd<T>>::assert_lt(self, bound);
    }

    #[track_caller]
    pub fn assert_le(&self, bound: T) {
        <Self as AssertOrd<T>>::assert_le(self, bound);
    }

    #[track_caller]
    pub fn assert_gt(&self, bound: T) {
        <Self as AssertOrd<T>>::assert_gt(self, bound);
    }

    #[track_caller]
    pub fn assert_ge(&self, bound: T) {
        <Self as AssertOrd<T>>::assert_ge(self, bound);
    }

    #[track_caller]
    pub fn assert_in(&self, range: RangeInclusive<T>) {
        <Self as AssertOrd<T>>::assert_in(self, range);
    }
}

impl<T: Copy + PartialEq + fmt::Debug> Observed<T> {
    #[track_caller]
    fn assert_value(
        &self,
        expected: T,
        source: Option<&str>,
        lower: fn(&PropKind, T) -> Option<AssertionKind>,
    ) {
        assert!(
            source.is_none_or(|source| !source.trim().is_empty()),
            "expected a source for the derived value"
        );
        self.record_lowered(
            self.meta.as_ref().and_then(|m| lower(&m.prop, expected)),
            "assert_eq",
        );
        verdict(self.value == expected, || {
            let origin = source.map_or_else(String::new, |s| format!(" from {s}"));
            format!(
                "bota_testkit: {} expected == {expected:?}{origin}, got {:?}",
                self.prop_label(),
                self.value
            )
        });
    }
}

impl<T> Observed<T>
where
    Self: AssertNum<T, T>,
{
    #[track_caller]
    pub fn assert_near(&self, expected: T, tolerance: T) {
        <Self as AssertNum<T, T>>::assert_near(self, expected, tolerance);
    }
}

impl Observed<i32> {
    /// Whole points after an exact integer scaling step, truncated toward zero.
    #[track_caller]
    pub fn assert_whole_points(&self, numerator: i32, denominator: i32, source: &str) {
        let expected = numerator
            .checked_div(denominator)
            .unwrap_or_else(|| panic!("{source}: invalid point ratio {numerator}/{denominator}"));
        self.assert_value(expected, Some(source), lower_i32_eq);
    }
}

impl Observed<Fixed> {
    /// A source ratio quantized once to Q16.16, truncated toward zero.
    #[track_caller]
    pub fn assert_ratio(&self, numerator: i32, denominator: i32, source: &str) {
        let expected = Fixed::try_from_ratio(numerator, denominator)
            .unwrap_or_else(|error| panic!("{source}: {numerator}/{denominator}: {error}"));
        self.assert_value(expected, Some(source), lower_fixed_eq);
    }
}

impl Observed<Duration> {
    /// A deadline rounded half up to the match's tick grid, then to the nearest nanosecond.
    #[track_caller]
    pub fn assert_tick_deadline(&self, span: Duration, rate: u16, source: &str) {
        assert_ne!(rate, 0, "{source}: zero tick rate");
        let ticks = (span.as_nanos() * u128::from(rate) + 500_000_000) / 1_000_000_000;
        let ticks = u32::try_from(ticks)
            .unwrap_or_else(|_| panic!("{source}: deadline overflows the tick counter"));
        self.assert_value(
            crate::ticks_to_duration(ticks, rate),
            Some(source),
            lower_dur_eq,
        );
    }
}

impl Observed<bool> {
    #[track_caller]
    pub fn assert_true(&self) {
        <Self as AssertBool>::assert_true(self);
    }

    #[track_caller]
    pub fn assert_false(&self) {
        <Self as AssertBool>::assert_false(self);
    }
}

impl Observed<Vec2> {
    #[track_caller]
    pub fn assert_outside(&self, center: Vec2, radius: Fixed) {
        self.record_lowered(
            Some(AssertionKind::PositionOutside {
                x: fixed_to_f64(center.x),
                y: fixed_to_f64(center.y),
                radius: fixed_to_f64(radius),
            }),
            "assert_outside",
        );
        assert!(
            !self.value.within(center, radius),
            "expected {:?} to lie outside {radius:?} of {center:?}",
            self.value
        );
    }

    #[track_caller]
    pub fn assert_near(&self, target: Vec2, radius: Fixed) {
        <Self as AssertPos>::assert_near(self, target, radius);
    }
}

// --- Structured Actor / Ability / Item / Damage Observers ---

/// Observed properties of a single hero or unit returned by [`TestServer::observe`].
pub struct ObservedActor<'a> {
    server: &'a TestServer,
    actor: ActorRef,
    rec_actor: ActorRecId,
    tick: u32,
    rec: Option<OwnedRecCtx>,

    pub alive: Observed<bool>,
    pub hp: Observed<i32>,
    pub max_hp: Observed<i32>,
    /// `hp / max_hp` as the client sees it (zero for a unit without health).
    pub health_fraction: Observed<Fixed>,
    pub mana: Observed<i32>,
    pub max_mana: Observed<i32>,
    pub armor: Observed<Fixed>,
    pub move_speed: Observed<Fixed>,
    pub pos: Observed<Vec2>,
    pub attack_damage: Observed<i32>,

    pub stunned: Observed<bool>,
    pub silenced: Observed<bool>,
    pub rooted: Observed<bool>,
    pub muted: Observed<bool>,
    pub hexed: Observed<bool>,
    pub disarmed: Observed<bool>,
    pub ethereal: Observed<bool>,
    pub debuff_immune: Observed<bool>,
    pub invulnerable: Observed<bool>,
    pub invisible: Observed<bool>,
    pub broken: Observed<bool>,
    pub taunted: Observed<bool>,
    pub phased: Observed<bool>,
}

impl<'a> ObservedActor<'a> {
    pub(crate) fn capture(server: &'a TestServer, actor: ActorRef) -> Self {
        let tick = server.current_tick();
        let owned = server.vscript_owned_rec(actor);
        let (rec_ctx, rec_actor) = match owned {
            Some((recorder, suppress, id)) => (Some(OwnedRecCtx { recorder, suppress }), id),
            None => (None, ActorRecId::Seat(actor.controller().index() as u8)),
        };

        // Capture a checkpoint label for HP delta `(hp_before - hp_after)` when recording.
        let hp_cp = rec_ctx.as_ref().and_then(|ctx| {
            if ctx.active()
                && let Ok(mut rec) = ctx.recorder.try_borrow_mut()
            {
                rec.snapshot_checkpoint_label(tick)
            } else {
                None
            }
        });

        let (alive, hp, max_hp, mana, max_mana, armor, move_speed, pos, attack_damage, status_bits) = {
            let _guard = server.suppress_vscript_recording();
            match server.try_actor_view(actor) {
                Some(u) => (
                    true,
                    u.hp,
                    u.max_hp,
                    u.mana,
                    u.max_mana,
                    u.armor,
                    u.move_speed,
                    u.pos,
                    u.attack_damage,
                    u.as_view().statuses.bits,
                ),
                None => (
                    false,
                    0,
                    0,
                    0,
                    0,
                    Fixed::ZERO,
                    Fixed::ZERO,
                    Vec2::ZERO,
                    0,
                    0,
                ),
            }
        };

        let mk = |prop: PropKind| -> Option<ObservedMeta> {
            Some(ObservedMeta {
                actor: rec_actor,
                prop,
                tick,
                rec: rec_ctx.clone(),
                dota_bug: None,
            })
        };
        let mk_status = |flag: StatusFlagKind, bit: u32| -> Observed<bool> {
            Observed::new(
                alive && (status_bits & bit != 0),
                mk(PropKind::Status(flag)),
            )
        };

        Self {
            server,
            actor,
            rec_actor,
            tick,
            rec: rec_ctx.clone(),
            alive: Observed::new(alive, mk(PropKind::Alive)),
            hp: Observed::new(
                hp,
                mk(PropKind::Hp {
                    checkpoint_label: hp_cp,
                }),
            ),
            max_hp: Observed::new(max_hp, mk(PropKind::MaxHp)),
            health_fraction: Observed::new(
                if max_hp > 0 {
                    Fixed::from_ratio(hp, max_hp)
                } else {
                    Fixed::ZERO
                },
                mk(PropKind::HealthFraction),
            ),
            mana: Observed::new(mana, mk(PropKind::Mana)),
            max_mana: Observed::new(max_mana, mk(PropKind::MaxMana)),
            armor: Observed::new(armor, mk(PropKind::Armor)),
            move_speed: Observed::new(move_speed, mk(PropKind::MoveSpeed)),
            pos: Observed::new(pos, mk(PropKind::Pos)),
            attack_damage: Observed::new(attack_damage, mk(PropKind::AttackDamage)),
            stunned: mk_status(StatusFlagKind::Stunned, StatusFlags::STUNNED),
            silenced: mk_status(StatusFlagKind::Silenced, StatusFlags::SILENCED),
            rooted: mk_status(StatusFlagKind::Rooted, StatusFlags::ROOTED),
            muted: mk_status(StatusFlagKind::Muted, StatusFlags::MUTED),
            hexed: mk_status(StatusFlagKind::Hexed, StatusFlags::HEXED),
            disarmed: mk_status(StatusFlagKind::Disarmed, StatusFlags::DISARMED),
            ethereal: mk_status(StatusFlagKind::Ethereal, StatusFlags::ETHEREAL),
            debuff_immune: mk_status(
                StatusFlagKind::DebuffImmune,
                StatusFlags::DEBUFF_IMMUNE | StatusFlags::MAGIC_IMMUNE,
            ),
            invulnerable: mk_status(StatusFlagKind::Invulnerable, StatusFlags::INVULNERABLE),
            invisible: mk_status(StatusFlagKind::Invisible, StatusFlags::INVISIBLE),
            broken: mk_status(StatusFlagKind::Broken, StatusFlags::BROKEN),
            taunted: mk_status(StatusFlagKind::Taunted, StatusFlags::TAUNTED),
            phased: mk_status(StatusFlagKind::Phased, StatusFlags::PHASED),
        }
    }

    fn meta(&self, prop: PropKind) -> Option<ObservedMeta> {
        Some(ObservedMeta {
            actor: self.rec_actor,
            prop,
            tick: self.tick,
            rec: self.rec.clone(),
            dota_bug: None,
        })
    }

    /// Observes any [`StatusFlags`] bit mask on this actor.
    #[must_use]
    pub fn status(&self, flag_bit: u32) -> Observed<bool> {
        let _guard = self.server.suppress_vscript_recording();
        let present = self
            .server
            .try_actor_view(self.actor)
            .is_some_and(|u| u.as_view().statuses.bits & flag_bit != 0);
        let prop =
            status_flag_from_bit(flag_bit).map_or(PropKind::RawStatus(flag_bit), PropKind::Status);
        Observed::new(present, self.meta(prop))
    }

    /// Observes whether an effect ([`EffectId`]) is currently active on this actor.
    #[must_use]
    pub fn has_effect(&self, effect: EffectId) -> Observed<bool> {
        let _guard = self.server.suppress_vscript_recording();
        let present = self
            .server
            .try_actor_view(self.actor)
            .is_some_and(|u| u.has_effect(effect));
        let prop = effect_key(effect).map_or(PropKind::Plain("effect"), |k| {
            PropKind::Effect(k.to_string())
        });
        Observed::new(present, self.meta(prop))
    }

    /// Observes an ability's level, remaining cooldown, and charges on this actor.
    #[must_use]
    pub fn ability(&self, ability: AbilityId) -> ObservedAbility {
        let _guard = self.server.suppress_vscript_recording();
        let key = ability_key(ability)
            .unwrap_or("unknown_ability")
            .to_string();
        let (level, cooldown, charges) =
            self.server
                .try_actor_view(self.actor)
                .map_or((0, Duration::ZERO, 0), |u| {
                    if u.try_ability(ability).is_some() {
                        (
                            u.ability_level(ability).unwrap_or(0),
                            u.ability_cooldown_remaining(ability),
                            u.ability_charges(ability),
                        )
                    } else {
                        (0, Duration::ZERO, 0)
                    }
                });
        ObservedAbility {
            level: Observed::new(level, self.meta(PropKind::AbilityLevel(key.clone()))),
            cooldown: Observed::new(cooldown, self.meta(PropKind::AbilityCooldown(key.clone()))),
            charges: Observed::new(charges, self.meta(PropKind::AbilityCharges(key))),
        }
    }

    /// Observes an item's presence, remaining cooldown, and charges on this actor.
    #[must_use]
    pub fn item(&self, item: impl IntoItem) -> ObservedItem {
        let _guard = self.server.suppress_vscript_recording();
        let id = item.resolve_item();
        let key = item_key(id).unwrap_or("unknown_item").to_string();
        let (has, cooldown, charges) =
            self.server
                .try_actor_view(self.actor)
                .map_or((false, Duration::ZERO, 0), |u| {
                    let present = u.has_item(id);
                    if present {
                        (true, u.item_cooldown(id), u.item_charges(id))
                    } else {
                        (false, Duration::ZERO, 0)
                    }
                });
        ObservedItem {
            has: Observed::new(has, self.meta(PropKind::ItemHas(key.clone()))),
            cooldown: Observed::new(cooldown, self.meta(PropKind::ItemCooldown(key.clone()))),
            charges: Observed::new(charges, self.meta(PropKind::ItemCharges(key))),
        }
    }
}

/// Observed ability state returned by [`ObservedActor::ability`].
pub struct ObservedAbility {
    pub level: Observed<u8>,
    pub cooldown: Observed<Duration>,
    pub charges: Observed<u8>,
}

/// Observed item state returned by [`ObservedActor::item`].
pub struct ObservedItem {
    pub has: Observed<bool>,
    pub cooldown: Observed<Duration>,
    pub charges: Observed<u8>,
}

/// Builder/observer for cumulative damage taken by an actor, returned by
/// [`TestServer::observe_damage`] and [`TestServer::observe_damage_since`].
pub struct ObservedDamage<'a> {
    server: &'a TestServer,
    victim: ActorRef,
    mark: Option<Checkpoint>,
    kind_filter: Option<DamageKind>,
    inflictor_filter: Option<Inflictor>,
    attack_only: bool,
    dota_bug: Option<DotaBugRef>,
}

impl<'a> ObservedDamage<'a> {
    pub(crate) fn new(
        server: &'a TestServer,
        victim: impl IntoActor,
        mark: Option<Checkpoint>,
    ) -> Self {
        Self {
            server,
            victim: victim.into_actor(),
            mark,
            kind_filter: None,
            inflictor_filter: None,
            attack_only: false,
            dota_bug: None,
        }
    }

    #[must_use]
    pub fn kind(mut self, kind: DamageKind) -> Self {
        self.kind_filter = Some(kind);
        self
    }

    #[must_use]
    pub fn by(mut self, inf: impl IntoInflictor) -> Self {
        self.inflictor_filter = Some(inf.resolve_inflictor());
        self.attack_only = false;
        self
    }

    #[must_use]
    pub fn by_ability(mut self, ab: AbilityId) -> Self {
        self.inflictor_filter = Some(Inflictor::Ability(ab));
        self.attack_only = false;
        self
    }

    #[must_use]
    pub fn by_item(mut self, item: impl IntoItem) -> Self {
        self.inflictor_filter = Some(Inflictor::Item(item.resolve_item()));
        self.attack_only = false;
        self
    }

    #[must_use]
    pub fn by_attack(mut self) -> Self {
        self.inflictor_filter = None;
        self.attack_only = true;
        self
    }

    #[must_use]
    pub fn expect_dota_bug(mut self, id: impl Into<String>, reason: impl Into<String>) -> Self {
        self.dota_bug = Some(DotaBugRef::new(id, reason));
        self
    }

    /// Evaluates total matching damage taken and returns an [`Observed<i32>`].
    #[must_use]
    pub fn total(&self) -> Observed<i32> {
        let tick = self.server.current_tick();
        let owned = self.server.vscript_owned_rec(self.victim);
        let (rec_ctx, rec_actor) = match owned {
            Some((recorder, suppress, id)) => (Some(OwnedRecCtx { recorder, suppress }), id),
            None => (
                None,
                ActorRecId::Seat(self.victim.controller().index() as u8),
            ),
        };
        let window = self.mark.and_then(|m| {
            rec_ctx.as_ref().and_then(|ctx| {
                ctx.recorder
                    .try_borrow()
                    .ok()
                    .and_then(|r| r.damage_window_for(m.tick))
            })
        });
        let inflictor_key = if self.attack_only {
            Some("__attack__".to_string())
        } else {
            self.inflictor_filter.and_then(|inf| match inf {
                Inflictor::Ability(id) => ability_key(id).map(str::to_string),
                Inflictor::Item(id) => item_key(id).map(str::to_string),
                Inflictor::MapRule(_) => None,
            })
        };

        let amount = {
            let _guard = self.server.suppress_vscript_recording();
            let viewer = self.victim.controller();
            let log = self.server.events_for(viewer);
            let mut q = match self.mark {
                Some(m) => log.since(m).damaged(self.victim),
                None => log.damaged(self.victim),
            };
            if let Some(dk) = self.kind_filter {
                q = q.kind(dk);
            }
            if let Some(inf) = self.inflictor_filter {
                q = q.by(inf);
            } else if self.attack_only {
                q = q.by_attack();
            }
            q.total()
        };

        // Damage from a map rule has no ability or item key Dota could filter by.
        let prop = if matches!(self.inflictor_filter, Some(Inflictor::MapRule(_))) {
            PropKind::Plain("damage_by_map_rule")
        } else {
            PropKind::DamageTaken {
                window,
                damage_kind: self.kind_filter.map(damage_kind_to_ir),
                inflictor: inflictor_key,
            }
        };
        Observed::new(
            amount,
            Some(ObservedMeta {
                actor: rec_actor,
                prop,
                tick,
                rec: rec_ctx,
                dota_bug: self.dota_bug.clone(),
            }),
        )
    }

    #[track_caller]
    pub fn assert_eq(&self, expected: i32) {
        self.total().assert_eq(expected);
    }

    #[track_caller]
    pub fn assert_in(&self, range: RangeInclusive<i32>) {
        self.total().assert_in(range);
    }

    #[track_caller]
    pub fn assert_gt(&self, bound: i32) {
        self.total().assert_gt(bound);
    }

    #[track_caller]
    pub fn assert_ge(&self, bound: i32) {
        self.total().assert_ge(bound);
    }

    #[track_caller]
    pub fn assert_lt(&self, bound: i32) {
        self.total().assert_lt(bound);
    }

    #[track_caller]
    pub fn assert_le(&self, bound: i32) {
        self.total().assert_le(bound);
    }

    #[track_caller]
    pub fn assert_near(&self, expected: i32, tol: i32) {
        self.total().assert_near(expected, tol);
    }
}

#[cfg(test)]
mod fixed_ord_recording_tests {
    use std::path::PathBuf;

    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, RulePreset, fixed};

    use crate::vscript::ir::{AssertionKind, StepIr};
    use crate::vscript::recorder::ScenarioRecorder;
    use crate::vscript::{VscriptOptions, compile_to_vscript};
    use crate::{ARENA_WEST, ScenarioBuilder, Seat};

    fn recorded_sven() -> (crate::TestServer, crate::SeatHandle) {
        let seat_spec = Seat::rad(HeroId::SVEN).at(ARENA_WEST).level(10).passive();
        let (mut s, [sven]) = ScenarioBuilder::new()
            .no_creeps()
            .all_vision(true)
            .seats([seat_spec.clone()])
            .build();
        let seats_slice = [seat_spec];
        let mut rec = ScenarioRecorder::new(
            PathBuf::new(),
            s.tick_rate(),
            1,
            DOTA_ID,
            RulePreset::default(),
            false,
            false,
            false,
            Some(true),
            true,
            None,
            None,
            false,
            false,
            false,
            &seats_slice,
        );
        let views = vec![s.own_hero_view(0)];
        rec.finalize_setup(
            s.current_tick(),
            &seats_slice,
            &views,
            &[false],
            &[false],
            &[0],
            false,
            false,
        );
        s.attach_vscript_recorder(rec);
        (s, sven)
    }

    fn recorded_ir(mut s: crate::TestServer) -> crate::vscript::ScenarioIr {
        let rec_rc = s.recorder.take().expect("attached recorder");
        rec_rc.borrow().scenario_clone()
    }

    #[test]
    fn raw_observations_are_reported_alongside_real_checks() {
        let (s, sven) = recorded_sven();
        s.observe(sven).alive.assert_true();
        assert!(s.observe(sven).max_hp.value() > 0);
        assert!(s.observe(sven).mana.into_inner() > 0);
        let ir = recorded_ir(s);
        assert_eq!(ir.assertion_count(), 1);
        assert_eq!(ir.raw_reads.len(), 2, "{:?}", ir.raw_reads);
    }

    #[test]
    fn an_assertion_without_a_dota_check_marks_the_export_unsupported() {
        let (s, sven) = recorded_sven();
        s.observe(sven)
            .ability(bota_proto::AbilityId::STORM_BOLT)
            .level
            .assert_ge(0);
        let ir = recorded_ir(s);
        let reason = format!("{:?}", ir.unsupported.expect("loud, not silent"));
        assert!(
            reason.contains("ability_level.sven_storm_bolt.assert_ge"),
            "{reason}"
        );
    }

    #[test]
    fn assert_ne_marks_the_export_unsupported() {
        let (s, sven) = recorded_sven();
        s.observe(sven).hp.assert_ne(1);
        let ir = recorded_ir(s);
        let reason = format!("{:?}", ir.unsupported.expect("loud, not silent"));
        assert!(reason.contains("hp.assert_ne"), "{reason}");
    }

    #[test]
    fn a_cooldown_bound_lowers_to_a_dota_cooldown_range() {
        let (s, sven) = recorded_sven();
        s.observe(sven)
            .ability(bota_proto::AbilityId::STORM_BOLT)
            .cooldown
            .assert_le(std::time::Duration::from_secs(1));
        let ir = recorded_ir(s);
        assert!(ir.unsupported.is_none(), "{:?}", ir.unsupported);
        let kinds: Vec<_> = ir
            .steps
            .iter()
            .filter_map(|step| match step {
                StepIr::Checkpoint(cp) => Some(cp.assertions.iter().map(|a| a.kind.clone())),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(
            kinds,
            vec![AssertionKind::AbilityCooldownNear {
                ability_key: "sven_storm_bolt".into(),
                expected: 0.5,
                tol: 0.5,
            }]
        );
    }

    #[test]
    fn assert_ord_fixed_records_move_speed_and_armor_ranges_into_vscript() {
        let seat_spec = Seat::rad(HeroId::SVEN).at(ARENA_WEST).level(10).passive();
        let (mut s, [sven]) = ScenarioBuilder::new()
            .no_creeps()
            .all_vision(true)
            .seats([seat_spec.clone()])
            .build();
        let seats_slice = [seat_spec];
        let mut rec = ScenarioRecorder::new(
            PathBuf::new(),
            s.tick_rate(),
            1,
            DOTA_ID,
            RulePreset::default(),
            false,
            false,
            false,
            Some(true),
            true,
            None,
            None,
            false,
            false,
            false,
            &seats_slice,
        );
        let views = vec![s.own_hero_view(0)];
        rec.finalize_setup(
            s.current_tick(),
            &seats_slice,
            &views,
            &[false],
            &[false],
            &[0],
            false,
            false,
        );
        s.attach_vscript_recorder(rec);

        s.observe(sven).move_speed.assert_lt(fixed!(400));
        s.observe(sven).move_speed.assert_le(fixed!(350));
        s.observe(sven).move_speed.assert_gt(fixed!(200));
        s.observe(sven).move_speed.assert_ge(fixed!(250));
        s.observe(sven)
            .move_speed
            .assert_in(fixed!(250)..=fixed!(400));

        s.observe(sven).armor.assert_lt(fixed!(50));
        s.observe(sven).armor.assert_le(fixed!(40));
        s.observe(sven).armor.assert_gt(fixed!(0));
        s.observe(sven).armor.assert_ge(fixed!(1));
        s.observe(sven).armor.assert_in(fixed!(1)..=fixed!(40));

        let rec_rc = s.recorder.take().expect("attached recorder");
        let ir = rec_rc.borrow().scenario_clone();
        assert_eq!(
            ir.assertion_count(),
            10,
            "all 10 AssertOrd<Fixed> calls must record into ScenarioIr"
        );
        let mut ms_ranges = 0usize;
        let mut armor_ranges = 0usize;
        for step in &ir.steps {
            if let StepIr::Checkpoint(cp) = step {
                for a in &cp.assertions {
                    match a.kind {
                        AssertionKind::MoveSpeedRange { .. } => ms_ranges += 1,
                        AssertionKind::ArmorRange { .. } => armor_ranges += 1,
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(ms_ranges, 5);
        assert_eq!(armor_ranges, 5);

        let lua = compile_to_vscript(&ir, &VscriptOptions::default()).expect("compile lua");
        assert_eq!(
            lua.matches("        assert_range(").count(),
            10,
            "compiled Lua must emit all 10 Fixed range assertions"
        );
        assert!(lua.contains(r#""move_speed""#));
        assert!(lua.contains(r#""armor""#));
    }
}
