//! Forced movement owned by the victim, including a channel's grip and an independent flight.
use crate::engine::{Fnv, Specimen, StateHash, state_hash};
use crate::game::{CastOrigin, Entity};
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, ForcedPhase, ForcedView, Inflictor, Team, Vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct Push {
    pub source: Entity,
    pub inflictor: Inflictor,
    pub team: Team,
    pub aim: Vec2,
    pub speed: Fixed,
    pub clear: Vec2,
    pub effect: Option<EffectId>,
    pub phase: PushPhase,
    pub kind: PushKind,
    /// Tick when this forced motion began (`0` if unset).
    pub began: u32,
    /// Scheduled duration in ticks (`0` for untimed speed-driven motions).
    pub lasts: u32,
    /// Extra tree-felling radius applied where this push sets its unit down (`0` for none).
    pub landing_tree_radius: i32,
}

impl StateHash for Push {
    fn state_hash(&self, h: &mut Fnv) {
        self.source.state_hash(h);
        self.inflictor.state_hash(h);
        self.team.state_hash(h);
        self.aim.state_hash(h);
        self.speed.state_hash(h);
        self.clear.state_hash(h);
        self.effect.state_hash(h);
        self.phase.state_hash(h);
        if self.kind != PushKind::Carry {
            h.u8(1);
            self.kind.state_hash(h);
        }
        // `Arc` and `Grip` hash their clocks inside `PushPhase`; clock-driven `Along` phases and
        // timed `Ground` pushes hash both fields so world fingerprints distinguish them.
        if matches!(
            self.phase,
            PushPhase::Chase { .. } | PushPhase::Steered { .. } | PushPhase::Orbit { .. }
        ) || (matches!(self.phase, PushPhase::Ground) && self.lasts > 0)
        {
            h.u8(2);
            self.began.state_hash(h);
            self.lasts.state_hash(h);
        }
        if self.landing_tree_radius != 0 {
            h.u8(3);
            self.landing_tree_radius.state_hash(h);
        }
    }
}

/// Relative precedence of concurrent forced-movement effects on the same unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MotionPriority {
    Low = 0,
    Medium = 1,
    High = 2,
}

/// Whether forced movement interrupts an active channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum PushKind {
    Carry,
    Displace,
}

/// What a forced motion answers to: what cuts it short on its way, and whether it moves a body
/// that forced movement cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PushPolicy {
    pub ended_by: MotionEnd,
    pub moves_the_immovable: bool,
}

/// What cuts a forced motion short, each kind with all of the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MotionEnd {
    /// Nothing that befalls its unit: whatever takes the unit over takes the motion off it.
    Handoff,
    /// A hook, a cyclone or a banish: something else holds the body.
    Capture,
    /// A stun or a hex as well: its unit makes this motion itself.
    Disable,
}

/// Controls that govern a body pulled toward another unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum FollowControl {
    #[state_hash(tag = 0)]
    RootOrLeash,
    #[state_hash(tag = 1)]
    HardInterrupt,
}

