//! What a forced or self movement declares besides its path: the states it holds its unit in,
//! where it sets the unit down and what becomes of the unit's orders.
//!
//! Dota moves a unit with a motion controller (`modifier_knockback` and the abilities' own
//! controllers). Every one of them lets its unit pass through other bodies, and only those that
//! ask for it (`should_stun`) stun it. Where it ends, the unit is put on the nearest ground its
//! hull fits ([`clear_space_candidates`](crate::clear_space_candidates)).

use dotaoss_proto::{AbilityId, Angle, EntityId, Fixed, ForcedPhase, Tick, Ticks, Vec2};

use crate::{State, clamp_to_map, forced_movement_bounds, forced_movement_bounds_for, point_ahead};

/// What becomes of the moved unit's orders when a motion sets it down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OrderAfter {
    /// The unit goes on with what it was doing: a knockback leaves a walk or an attack standing.
    #[default]
    Keep,
    /// The unit stops, as Dota's `Stop()`: a return to a mark leaves it standing there.
    Stop,
}

/// The geometric shape of a forced movement along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Line {
        aim: Vec2,
    },
    /// Clock-driven parabolic/planar arc from `from` to `aim` over `Along::lasts`.
    Arc {
        from: Vec2,
        aim: Vec2,
    },
    Follow {
        anchor: EntityId,
        gap: Fixed,
    },
    Chase {
        target: EntityId,
    },
    Carried {
        by: EntityId,
        offset: Vec2,
    },
    /// Heading-steered flight rotating toward `desired` (or active unit order when `None`)
    /// by at most `turn_rate` per tick.
    Steered {
        desired: Option<Angle>,
        turn_rate: Angle,
    },
    /// Clock-driven elliptical (or circular) orbit starting at `origin`, reaching `origin + axis`
    /// halfway through `Along::lasts`, and displaced laterally by `perp` at quarter-period.
    Orbit {
        origin: Vec2,
        axis: Vec2,
        perp: Vec2,
    },
}

impl Path {
    /// Builds a circular [`Path::Orbit`] centered at `centre` beginning at `start` (CCW).
    #[must_use]
    pub fn circular_orbit(centre: Vec2, start: Vec2) -> Self {
        let rx = start.x.raw.saturating_sub(centre.x.raw);
        let ry = start.y.raw.saturating_sub(centre.y.raw);
        Self::Orbit {
            origin: start,
            axis: Vec2 {
                x: Fixed {
                    raw: rx.saturating_mul(-2),
                },
                y: Fixed {
                    raw: ry.saturating_mul(-2),
                },
            },
            perp: Vec2 {
                x: Fixed {
                    raw: ry.saturating_neg(),
                },
                y: Fixed { raw: rx },
            },
        }
    }
}

/// One forced-movement controller with an explicit clock and speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Along {
    pub path: Path,
    pub began: Tick,
    pub lasts: Ticks,
    pub speed: Fixed,
}

impl Along {
    #[must_use]
    pub const fn new(path: Path, began: Tick, lasts: Ticks, speed: Fixed) -> Self {
        Self {
            path,
            began,
            lasts,
            speed,
        }
    }

    /// Ticks elapsed since this motion began at `now`.
    #[must_use]
    pub const fn elapsed(self, now: Tick) -> u32 {
        now.saturating_since(self.began).count()
    }

    /// Ticks remaining at `now` for a timed motion (`0` once elapsed or untimed).
    #[must_use]
    pub const fn remaining(self, now: Tick) -> u32 {
        self.lasts.count().saturating_sub(self.elapsed(now))
    }

    /// Whether a timed motion has reached or passed its scheduled end at `now`.
    #[must_use]
    pub const fn finished(self, now: Tick) -> bool {
        !self.lasts.is_zero() && self.elapsed(now) >= self.lasts.count()
    }

    /// Parabolic height at `now` for a timed flight with apex `peak`:
    /// `4 * peak * age * (span - age) / span^2`.
    #[must_use]
    pub fn parabolic_height(self, now: Tick, peak: Fixed) -> Fixed {
        let span = self.lasts.count();
        if span == 0 || peak <= Fixed::ZERO {
            return Fixed::ZERO;
        }
        let span = i128::from(span);
        let age = i128::from(self.elapsed(now).min(self.lasts.count()));
        let raw = 4 * i128::from(peak.raw) * age * (span - age) / (span * span);
        Fixed {
            raw: raw.clamp(0, i128::from(i32::MAX)) as i32,
        }
    }

