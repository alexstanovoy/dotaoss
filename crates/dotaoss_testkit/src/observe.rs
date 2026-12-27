//! Unified non-macro observation and assertion API for `dotaoss_testkit`.
//!
//! All assertions run with **exact determinism** inside `DotaOSS`, while transparently recording
//! typed [`AssertionIr`] entries (and optional [`DotaBugRef`] annotations) when
//! `DOTAOSS_EXPORT_VSCRIPT=<dir>` is enabled. Dota-specific physical noise tolerances are applied
//! solely by the VScript compiler in emitted `.lua`, never inside deterministic `DotaOSS` checks.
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
use core::ops::Sub;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId, AbilityView, DamageKind, EffectId, Fixed, Inflictor, StatusFlags, TickRate, Ticks,
    Vec2,
};

use crate::Interval;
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
    Xp {
        checkpoint_label: Option<String>,
    },
    XpDelta {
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
    AbilityOn(String),
    ItemHas(String),
    ItemCooldown(String),
    ItemCharges(String),
    CooldownReadyElapsed(String),
    VisibleTo(String),
    RuneExists,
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
            Self::Xp { .. } => "xp".into(),
            Self::XpDelta { .. } => "xp_delta".into(),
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
            Self::AbilityOn(k) => format!("ability_on.{k}"),
            Self::ItemHas(k) => format!("has_item.{k}"),
            Self::ItemCooldown(k) => format!("item_cd.{k}"),
            Self::ItemCharges(k) => format!("item_charges.{k}"),
            Self::CooldownReadyElapsed(k) => format!("cooldown_ready_at.{k}"),
            Self::VisibleTo(v) => format!("visible_to.{v}"),
            Self::RuneExists => "rune_exists".into(),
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
/// (`assert_eq`, `assert_in`, `assert_true`, `assert_false`, `Sub` deltas) and
/// automatic VScript assertion lowering when `DOTAOSS_EXPORT_VSCRIPT` is set.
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
    /// - In `DotaOSS` (`cargo test`), the assertion runs normally and MUST PASS.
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
    fn record_lowered(
        &self,
        lowered: Option<AssertionKind>,
        op: &str,
        passed: bool,
        actual: String,
    ) {
        self.record_check(lowered, op, None, passed, actual);
    }

    fn record_interval(
        &self,
        lowered: Option<AssertionKind>,
        derivation: &str,
        passed: bool,
        actual: String,
    ) {
        self.record_check(lowered, "assert_in", Some(derivation), passed, actual);
    }

    fn record_check(
        &self,
        lowered: Option<AssertionKind>,
        op: &str,
        derivation: Option<&str>,
        passed: bool,
        actual: String,
    ) {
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
                rec.record_explicit_assertion(
                    meta.tick,
                    meta.actor,
                    meta.prop.label(),
                    kind,
                    meta.dota_bug.clone(),
                    derivation,
                    passed,
                    actual,
                );
            }
            None => rec.mark_unsupported(UnsupportedReason::Other(format!(
                "`{}.{op}` has no Dota check",
                meta.prop.label()
            ))),
        }
    }
}

trait TraceValue {
    fn trace_value(&self) -> String;
}

impl TraceValue for i32 {
    fn trace_value(&self) -> String {
        self.to_string()
    }
}

impl TraceValue for u8 {
    fn trace_value(&self) -> String {
        self.to_string()
    }
}

impl TraceValue for bool {
    fn trace_value(&self) -> String {
        self.to_string()
    }
}

impl TraceValue for Fixed {
    fn trace_value(&self) -> String {
        self.shortest_decimal().to_string()
    }
}

impl TraceValue for Duration {
    fn trace_value(&self) -> String {
        format!("{:.4}", self.as_secs_f64())
    }
}

impl TraceValue for Vec2 {
    fn trace_value(&self) -> String {
        format!("({:.2}, {:.2})", fixed_to_f64(self.x), fixed_to_f64(self.y))
    }
}