impl StateHash for PushKind {
    fn state_hash(&self, h: &mut Fnv) {
        (*self == Self::Carry).state_hash(h);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RelocateSpec {
    pub disjoint: bool,
    pub blocked_by_root_or_leash: bool,
    pub interrupt_channel: bool,
    pub respect_forced_move_immune: bool,
    pub destroy_trees_radius: i32,
    pub clamp_to_walls: bool,
    pub skip_fissure: bool,
    /// How the jump is told when it moves the unit.
    pub cause: dotaoss_proto::RelocationCause,
    /// The move sets down a unit a forced motion carried step by step: its last step is part
    /// of that motion, no jump to tell.
    pub ends_motion: bool,
    /// The relocation cancels any active horizontal forced motion (Swap, Glimpse).
    pub cancels_motion: bool,
    /// What becomes of the unit's orders where it is set down.
    pub order: dotaoss_core::OrderAfter,
}

impl RelocateSpec {
    /// A voluntary teleport or blink that dodges incoming missiles.
    pub const TELEPORT: Self = Self {
        disjoint: true,
        blocked_by_root_or_leash: true,
        interrupt_channel: false,
        respect_forced_move_immune: false,
        destroy_trees_radius: 0,
        clamp_to_walls: false,
        skip_fissure: false,
        cause: dotaoss_proto::RelocationCause::Blink,
        ends_motion: false,
        cancels_motion: false,
        order: dotaoss_core::OrderAfter::Keep,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocateOutcome {
    Landed(Vec2),
    Blocked,
}

impl RelocateOutcome {
    pub fn landing(self) -> Option<Vec2> {
        match self {
            Self::Landed(at) => Some(at),
            Self::Blocked => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum PushPhase {
    Ground,
    Follow {
        anchor: Entity,
        gap: Fixed,
        control: FollowControl,
    },
    Grip {
        started: u32,
        level: u8,
        contacted: bool,
        combo: u8,
    },
    ReboundDash {
        anchor: Entity,
        origin: Vec2,
        offset: Vec2,
        level: u8,
        carry: bool,
    },
    Arc {
        from: Vec2,
        started: u32,
        duration: u32,
        height: i32,
        tree_radius: i32,
        landing: Option<Landing>,
    },
    Chase {
        target: Entity,
    },
    Steered {
        desired: Option<Angle>,
        turn_rate: Angle,
    },
    Orbit {
        origin: Vec2,
        axis: Vec2,
        perp: Vec2,
    },
}

/// Values captured at launch. Health-based growth reads the game clock on landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Landing {
    pub damage: i32,
    pub health_growth: Option<dotaoss_core::DamageGrowth>,
    pub level: u8,
    pub kind: DamageKind,
    pub stun: u32,
    pub origin: CastOrigin,
    /// Set when the one that lands is the caster of a leaping spell: it lands on the foes round
    /// it, not on itself.
    #[state_hash(ext = 1)]
    pub leap: Option<Leaping>,
    #[state_hash(ext = 2, default = 0)]
    pub area_radius: i32,
}

/// A leap of the caster, with those it has yet to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Leaping {
    pub ability: dotaoss_proto::AbilityId,
    pub level: u8,
    pub leaps_left: u8,
}
impl Push {
    pub fn with_clock(mut self, began: u32, lasts: u32) -> Self {
        self.began = began;
        self.lasts = lasts;
        self
    }

    pub fn with_landing_tree_radius(mut self, radius: i32) -> Self {
        self.landing_tree_radius = radius;
        self
    }

    pub fn in_arc(
        mut self,
        started: u32,
        duration: u32,
        height: i32,
        tree_radius: i32,
        landing: Option<Landing>,
    ) -> Self {
        let duration = duration.max(1);
        self.began = started;
        self.lasts = duration;
        self.phase = PushPhase::Arc {
            from: self.clear,
            started,
            duration,
            height,
            tree_radius,
            landing,
        };
        self
    }

    pub fn chasing(mut self, target: Entity, began: u32, lasts: u32) -> Self {
        self.began = began;
        self.lasts = lasts;
        self.phase = PushPhase::Chase { target };
        self
    }

    pub fn steered(
        mut self,
        desired: Option<Angle>,
        turn_rate: Angle,
        began: u32,
        lasts: u32,
    ) -> Self {
        self.began = began;
        self.lasts = lasts;
        self.phase = PushPhase::Steered { desired, turn_rate };
        self
    }

    pub fn orbiting(
        mut self,
        origin: Vec2,
        axis: Vec2,
        perp: Vec2,
        began: u32,
        lasts: u32,
    ) -> Self {
        self.began = began;
        self.lasts = lasts.max(1);
        self.phase = PushPhase::Orbit { origin, axis, perp };
        self
    }

    /// Precedence tier used when resolving concurrent forced-movement starts.
    pub const fn priority(self) -> MotionPriority {
        use dotaoss_proto::{AbilityId, ItemId};
        match self.inflictor {
            Inflictor::Ability(AbilityId::MARCI_DISPOSE | AbilityId::MARCI_REBOUND) => {
                match self.phase {
                    PushPhase::ReboundDash { .. } => MotionPriority::Medium,
                    _ => MotionPriority::High,
                }
            }
            Inflictor::Item(ItemId::FORCE_STAFF | ItemId::HURRICANE_PIKE | ItemId::CADUCEUS)
            | Inflictor::Ability(
                AbilityId::CATCHY_LICK
                | AbilityId::CONCUSSIVE_GRENADE
                | AbilityId::ESCAPE_ACT
                | AbilityId::GRAPPLING_CLAW,
            ) => MotionPriority::Medium,
            _ => match self.phase {
                PushPhase::Grip { .. }
                | PushPhase::ReboundDash { .. }
                | PushPhase::Follow { .. }
                | PushPhase::Chase { .. }
                | PushPhase::Steered { .. }
                | PushPhase::Orbit { .. } => MotionPriority::Medium,
                PushPhase::Ground | PushPhase::Arc { .. } => match self.kind {
                    PushKind::Displace => MotionPriority::Medium,
                    PushKind::Carry => MotionPriority::Low,
                },
            },
        }
    }

    /// What this push answers to while it moves `on`.
    pub fn policy(self, on: Entity) -> PushPolicy {
        let own = self.source == on;
        PushPolicy {
            ended_by: match self.inflictor {
                Inflictor::Ability(
                    ability @ (AbilityId::TREE_DANCE | AbilityId::ENCHANT_TOTEM),
                ) if own => {
                    if dotaoss_core::flight_row(ability).is_some_and(|row| {
                        row.ended_by.intersects(
                            dotaoss_core::State::STUNNED
                                | dotaoss_core::State::HEXED
                                | dotaoss_core::State::ROOTED
                                | dotaoss_core::State::TAUNTED,
                        )
                    }) {
                        MotionEnd::Disable
                    } else {
                        MotionEnd::Handoff
                    }
                }
                Inflictor::Ability(AbilityId::PRIMAL_SPRING) if own => MotionEnd::Disable,
                Inflictor::Ability(AbilityId::CRYSTAL_CLONE) => MotionEnd::Capture,
                _ => MotionEnd::Handoff,
            },
            moves_the_immovable: own && self.kind == PushKind::Carry,
        }
    }

    pub fn is_marci_motion(self) -> bool {
        use dotaoss_proto::AbilityId;
        matches!(
            self.inflictor,
            Inflictor::Ability(AbilityId::MARCI_DISPOSE | AbilityId::MARCI_REBOUND)
        )
    }

    /// Whether this push passes over Earthshaker Fissure walls.
    pub const fn crosses_fissure(self) -> bool {
        use dotaoss_proto::ItemId;
        matches!(
            self.inflictor,
            Inflictor::Item(ItemId::FORCE_STAFF | ItemId::HURRICANE_PIKE | ItemId::CADUCEUS)
        )
    }

    /// Whether this push is a vertical arc motion controller (`height > 0`).
    pub const fn is_vertical(self) -> bool {
        matches!(self.phase, PushPhase::Arc { height, .. } if height > 0)
    }

    /// Whether this push is purely vertical (`height > 0` with no horizontal travel), so a
    /// purely horizontal motion controller may run concurrently alongside it.
    pub fn is_vertical_only(self) -> bool {
        !self.is_marci_motion()
            && matches!(self.phase, PushPhase::Arc { from, height, .. } if height > 0 && from == self.aim)
    }

    /// Whether this push is a purely horizontal motion controller (runs concurrently with vertical).
    pub fn is_horizontal_only(self) -> bool {
        !self.is_vertical()
            && !self.is_marci_motion()
            && matches!(
                self.phase,
                PushPhase::Arc { .. }
                    | PushPhase::Ground
                    | PushPhase::Chase { .. }
                    | PushPhase::Steered { .. }
                    | PushPhase::Orbit { .. }
            )
    }

    /// Whether `self` and `other` occupy orthogonal (vertical-only + horizontal-only) motion
    /// controller slots.
    pub fn is_orthogonal_to(self, other: Self) -> bool {
        (self.is_vertical_only() && other.is_horizontal_only())
            || (other.is_vertical_only() && self.is_horizontal_only())
    }

    /// Whether the phase uses the airborne hold and collision rules.
    pub fn carries(self) -> bool {
        !matches!(self.phase, PushPhase::Ground)
    }

    /// The states this push holds its unit in ([`dotaoss_core::forced_motion_states`]): phased
    /// always, stunned where the client bounds pin a stun for what it is told as.
    pub fn states(self) -> dotaoss_core::State {
        dotaoss_core::forced_motion_states(self.forced_view(0).map(|view| {
            let ability = match view.inflictor {
                Some(Inflictor::Ability(ability)) => ability,
                _ => AbilityId(0),
            };
            (ability, view.phase)
        }))
    }

    /// What a client is told while this push moves its unit, and nothing during a rebound dash,
    /// which shows as the dash.
    pub fn forced_view(self, tick: u32) -> Option<ForcedView> {
        let airborne = match self.inflictor {
            Inflictor::Ability(_) => ForcedPhase::Airborne,
            Inflictor::Item(_) | Inflictor::MapRule(_) => ForcedPhase::Pushed,
        };
        let phase = match self.phase {
            PushPhase::ReboundDash { .. } => return None,
            PushPhase::Grip { .. } => ForcedPhase::Held,
            PushPhase::Arc { .. } => airborne,
            PushPhase::Ground
            | PushPhase::Follow { .. }
            | PushPhase::Chase { .. }
            | PushPhase::Steered { .. }
            | PushPhase::Orbit { .. } => ForcedPhase::Pushed,
        };
        Some(ForcedView {
            phase,
            height: self.height(tick),
            inflictor: Some(self.inflictor),
        })
    }

    /// Whether every view of this push, through its whole arc, is one a client session accepts
    /// ([`dotaoss_core::forced_movement_bounds`]): its ability may move a body in its phase, its peak
    /// stays under the ability's height, and it stuns as the bound asks.
    pub fn fits_client_bounds(self) -> bool {
        let Some(view) = self.forced_view(0) else {
            return true;
        };
        let ability = match view.inflictor {
            Some(Inflictor::Ability(ability)) => ability,
            _ => AbilityId(0),
        };
        let peak = match self.phase {
            PushPhase::Arc { height, .. } => height.max(0),
            _ => 0,
        };
        dotaoss_core::forced_movement_bounds(ability, view.phase, false).is_some_and(|bounds| {
            peak <= bounds.max_height
                && (!bounds.needs_stun || self.states().contains(dotaoss_core::State::STUNNED))
        })
    }
    pub fn height(self, tick: u32) -> Fixed {
        let PushPhase::Arc {
            started,
            duration,
            height,
            ..
        } = self.phase
        else {
            return Fixed::ZERO;
        };
        let span = i128::from(duration.max(1));
        let age = i128::from(tick.saturating_sub(started).min(duration));
        let raw = 4 * i128::from(height.max(0)) * i128::from(Fixed::ONE.raw) * age * (span - age)
            / (span * span);
        Fixed {
            raw: raw.clamp(0, i32::MAX.into()) as i32,
        }
    }

    /// Projects this push controller onto the shared two-axis [`dotaoss_core::ForcedMotion`]
    /// seam using the stored clock (`began`, `lasts`) and geometric shape.
    pub fn to_forced_motion(self) -> dotaoss_core::ForcedMotion {
        use dotaoss_core::{Along, ForcedMotion, Path};
        use dotaoss_proto::{Tick, Ticks};
        let began = Tick::new(self.began);
        let lasts = Ticks::new(self.lasts);
        match self.phase {
            PushPhase::Ground => ForcedMotion::empty().with_plane(Along::new(
                Path::Line { aim: self.aim },
                began,
                lasts,
                self.speed,
            )),
            PushPhase::Follow { anchor, gap, .. } => ForcedMotion::empty().with_plane(Along::new(
                Path::Follow {
                    anchor: crate::game::wire_id(anchor),
                    gap,
                },
                began,
                lasts,
                self.speed,
            )),
            PushPhase::Arc {
                from,
                started,
                duration,
                height,
                ..
            } => {
                let along = Along::new(
                    Path::Arc {
                        from,
                        aim: self.aim,
                    },
                    Tick::new(started),
                    Ticks::new(duration),
                    self.speed,
                );
                if height > 0 {
                    ForcedMotion {
                        plane: Some(along),
                        height: Some(along),
                    }
                } else {
                    ForcedMotion::empty().with_plane(along)
                }
            }
            PushPhase::Grip { started, .. } => ForcedMotion::empty().with_plane(Along::new(
                Path::Carried {
                    by: crate::game::wire_id(self.source),
                    offset: Vec2::ZERO,
                },
                Tick::new(started),
                lasts,
                Fixed::ZERO,
            )),
            PushPhase::ReboundDash { anchor, offset, .. } => {
                ForcedMotion::empty().with_plane(Along::new(
                    Path::Carried {
                        by: crate::game::wire_id(anchor),
                        offset,
                    },
                    began,
                    lasts,
                    self.speed,
                ))
            }
            PushPhase::Chase { target } => ForcedMotion::empty().with_plane(Along::new(
                Path::Chase {
                    target: crate::game::wire_id(target),
                },
                began,
                lasts,
                self.speed,
            )),
            PushPhase::Steered { desired, turn_rate } => {
                ForcedMotion::empty().with_plane(Along::new(
                    Path::Steered { desired, turn_rate },
                    began,
                    lasts,
                    self.speed,
                ))
            }
            PushPhase::Orbit { origin, axis, perp } => ForcedMotion::empty().with_plane(
                Along::new(Path::Orbit { origin, axis, perp }, began, lasts, self.speed),
            ),
        }
    }
}
// A landing that is not a leap's hashes as one before the field was.
impl StateHash for dotaoss_core::DamageGrowth {
    fn state_hash(&self, h: &mut Fnv) {
        self.clock.first_after_horn.state_hash(h);
        self.clock.period.state_hash(h);
        self.clock.cap.state_hash(h);
        self.per_step.state_hash(h);
    }
}
impl StateHash for PushPhase {
    fn state_hash(&self, h: &mut Fnv) {
        match self {
            Self::Ground => h.u8(0),
            Self::Follow {
                anchor,
                gap,
                control,
            } => {
                h.u8(0x39);
                anchor.state_hash(h);
                gap.state_hash(h);
                control.state_hash(h);
            }
            Self::ReboundDash {
                anchor,
                origin,
                offset,
                level,
                carry,
            } => {
                h.u8(0x38);
                anchor.state_hash(h);
                origin.state_hash(h);
                offset.state_hash(h);
                level.state_hash(h);
                carry.state_hash(h);
            }
            Self::Grip {
                started,
                level,
                contacted,
                combo,
            } => {
                h.u8(1);
                started.state_hash(h);
                level.state_hash(h);
                contacted.state_hash(h);
                combo.state_hash(h);
            }
            Self::Arc {
                from,
                started,
                duration,
                height,
                tree_radius,
                landing,
            } => {
                h.u8(2);
                from.state_hash(h);
                started.state_hash(h);
                duration.state_hash(h);
                height.state_hash(h);
                tree_radius.state_hash(h);
                landing.state_hash(h);
            }
            Self::Chase { target } => {
                h.u8(0x3A);
                target.state_hash(h);
            }
            Self::Steered { desired, turn_rate } => {
                h.u8(0x3B);
                desired.state_hash(h);
                turn_rate.state_hash(h);
            }
            Self::Orbit { origin, axis, perp } => {
                h.u8(0x3C);
                origin.state_hash(h);
                axis.state_hash(h);
                perp.state_hash(h);
            }
        }
    }
}

impl StateHash for dotaoss_core::AoeBonus {
    fn state_hash(&self, h: &mut Fnv) {
        self.units.state_hash(h);
        self.fraction.state_hash(h);
        self.pct.state_hash(h);
    }
}
#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for dotaoss_core::AoeBonus {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            units: Specimen::high(),
            fraction: Specimen::high(),
            pct: Specimen::high(),
        }
    }
}

state_hash!(EffectId(0));
#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for dotaoss_core::DamageGrowth {
    fn low() -> Self {
        Self {
            clock: dotaoss_core::GrowthClock {
                first_after_horn: 0,
                period: 1,
                cap: 1,
            },
            per_step: [0; 4],
        }
    }
    fn high() -> Self {
        Self {
            clock: dotaoss_core::GrowthClock {
                first_after_horn: 1,
                period: 2,
                cap: 2,
            },
            per_step: [1; 4],
        }
    }
}