    /// Incremental planar step for a timed [`Path::Arc`] at `now`, preserving exact endpoints
    /// when run alone and adding cleanly when composed with an orthogonal horizontal controller.
    #[must_use]
    pub fn arc_step(self, before: Vec2, now: Tick) -> Vec2 {
        let Path::Arc { from, aim } = self.path else {
            return before;
        };
        let duration = self.lasts.count().max(1);
        let age = self.elapsed(now).min(duration);
        let prev = age.saturating_sub(1);
        let delta = |a: Fixed, b: Fixed| {
            let span = i64::from(b.raw) - i64::from(a.raw);
            (span * i64::from(age) / i64::from(duration)
                - span * i64::from(prev) / i64::from(duration)) as i32
        };
        clamp_to_map(Vec2 {
            x: Fixed {
                raw: before.x.raw.saturating_add(delta(from.x, aim.x)),
            },
            y: Fixed {
                raw: before.y.raw.saturating_add(delta(from.y, aim.y)),
            },
        })
    }

    /// Position on a [`Path::Orbit`] (elliptical such as Icarus Dive, or circular) at `now`,
    /// driven by `self.began` and `self.lasts`.
    #[must_use]
    pub fn orbit_at(self, now: Tick) -> Vec2 {
        let Path::Orbit { origin, axis, perp } = self.path else {
            return Vec2::ZERO;
        };
        let total = self.lasts.count().max(1);
        let elapsed = self.elapsed(now).min(total);
        let brads = ((u64::from(elapsed) * 65536) / u64::from(total)) as u16;
        let trig_scale = 1000;
        let trig = point_ahead(Vec2::ZERO, Angle { brads }, Fixed::from_int(trig_scale));
        let f_num = trig_scale - trig.x.to_int();
        let s_num = trig.y.to_int();
        let nx = origin.x.to_int()
            + (axis.x.to_int() * f_num) / (2 * trig_scale)
            + (perp.x.to_int() * s_num) / trig_scale;
        let ny = origin.y.to_int()
            + (axis.y.to_int() * f_num) / (2 * trig_scale)
            + (perp.y.to_int() * s_num) / trig_scale;
        Vec2::from_ints(nx, ny)
    }
}

/// Two orthogonal forced-movement axes on one body: what is in the air can be pushed horizontally
/// at the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ForcedMotion {
    pub plane: Option<Along>,
    pub height: Option<Along>,
}

/// Outcome of checking active unit [`State`] against a [`FlightRow`]'s interruption sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightHold {
    /// Neither axis was interrupted.
    Running,
    /// Horizontal travel was held in place while vertical flight continues.
    HeldInPlane,
    /// The entire flight was terminated.
    Ended,
}

impl ForcedMotion {
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            plane: None,
            height: None,
        }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.plane.is_none() && self.height.is_none()
    }

    #[must_use]
    pub const fn has_plane(self) -> bool {
        self.plane.is_some()
    }

    #[must_use]
    pub const fn has_height(self) -> bool {
        self.height.is_some()
    }

    #[must_use]
    pub const fn with_plane(mut self, along: Along) -> Self {
        self.plane = Some(along);
        self
    }

    #[must_use]
    pub const fn with_height(mut self, along: Along) -> Self {
        self.height = Some(along);
        self
    }

    pub const fn set_plane(&mut self, along: Along) {
        self.plane = Some(along);
    }

    pub const fn set_height(&mut self, along: Along) {
        self.height = Some(along);
    }

    /// Applies an external horizontal pull while a body is running a flight declared by `row`.
    pub fn apply_pull(&mut self, pull: Along, row: FlightRow) -> PulledImpact {
        self.plane = Some(pull);
        if row.when_pulled == WhenPulled::Falls {
            self.height = None;
        }
        row.impact
    }

    /// Evaluates active states against `row`'s `ended_by` and `held_by` sets.
    pub fn apply_states(&mut self, active: State, row: FlightRow) -> FlightHold {
        if active.intersects(row.ended_by) {
            self.plane = None;
            self.height = None;
            FlightHold::Ended
        } else if active.intersects(row.held_by) {
            self.plane = None;
            FlightHold::HeldInPlane
        } else {
            FlightHold::Running
        }
    }
}

/// The measured rules of one airborne flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlightRow {
    pub height: FlightHeight,
    /// Alternate vertical height when cast in an alternate form (e.g. Shield Crash during Rolling
    /// Thunder / Roll Up ball form: `350` units from VPK `jump_height_gyroshell`).
    pub alt_height: Option<FlightHeight>,
    pub when_pulled: WhenPulled,
    pub impact: PulledImpact,
    /// States that end the whole flight.
    ///
    /// Note: Dota's Sleep also ends Enchant Totem and Tree Dance flights, but [`State`] does not
    /// currently define a dedicated `SLEEP` bit; sleep interruption will attach here once `State`
    /// tracks sleep explicitly.
    pub ended_by: State,
    /// States that hold the body in the plane while it comes down.
    pub held_by: State,
}