thread_local! {
    static SOFT_FAILURES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// `DOTAOSS_EXPORT_VSCRIPT_SOFT=1` keeps a test running past a failed assertion, so that a red
/// test's export carries every later step and assertion for the live-Dota oracle; the test
/// still fails, when its [`TestServer`] drops, naming the first failed assertion.
fn soft_assertions() -> bool {
    static SOFT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SOFT.get_or_init(|| {
        std::env::var_os("DOTAOSS_EXPORT_VSCRIPT_SOFT").is_some_and(|v| !v.is_empty() && v != "0")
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
        eprintln!("dotaoss_testkit: SOFT FAIL at {at}: {message}");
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
                    tick: t2,
                    rec: r2,
                    dota_bug: b2,
                }),
            ) if a1 == a2 => {
                if t1 <= t2 {
                    Some(ObservedMeta {
                        actor: a1,
                        prop: PropKind::HpDelta {
                            from_checkpoint: cp1,
                            negated: true,
                        },
                        tick: t2,
                        rec: r2.or(r1),
                        dota_bug: b1.or(b2),
                    })
                } else {
                    Some(ObservedMeta {
                        actor: a1,
                        prop: PropKind::HpDelta {
                            from_checkpoint: cp2,
                            negated: false,
                        },
                        tick: t1,
                        rec: r1.or(r2),
                        dota_bug: b1.or(b2),
                    })
                }
            }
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
            (
                Some(ObservedMeta {
                    actor: a1,
                    prop:
                        PropKind::Xp {
                            checkpoint_label: Some(cp1),
                        },
                    tick: t1,
                    rec: r1,
                    dota_bug: b1,
                }),
                Some(ObservedMeta {
                    actor: a2,
                    prop: PropKind::Xp { .. },
                    tick: t2,
                    rec: r2,
                    dota_bug: b2,
                }),
            ) if a1 == a2 && t1 <= t2 => Some(ObservedMeta {
                actor: a1,
                prop: PropKind::XpDelta {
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
                    prop: PropKind::Xp { .. },
                    tick: t1,
                    rec: r1,
                    dota_bug: b1,
                }),
                Some(ObservedMeta {
                    actor: a2,
                    prop:
                        PropKind::Xp {
                            checkpoint_label: Some(cp2),
                        },
                    tick: t2,
                    rec: r2,
                    dota_bug: b2,
                }),
            ) if a1 == a2 && t1 > t2 => Some(ObservedMeta {
                actor: a1,
                prop: PropKind::XpDelta {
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
    fn assert_in(&self, range: Interval<Rhs>);
}

/// Boolean truth assertions on an [`Observed<bool>`].
pub trait AssertBool {
    #[track_caller]
    fn assert_true(&self);
    #[track_caller]
    fn assert_false(&self);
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
        PropKind::Xp { .. } => Some(AssertionKind::XpEq { expected }),
        PropKind::XpDelta {
            from_checkpoint,
            negated,
        } => Some(AssertionKind::XpDeltaEq {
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
    lower_i32_range_exact(prop, lo, hi, None)
}

fn lower_i32_range_exact(
    prop: &PropKind,
    lo: i32,
    hi: i32,
    dotaoss_exact: Option<i32>,
) -> Option<AssertionKind> {
    match prop {
        PropKind::MaxHp => Some(AssertionKind::MaxHpRange { min: lo, max: hi }),
        PropKind::MaxMana => Some(AssertionKind::MaxManaRange { min: lo, max: hi }),
        PropKind::Hp { .. } => match dotaoss_exact {
            Some(exact) => Some(AssertionKind::HpBeatRange {
                exact,
                min: lo,
                max: hi,
            }),
            None => Some(AssertionKind::HpRange { min: lo, max: hi }),
        },
        PropKind::HpDelta {
            from_checkpoint,
            negated,
        } => {
            let (min, max) = if *negated { (-hi, -lo) } else { (lo, hi) };
            match dotaoss_exact {
                Some(v) => Some(AssertionKind::HpDeltaBeatRange {
                    from_checkpoint: from_checkpoint.clone(),
                    exact: if *negated { -v } else { v },
                    min,
                    max,
                }),
                None => Some(AssertionKind::HpDeltaRange {
                    from_checkpoint: from_checkpoint.clone(),
                    min,
                    max,
                }),
            }
        }
        PropKind::Xp { .. } => Some(AssertionKind::XpRange { min: lo, max: hi }),
        PropKind::XpDelta {
            from_checkpoint,
            negated,
        } => {
            let (min, max) = if *negated { (-hi, -lo) } else { (lo, hi) };
            Some(AssertionKind::XpDeltaRange {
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
        } => match dotaoss_exact {
            Some(exact) => Some(AssertionKind::DamageTakenBeatRange {
                window: window.clone(),
                damage_kind: *damage_kind,
                inflictor: inflictor.clone(),
                exact,
                min: lo,
                max: hi,
            }),
            None => Some(AssertionKind::DamageTakenRange {
                window: window.clone(),
                damage_kind: *damage_kind,
                inflictor: inflictor.clone(),
                min: lo,
                max: hi,
            }),
        },
        _ => None,
    }
}

#[allow(
    clippy::float_arithmetic,
    reason = "exact Q16.16 Fixed -> f64 conversion for VScript IR assertions"
)]
pub(crate) fn fixed_to_f64(value: Fixed) -> f64 {
    f64::from(value.raw) / f64::from(1u32 << Fixed::FRAC_BITS)
}

fn lower_fixed_eq(prop: &PropKind, expected: Fixed) -> Option<AssertionKind> {
    match prop {
        PropKind::HealthFraction => Some(AssertionKind::HealthFractionEq { expected }),
        PropKind::Armor => Some(AssertionKind::ArmorEq { expected }),
        PropKind::MoveSpeed => Some(AssertionKind::MoveSpeedEq { expected }),
        _ => None,
    }
}

fn lower_fixed_range(prop: &PropKind, lo: Fixed, hi: Fixed) -> Option<AssertionKind> {
    match prop {
        PropKind::HealthFraction => Some(AssertionKind::HealthFractionRange { min: lo, max: hi }),
        PropKind::Armor => Some(AssertionKind::ArmorRange { min: lo, max: hi }),
        PropKind::MoveSpeed => Some(AssertionKind::MoveSpeedRange { min: lo, max: hi }),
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
        PropKind::AbilityOn(key) => Some(AssertionKind::AbilityOn {
            ability_key: key.clone(),
            expected,
        }),
        PropKind::RuneExists => Some(AssertionKind::RuneExists { expected }),
        PropKind::VisibleTo(viewer) => Some(AssertionKind::VisibleTo {
            viewer: viewer.clone(),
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
    lower_dur_eq_mode(prop, expected, false)
}

fn lower_dur_eq_mode(
    prop: &PropKind,
    expected: Duration,
    clock_10hz: bool,
) -> Option<AssertionKind> {
    match prop {
        PropKind::AbilityCooldown(k) if clock_10hz => Some(AssertionKind::AbilityCooldownEq10Hz {
            ability_key: k.clone(),
            expected,
        }),
        PropKind::AbilityCooldown(k) => Some(AssertionKind::AbilityCooldownEq {
            ability_key: k.clone(),
            expected,
        }),
        PropKind::ItemCooldown(k) if clock_10hz => Some(AssertionKind::ItemCooldownEq10Hz {
            item_key: k.clone(),
            expected,
        }),
        PropKind::ItemCooldown(k) => Some(AssertionKind::ItemCooldownEq {
            item_key: k.clone(),
            expected,
        }),
        PropKind::CooldownReadyElapsed(_) => Some(AssertionKind::CooldownReadyElapsedEq {
            expected,
            clock_10hz,
        }),
        _ => None,
    }
}

/// Upper bound standing in for "no upper bound" in a duration range lowered to Dota.
const DURATION_CEILING: Duration = Duration::from_secs(1_000_000);

fn lower_dur_range(prop: &PropKind, min: Duration, max: Duration) -> Option<AssertionKind> {
    lower_dur_range_mode(prop, min, max, false)
}

fn lower_dur_range_mode(
    prop: &PropKind,
    min: Duration,
    max: Duration,
    clock_10hz: bool,
) -> Option<AssertionKind> {
    match prop {
        PropKind::AbilityCooldown(k) if clock_10hz => {
            Some(AssertionKind::AbilityCooldownRange10Hz {
                ability_key: k.clone(),
                min,
                max,
            })
        }
        PropKind::AbilityCooldown(k) => Some(AssertionKind::AbilityCooldownRange {
            ability_key: k.clone(),
            min,
            max,
        }),
        PropKind::ItemCooldown(k) if clock_10hz => Some(AssertionKind::ItemCooldownRange10Hz {
            item_key: k.clone(),
            min,
            max,
        }),
        PropKind::ItemCooldown(k) => Some(AssertionKind::ItemCooldownRange {
            item_key: k.clone(),
            min,
            max,
        }),
        PropKind::CooldownReadyElapsed(_) => Some(AssertionKind::CooldownReadyElapsedRange {
            min,
            max,
            clock_10hz,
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
        let holds = self.value != unexpected;
        self.record_lowered(None, "assert_ne", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected != {unexpected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<i32> for Observed<i32> {
    #[track_caller]
    fn assert_lt(&self, bound: i32) {
        let holds = self.value < bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, i32::MIN / 2, bound.saturating_sub(1))),
            "assert_lt",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected < {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_le(&self, bound: i32) {
        let holds = self.value <= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, i32::MIN / 2, bound)),
            "assert_le",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected <= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_gt(&self, bound: i32) {
        let holds = self.value > bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, bound.saturating_add(1), i32::MAX / 2)),
            "assert_gt",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected > {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ge(&self, bound: i32) {
        let holds = self.value >= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, bound, i32::MAX / 2)),
            "assert_ge",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected >= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_in(&self, range: Interval<i32>) {
        let (lo, hi) = range.endpoints();
        let holds = range.contains(self.value);
        self.record_interval(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range(&m.prop, lo, hi)),
            range.derivation(),
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "{} expected {lo:?}..={hi:?} from {}, got {:?}",
                self.prop_label(),
                range.derivation(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, u8> ---

impl AssertEq<u8> for Observed<u8> {
    #[track_caller]
    fn assert_eq(&self, expected: u8) {
        let holds = self.value == expected;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_u8_eq(&m.prop, expected)),
            "assert_eq",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected == {expected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: u8) {
        let holds = self.value != unexpected;
        self.record_lowered(None, "assert_ne", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected != {unexpected}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<u8> for Observed<u8> {
    #[track_caller]
    fn assert_lt(&self, bound: u8) {
        let holds = self.value < bound;
        self.record_lowered(None, "assert_lt", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected < {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: u8) {
        let holds = self.value <= bound;
        self.record_lowered(None, "assert_le", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected <= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: u8) {
        let holds = self.value > bound;
        self.record_lowered(None, "assert_gt", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected > {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: u8) {
        let holds = self.value >= bound;
        self.record_lowered(None, "assert_ge", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected >= {bound}, got {}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: Interval<u8>) {
        let holds = range.contains(self.value);
        self.record_lowered(None, "assert_in", holds, self.value.trace_value());
        let (lo, hi) = range.endpoints();
        verdict(holds, || {
            format!(
                "{} expected {lo:?}..={hi:?} from {}, got {:?}",
                self.prop_label(),
                range.derivation(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, bool> ---

impl AssertEq<bool> for Observed<bool> {
    #[track_caller]
    fn assert_eq(&self, expected: bool) {
        let holds = self.value == expected;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_bool_eq(&m.prop, expected)),
            "assert_eq",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected == {expected}, got {}",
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
        let holds = self.value != unexpected;
        self.record_lowered(None, "assert_ne", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<Fixed> for Observed<Fixed> {
    #[track_caller]
    fn assert_lt(&self, bound: Fixed) {
        let holds = self.value < bound;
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
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected < {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: Fixed) {
        let holds = self.value <= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, Fixed::MIN, bound)),
            "assert_le",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected <= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: Fixed) {
        let holds = self.value > bound;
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
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected > {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: Fixed) {
        let holds = self.value >= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, bound, Fixed::MAX)),
            "assert_ge",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected >= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: Interval<Fixed>) {
        let (lo, hi) = range.endpoints();
        let holds = range.contains(self.value);
        self.record_interval(
            self.meta
                .as_ref()
                .and_then(|m| lower_fixed_range(&m.prop, lo, hi)),
            range.derivation(),
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "{} expected {lo:?}..={hi:?} from {}, got {:?}",
                self.prop_label(),
                range.derivation(),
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
        let holds = self.value != unexpected;
        self.record_lowered(None, "assert_ne", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
}

impl AssertOrd<Duration> for Observed<Duration> {
    #[track_caller]
    fn assert_lt(&self, bound: Duration) {
        let holds = self.value < bound;
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_dur_range(
                    &m.prop,
                    Duration::ZERO,
                    bound.saturating_sub(Duration::from_nanos(1)),
                )
            }),
            "assert_lt",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected < {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_le(&self, bound: Duration) {
        let holds = self.value <= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, Duration::ZERO, bound)),
            "assert_le",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected <= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_gt(&self, bound: Duration) {
        let holds = self.value > bound;
        self.record_lowered(
            self.meta.as_ref().and_then(|m| {
                lower_dur_range(
                    &m.prop,
                    bound.saturating_add(Duration::from_nanos(1)),
                    DURATION_CEILING,
                )
            }),
            "assert_gt",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected > {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_ge(&self, bound: Duration) {
        let holds = self.value >= bound;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, bound, DURATION_CEILING)),
            "assert_ge",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected >= {bound:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }
    #[track_caller]
    fn assert_in(&self, range: Interval<Duration>) {
        let (lo, hi) = range.endpoints();
        let holds = range.contains(self.value);
        self.record_interval(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range(&m.prop, lo, hi)),
            range.derivation(),
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "{} expected {lo:?}..={hi:?} from {}, got {:?}",
                self.prop_label(),
                range.derivation(),
                self.value,
            )
        });
    }
}

// --- Observed<'_, Vec2> ---

impl AssertEq<Vec2> for Observed<Vec2> {
    #[track_caller]
    fn assert_eq(&self, expected: Vec2) {
        let holds = self.value == expected;
        self.record_lowered(
            Some(AssertionKind::PosEq { expected }),
            "assert_eq",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected == {expected:?}, got {:?}",
                self.prop_label(),
                self.value,
            )
        });
    }

    #[track_caller]
    fn assert_ne(&self, unexpected: Vec2) {
        let holds = self.value != unexpected;
        self.record_lowered(None, "assert_ne", holds, self.value.trace_value());
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected != {unexpected:?}, got {:?}",
                self.prop_label(),
                self.value,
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
    pub fn assert_in(&self, range: Interval<T>) {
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
    ) where
        T: TraceValue,
    {
        assert!(
            source.is_none_or(|source| !source.trim().is_empty()),
            "expected a source for the derived value"
        );
        let holds = self.value == expected;
        self.record_lowered(
            self.meta.as_ref().and_then(|m| lower(&m.prop, expected)),
            "assert_eq",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            let origin = source.map_or_else(String::new, |s| format!(" from {s}"));
            format!(
                "dotaoss_testkit: {} expected == {expected:?}{origin}, got {:?}",
                self.prop_label(),
                self.value
            )
        });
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

    /// Asserts an **exact** beat-based total in deterministic `DotaOSS`, while lowering to
    /// `live_range` in emitted Dota 7.42a VScript where float32 think timing can land across a
    /// boundary (P-15).
    #[track_caller]
    pub fn assert_beat_count(&self, exact: i32, live_range: Interval<i32>) {
        let (lo, hi) = live_range.endpoints();
        assert!(
            (lo..=hi).contains(&exact),
            "dotaoss_testkit: assert_beat_count exact {exact} must lie inside live_range {lo}..={hi}"
        );
        let holds = self.value == exact;
        let derivation = format!(
            "exact {exact} in DotaOSS; live range {lo}..={hi} ({})",
            live_range.derivation()
        );
        self.record_interval(
            self.meta
                .as_ref()
                .and_then(|m| lower_i32_range_exact(&m.prop, lo, hi, Some(exact))),
            &derivation,
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected exact {exact} (live {lo}..={hi} from {}), got {}",
                self.prop_label(),
                live_range.derivation(),
                self.value
            )
        });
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
    pub fn assert_tick_deadline(&self, span: Duration, rate: TickRate, source: &str) {
        let ticks = (span.as_nanos() * u128::from(rate.per_second()) + 500_000_000) / 1_000_000_000;
        let ticks = u32::try_from(ticks)
            .unwrap_or_else(|_| panic!("{source}: deadline overflows the tick counter"));
        self.assert_value(
            crate::ticks_to_duration(Ticks::new(ticks), rate),
            Some(source),
            lower_dur_eq,
        );
    }

    /// Asserts **exact** nominal cooldown equality in deterministic `DotaOSS`, while lowering to
    /// a lag-only 10 Hz clock-aware check in live Dota 7.42a VScript (P-06: live cooldown getters
    /// step on a 10 Hz think clock anchored at cast/use + 1 tick and become ready 0..4 ticks after
    /// nominal expiry).
    ///
    /// **Read-grid requirement:** callers must read on live's `0.1 s` grid (multiples of 3 ticks
    /// from cast/use, e.g. `+200 ms`, `+500 ms`, `+1.2 s`). Off-grid reads (e.g. `+7` ticks) can
    /// quantize down up to `~0.09 s` below nominal on live and will be rejected by the lag-only
    /// `[expected - 0.002 s, expected + 4/30 s + 0.002 s]` live window.
    #[track_caller]
    pub fn assert_eq_10hz(&self, expected: Duration) {
        let holds = self.value == expected;
        self.record_lowered(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_eq_mode(&m.prop, expected, true)),
            "assert_eq_10hz",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "dotaoss_testkit: {} expected == {expected:?} (10Hz live clock), got {:?}",
                self.prop_label(),
                self.value
            )
        });
    }

    /// Asserts nominal cooldown range containment in deterministic `DotaOSS`, while widening only
    /// the emitted Dota 7.42a VScript check for the live 10 Hz cooldown think clock (P-06).
    ///
    /// **Read-grid requirement:** callers must read on live's `0.1 s` grid (multiples of 3 ticks
    /// from cast/use); off-grid reads can quantize down up to `~0.09 s` below nominal on live and
    /// will be rejected by the lag-only `[lo - 0.002 s, hi + 4/30 s + 0.002 s]` live window.
    #[track_caller]
    pub fn assert_in_10hz(&self, range: Interval<Duration>) {
        let (lo, hi) = range.endpoints();
        let holds = range.contains(self.value);
        self.record_interval(
            self.meta
                .as_ref()
                .and_then(|m| lower_dur_range_mode(&m.prop, lo, hi, true)),
            range.derivation(),
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "{} expected {lo:?}..={hi:?} from {} (10Hz live clock), got {:?}",
                self.prop_label(),
                range.derivation(),
                self.value,
            )
        });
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
        let holds = !self.value.within(center, radius);
        self.record_lowered(
            Some(AssertionKind::PositionOutside { center, radius }),
            "assert_outside",
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "expected {:?} to lie outside {radius:?} of {center:?}",
                self.value
            )
        });
    }

    /// Membership in a game area, measured from its centre to the unit origin.
    #[track_caller]
    pub fn assert_within(&self, center: Vec2, area: Interval<Fixed>) {
        let (lo, radius) = area.endpoints();
        assert!(
            lo <= Fixed::ZERO && radius >= Fixed::ZERO,
            "area must include its centre"
        );
        let holds = self.value.within(center, radius);
        self.record_interval(
            Some(AssertionKind::PosWithin { center, radius }),
            area.derivation(),
            holds,
            self.value.trace_value(),
        );
        verdict(holds, || {
            format!(
                "{} expected within {radius:?} of {center:?} from {}, got {:?} (distance {})",
                self.prop_label(),
                area.derivation(),
                self.value,
                dist_units(self.value, center)
            )
        });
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
    pub xp: Observed<i32>,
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

        let xp = {
            let _guard = server.suppress_vscript_recording();
            match actor {
                ActorRef::Seat(seat) => server.player(seat).xp(),
                ActorRef::Unit(_) => 0,
            }
        };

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
                    checkpoint_label: hp_cp.clone(),
                }),
            ),
            xp: Observed::new(
                xp,
                mk(PropKind::Xp {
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

    /// The abilities this actor's own side is told it holds: its bar, then what it holds off the bar.
    /// Of a fallen hero the view tells the bar alone.
    #[track_caller]
    fn told_abilities(&self) -> (&[AbilityView], &[AbilityView]) {
        if let ActorRef::Seat(seat) = self.actor
            && let Some(player) = self.server.own_player_view(seat.index())
            && let Some(kit) = player.kit()
        {
            return (&kit.abilities, &[]);
        }
        let unit = self.server.actor_view(self.actor).as_view();
        (&unit.abilities, unit.hidden_abilities())
    }

    /// Observes an ability's level, remaining cooldown, charges and toggle on this actor, whether it
    /// stands on the bar or off it.
    ///
    /// # Panics
    ///
    /// Panics if the actor is not in view, or is not seen to hold the ability: that is not the same as
    /// one it has yet to learn. [`Self::assert_lacks_ability`] asks for an ability to be missing.
    #[must_use]
    #[track_caller]
    pub fn ability(&self, ability: AbilityId) -> ObservedAbility {
        let _guard = self.server.suppress_vscript_recording();
        let key = ability_key(ability)
            .unwrap_or("unknown_ability")
            .to_string();
        let (bar, hidden) = self.told_abilities();
        let held = bar
            .iter()
            .chain(hidden)
            .find(|held| held.id == ability)
            .unwrap_or_else(|| {
                panic!(
                    "dotaoss_testkit: {:?} is not seen to hold {key}: its bar is {:?}, off it are {:?}",
                    self.actor,
                    ability_keys(bar),
                    ability_keys(hidden)
                )
            });
        let level = held.level.unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: the level of {key} on {:?} is its own side's to know",
                self.actor
            )
        });
        let cooldown = crate::ticks_to_duration(held.cooldown_left(), self.server.tick_rate());
        let (charges, on) = (held.charges(), held.on);
        ObservedAbility {
            level: Observed::new(level, self.meta(PropKind::AbilityLevel(key.clone()))),
            cooldown: Observed::new(cooldown, self.meta(PropKind::AbilityCooldown(key.clone()))),
            charges: Observed::new(charges, self.meta(PropKind::AbilityCharges(key.clone()))),
            on: Observed::new(on, self.meta(PropKind::AbilityOn(key))),
        }
    }

    /// Asserts that this actor does not hold an ability at all, on its bar or off it. Live Dota is
    /// asked for its level, which it answers with 0 for an ability a unit does not have.
    ///
    /// # Panics
    ///
    /// Panics if the actor is not in view or holds the ability.
    #[track_caller]
    pub fn assert_lacks_ability(&self, ability: AbilityId) {
        let key = ability_key(ability)
            .unwrap_or("unknown_ability")
            .to_string();
        let (bar, hidden) = {
            let _guard = self.server.suppress_vscript_recording();
            self.told_abilities()
        };
        for (held, place) in [(bar, "on its bar"), (hidden, "off its bar")] {
            assert!(
                held.iter().all(|held| held.id != ability),
                "dotaoss_testkit: {:?} holds {key} {place}: {:?}",
                self.actor,
                ability_keys(held)
            );
        }
        Observed::new(0u8, self.meta(PropKind::AbilityLevel(key))).assert_eq(0);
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

/// The internal names of the abilities of a list, for a failure to tell.
fn ability_keys(held: &[AbilityView]) -> Vec<&'static str> {
    held.iter()
        .filter(|held| held.id != AbilityId::EMPTY)
        .map(|held| ability_key(held.id).unwrap_or("unknown_ability"))
        .collect()
}

/// Observed ability state returned by [`ObservedActor::ability`].
pub struct ObservedAbility {
    pub level: Observed<u8>,
    pub cooldown: Observed<Duration>,
    pub charges: Observed<u8>,
    pub on: Observed<bool>,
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
    pub fn assert_in(&self, range: Interval<i32>) {
        self.total().assert_in(range);
    }

    /// Asserts exact beat-based damage in `DotaOSS` while allowing `live_range` in live Dota 7.42a.
    #[track_caller]
    pub fn assert_beat_count(&self, exact: i32, live_range: Interval<i32>) {
        self.total().assert_beat_count(exact, live_range);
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
}

#[cfg(test)]
mod fixed_ord_recording_tests {
    use std::path::PathBuf;

    use dotaoss_core::DOTA_ID;
    use dotaoss_proto::{HeroId, RulePreset, fixed};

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
            .build_with(&dotaoss_world::KITS);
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
            .ability(dotaoss_proto::AbilityId::STORM_BOLT)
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
    fn a_missing_ability_is_exported_as_a_level_of_0() {
        let (s, sven) = recorded_sven();
        s.observe(sven)
            .assert_lacks_ability(dotaoss_proto::AbilityId::DRAGON_SLAVE);
        let ir = recorded_ir(s);
        assert!(ir.unsupported.is_none(), "{:?}", ir.unsupported);
        assert_eq!(ir.assertion_count(), 1);
        let exported = ir.steps.iter().any(|step| {
            matches!(step, StepIr::Checkpoint(checkpoint) if checkpoint.assertions.iter().any(
                |assertion| assertion.kind == AssertionKind::AbilityLevelEq {
                    ability_key: "lina_dragon_slave".into(),
                    expected: 0,
                }
            ))
        });
        assert!(exported, "{:?}", ir.steps);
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
            .ability(dotaoss_proto::AbilityId::STORM_BOLT)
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
            vec![AssertionKind::AbilityCooldownRange {
                ability_key: "sven_storm_bolt".into(),
                min: std::time::Duration::ZERO,
                max: std::time::Duration::from_secs(1),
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
            .build_with(&dotaoss_world::KITS);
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
        s.observe(sven).move_speed.assert_in(crate::Interval::data(
            "speed fixture",
            fixed!(250)..=fixed!(400),
        ));

        s.observe(sven).armor.assert_lt(fixed!(50));
        s.observe(sven).armor.assert_le(fixed!(40));
        s.observe(sven).armor.assert_gt(fixed!(0));
        s.observe(sven).armor.assert_ge(fixed!(1));
        s.observe(sven).armor.assert_in(crate::Interval::data(
            "armor fixture",
            fixed!(1)..=fixed!(40),
        ));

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

#[cfg(test)]
mod ability_observation_tests {
    use std::time::Duration;

    use dotaoss_proto::{AbilityId, HeroId};

    use crate::{ARENA_WEST, ScenarioBuilder, Seat, SeatHandle, TestServer};

    fn sven() -> (TestServer, SeatHandle) {
        let (server, [sven]) = ScenarioBuilder::new()
            .no_creeps()
            .seats([Seat::rad(HeroId::SVEN).at(ARENA_WEST).level(6).passive()])
            .build_with(&dotaoss_world::KITS);
        (server, sven)
    }

    #[test]
    fn an_ability_off_the_bar_is_observed_at_its_level() {
        let (server, sven) = sven();
        let innate = AbilityId::WRATH_OF_GOD;
        assert!(!server.actor_view(sven).ability_bar().contains(&innate));
        server.observe(sven).ability(innate).level.assert_eq(1);
    }

    #[test]
    fn an_ability_on_the_bar_that_is_not_learned_is_observed_at_level_0() {
        let (server, sven) = sven();
        let unlearned = AbilityId::STORM_BOLT;
        server.observe(sven).ability(unlearned).level.assert_eq(0);
    }

    #[test]
    #[should_panic(
        expected = "not seen to hold lina_dragon_slave: its bar is [\"sven_storm_bolt\""
    )]
    fn observing_an_ability_the_actor_does_not_hold_panics_with_what_it_holds() {
        let (server, sven) = sven();
        let foreign = AbilityId::DRAGON_SLAVE;
        server.observe(sven).ability(foreign).level.assert_eq(0);
    }

    #[test]
    fn an_actor_lacks_an_ability_of_another_hero() {
        let (server, sven) = sven();
        server
            .observe(sven)
            .assert_lacks_ability(AbilityId::DRAGON_SLAVE);
    }

    #[test]
    #[should_panic(expected = "holds sven_storm_bolt on its bar")]
    fn an_actor_does_not_lack_an_ability_it_has_yet_to_learn() {
        let (server, sven) = sven();
        server
            .observe(sven)
            .assert_lacks_ability(AbilityId::STORM_BOLT);
    }

    #[test]
    #[should_panic(expected = "holds sven_wrath_of_god off its bar")]
    fn an_actor_does_not_lack_an_ability_off_its_bar() {
        let (server, sven) = sven();
        server
            .observe(sven)
            .assert_lacks_ability(AbilityId::WRATH_OF_GOD);
    }

    #[test]
    fn the_abilities_of_a_fallen_hero_are_observed_from_its_kit() {
        let (mut server, sven) = sven();
        server.hero(sven).learn(AbilityId::STORM_BOLT, 2).suicide();
        server.advance(Duration::from_millis(200));
        let fallen = server.observe(sven);
        fallen.alive.assert_false();
        fallen.ability(AbilityId::STORM_BOLT).level.assert_eq(2);
        fallen.assert_lacks_ability(AbilityId::DRAGON_SLAVE);
    }
}