/// How a flight's vertical apex is determined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightHeight {
    Peak(Fixed),
    PerDistance { divisor: u8, most: i32 },
    Lift(Fixed),
}

impl FlightHeight {
    /// Vertical apex for a jump spanning `distance`.
    #[must_use]
    pub fn peak_for(self, distance: Fixed) -> Fixed {
        match self {
            Self::Peak(peak) | Self::Lift(peak) => peak,
            Self::PerDistance { divisor, most } => {
                let d = i32::from(divisor.max(1));
                (distance / Fixed::from_int(d))
                    .min(Fixed::from_int(most))
                    .max(Fixed::ZERO)
            }
        }
    }
}

/// What happens to vertical height when a flying body is pulled horizontally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhenPulled {
    KeepsHeight,
    Falls,
}

/// What happens to a flight's landing payload when pulled horizontally mid-air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PulledImpact {
    Lost,
    WhereItFell,
    AtOnce,
}

/// Measured flight rules table for airborne hero jumps.
///
/// Sleep limitation: Dota's Sleep interrupts Enchant Totem and Tree Dance in addition to the
/// [`State`] bits listed below; [`State`] does not yet have a `SLEEP` flag.
pub const FLIGHT_ROWS: &[(AbilityId, FlightRow)] = &[
    (
        AbilityId::ENCHANT_TOTEM,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::ENCHANT_TOTEM_FLIGHT_PEAK),
            alt_height: None,
            when_pulled: WhenPulled::KeepsHeight,
            impact: PulledImpact::Lost,
            // Also interrupted by Sleep in Dota once `State` adds a sleep bit.
            ended_by: State::STUNNED.union(State::HEXED).union(State::ROOTED),
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::POUNCE,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::POUNCE_FLIGHT_PEAK),
            alt_height: None,
            when_pulled: WhenPulled::KeepsHeight,
            impact: PulledImpact::Lost,
            ended_by: State::NONE,
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::LEAP,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::LEAP_FLIGHT_PEAK),
            alt_height: None,
            when_pulled: WhenPulled::KeepsHeight,
            impact: PulledImpact::Lost,
            ended_by: State::NONE,
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::BLAST_OFF,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::BLAST_OFF_FLIGHT_PEAK),
            alt_height: None,
            when_pulled: WhenPulled::KeepsHeight,
            impact: PulledImpact::Lost,
            ended_by: State::NONE,
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::TINY_TOSS,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::TINY_TOSS_FLIGHT_PEAK),
            alt_height: None,
            when_pulled: WhenPulled::KeepsHeight,
            impact: PulledImpact::WhereItFell,
            ended_by: State::NONE,
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::FIRESNAP_COOKIE,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::fixed(
                crate::heroes::snapfire::data::SNAPFIRE_FIRESNAP_COOKIE_V
                    .jump_height
                    .at(0),
            )),
            alt_height: None,
            when_pulled: WhenPulled::Falls,
            impact: PulledImpact::AtOnce,
            ended_by: State::NONE,
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::TREE_DANCE,
        FlightRow {
            height: FlightHeight::PerDistance {
                divisor: dotaoss_data::measured::TREE_DANCE_FLIGHT_DIVISOR,
                most: dotaoss_data::measured::TREE_DANCE_FLIGHT_MAX_HEIGHT,
            },
            alt_height: None,
            when_pulled: WhenPulled::Falls,
            impact: PulledImpact::Lost,
            // Also interrupted by Sleep in Dota once `State` adds a sleep bit.
            ended_by: State::STUNNED
                .union(State::HEXED)
                .union(State::ROOTED)
                .union(State::LEASHED)
                .union(State::TAUNTED),
            held_by: State::NONE,
        },
    ),
    (
        AbilityId::SHIELD_CRASH,
        FlightRow {
            height: FlightHeight::Peak(dotaoss_data::measured::SHIELD_CRASH_FLIGHT_PEAK),
            alt_height: Some(FlightHeight::Peak(dotaoss_data::fixed(
                crate::heroes::pangolier::data::PANGOLIER_SHIELD_CRASH_V
                    .jump_height_gyroshell
                    .at(0),
            ))),
            when_pulled: WhenPulled::Falls,
            impact: PulledImpact::Lost,
            ended_by: State::NONE,
            held_by: State::ROOTED.union(State::LEASHED),
        },
    ),
];

/// Looks up the measured [`FlightRow`] for `ability`, if declared.
#[must_use]
pub fn flight_row(ability: AbilityId) -> Option<FlightRow> {
    FLIGHT_ROWS
        .iter()
        .find_map(|&(id, row)| (id == ability).then_some(row))
}

/// The states a forced motion holds its unit in while it moves it, keyed by full [`Inflictor`].
#[must_use]
pub fn forced_motion_states_for(
    view: Option<(Option<dotaoss_proto::Inflictor>, ForcedPhase)>,
) -> State {
    let stuns = view.is_some_and(|(inflictor, phase)| {
        forced_movement_bounds_for(inflictor, phase, false).is_some_and(|bounds| bounds.needs_stun)
    });
    if stuns {
        State::PHASED | State::STUNNED
    } else {
        State::PHASED
    }
}

/// The states a forced motion holds its unit in while it moves it, told as `phase` for `ability`
/// (the ability is `AbilityId(0)` for an item or a map rule).
///
/// Every motion phases its unit. It stuns only where [`forced_movement_bounds`] pins a stun:
/// that table is what every client accepts of a motion, so the two cannot disagree.
#[must_use]
pub fn forced_motion_states(view: Option<(AbilityId, ForcedPhase)>) -> State {
    let stuns = view.is_some_and(|(ability, phase)| {
        forced_movement_bounds(ability, phase, false).is_some_and(|bounds| bounds.needs_stun)
    });
    if stuns {
        State::PHASED | State::STUNNED
    } else {
        State::PHASED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_stuns_only_where_the_client_bounds_pin_a_stun() {
        for pinned in [
            Some((AbilityId::MARCI_DISPOSE, ForcedPhase::Airborne)),
            Some((AbilityId::WALRUS_KICK, ForcedPhase::Airborne)),
        ] {
            assert_eq!(
                forced_motion_states(pinned),
                State::PHASED | State::STUNNED,
                "{pinned:?}"
            );
        }
        for free in [
            Some((AbilityId(0), ForcedPhase::Pushed)),
            Some((AbilityId::ELECTROMAGNETIC_REPULSION, ForcedPhase::Pushed)),
            Some((AbilityId::POUNCE, ForcedPhase::Airborne)),
            Some((AbilityId::FLAMEBREAK, ForcedPhase::Airborne)),
            Some((AbilityId::BUNNY_HOP, ForcedPhase::Airborne)),
            None,
        ] {
            assert_eq!(forced_motion_states(free), State::PHASED, "{free:?}");
        }
    }

    #[test]
    fn forced_motion_holds_plane_and_height_axes_concurrently() {
        let arc = Along::new(
            Path::Arc {
                from: Vec2::ZERO,
                aim: Vec2::from_ints(400, 0),
            },
            Tick::new(10),
            Ticks::new(20),
            Fixed::ZERO,
        );
        let pull = Along::new(
            Path::Line {
                aim: Vec2::from_ints(300, 0),
            },
            Tick::new(14),
            Ticks::new(10),
            Fixed::from_int(600),
        );
        let mut motion = ForcedMotion::empty().with_plane(arc).with_height(arc);
        assert!(motion.has_plane() && motion.has_height());

        // Toss keeps height while pulled horizontally and delivers its impact where it falls.
        let toss = flight_row(AbilityId::TINY_TOSS).expect("toss flight row");
        assert_eq!(motion.apply_pull(pull, toss), PulledImpact::WhereItFell);
        assert_eq!(motion.plane, Some(pull));
        assert_eq!(motion.height, Some(arc));

        // Firesnap Cookie drops vertical height and triggers impact immediately on pull.
        let cookie = flight_row(AbilityId::FIRESNAP_COOKIE).expect("cookie flight row");
        assert_eq!(cookie.height.peak_for(Fixed::ZERO), Fixed::from_int(257));
        assert_eq!(motion.apply_pull(pull, cookie), PulledImpact::AtOnce);
        assert_eq!(motion.plane, Some(pull));
        assert_eq!(motion.height, None);
    }

    #[test]
    fn flight_row_state_sets_distinguish_ended_and_held_in_plane() {
        let arc = Along::new(
            Path::Arc {
                from: Vec2::ZERO,
                aim: Vec2::from_ints(300, 0),
            },
            Tick::new(1),
            Ticks::new(18),
            Fixed::ZERO,
        );

        // Enchant Totem ends on Root, but not on Leash.
        let totem = flight_row(AbilityId::ENCHANT_TOTEM).expect("totem row");
        let mut on_leash = ForcedMotion::empty().with_plane(arc).with_height(arc);
        assert_eq!(
            on_leash.apply_states(State::LEASHED, totem),
            FlightHold::Running
        );
        assert_eq!(
            on_leash.apply_states(State::ROOTED, totem),
            FlightHold::Ended
        );
        assert!(on_leash.is_empty());

        // Shield Crash is held in the horizontal plane by Root/Leash while keeping height,
        // and records both normal (250) and Rolling Thunder ball-form (350) heights.
        let crash = flight_row(AbilityId::SHIELD_CRASH).expect("shield crash row");
        assert_eq!(crash.height.peak_for(Fixed::ZERO), Fixed::from_int(250));
        assert_eq!(
            crash.alt_height.map(|h| h.peak_for(Fixed::ZERO)),
            Some(Fixed::from_int(350))
        );
        let mut crashed = ForcedMotion::empty().with_plane(arc).with_height(arc);
        assert_eq!(
            crashed.apply_states(State::ROOTED, crash),
            FlightHold::HeldInPlane
        );
        assert!(crashed.plane.is_none());
        assert_eq!(crashed.height, Some(arc));
    }

    #[test]
    fn along_clock_parabola_and_per_distance_height_are_exact() {
        let along = Along::new(
            Path::Arc {
                from: Vec2::ZERO,
                aim: Vec2::from_ints(400, 0),
            },
            Tick::new(100),
            Ticks::new(20),
            Fixed::ZERO,
        );
        assert_eq!(along.elapsed(Tick::new(105)), 5);
        assert_eq!(along.remaining(Tick::new(105)), 15);
        assert!(!along.finished(Tick::new(119)));
        assert!(along.finished(Tick::new(120)));

        let peak = Fixed::from_int(200);
        assert_eq!(along.parabolic_height(Tick::new(100), peak), Fixed::ZERO);
        assert_eq!(along.parabolic_height(Tick::new(110), peak), peak);
        assert_eq!(along.parabolic_height(Tick::new(120), peak), Fixed::ZERO);

        let tree_dance = flight_row(AbilityId::TREE_DANCE).expect("tree dance row");
        assert_eq!(
            tree_dance.height.peak_for(Fixed::from_int(300)),
            Fixed::from_int(100)
        );
        assert_eq!(
            tree_dance.height.peak_for(Fixed::from_int(900)),
            Fixed::from_int(200)
        );
    }

    #[test]
    fn along_arc_step_reaches_exact_endpoint_and_orbit_closes_loop() {
        let from = Vec2::from_ints(100, 50);
        let aim = Vec2::from_ints(400, 350);
        let along = Along::new(
            Path::Arc { from, aim },
            Tick::new(10),
            Ticks::new(12),
            Fixed::ZERO,
        );
        let mut pos = from;
        for t in 11..=22 {
            pos = along.arc_step(pos, Tick::new(t));
        }
        assert_eq!(pos, aim);

        let start = Vec2::from_ints(0, 0);
        let axis = Vec2::from_ints(1000, 0);
        let perp = Vec2::from_ints(0, 500);
        let orbit = Along::new(
            Path::Orbit {
                origin: start,
                axis,
                perp,
            },
            Tick::new(10),
            Ticks::new(60),
            Fixed::ZERO,
        );
        assert_eq!(orbit.orbit_at(Tick::new(10)), start);
        assert_eq!(orbit.orbit_at(Tick::new(25)), Vec2::from_ints(500, 500));
        assert_eq!(orbit.orbit_at(Tick::new(40)), Vec2::from_ints(1000, 0));
        assert_eq!(orbit.orbit_at(Tick::new(70)), start);

        // Circular orbit helper around (1000, 1000) starting at (1100, 1000).
        let circle = Along::new(
            Path::circular_orbit(Vec2::from_ints(1000, 1000), Vec2::from_ints(1100, 1000)),
            Tick::new(0),
            Ticks::new(40),
            Fixed::ZERO,
        );
        assert_eq!(circle.orbit_at(Tick::new(0)), Vec2::from_ints(1100, 1000));
        assert_eq!(circle.orbit_at(Tick::new(10)), Vec2::from_ints(1000, 1100));
        assert_eq!(circle.orbit_at(Tick::new(20)), Vec2::from_ints(900, 1000));
        assert_eq!(circle.orbit_at(Tick::new(40)), Vec2::from_ints(1100, 1000));
    }
}
