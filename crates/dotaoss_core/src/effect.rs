//! Every timed effect a unit may show on the wire, and how a client treats
//! it.

use dotaoss_proto::{EffectId, Team, Ticks};

use crate::{State, StateRow, TickSchedule, heroes::REGISTERED_HEROES};

/// Where an effect key originates: Dota's `libserver.so` or an internal `bota_` key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Named by `libserver.so` of the target build.
    Game(&'static str),
    /// Internal `bota_` modifier key.
    Ours(&'static str),
}

/// How newly applied instances of an effect interact with existing active instances on a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackPolicy {
    /// New instance replaces any existing instance of the same effect/kind.
    Replace,
    /// New instance replaces only an existing instance from the same source.
    PerSource,
    /// Every instance coexists independently with its own duration.
    Multiple,
    /// Each source lays its own, and so does each of its abilities and items. Of one of these the
    /// instance that lasts longest holds: a new one replaces what it outlasts, and stays beside
    /// what outlasts it.
    PerInflictor,
    /// Replaces any active instance belonging to the same lockout family id.
    LockoutFamily(u8),
}

/// What an effect's icon counter displays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// No icon count (for example barriers and plain buffs/debuffs).
    None,
    /// Explicit stack counter capped at `most`.
    Stacks { most: u16 },
    /// Folds coexisting active rows of this effect into one counted HUD icon.
    Rows,
}

/// Which clock model governs an effect's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// Timed countdown in ticks.
    Timed,
    /// Permanent / no natural expiry.
    Endless,
    /// Aura buff/debuff with explicit linger duration after leaving the emitter.
    Aura { linger: Ticks },
    /// Countdown pauses while any state bit in the mask is active on the wearer.
    StopsWhile(u32),
    /// Internal expiry timer exists, but no countdown clock is projected to clients.
    Hidden,
    /// Clock behavior has not yet been traced at runtime.
    Unverified,
}

/// Whether an illusion spawned from a wearer inherits this effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inherit {
    Yes,
    No,
}

/// The four explicit operations on an effect clock, by one name each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockStep {
    /// Sets both remaining and total duration to `Ticks`.
    Set(Ticks),
    /// Resets remaining duration back to the existing total duration.
    Refresh,
    /// Extends remaining duration by `Ticks`, growing total alongside it.
    Extend(Ticks),
    /// Leaves remaining and total duration unchanged.
    Hold,
}

impl ClockStep {
    /// Applies this clock operation to `(remaining, total)` without mutating external state.
    #[must_use]
    pub const fn advance(
        self,
        remaining: Option<Ticks>,
        total: Option<Ticks>,
    ) -> (Option<Ticks>, Option<Ticks>) {
        match self {
            Self::Set(ticks) => (Some(ticks), Some(ticks)),
            Self::Refresh => match total {
                Some(total) => (Some(total), Some(total)),
                None => (remaining, None),
            },
            Self::Extend(add) => match remaining {
                Some(left) => {
                    let next_left = Ticks::new(left.count().saturating_add(add.count()));
                    let next_total = match total {
                        Some(tot) => {
                            let grown = tot.count().saturating_add(add.count());
                            Ticks::new(if grown >= next_left.count() {
                                grown
                            } else {
                                next_left.count()
                            })
                        }
                        None => next_left,
                    };
                    (Some(next_left), Some(next_total))
                }
                None => (None, total),
            },
            Self::Hold => (remaining, total),
        }
    }
}

/// Explicit policy bundle required on every effect row (no implicit defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectPolicy {
    pub stack: StackPolicy,
    pub count: Count,
    pub clock: Clock,
    pub illusions: Inherit,
    pub breaks: BreakPolicy,
    pub resist: Resist,
    pub immunity: ImmunityPolicy,
    pub beat: TickSchedule,
}

/// Declarative effect-row projection (zero implicit defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectRow {
    pub id: EffectId,
    pub origin: Origin,
    pub stack: StackPolicy,
    pub count: Count,
    pub clock: Clock,
    pub illusions: Inherit,
    pub breaks: BreakPolicy,
    pub resist: Resist,
    pub immunity: ImmunityPolicy,
    pub beat: TickSchedule,
    pub no_health_bar: bool,
}

/// Which dispels take an effect off its wearer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispelClass {
    /// None does.
    Never,
    /// Every dispel does.
    Basic,
    /// Only a strong dispel does.
    Strong,
}

/// Whether debuff immunity holds off a harmful effect: one that is held off does nothing until the
/// immunity ends, and its time runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmunityPolicy {
    /// It is held off unless the ability or item that laid it pierces debuff immunity.
    AsInflictor,
    /// It works through debuff immunity, whatever laid it.
    Pierces,
    /// It is held off, though the ability or item that laid it pierces debuff immunity, and though an
    /// ally laid it.
    HeldOff,
    /// Only the states it puts its wearer in are held off: what it does to stats goes on.
    StatesHeldOff,
}

/// What happens to an existing effect when its wearer is broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakPolicy {
    /// Break gates the passive trigger. Already applied effects keep working.
    GateTrigger,
    /// The effect stays on the wearer but contributes nothing during Break.
    SuppressEffect,
}

/// Which team can learn that a visible unit wears an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectAudience {
    Public,
    WearerSide,
    CasterSide,
    WearerOrCasterSide,
    /// Never disclosed on the wire to either side (internal or hidden modifier).
    Hidden,
}

impl EffectAudience {
    pub fn includes(
        self,
        viewer: Team,
        wearer: Option<Team>,
        caster: impl FnOnce() -> Option<Team>,
    ) -> bool {
        match self {
            Self::Public => true,
            Self::WearerSide => wearer == Some(viewer),
            Self::CasterSide => caster() == Some(viewer),
            Self::WearerOrCasterSide => wearer == Some(viewer) || caster() == Some(viewer),
            Self::Hidden => false,
        }
    }
}

pub mod no_health_bar;
pub mod resist;

pub use no_health_bar::{
    NO_HEALTH_BAR_EFFECT_KEYS, NO_HEALTH_BAR_TEMPLATES, template_hides_health_bar,
};

/// How status resistance and debuff amplification treat the duration of an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resist {
    /// The target's status resistance and the caster's debuff amplification scale it.
    Scaled,
    /// It lasts as long as it was given: a countdown that fires a resisted effect later, a lifetime Dota fixes, or a
    /// pulse carrier whose beats are resisted one by one as they fire.
    Fixed,
}

/// One entry of the effect list.
#[derive(Clone, Copy, Debug)]
pub struct EffectDef {
    /// The id it answers to on the wire, which [`EFFECTS`] places it at.
    pub id: EffectId,
    /// Dota's internal name of the modifier it is, its line of the id
    /// registry; a `bota_` key for one Dota has no modifier for.
    pub key: &'static str,
    /// Whether it hurts whoever wears it: a debuff, apart from the buffs.
    pub harmful: bool,
    /// Whether the id is out of use for good: kept so that no other effect
    /// takes its number.
    pub retired: bool,
    /// Whether a basic dispel takes it off.
    pub dispellable: bool,
    /// Additional eligibility for strong dispels; basic dispels are always strong-dispellable.
    pub strong_dispellable: bool,
    /// Whether a hero keeps it through death, as Dota keeps a modifier that is
    /// not removed on death: what it has gathered.
    pub kept_through_death: bool,
    /// Whether an illusion spawned from a wearer inherits this modifier (e.g. Armlet Unholy Strength).
    pub illusions: Inherit,
    /// Whether Dota marks this modifier hidden from the buff bar.
    pub hidden: bool,
    /// Whether stock Dota shows this hidden modifier in the world (gesture, particle, sound,
    /// model/stance transform, or motion visual) so clients draw it without listing it on the
    /// buff bar.
    pub shown_in_world: bool,
    /// Declarative stacking policy on re-application.
    pub stack: StackPolicy,
    /// Declarative icon count policy.
    pub count: Count,
    /// Declarative clock policy.
    pub clock: Clock,
    pub immunity: ImmunityPolicy,
    pub tick_schedule: TickSchedule,
    pub break_policy: BreakPolicy,
    /// How status resistance, debuff amplification and buff duration amplification treat its duration.
    pub resist: Resist,
    /// Whether its allegiance (Friendly vs Hostile) is derived from caster-vs-target relation.
    pub dynamic_allegiance: bool,
    pub audience: EffectAudience,
    pub(crate) audience_declared: bool,
    /// Flying vision around an enemy wearer for the caster's team, in world units.
    pub caster_vision: u16,
    /// Whether the caster's team detects the wearer through invisibility.
    pub true_sight_target: bool,
    /// Whether whatever wears it is gone when it runs out, as Dota's
    /// `modifier_kill` and `modifier_illusion` end their units.
    pub ends_its_wearer: bool,
    /// Whether another side is told of it only while it sees where its
    /// wearer stands: what a building both sides always know of shows
    /// through the fog, but not this, as Dota draws a particle in the fog
    /// only for whoever sees its spot.
    pub sighted_only: bool,
    /// Whether periodic damage ticks from this effect carry `NO_CANCEL`
    /// (do not mute Blink Dagger or cancel breakable consumables).
    pub no_cancel: bool,
    /// Whether this effect hides its wearer's overhead health bar (`StatusFlags::NO_HEALTH_BAR`).
    pub no_health_bar: bool,
    /// Whether this effect runs its removal hook with `RemovalReason::Death` when its wearer dies.
    pub on_death_remove: bool,
    /// Whether this effect's `incoming_damage_bp` is evaluated conditionally at hit time rather
    /// than folded unconditionally into `Stats::damage_taken_bp`.
    pub hit_time_incoming_damage: bool,
    /// Whether the stats of whatever wears it go by who laid it as well: by what that one has learned, or by whether the
    /// wearer laid it itself.
    pub stats_read_source: bool,
    /// How it changes the stats of whatever wears it ([`crate::effect_stat`]).
    pub stat: Option<crate::StatTable>,
    /// The states it holds on whatever wears it, as Dota's modifier declares them.
    pub states: StateRow,
    /// Whether it has a say in where its wearer goes, or keeps it from going anywhere by itself. A stun, a fear and a
    /// taunt tell of that by their states.
    pub steers_movement: bool,
}

impl EffectDef {
    pub(crate) const fn with_audience(mut self, audience: EffectAudience) -> Self {
        self.audience = audience;
        self.audience_declared = true;
        self
    }

    pub(crate) const fn with_caster_sight(mut self, radius: u16, detect_target: bool) -> Self {
        self.caster_vision = radius;
        self.true_sight_target = detect_target;
        self
    }

    pub(crate) const fn with_no_cancel(mut self) -> Self {
        self.no_cancel = true;
        self
    }

    pub(crate) const fn with_on_death_remove(mut self) -> Self {
        self.on_death_remove = true;
        self
    }

    pub(crate) const fn with_hit_time_incoming_damage(mut self) -> Self {
        self.hit_time_incoming_damage = true;
        self
    }

    pub(crate) const fn with_stats_read_source(mut self) -> Self {
        self.stats_read_source = true;
        self
    }

    pub(crate) const fn with_stat(mut self, table: crate::StatTable) -> Self {
        self.stat = Some(table);
        self
    }

    pub(crate) const fn with_steers_movement(mut self) -> Self {
        self.steers_movement = true;
        self
    }

    pub(crate) const fn with_states(mut self, row: StateRow) -> Self {
        self.states = row;
        self
    }

    /// Which dispels take it off.
    pub const fn dispel_class(&self) -> DispelClass {
        if self.dispellable {
            DispelClass::Basic
        } else if self.strong_dispellable {
            DispelClass::Strong
        } else {
            DispelClass::Never
        }
    }

    /// Explicit stacking policy declared on this row.
    pub const fn stack_policy(&self) -> StackPolicy {
        self.stack
    }

    /// Whether this row maintains independent per-source instances.
    pub const fn is_per_source(&self) -> bool {
        matches!(self.stack, StackPolicy::PerSource)
    }

    /// Whether illusions inherit this effect on spawn.
    pub const fn inherited_by_illusions(&self) -> bool {
        matches!(self.illusions, Inherit::Yes)
    }

    /// Whether the effect key comes from Dota's `libserver.so` or an internal `bota_` key.
    pub const fn origin(&self) -> Origin {
        if let [b'b', b'o', b't', b'a', b'_', ..] = self.key.as_bytes() {
            Origin::Ours(self.key)
        } else {
            Origin::Game(self.key)
        }
    }

    /// Projects this effect definition into its declarative [`EffectRow`] view.
    pub const fn row(&self) -> EffectRow {
        EffectRow {
            id: self.id,
            origin: self.origin(),
            stack: self.stack,
            count: self.count,
            clock: self.clock,
            illusions: self.illusions,
            breaks: self.break_policy,
            resist: self.resist,
            immunity: self.immunity,
            beat: self.tick_schedule,
            no_health_bar: self.no_health_bar,
        }
    }
}

/// An effect of which every policy field must be supplied explicitly via [`EffectPolicy`].
const fn effect(
    id: u16,
    key: &'static str,
    harmful: bool,
    dispel: DispelClass,
    policy: EffectPolicy,
) -> EffectDef {
    EffectDef {
        id: EffectId(id),
        key,
        harmful,
        retired: false,
        dispellable: matches!(dispel, DispelClass::Basic),
        strong_dispellable: matches!(dispel, DispelClass::Strong),
        kept_through_death: false,
        illusions: policy.illusions,
        hidden: false,
        shown_in_world: false,
        stack: policy.stack,
        count: policy.count,
        clock: policy.clock,
        immunity: policy.immunity,
        tick_schedule: policy.beat,
        break_policy: policy.breaks,
        resist: policy.resist,
        dynamic_allegiance: false,
        audience: EffectAudience::Hidden,
        audience_declared: false,
        caster_vision: 0,
        true_sight_target: false,
        ends_its_wearer: false,
        sighted_only: false,
        no_cancel: false,
        no_health_bar: false,
        on_death_remove: false,
        hit_time_incoming_damage: false,
        stats_read_source: false,
        stat: None,
        states: StateRow::NONE,
        steers_movement: false,
    }
}

/// A buff no dispel takes off.
pub(crate) const fn buff(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    effect(id, key, false, DispelClass::Never, policy)
}

/// A buff a basic dispel takes off.
pub(crate) const fn fleeting(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    effect(id, key, false, DispelClass::Basic, policy)
}

/// A debuff no dispel takes off.
pub(crate) const fn debuff(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    effect(id, key, true, DispelClass::Never, policy)
}

/// A debuff a basic dispel takes off.
pub(crate) const fn dispellable_debuff(
    id: u16,
    key: &'static str,
    policy: EffectPolicy,
) -> EffectDef {
    effect(id, key, true, DispelClass::Basic, policy)
}

/// A debuff only a strong dispel takes off.
pub(crate) const fn strong_debuff(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    effect(id, key, true, DispelClass::Strong, policy)
}

/// A control that many abilities and items lay alike, as Dota's `modifier_stunned`: a short one
/// never ends a longer one early.
const fn shared_control(
    id: u16,
    key: &'static str,
    dispel: DispelClass,
    policy: EffectPolicy,
) -> EffectDef {
    effect(id, key, true, dispel, policy)
}

/// A count of what a hero has gathered, kept through its deaths.
pub(crate) const fn gathered(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    EffectDef {
        kept_through_death: true,
        ..buff(id, key, policy)
    }
}

/// A modifier no client is told of.
pub(crate) const fn hidden(id: u16, key: &'static str, policy: EffectPolicy) -> EffectDef {
    EffectDef {
        hidden: true,
        shown_in_world: false,
        audience: EffectAudience::Hidden,
        audience_declared: true,
        ..buff(id, key, policy)
    }
}

/// Non-hero effects (items, runes, creeps, neutrals, buildings, shared controls).
/// Hero effects live in each hero's `HeroEntry::effects`.
const COMMON_EFFECT_ROWS: &[EffectDef] = &[
    EffectDef {
        retired: true,
        ..buff(
            0,
            "bota_haste",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    fleeting(
        1,
        "modifier_flask_healing",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        2,
        "modifier_clarity_potion",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::clarity_potion),
    buff(
        3,
        "modifier_fountain_aura_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(90),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    shared_control(
        4,
        "modifier_stunned",
        DispelClass::Strong,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::STUNNED)),
    // Retired: no Dota modifier is a slow in general; each slow is its source's own.
    EffectDef {
        retired: true,
        ..dispellable_debuff(
            5,
            "bota_slowed",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    // Retired: the burn of the Ice Shaman's bomb is Dota's `modifier_ice_shaman_incendiary_bomb`.
    EffectDef {
        retired: true,
        ..debuff(
            6,
            "bota_burning",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    fleeting(
        7,
        "modifier_courier_burst",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        8,
        "modifier_courier_shield",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        9,
        "modifier_item_phase_boots_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::phase_boots_active),
    buff(
        13,
        "modifier_tower_armor_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        14,
        "modifier_flagbearer_creep_aura_effect",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::creep_stats::flagbearer_inspiration),
    dispellable_debuff(
        21,
        "modifier_item_blood_grenade_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::ImmediateAndFinal,
        },
    )
    .with_stat(crate::item_stats::blood_grenade),
    shared_control(
        22,
        "modifier_rooted",
        DispelClass::Basic,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::ROOTED)),
    shared_control(
        23,
        "modifier_disarmed",
        DispelClass::Basic,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::DISARMED)),
    shared_control(
        24,
        "modifier_break",
        DispelClass::Basic,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::BROKEN)),
    EffectDef {
        retired: true,
        ..buff(
            25,
            "modifier_kobold_disarm",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        26,
        "modifier_kobold_taskmaster_speed_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::kobold_speed_aura),
    dispellable_debuff(
        27,
        "modifier_gnoll_assassin_envenomed_weapon_poison",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::gnoll_envenomed_weapon),
    dispellable_debuff(
        28,
        "modifier_ghost_frost_attack_slow",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::ghost_frost_attack),
    buff(
        29,
        "modifier_mudgolem_cloak_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::cloak_aura),
    dispellable_debuff(
        30,
        "modifier_giant_wolf_intimidate",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        31,
        "modifier_alpha_wolf_command_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::alpha_wolf_command_aura),
    buff(
        32,
        "modifier_forest_troll_high_priest_mana_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::mana_aura),
    buff(
        33,
        "modifier_satyr_hellcaller_unholy_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::unholy_aura),
    debuff(
        34,
        "modifier_mud_golem_rock_destroy",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        35,
        "modifier_centaur_khan_endurance_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::swiftness_aura),
    fleeting(
        36,
        "modifier_furbolg_enrage_attack_speed",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::death_throe_rush),
    dispellable_debuff(
        37,
        "modifier_polar_furbolg_ursa_warrior_thunder_clap",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::thunder_clap),
    fleeting(
        38,
        "modifier_furbolg_enrage_damage",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::death_throe_power),
    buff(
        39,
        "modifier_enraged_wildkin_toughness_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::toughness_aura),
    debuff(
        40,
        "modifier_black_drake_magic_amplification",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::magic_amplification_aura),
    buff(
        41,
        "modifier_black_dragon_dragonhide_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::dragonhide_aura),
    debuff(
        42,
        "modifier_ancient_rock_golem_weakening",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::weakening_aura),
    buff(
        43,
        "modifier_granite_golem_hp_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        44,
        "modifier_big_thunder_lizard_wardrums_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::wardrums_aura),
    dispellable_debuff(
        45,
        "modifier_big_thunder_lizard_slam",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::thunder_lizard_slam),
    fleeting(
        46,
        "modifier_big_thunder_lizard_frenzy",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::thunder_lizard_frenzy),
    buff(
        47,
        "modifier_frostbitten_golem_time_warp_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        48,
        "modifier_spawnlord_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::prowler_aura),
    dispellable_debuff(
        49,
        "modifier_spawnlord_master_stomp",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::desecrate),
    dispellable_debuff(
        50,
        "modifier_spawnlord_master_freeze_root",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::ROOTED)),
    buff(
        51,
        "modifier_frogmen_riverborn_aura_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::riverborn_aura),
    buff(
        52,
        "modifier_hill_troll_rally",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::hill_troll_rally),
    debuff(
        53,
        "modifier_tornado_tempest_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::tornado_tempest),
    fleeting(
        54,
        "modifier_frogmen_water_bubble",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        55,
        "modifier_satyr_trickster_purge",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::satyr_purge),
    buff(
        56,
        "modifier_fountain_glyph",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(3),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        59,
        "modifier_backdoor_protection_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        audience: EffectAudience::WearerSide,
        ends_its_wearer: true,
        ..buff(
            60,
            "modifier_illusion",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        ends_its_wearer: true,
        ..buff(
            61,
            "modifier_kill",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    hidden(
        62,
        "modifier_neutral_upgrade",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        63,
        "modifier_courier_flying",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(
        State::FLYING_MOVEMENT.union(State::FLYING_VISION),
    )),
    // The protection of a hero respawned in its fountain: it can neither be hurt nor swing, nor be attacked.
    buff(
        64,
        "modifier_fountain_invulnerability",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(
        State::INVULNERABLE
            .union(State::DISARMED)
            .union(State::ETHEREAL),
    )),
    hidden(
        65,
        "modifier_fountain_passive",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        66,
        "modifier_fountain_fury_swipes_damage_increase",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::Pierces,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        sighted_only: true,
        ..buff(
            67,
            "modifier_lamp_on",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        sighted_only: true,
        ..buff(
            68,
            "modifier_lamp_off",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        69,
        "modifier_watch_tower_invulnerable",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    // Retired: a Shrine holding its experience wears Dota's `modifier_xp_fountain_aura`.
    EffectDef {
        retired: true,
        ..buff(
            70,
            "bota_shrine_ready",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    fleeting(
        71,
        "modifier_rune_haste",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        72,
        "modifier_rune_doubledamage",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        73,
        "modifier_rune_arcane",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        74,
        "modifier_rune_regen",
        EffectPolicy {
            stack: StackPolicy::Multiple,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        75,
        "modifier_rune_invis",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        76,
        "modifier_rune_shield",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        77,
        "modifier_bottle_regeneration",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::bottle_regeneration),
    dispellable_debuff(
        78,
        "modifier_blight_stone_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        79,
        "modifier_item_orb_of_venom_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        80,
        "modifier_orb_of_frost_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        81,
        "modifier_aegis_regen",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        82,
        "modifier_roshan_devotion",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        83,
        "modifier_roshan_inherent_buffs",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        84,
        "modifier_roshan_devotion_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        85,
        "modifier_roshan_spell_block",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        86,
        "modifier_roshan_slam",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    shared_control(
        87,
        "modifier_bashed",
        DispelClass::Strong,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        88,
        "modifier_roshan_revengeroar_windup",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        89,
        "modifier_roshan_revengeroar_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        90,
        "modifier_roshan_revengeroar_disarm",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        91,
        "modifier_roshan_revengeroar",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    shared_control(
        92,
        "modifier_silence",
        DispelClass::Basic,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::SILENCED)),
    debuff(
        93,
        "modifier_roshan_grab",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        94,
        "modifier_roshan_grab_thrown",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        95,
        "modifier_roshan_moving",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        96,
        "modifier_knockback",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        97,
        "modifier_roshan_moving_knockback_timeout",
        EffectPolicy {
            stack: StackPolicy::PerSource,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        dynamic_allegiance: true,
        ..fleeting(
            98,
            "modifier_ghost_state",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    }
    .with_stat(crate::item_stats::ghost_form),
    // Both gates glow while a warp is channelled through either [Liquipedia
    // and the Dota 2 Wiki, Twin Gate: "the other Twin Gate plays its
    // channeling animation and channeling sounds as well"]; each glow is seen
    // by whoever sees that gate: "Twin Gates are always visible through the
    // Fog of War, though enemies cannot see when a Twin Gate gets used without
    // having vision over them" [Liquipedia, Buildings/Neutral Buildings]. A
    // side watching the exit sees it glow, not who channels.
    EffectDef {
        sighted_only: true,
        ..buff(
            99,
            "modifier_twin_gate_fx",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Endless,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        101,
        "modifier_item_headdress_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::headdress_aura),
    EffectDef {
        retired: true,
        ..buff(
            102,
            "modifier_item_ring_of_basilius_aura",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        103,
        "modifier_item_buckler_effect",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        104,
        "modifier_item_mekansm_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        105,
        "modifier_item_mekansm_noheal",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        106,
        "modifier_item_ancient_janggo_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::ancient_janggo_aura),
    EffectDef {
        dispellable: true,
        ..buff(
            107,
            "modifier_item_ancient_janggo_active",
            EffectPolicy {
                stack: StackPolicy::PerSource,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    }
    .with_stat(crate::item_stats::ancient_janggo_active),
    buff(
        108,
        "modifier_item_pipe_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        109,
        "modifier_item_pipe_barrier",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        110,
        "modifier_item_pipe_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        111,
        "modifier_item_guardian_greaves_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    hidden(
        112,
        "modifier_item_guardian_greaves_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..buff(
            113,
            "modifier_item_assault_positive_armor",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    debuff(
        114,
        "modifier_item_assault_negative_armor",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::assault_negative_armor),
    buff(
        115,
        "modifier_item_vladmir_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        116,
        "modifier_item_radiance_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        117,
        "modifier_item_shivas_guard_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::shivas_guard_aura),
    dispellable_debuff(
        118,
        "modifier_item_shivas_guard_blast",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::shivas_guard_blast),
    buff(
        119,
        "modifier_item_boots_of_bearing_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::boots_of_bearing_aura),
    EffectDef {
        dispellable: true,
        ..buff(
            120,
            "modifier_item_boots_of_bearing_active",
            EffectPolicy {
                stack: StackPolicy::PerSource,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    }
    .with_stat(crate::item_stats::boots_of_bearing_active),
    EffectDef {
        retired: true,
        ..buff(
            121,
            "modifier_item_boots_of_bearing_active_bonus",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    // Retired: the spell immunity a cheat grants is Dota's `modifier_black_king_bar_immune`.
    EffectDef {
        retired: true,
        ..hidden(
            122,
            "bota_spell_immunity",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    debuff(
        123,
        "modifier_item_crellas_crozier_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        124,
        "modifier_item_crellas_crozier_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        125,
        "modifier_item_crellas_crozier_movespeed_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        126,
        "modifier_item_crellas_crozier_movespeed_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        127,
        "modifier_odobenus_blight_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::odobenus_blight),
    debuff(
        128,
        "modifier_eimermole_miners",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::miners_aura),
    debuff(
        129,
        "modifier_ogre_seal_pup_disapproval",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::seal_disapproval_aura),
    dispellable_debuff(
        130,
        "modifier_eimermole_miners_slam_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::miners_slam),
    dispellable_debuff(
        131,
        "modifier_warpine_raider_seed_shot_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::seed_shot_slow),
    dispellable_debuff(
        132,
        "modifier_ogre_seal_flop_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::seal_flop_slow),
    EffectDef {
        audience: EffectAudience::WearerSide,
        ..buff(
            133,
            "modifier_smoke_of_deceit",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    }
    .with_stat(crate::item_stats::smoke_of_deceit)
    .with_states(StateRow::always(
        State::INVISIBLE.union(State::TRUESIGHT_IMMUNE),
    )),
    buff(
        134,
        "modifier_item_kobold_cup",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        135,
        "modifier_item_ash_legion_shield",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..debuff(
            136,
            "bota_item_ash_legion_shield_slow",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            171,
            "modifier_item_orb_of_corrosion_debuff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        172,
        "modifier_item_satanic_unholy",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        crate::ITEM_DEBUFF_IMMUNITY_EFFECT.0,
        "modifier_black_king_bar_immune",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(
        State::DEBUFF_IMMUNE.union(State::MAGIC_IMMUNE),
    )),
    buff(
        174,
        "modifier_item_blade_mail_reflect",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        175,
        "modifier_item_bloodstone_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        176,
        "modifier_item_bloodstone_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        177,
        "modifier_item_ristuls_devotion_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        178,
        "modifier_item_veil_of_discord_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        179,
        "modifier_item_mask_of_madness_berserk",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        180,
        "modifier_item_crimson_guard_extra",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        181,
        "modifier_item_crimson_guard_nostack",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        182,
        "modifier_item_pavise_shield",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        183,
        "modifier_item_solar_crest_armor_addition",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    strong_debuff(
        184,
        "modifier_heavens_halberd_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        185,
        "modifier_rod_of_atos_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    strong_debuff(
        crate::SCYTHE_HEX_EFFECT.0,
        "modifier_sheepstick_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..buff(
            187,
            "modifier_abyssal_blade_stun",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    dispellable_debuff(
        188,
        "modifier_orchid_malevolence_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        189,
        "modifier_bloodthorn_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        190,
        "modifier_item_ethereal_blade_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        191,
        "modifier_item_nullifier_mute",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        192,
        "modifier_item_soul_ring_buff",
        EffectPolicy {
            stack: StackPolicy::Multiple,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        193,
        "modifier_item_skadi_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        194,
        "modifier_desolator_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    gathered(
        195,
        "modifier_item_desolator_soul_stealer",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        196,
        "modifier_item_mage_slayer_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        197,
        "modifier_item_witch_blade_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..buff(
            198,
            "modifier_item_devastator_slow",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            199,
            "modifier_item_devastator_reduce_magic_resistance",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    dispellable_debuff(
        200,
        "modifier_item_hydras_breath_poison",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        201,
        "modifier_item_diffusal_blade_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::diffusal_blade_slow),
    fleeting(
        202,
        "modifier_item_disperser_movespeed_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        203,
        "modifier_echo_sabre_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::echo_sabre_slow),
    fleeting(
        204,
        "modifier_item_swift_blink_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::swift_blink),
    dispellable_debuff(
        205,
        "modifier_item_overwhelming_blink_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::overwhelming_blink),
    fleeting(
        206,
        "modifier_item_hurricane_pike_range",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        dynamic_allegiance: true,
        ..fleeting(
            207,
            "modifier_eul_cyclone",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Fixed,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        dynamic_allegiance: true,
        ..fleeting(
            208,
            "modifier_wind_waker",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Fixed,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        209,
        "modifier_item_sphere_target",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        210,
        "modifier_item_lotus_orb_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        211,
        "modifier_item_shadow_amulet_fade",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::shadow_amulet_fade),
    fleeting(
        212,
        "modifier_item_glimmer_cape_fade",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::glimmer_cape_fade),
    buff(
        213,
        "modifier_item_invisibility_edge_windwalk",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::shadow_blade_windwalk),
    // Silver Edge phases its user from the start of the fade; Shadow Blade only once it hides.
    buff(
        214,
        "modifier_item_silver_edge_windwalk",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::silver_edge_windwalk)
    .with_states(StateRow::always(State::PHASED)),
    dispellable_debuff(
        215,
        "modifier_item_dustofappearance",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::dust_of_appearance),
    dispellable_debuff(
        216,
        "modifier_item_caduceus_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::caduceus_slow),
    fleeting(
        217,
        "modifier_item_caduceus_haste",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::caduceus_haste),
    fleeting(
        218,
        "modifier_item_urn_heal",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        219,
        "modifier_item_urn_damage",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        220,
        "modifier_item_spirit_vessel_heal",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::spirit_vessel_heal),
    dispellable_debuff(
        221,
        "modifier_item_spirit_vessel_damage",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::spirit_vessel_damage),
    EffectDef {
        retired: true,
        ..buff(
            222,
            "modifier_item_holy_locket_buff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    dispellable_debuff(
        223,
        "modifier_item_phylactery_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::phylactery_slow),
    dispellable_debuff(
        224,
        "modifier_item_bloodslinger_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::ImmediateAndFinal,
        },
    )
    .with_stat(crate::item_stats::bloodslinger),
    fleeting(
        225,
        "modifier_item_essence_distiller_heal",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        226,
        "modifier_item_essence_distiller_damage",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_caster_sight(200, true),
    EffectDef {
        retired: true,
        ..buff(
            227,
            "modifier_item_consecrated_wraps_barrier",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    // The split: the caster leaves the world for a moment, stunned, and comes back among its images.
    buff(
        228,
        "modifier_manta_phase",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(
        State::STUNNED
            .union(State::INVULNERABLE)
            .union(State::OUT_OF_GAME)
            .union(State::HIDDEN_BODY)
            .union(State::CONCEALED)
            .union(State::TRUESIGHT_IMMUNE)
            .union(State::PHASED),
    )),
    buff(
        229,
        "modifier_item_armlet_unholy_strength",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::Yes,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::unholy_strength),
    fleeting(
        230,
        "modifier_item_aeon_disk_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        231,
        "modifier_dominated",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::dominated),
    EffectDef {
        retired: true,
        ..buff(
            232,
            "modifier_meteor_hammer_burn",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    fleeting(
        233,
        "modifier_item_mjollnir_static",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        234,
        "modifier_item_consecrated_wraps_speed_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::consecrated_wraps_speed),
    dispellable_debuff(
        235,
        "modifier_item_starforge_frostfire_burn",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::starforge_frostfire_burn),
    buff(
        966,
        "modifier_miniboss_unyielding_shield",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        967,
        "modifier_miniboss_reflect",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        968,
        "modifier_miniboss_alleviation_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        969,
        "modifier_miniboss_radiance",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1040,
        "modifier_tango_heal",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::tango_heal),
    fleeting(
        1041,
        "modifier_item_balmhook_protection",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::balmhook_protection),
    EffectDef {
        retired: true,
        ..buff(
            1042,
            "modifier_royale_with_cheese",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        1043,
        "modifier_item_seeds_of_serenity_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1044,
        "modifier_temp_attack_speed_boosted",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::echo_sabre_haste),
    buff(
        1045,
        "modifier_kez_katana",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1046,
        "modifier_largo_frogling",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1047,
        "modifier_largo_amphibian_rhapsody_encore",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    gathered(
        1049,
        "modifier_ringmaster_dark_carnival_souvenirs",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    gathered(
        1050,
        "modifier_foragers_kit",
        EffectPolicy {
            stack: StackPolicy::Multiple,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::foragers_stats),
    fleeting(
        1108,
        "modifier_foragers_health_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    // An upgrade of the seat, shown on its bodies.
    buff(
        1110,
        "modifier_item_moon_shard_consumed",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    strong_debuff(
        1051,
        "modifier_frogmen_arm_of_the_deep_stun",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::STUNNED)),
    buff(
        1052,
        "modifier_dawnbreaker_luminosity",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Unverified,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    strong_debuff(
        1053,
        "modifier_skypiercer_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1054,
        "modifier_item_helm_of_the_hivemind",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::helm_of_the_hivemind),
    dispellable_debuff(
        1055,
        "modifier_item_jidi_pollen_bag",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::ImmediateAndFinal,
        },
    ),
    fleeting(
        1056,
        "modifier_idol_of_screeauk",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1057,
        "modifier_black_dragon_fireball_burn",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1058,
        "modifier_stacked_neutral",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1059,
        "modifier_fel_beast_haunt",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1060,
        "modifier_item_vile_phial_counter",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1061,
        "modifier_gungnir_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        1062,
        "modifier_ceremonial_robe_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        1063,
        "modifier_metamorphic_mandible_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1064,
        "modifier_item_crippling_crossbow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        1065,
        "modifier_item_vile_phial_poison",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..buff(
            399,
            "modifier_undying_tombstone_bunker_friendly",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..debuff(
            400,
            "modifier_undying_tombstone_bunker_cooldown",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        1068,
        "modifier_necronomicon_archer_aura",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::necronomicon_archer_aura),
    EffectDef {
        retired: true,
        ..buff(
            1071,
            "modifier_item_mana_draught_regeneration",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        1072,
        "modifier_harpy_scout_take_off",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::harpy_take_off),
    // Retired: Dota's own generic `modifier_muted` takes its place.
    EffectDef {
        retired: true,
        ..dispellable_debuff(
            1073,
            "bota_muted",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    dispellable_debuff(
        1074,
        "modifier_item_stormcrafter_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::stormcrafter_slow),
    dispellable_debuff(
        1075,
        "modifier_item_rattlecage_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::rattlecage_slow),
    dispellable_debuff(
        1076,
        "modifier_ogre_magi_frost_armor_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::ogre_frost_armor_slow),
    dispellable_debuff(
        1078,
        "modifier_creep_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::creep_stats::creep_slow),
    buff(
        1079,
        "modifier_creep_haste",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::creep_stats::creep_haste),
    buff(
        1080,
        "modifier_phased",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::PHASED)),
    dispellable_debuff(
        1081,
        "modifier_ice_shaman_incendiary_bomb",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::ImmediateAndFinal,
        },
    ),
    shared_control(
        1082,
        "modifier_muted",
        DispelClass::Basic,
        EffectPolicy {
            stack: StackPolicy::PerInflictor,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::MUTED)),
    // The Shrine itself wears it while it holds experience (Dota keeps the modifier on the
    // Shrine's thinker for good, with one stack while the Shrine holds experience).
    EffectDef {
        sighted_only: true,
        ..buff(
            1083,
            "modifier_xp_fountain_aura",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Endless,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    // Retired: Spectre's free pathing is worn as `modifier_spectre_spectral_dagger_path_phased`,
    // `modifier_spectre_shadow_step_illusion`, `modifier_spectre_haunt` and
    // `modifier_spectre_reality`, as Dota names it.
    EffectDef {
        retired: true,
        ..hidden(
            737,
            "bota_spectral_dagger_free_pathing",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    // Retired: the wolf's invisibility breaking is the wolf's own state, not an effect of Dota's.
    EffectDef {
        retired: true,
        ..hidden(
            866,
            "bota_lycan_wolf_fade",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    dispellable_debuff(
        1112,
        "modifier_necronomicon_archer_purge",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::necronomicon_archer_purge),
    fleeting(
        1113,
        "modifier_ogre_magi_frost_armor",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::neutral_stats::ogre_frost_armor),
    dispellable_debuff(
        1114,
        "modifier_radigull_eggstremism_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::SILENCED)),
    buff(
        1115,
        "modifier_forest_troll_high_priest_heal_amp_bonus",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        1116,
        "modifier_kobold_tunneler_prospecting_aura_money",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    debuff(
        1117,
        "modifier_enraged_wildkin_hurricane",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        retired: true,
        ..buff(
            169,
            "modifier_witchdoctor_voodoo_switcheroo",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            246,
            "modifier_necrolyte_reapers_scythe_kill_counter",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            248,
            "modifier_necrolyte_death_seeker",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            283,
            "modifier_slark_essence_shift_buff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            358,
            "modifier_mars_dauntless",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            359,
            "modifier_mars_arena_of_blood_regen",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            398,
            "modifier_undying_tombstone_zombie_modifier",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            418,
            "modifier_chaos_knight_armageddon_speed",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            446,
            "modifier_drow_ranger_glacier_hilltop_buff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            447,
            "modifier_drow_ranger_trueshot_aura",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            475,
            "modifier_tusk_ice_shards_slow",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            531,
            "modifier_centaur_work_horse",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            532,
            "modifier_centaur_cart",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            544,
            "modifier_leshrac_greater_lightning_storm",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            545,
            "modifier_leshrac_greater_lightning_storm_debuff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            549,
            "modifier_bristleback_bristleback_active",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            564,
            "modifier_alchemist_scepter_synth",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            599,
            "modifier_disruptor_thunder_strike_slow",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            610,
            "modifier_hoodwink_boomerang_mark",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            639,
            "modifier_pugna_decrepify_ally",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            663,
            "modifier_shredder_reactive_armor_stack",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            675,
            "modifier_silencer_brain_drain_loss",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            688,
            "modifier_winter_wyvern_eldwurms_edda",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            723,
            "modifier_rattletrap_overclocking_debuff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            726,
            "modifier_rattletrap_armor_power_chainmail",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            785,
            "modifier_void_spirit_resonant_pulse_silence",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            817,
            "modifier_grimstroke_dark_portrait_buff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            834,
            "modifier_troll_warlord_fervor_stacks",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            838,
            "modifier_phantom_lancer_doppelwalk_phase",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            849,
            "modifier_naga_siren_mirror_image_invuln",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            901,
            "modifier_keeper_of_the_light_will_o_wisp_beacon",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            904,
            "modifier_elder_titan_ancestral_spirit_immunity",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            952,
            "modifier_earth_spirit_stone_caller_buff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            965,
            "modifier_earth_spirit_petrify_enemy",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            982,
            "modifier_kez_sai_stance",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            983,
            "modifier_kez_switch_weapons_katana_bonus",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            984,
            "modifier_kez_switch_weapons_sai_bonus",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            986,
            "modifier_kez_grappling_claw_debuff",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            987,
            "modifier_kez_kazurai_katana_bleed",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            988,
            "modifier_kez_raptor_dance",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            1006,
            "modifier_arc_warden_magnetic_field",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            1030,
            "modifier_brewmaster_liquid_courage",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    EffectDef {
        retired: true,
        ..buff(
            1034,
            "modifier_brewmaster_fire_phase",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Unverified,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    buff(
        EffectId::RING_OF_BASILIUS_AURA.0,
        "modifier_item_ring_of_basilius_effect",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::ASSAULT_POSITIVE_ARMOR.0,
        "modifier_item_assault_positive",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::assault_positive_armor),
    dispellable_debuff(
        EffectId::ORB_OF_CORROSION_DEBUFF.0,
        "modifier_orb_of_corrosion_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        EffectId::DEVASTATOR_MAGIC_RESIST.0,
        "modifier_devastator_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        EffectId::HOLY_LOCKET_BUFF.0,
        "modifier_holy_locket_active_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Aura {
                linger: dotaoss_proto::Ticks::new(15),
            },
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        EffectId::CONSECRATED_WRAPS_BARRIER.0,
        "modifier_item_consecrated_wraps_auto_barrier",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        EffectId::METEOR_HAMMER_BURN.0,
        "modifier_item_meteor_hammer_burn",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        kept_through_death: true,
        ..buff(
            EffectId::ROYALE_WITH_CHEESE_SHIELD.0,
            "modifier_item_royale_with_cheese",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    },
    fleeting(
        EffectId::MANA_DRAUGHT.0,
        "modifier_mana_draught_regeneration",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    EffectDef {
        dynamic_allegiance: true,
        ..fleeting(
            EffectId::ETHEREAL_BLADE_ETHEREAL.0,
            "modifier_item_ethereal_blade_ethereal",
            EffectPolicy {
                stack: StackPolicy::Replace,
                count: Count::None,
                clock: Clock::Timed,
                illusions: Inherit::No,
                breaks: BreakPolicy::GateTrigger,
                resist: Resist::Scaled,
                immunity: ImmunityPolicy::AsInflictor,
                beat: TickSchedule::AfterInterval,
            },
        )
    }
    .with_stat(crate::item_stats::ghost_form),
    gathered(
        EffectId::FORAGERS_NUTS_CONSUMED.0,
        "modifier_item_foragers_nuts_consumed",
        EffectPolicy {
            stack: StackPolicy::Multiple,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::foragers_stats),
    buff(
        EffectId::BERSERKERS_SABATONS_ACTIVE.0,
        "modifier_item_berserkers_sabatons_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::Yes,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::unholy_strength),
    fleeting(
        EffectId::POLLIWOG_CHARM_BUFF.0,
        "modifier_item_polliwog_charm_buff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    dispellable_debuff(
        EffectId::HARPOON_SLOW.0,
        "modifier_item_harpoon_slow",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_stat(crate::item_stats::echo_sabre_slow),
    dispellable_debuff(
        EffectId::FALLEN_SKY_BURN.0,
        "modifier_item_fallen_sky_burn",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::MINOTAUR_HORN_IMMUNE.0,
        "modifier_minotaur_horn_immune",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(
        State::DEBUFF_IMMUNE.union(State::MAGIC_IMMUNE),
    )),
    debuff(
        EffectId::SILVER_EDGE_DEBUFF.0,
        "modifier_silver_edge_debuff",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    )
    .with_states(StateRow::always(State::BROKEN)),
    buff(
        EffectId::CADUCEUS_ENEMY_COOLDOWN.0,
        "modifier_item_caduceus_enemy_cooldown",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::CADUCEUS_ALLY_COOLDOWN.0,
        "modifier_item_caduceus_ally_cooldown",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::HARMONIZER_BUFF.0,
        "modifier_item_harmonizer",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    fleeting(
        EffectId::SPELLSLINGER_RESTORE.0,
        "modifier_spellslinger_restore",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::POGO_STICK_ACTIVE.0,
        "modifier_item_pogostick_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Hidden,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::PROPHETS_PENDULUM_DEBT.0,
        "modifier_item_prophets_pendulum",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::Stacks { most: u16::MAX },
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::RED_LEDGER_BOUNTY.0,
        "modifier_item_red_ledger_bounty",
        EffectPolicy {
            stack: StackPolicy::Multiple,
            count: Count::None,
            clock: Clock::Endless,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::OGRE_SEAL_FLOP.0,
        "modifier_ogre_seal_flop",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Hidden,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::BLACK_DRAGON_FIREBALL_DIVE.0,
        "modifier_black_dragon_fireball_dive",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::FORCE_STAFF_ACTIVE.0,
        "modifier_item_forcestaff_active",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Hidden,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
    buff(
        EffectId::HARPOON_PULL.0,
        "modifier_item_harpoon_pull",
        EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Hidden,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Fixed,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        },
    ),
];

const fn hero_effect_count() -> usize {
    let mut count = 0;
    let mut at = 0;
    while at < REGISTERED_HEROES.len() {
        count += REGISTERED_HEROES[at].effects.len();
        at += 1;
    }
    count
}

/// How many effect ids the protocol has ever handed out, retired ones
/// included: every table indexed by [`EffectId`] is this long.
pub const EFFECT_COUNT: usize = COMMON_EFFECT_ROWS.len() + hero_effect_count();

/// Explicit per-effect visibility classification (no silent default audience).
#[derive(Clone, Copy)]
enum EffectVisibilitySpec {
    /// Visible on the buff bar to both sides.
    Public,
    /// Visible on the buff bar only to the wearer's side.
    WearerSide,
    /// Visible on the buff bar only to the caster's side.
    CasterSide,
    /// Hidden from both sides on the wire.
    Hidden,
    /// Hidden non-visual modifier restricted strictly to the wearer's side.
    HiddenWearerSide,
    /// Hidden from the buff bar but rendered in the world for both sides.
    HiddenShownInWorldPublic,
    /// Hidden from the buff bar but rendered in the world for the caster's side.
    HiddenShownInWorldCasterSide,
    /// Hidden from the buff bar but rendered in the world for the wearer's or caster's side.
    HiddenShownInWorldWearerOrCasterSide,
}

/// Explicit visibility table for every live effect that does not set `.with_audience(...)`
/// directly on its row, ordered by ascending [`EffectId`].
const EFFECT_VISIBILITY_BY_KEY: &[(&str, EffectVisibilitySpec)] = &[
    ("modifier_flask_healing", EffectVisibilitySpec::Public),
    ("modifier_clarity_potion", EffectVisibilitySpec::Public),
    ("modifier_fountain_aura_buff", EffectVisibilitySpec::Public),
    ("modifier_stunned", EffectVisibilitySpec::Public),
    ("modifier_courier_burst", EffectVisibilitySpec::Public),
    ("modifier_courier_shield", EffectVisibilitySpec::Public),
    (
        "modifier_item_phase_boots_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_pudge_innate_graft_flesh",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nevermore_necromastery",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_nevermore_presence", EffectVisibilitySpec::Public),
    ("modifier_tower_armor_bonus", EffectVisibilitySpec::Public),
    (
        "modifier_flagbearer_creep_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nevermore_shadowraze_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pudge_rot", EffectVisibilitySpec::Public),
    (
        "modifier_nevermore_requiem_fear",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nevermore_requiem_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_nevermore_frenzy", EffectVisibilitySpec::Public),
    (
        "modifier_nevermore_feast_of_souls_linger",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_blood_grenade_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rooted", EffectVisibilitySpec::Public),
    ("modifier_disarmed", EffectVisibilitySpec::Public),
    ("modifier_break", EffectVisibilitySpec::Public),
    (
        "modifier_kobold_taskmaster_speed_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_gnoll_assassin_envenomed_weapon_poison",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ghost_frost_attack_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mudgolem_cloak_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_giant_wolf_intimidate",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alpha_wolf_command_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_forest_troll_high_priest_mana_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_satyr_hellcaller_unholy_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mud_golem_rock_destroy",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_centaur_khan_endurance_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furbolg_enrage_attack_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_polar_furbolg_ursa_warrior_thunder_clap",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furbolg_enrage_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enraged_wildkin_toughness_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_black_drake_magic_amplification",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_black_dragon_dragonhide_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ancient_rock_golem_weakening",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_granite_golem_hp_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_big_thunder_lizard_wardrums_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_big_thunder_lizard_slam",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_big_thunder_lizard_frenzy",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_frostbitten_golem_time_warp_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spawnlord_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spawnlord_master_stomp",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spawnlord_master_freeze_root",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_frogmen_riverborn_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_hill_troll_rally", EffectVisibilitySpec::Public),
    (
        "modifier_tornado_tempest_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_frogmen_water_bubble",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_satyr_trickster_purge",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_fountain_glyph", EffectVisibilitySpec::Public),
    (
        "modifier_pudge_flesh_heap_block",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pudge_dismember", EffectVisibilitySpec::Public),
    (
        "modifier_backdoor_protection_active",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_illusion", EffectVisibilitySpec::WearerSide),
    (
        "modifier_kill",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_courier_flying",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_fountain_invulnerability",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_fountain_fury_swipes_damage_increase",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lamp_on", EffectVisibilitySpec::Public),
    ("modifier_lamp_off", EffectVisibilitySpec::Public),
    (
        "modifier_watch_tower_invulnerable",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rune_haste", EffectVisibilitySpec::Public),
    ("modifier_rune_doubledamage", EffectVisibilitySpec::Public),
    ("modifier_rune_arcane", EffectVisibilitySpec::Public),
    ("modifier_rune_regen", EffectVisibilitySpec::Public),
    ("modifier_rune_invis", EffectVisibilitySpec::Public),
    ("modifier_rune_shield", EffectVisibilitySpec::Public),
    ("modifier_bottle_regeneration", EffectVisibilitySpec::Public),
    ("modifier_blight_stone_buff", EffectVisibilitySpec::Public),
    (
        "modifier_item_orb_of_venom_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_orb_of_frost_debuff", EffectVisibilitySpec::Public),
    ("modifier_aegis_regen", EffectVisibilitySpec::Public),
    ("modifier_roshan_devotion", EffectVisibilitySpec::Public),
    ("modifier_roshan_slam", EffectVisibilitySpec::Public),
    ("modifier_bashed", EffectVisibilitySpec::Public),
    (
        "modifier_roshan_revengeroar_disarm",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_roshan_revengeroar", EffectVisibilitySpec::Public),
    ("modifier_silence", EffectVisibilitySpec::Public),
    ("modifier_roshan_grab", EffectVisibilitySpec::Public),
    ("modifier_roshan_grab_thrown", EffectVisibilitySpec::Public),
    ("modifier_roshan_moving", EffectVisibilitySpec::Public),
    ("modifier_knockback", EffectVisibilitySpec::Public),
    ("modifier_ghost_state", EffectVisibilitySpec::Public),
    (
        "modifier_twin_gate_fx",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_item_headdress_aura", EffectVisibilitySpec::Public),
    ("modifier_item_buckler_effect", EffectVisibilitySpec::Public),
    ("modifier_item_mekansm_aura", EffectVisibilitySpec::Public),
    ("modifier_item_mekansm_noheal", EffectVisibilitySpec::Public),
    (
        "modifier_item_ancient_janggo_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_ancient_janggo_active",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_pipe_aura", EffectVisibilitySpec::Public),
    ("modifier_item_pipe_barrier", EffectVisibilitySpec::Public),
    ("modifier_item_pipe_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_item_guardian_greaves_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_assault_negative_armor",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_vladmir_aura", EffectVisibilitySpec::Public),
    (
        "modifier_item_radiance_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_shivas_guard_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_shivas_guard_blast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_boots_of_bearing_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_boots_of_bearing_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crellas_crozier_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crellas_crozier_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crellas_crozier_movespeed_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crellas_crozier_movespeed_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_odobenus_blight_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_eimermole_miners", EffectVisibilitySpec::Public),
    (
        "modifier_ogre_seal_pup_disapproval",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_eimermole_miners_slam_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_warpine_raider_seed_shot_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ogre_seal_flop_slow", EffectVisibilitySpec::Public),
    ("modifier_smoke_of_deceit", EffectVisibilitySpec::WearerSide),
    ("modifier_item_kobold_cup", EffectVisibilitySpec::Public),
    (
        "modifier_item_ash_legion_shield",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pudge_swallow_hide", EffectVisibilitySpec::Public),
    ("modifier_sven_warcry", EffectVisibilitySpec::Public),
    (
        "modifier_sven_warcry_barrier",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_sven_gods_strength", EffectVisibilitySpec::Public),
    (
        "modifier_sven_stormbolt_hide",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_lion_impale", EffectVisibilitySpec::Public),
    ("modifier_lion_voodoo", EffectVisibilitySpec::Public),
    ("modifier_lion_mana_drain", EffectVisibilitySpec::Public),
    (
        "modifier_lion_mana_drain_immunity",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lion_finger_of_death",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lion_finger_of_death_delay",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lion_finger_of_death_kill_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lion_finger_punch", EffectVisibilitySpec::Public),
    (
        "modifier_lion_to_hell_and_back_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lion_to_hell_and_back_respawn_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_queenofpain_shadow_strike",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_queenofpain_sonic_wave_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_queenofpain_sonic_wave_knockback",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_axe_berserkers_call", EffectVisibilitySpec::Public),
    (
        "modifier_axe_berserkers_call_armor",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_axe_battle_hunger", EffectVisibilitySpec::Public),
    (
        "modifier_axe_battle_hunger_self_movespeed",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_axe_counter_helix", EffectVisibilitySpec::Public),
    (
        "modifier_axe_counter_helix_damage_reduction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_axe_culling_blade_boost",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_axe_culling_blade_permanent",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_axe_one_man_army", EffectVisibilitySpec::Public),
    (
        "modifier_voodoo_restoration_aura",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_voodoo_restoration_heal",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_maledict", EffectVisibilitySpec::Public),
    (
        "modifier_item_grisgris_counter",
        EffectVisibilitySpec::WearerSide,
    ),
    ("modifier_item_satanic_unholy", EffectVisibilitySpec::Public),
    (
        "modifier_black_king_bar_immune",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_blade_mail_reflect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_bloodstone_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_bloodstone_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_ristuls_devotion_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_veil_of_discord_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_mask_of_madness_berserk",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crimson_guard_extra",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crimson_guard_nostack",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_pavise_shield", EffectVisibilitySpec::Public),
    (
        "modifier_item_solar_crest_armor_addition",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_heavens_halberd_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rod_of_atos_debuff", EffectVisibilitySpec::Public),
    ("modifier_sheepstick_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_orchid_malevolence_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bloodthorn_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_item_ethereal_blade_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_nullifier_mute", EffectVisibilitySpec::Public),
    ("modifier_item_soul_ring_buff", EffectVisibilitySpec::Public),
    ("modifier_item_skadi_slow", EffectVisibilitySpec::Public),
    ("modifier_desolator_buff", EffectVisibilitySpec::Public),
    (
        "modifier_item_desolator_soul_stealer",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_mage_slayer_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_witch_blade_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_hydras_breath_poison",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_diffusal_blade_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_disperser_movespeed_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_echo_sabre_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_item_swift_blink_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_overwhelming_blink_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_hurricane_pike_range",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_eul_cyclone", EffectVisibilitySpec::Public),
    ("modifier_wind_waker", EffectVisibilitySpec::Public),
    ("modifier_item_sphere_target", EffectVisibilitySpec::Public),
    (
        "modifier_item_lotus_orb_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_shadow_amulet_fade",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_glimmer_cape_fade",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_invisibility_edge_windwalk",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_silver_edge_windwalk",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_dustofappearance",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_caduceus_slow", EffectVisibilitySpec::Public),
    ("modifier_item_caduceus_haste", EffectVisibilitySpec::Public),
    ("modifier_item_urn_heal", EffectVisibilitySpec::Public),
    ("modifier_item_urn_damage", EffectVisibilitySpec::Public),
    (
        "modifier_item_spirit_vessel_heal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_spirit_vessel_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_phylactery_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_bloodslinger_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_essence_distiller_heal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_essence_distiller_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_manta_phase",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_armlet_unholy_strength",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_aeon_disk_buff", EffectVisibilitySpec::Public),
    (
        "modifier_dominated",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_mjollnir_static",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_consecrated_wraps_speed_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_starforge_frostfire_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earthshaker_fissure_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earthshaker_fissure_shard_pathing",
        EffectVisibilitySpec::Hidden,
    ),
    (
        "modifier_earthshaker_enchant_totem",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earthshaker_enchant_totem_leap",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_earthshaker_aftershock",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_earthshaker_slugger", EffectVisibilitySpec::Public),
    (
        "modifier_necrolyte_ghost_shroud_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necrolyte_ghost_shroud_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necrolyte_heartstopper_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necrolyte_reapers_scythe",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necrolyte_sadist_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tidehunter_gush", EffectVisibilitySpec::Public),
    (
        "modifier_tidehunter_kraken_shell",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tidehunter_kraken_shell_boost",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tidehunter_anchor_smash",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tidehunter_ravage", EffectVisibilitySpec::Public),
    (
        "modifier_tidehunter_dead_in_the_water",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tidehunter_leviathans_catch",
        EffectVisibilitySpec::Hidden,
    ),
    (
        "modifier_viper_poison_attack_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_viper_nethertoxin", EffectVisibilitySpec::Public),
    (
        "modifier_viper_corrosive_skin_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_viper_viper_strike_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_viper_nose_dive",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_death_prophet_crypt_swarm_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_death_prophet_silence",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_death_prophet_spirit_siphon",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_death_prophet_spirit_siphon_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_death_prophet_exorcism",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_riki_smoke_screen", EffectVisibilitySpec::Public),
    (
        "modifier_riki_blinkstrike_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_riki_tricks_of_the_trade_phase",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_riki_tricks_of_the_trade_ally",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_riki_backstab", EffectVisibilitySpec::Hidden),
    (
        "modifier_slark_dark_pact",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_slark_pounce",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_slark_pounce_leash", EffectVisibilitySpec::Public),
    (
        "modifier_slark_saltwater_shiv_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_slark_saltwater_shiv_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_slark_essence_shift_debuff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_slark_essence_shift_permanent_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_slark_shadow_dance", EffectVisibilitySpec::Public),
    (
        "modifier_slark_shadow_dance_passive_regen",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_gyrocopter_rocket_barrage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_gyrocopter_homing_missile",
        EffectVisibilitySpec::HiddenShownInWorldCasterSide,
    ),
    (
        "modifier_gyrocopter_flak_cannon",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_gyrocopter_call_down_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_gyrocopter_afterburner",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_plasma_field_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_static_link_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_static_link_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_storm_surge_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_eye_of_the_storm",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_eye_of_the_storm_armor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_razor_unstable_current",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    (
        "modifier_crystal_maiden_crystal_nova",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_crystal_nova_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_frostbite",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_brilliance_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_freezing_field",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_freezing_field_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_crystal_maiden_crystal_clone_statue",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_skywrath_mage_concussive_shot_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skywrath_mage_ancient_seal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skywrath_mage_shield_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skywrath_mage_shard_bonus_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_luna_moon_glaive_shield",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_luna_lunar_blessing_aura",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_luna_eclipse", EffectVisibilitySpec::Public),
    (
        "modifier_skeleton_king_hellfire_blast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skeleton_king_bone_guard",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skeleton_king_bone_guard_summon",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skeleton_king_hellfire_blast_skeleton_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_skeleton_king_curse", EffectVisibilitySpec::Public),
    (
        "modifier_skeleton_king_reincarnate_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_skeleton_king_reincarnation_scepter_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_juggernaut_blade_fury",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_juggernaut_healing_ward_heal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_juggernaut_bladeform",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_juggernaut_bladeform_linger",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_juggernaut_omnislash",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_zuus_heavenly_jump",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_zuus_static_field_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_zuus_lightning_hands",
        EffectVisibilitySpec::Hidden,
    ),
    (
        "modifier_zuus_cloud",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_lich_frostnova_slow", EffectVisibilitySpec::Public),
    ("modifier_lich_frost_shield", EffectVisibilitySpec::Public),
    (
        "modifier_lich_frost_shield_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lich_sinister_gaze", EffectVisibilitySpec::Public),
    (
        "modifier_lich_chainfrost_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lich_ice_spire", EffectVisibilitySpec::Public),
    (
        "modifier_lich_ice_spire_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_antimage_counterspell",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_antimage_empowered_mana_break",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_antimage_empowered_mana_break_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_antimage_persectur_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_stiflingdagger",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_phantom_strike",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_blur_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_blurred",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_fan_of_knives",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_assassin_mark_of_death",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_voodoo",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_shackles",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_chicken_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_fowl_play_damage_reduction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_fowl_play_invuln",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_shaman_serpent_ward",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_mars_spear_impale",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_mars_spear_stun", EffectVisibilitySpec::Public),
    (
        "modifier_special_mars_spear_burning_trail_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mars_gods_rebuke_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_mars_bulwark_active", EffectVisibilitySpec::Public),
    (
        "modifier_mars_arena_of_blood_scepter_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_overwhelming_odds",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_overwhelming_odds_shield",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_intimidate_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_press_the_attack",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_press_the_attack_immunity",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_moment_of_courage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_moment_of_courage_lifesteal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_outfight_them_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_duel",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_legion_commander_duel_damage_boost",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ursa_earthshock", EffectVisibilitySpec::Public),
    (
        "modifier_ursa_earthshock_move",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_ursa_overpower", EffectVisibilitySpec::Public),
    (
        "modifier_ursa_fury_swipes_damage_increase",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ursa_enrage", EffectVisibilitySpec::Public),
    (
        "modifier_spirit_breaker_charge_of_darkness",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_charge_of_darkness_target",
        EffectVisibilitySpec::CasterSide,
    ),
    (
        "modifier_spirit_breaker_bulldoze",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_bulldoze_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spiritbreaker_greater_bash_knockback",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_greater_bash_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_planar_pocket",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_planar_pocket_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spirit_breaker_bull_rush",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_dazzle_poison_touch", EffectVisibilitySpec::Public),
    ("modifier_hexxed", EffectVisibilitySpec::Public),
    (
        "modifier_dazzle_shallow_grave",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dazzle_innate_weave_armor_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dazzle_nothl_projection_soul_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dazzle_nothl_projection_physical_body_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragonknight_breathefire_reduction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragon_knight_fireball_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragon_knight_dragon_form",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragon_knight_corrosive_breath_dot",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragon_knight_frost_breath_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_decay_debuff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_decay_buff_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_undying_flesh_golem", EffectVisibilitySpec::Public),
    (
        "modifier_undying_flesh_golem_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_ceaseless_dirge_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_night_stalker_void", EffectVisibilitySpec::Public),
    (
        "modifier_night_stalker_crippling_fear_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_night_stalker_crippling_fear",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_night_stalker_darkness",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_warlock_fatal_bonds", EffectVisibilitySpec::Public),
    ("modifier_warlock_shadow_word", EffectVisibilitySpec::Public),
    ("modifier_warlock_upheaval", EffectVisibilitySpec::Public),
    (
        "modifier_warlock_upheaval_ally",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_warlock_golem_permanent_immolation",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_warlock_imp_speed", EffectVisibilitySpec::Public),
    (
        "modifier_chaos_knight_reality_rift_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chaos_knight_phantasm",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_chaos_knight_armageddon_windup",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_chaos_knight_armageddon_charge",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ogre_magi_ignite", EffectVisibilitySpec::Public),
    ("modifier_ogre_magi_bloodlust", EffectVisibilitySpec::Public),
    (
        "modifier_ogre_magi_smash_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_venomous_gale",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_snakebite",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_poison_sting",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_poison_sting_ward",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_plague_ward",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_noxious_plague_primary",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_noxious_plague_contagious",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_venomancer_noxious_plague_secondary",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bounty_hunter_wind_walk",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bounty_hunter_wind_walk_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bounty_hunter_track",
        EffectVisibilitySpec::CasterSide,
    ),
    (
        "modifier_abaddon_mist_coil_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_mist_coil_ally_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_aphotic_shield",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_frostmourne_debuff_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_frostmourne_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_withering_mist_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abaddon_borrowed_time",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_frost_arrows_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_frost_arrows_hypothermia",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_frost_arrows_shard_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drowranger_wave_of_silence",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_wave_of_silence_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_multishot",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_marksmanship_aura_bonus",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lina_fiery_soul", EffectVisibilitySpec::Public),
    ("modifier_lina_flame_cloak", EffectVisibilitySpec::Public),
    ("modifier_lina_slow_burn", EffectVisibilitySpec::Public),
    ("modifier_lina_laguna_blade", EffectVisibilitySpec::Public),
    ("modifier_lina_super_charged", EffectVisibilitySpec::Public),
    ("modifier_omniknight_martyr", EffectVisibilitySpec::Public),
    (
        "modifier_omniknight_hammer_of_purity_bomb",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_omniknight_hammer_of_purity_heal",
        EffectVisibilitySpec::Hidden,
    ),
    (
        "modifier_omniknight_degen_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_omninight_guardian_angel_self_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_omninight_guardian_angel",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_omniknight_purification_recast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_wave_of_terror",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_wave_of_terror_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_command_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_retribution_tracker",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_nether_swap_damage_reduction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_vengefulspirit_hybrid_xp_earn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_dual_breath_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_dual_breath_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_ice_path_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_liquid_fire_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_liquid_ice_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_macropyre_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_jakiro_macropyre_ice_edge_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_tag_team_attack_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_snowball_movement",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_tusk_tag_team", EffectVisibilitySpec::Public),
    ("modifier_tusk_tag_team_slow", EffectVisibilitySpec::Public),
    (
        "modifier_tusk_drinking_buddies_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_walrus_kick_air_time",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_walrus_kick_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_walrus_punch_air_time",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_tusk_walrus_punch_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_scatterblast_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_lil_shredder_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_lil_shredder_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_gobble_up_creep",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_gobble_up_belly_has_unit",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_mortimer_kisses",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_snapfire_magma_burn_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_fire_wreath_caster",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_fire_wreath_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_fire_wreath_smash_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_converge",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_luminosity_attack_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_break_of_dawn",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_dawnbreaker_solar_guardian_air_time",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_solar_guardian_disable",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_onslaught_windup",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_onslaught_movement_adjustable",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_trample",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_primal_beast_uproar", EffectVisibilitySpec::Public),
    (
        "modifier_primal_beast_roared_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_uproar_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_uproar_break",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_pulverize_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_pulverize",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_primal_beast_colossal",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    ("modifier_dark_seer_vacuum", EffectVisibilitySpec::Public),
    ("modifier_dark_seer_ion_shell", EffectVisibilitySpec::Public),
    ("modifier_dark_seer_surge", EffectVisibilitySpec::Public),
    (
        "modifier_dark_seer_surge_trail",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dark_seer_normal_punch_stun",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_dark_seer_wall_slow", EffectVisibilitySpec::Public),
    (
        "modifier_huskar_inner_fire_disarm",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_huskar_burning_spear_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_huskar_berserkers_blood_shard",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_huskar_life_break_charge",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_huskar_life_break_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_huskar_life_break_taunt",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_medusa_split_shot",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_medusa_gorgon_grasp_root",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_medusa_stone_gaze", EffectVisibilitySpec::Public),
    (
        "modifier_medusa_stone_gaze_facing",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_medusa_stone_gaze_stone",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_centaur_hoof_stomp_windup",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_centaur_doubleedge_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_centaur_doubleedge_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_centaur_stampede", EffectVisibilitySpec::Public),
    (
        "modifier_centaur_stampede_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bloodseeker_bloodrage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bloodseeker_thirst_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bloodseeker_thirst_vision",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bloodseeker_rupture", EffectVisibilitySpec::Public),
    ("modifier_slardar_sprint", EffectVisibilitySpec::Public),
    ("modifier_slithereen_crush", EffectVisibilitySpec::Public),
    ("modifier_slardar_bash_active", EffectVisibilitySpec::Public),
    (
        "modifier_slardar_seaborn_sentinel_river",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_slardar_amplify_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_leshrac_diabolic_edict",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_leshrac_lightning_storm_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_leshrac_pulse_nova", EffectVisibilitySpec::Public),
    (
        "modifier_bristleback_viscous_nasal_goo",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bristleback_quill_spray",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bristleback_warpath", EffectVisibilitySpec::Public),
    (
        "modifier_muerta_dead_shot_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_muerta_dead_shot_fear",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_muerta_the_calling_aura_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_muerta_the_calling_silence",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_muerta_spectral_slug_ethereal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_muerta_pierce_the_veil_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_muerta_supernatural", EffectVisibilitySpec::Public),
    (
        "modifier_alchemist_acid_spray",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alchemist_unstable_concoction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alchemist_corrosive_weaponry_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alchemist_berserk_potion",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alchemist_goblins_greed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_alchemist_chemical_rage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_windrunner_shackle_shot",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_windrunner_powershot_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_windrunner_windrun", EffectVisibilitySpec::Public),
    (
        "modifier_windrunner_focusfire",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_windrunner_tailwind_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_life_stealer_rage", EffectVisibilitySpec::Public),
    (
        "modifier_life_stealer_open_wounds",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_life_stealer_feast", EffectVisibilitySpec::Public),
    ("modifier_life_stealer_infest", EffectVisibilitySpec::Public),
    (
        "modifier_life_stealer_infest_effect",
        EffectVisibilitySpec::HiddenShownInWorldWearerOrCasterSide,
    ),
    (
        "modifier_life_stealer_infest_dot",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_magnataur_shockwave", EffectVisibilitySpec::Public),
    (
        "modifier_magnataur_shockwave_pull",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_magnataur_empower", EffectVisibilitySpec::Public),
    (
        "modifier_magnataur_skewer_impact",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_magnataur_skewer_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_magnataur_horn_toss",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_magnataur_horn_toss_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_magnataur_reverse_polarity_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_magnataur_reverse_polarity_stats",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_nyx_assassin_impale", EffectVisibilitySpec::Public),
    (
        "modifier_nyx_assassin_spiked_carapace",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_nyx_assassin_burrow", EffectVisibilitySpec::Public),
    (
        "modifier_nyx_assassin_vendetta",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nyx_assassin_vendetta_fast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nyx_assassin_vendetta_break",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_nyx_assassin_scarab_metabolism",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ancient_apparition_bone_chill_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_cold_feet", EffectVisibilitySpec::Public),
    (
        "modifier_ancientapparition_coldfeet_freeze",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ice_vortex", EffectVisibilitySpec::Public),
    (
        "modifier_chilling_touch_super_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_ice_blast", EffectVisibilitySpec::Public),
    (
        "modifier_disruptor_thunder_strike",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_disruptor_static_storm",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tiny_avalanche_stun", EffectVisibilitySpec::Public),
    (
        "modifier_tiny_toss",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_tiny_tree_grab", EffectVisibilitySpec::Public),
    ("modifier_tiny_grow_land_slow", EffectVisibilitySpec::Public),
    (
        "modifier_hoodwink_acorn_shot_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_bushwhack_trap",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_scurry_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_decoy_invisibility",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_decoy_illusion",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_hoodwink_sharpshooter_windup",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_sharpshooter_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_hoodwink_sharpshooter_recoil",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_kunkka_torrent", EffectVisibilitySpec::Public),
    ("modifier_kunkka_torrent_slow", EffectVisibilitySpec::Public),
    (
        "modifier_kunkka_tidebringer_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kunkka_tidebringer_armor_pierce",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kunkka_x_marks_the_spot",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kunkka_ghost_ship_damage_absorb",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kunkka_ghost_ship_damage_delay",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kunkka_tidal_wave_knockback",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_sandking_impale", EffectVisibilitySpec::Public),
    ("modifier_sandking_sand_storm", EffectVisibilitySpec::Public),
    (
        "modifier_sandking_sand_storm_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_sand_king_scorpion_strike_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_sand_king_caustic_finale_orb",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_sand_king_epicenter", EffectVisibilitySpec::Public),
    (
        "modifier_sand_king_epicenter_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pugna_decrepify", EffectVisibilitySpec::Public),
    (
        "modifier_pugna_nether_ward",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_pugna_nether_ward_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_pugna_life_drain_caster",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pugna_life_drain", EffectVisibilitySpec::Public),
    (
        "modifier_dark_willow_bramble_maze",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dark_willow_shadow_realm_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dark_willow_cursed_crown",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_dark_willow_bedlam", EffectVisibilitySpec::Public),
    (
        "modifier_dark_willow_debuff_fear",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_galvanized",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_electric_vortex_pull",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_overload",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_overload_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_electric_rave",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_storm_spirit_ball_lightning",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_doom_bringer_devour", EffectVisibilitySpec::Public),
    (
        "modifier_doom_bringer_scorched_earth_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_doom_bringer_infernal_blade_burn",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_doom_bringer_doom", EffectVisibilitySpec::Public),
    (
        "modifier_doom_bringer_doom_aura_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_doom_bringer_lvl_pain_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mirana_leap",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_mirana_leap_buff", EffectVisibilitySpec::Public),
    (
        "modifier_mirana_moonlight_shadow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mirana_celestial_quiver",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_enigma_malefice", EffectVisibilitySpec::Public),
    ("modifier_demonic_conversion", EffectVisibilitySpec::Public),
    (
        "modifier_enigma_midnight_pulse_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enigma_event_horizon_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enigma_black_hole_pull",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_whirling_death_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_timber_chain",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_reactive_armor_bomb",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_flamethrower",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_flamethrower_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_chakram_disarm",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_chakram_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_curse_of_the_silent",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_glaives_of_wisdom_buff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_glaives_of_wisdom_debuff_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_silencer_last_word", EffectVisibilitySpec::Public),
    (
        "modifier_silencer_last_word_disarm",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_brain_drain",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_global_silence",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_obsidian_destroyer_astral_imprisonment_prison",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_obsidian_destroyer_equilibrium_debuff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_obsidian_destroyer_equilibrium_buff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_obsidian_destroyer_equilibrium_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_arctic_burn_flight",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_arctic_burn_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_splinter_blast_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_cold_embrace",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_cold_embrace_damage_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_winters_curse_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_winter_wyvern_winters_curse",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_weaver_swarm_debuff", EffectVisibilitySpec::Public),
    ("modifier_weaver_shukuchi", EffectVisibilitySpec::Public),
    (
        "modifier_shukuchi_geminate_attack_mark",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_weaver_threads_of_fate_established",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_shukuchi_slow", EffectVisibilitySpec::Public),
    (
        "modifier_shadow_demon_disruption",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_demon_disseminate",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_demon_shadow_poison",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_demon_demonic_cleanse",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_demon_purge_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shadow_demon_menace_crushed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_time_walk",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_faceless_void_time_walk_shardbuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_time_dilation_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_time_dilation_selfbuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_timelock_freeze",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_chronosphere_freeze",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_faceless_void_chronosphere_selfbuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furion_teleport_shield",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furion_curse_of_the_forest",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furion_sprout_entangle",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furion_wrathofnature_buff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_furion_spirit_of_the_forest",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    ("modifier_clinkz_strafe", EffectVisibilitySpec::Public),
    ("modifier_clinkz_death_pact", EffectVisibilitySpec::Public),
    ("modifier_clinkz_wind_walk", EffectVisibilitySpec::Public),
    (
        "modifier_clinkz_infernal_shred_armor_piercing",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_clinkz_burning_barrage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_clinkz_burning_army",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_rattletrap_battery_assault",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_rattletrap_cog",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_rattletrap_cog_push", EffectVisibilitySpec::Public),
    (
        "modifier_rattletrap_rocket_flare_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_rattletrap_overclocking",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rattletrap_jetpack", EffectVisibilitySpec::Public),
    ("modifier_rattletrap_hookshot", EffectVisibilitySpec::Public),
    (
        "modifier_bane_enfeeble_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bane_nightmare_invulnerable",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bane_nightmare", EffectVisibilitySpec::Public),
    ("modifier_bane_fiends_grip", EffectVisibilitySpec::Public),
    (
        "modifier_bane_ichor_of_nyctasha_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spectre_spectral_dagger",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spectre_spectral_dagger_in_path",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_spectre_dispersion_boost",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_spectre_haunt_fear", EffectVisibilitySpec::Public),
    (
        "modifier_spectre_spectral_dagger_haste",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_refraction_absorb",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_refraction_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_meld",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_meld_armor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_trap",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_templar_assassin_trap_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_templar_assassin_inner_peace",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_puck_phase_shift", EffectVisibilitySpec::Public),
    ("modifier_puck_coiled", EffectVisibilitySpec::Public),
    (
        "modifier_puck_coil_break_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_batrider_sticky_napalm",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_batrider_smoldering_resin_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_flamebreak_damage", EffectVisibilitySpec::Public),
    ("modifier_batrider_firefly", EffectVisibilitySpec::Public),
    (
        "modifier_batrider_flaming_lasso",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_batrider_flaming_lasso_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_treant_natures_guise_invis",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_treant_natures_guise_damage_cooldown",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_treant_natures_grasp_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_treant_leech_seed_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_treant_living_armor", EffectVisibilitySpec::Public),
    ("modifier_treant_overgrowth", EffectVisibilitySpec::Public),
    ("modifier_treant_super_bloom", EffectVisibilitySpec::Public),
    ("modifier_enchantress_enchant", EffectVisibilitySpec::Public),
    (
        "modifier_enchantress_enchant_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enchantress_natures_attendants",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enchantress_bunny_hop",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_enchantress_little_friends",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enchantress_little_friends_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enchantress_untouchable_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enchantress_rabblerouser",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abyssal_underlord_firestorm_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abyssal_underlord_pit_of_malice_ensare",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abyssal_underlord_pit_of_malice_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abyssal_underlord_atrophy_aura_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_underlord_portal_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_underlord_portal_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_searing_chains",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_sleight_of_fist_caster",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_flame_guard",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_fire_remnant",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_immolation_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_void_spirit_aether_remnant_pull",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_void_spirit_dissimilate_phase",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_void_spirit_dissimilate_root",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_void_spirit_resonant_pulse_physical_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_void_spirit_astral_step_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phoenix_icarus_dive",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_phoenix_icarus_dive_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phoenix_fire_spirit_count",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phoenix_fire_spirit_burn",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_phoenix_sun_ray", EffectVisibilitySpec::Public),
    (
        "modifier_phoenix_dying_light_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phoenix_supernova_hiding",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_phoenix_sun", EffectVisibilitySpec::Public),
    ("modifier_phoenix_sun_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_pangolier_swashbuckle_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_pangolier_shield_crash_jump",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_pangolier_shield_crash_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_pangolier_luckyshot_disarm",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pangolier_gyroshell", EffectVisibilitySpec::Public),
    (
        "modifier_pangolier_gyroshell_stunned",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_pangolier_rollup", EffectVisibilitySpec::Public),
    (
        "modifier_pangolier_fortune_favors_the_bold_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_marci_grapple_victim_motion",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_marci_dispose_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_marci_companion_run_ally_movespeed",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_marci_bodyguarded", EffectVisibilitySpec::Public),
    (
        "modifier_marci_bodyguard_barrier",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_marci_unleash", EffectVisibilitySpec::Public),
    (
        "modifier_marci_unleash_flurry",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_marci_unleash_flurry_cooldown",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_marci_unleash_flurry_pulse_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_marci_unleash_pulse_silence",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_dark_artistry_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_ink_creature_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_spirit_walk_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_soul_chain",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_ink_trail_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_boundless_strike_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_bounce_perch",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_monkey_king_unperched_stunned",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_spring_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_quadruple_tap_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_quadruple_tap_bonuses",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_transform",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_fur_army_bonus_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_fur_army_soldier",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_troll_warlord_berserkers_rage",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_troll_warlord_berserkers_rage_ensnare",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_berserkers_rage_maim",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_whirling_axes_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_whirling_axes_blind",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_battle_trance",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_battle_trance_ally",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_lancer_spirit_lance",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_lancer_phantom_edge_boost",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_lancer_juxtapose_invisibility",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantom_lancer_illusory_armaments",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_terrorblade_reflection_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_terrorblade_reflection_invulnerability",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_terrorblade_metamorphosis",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_terrorblade_demon_zeal",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_terrorblade_fear", EffectVisibilitySpec::Public),
    (
        "modifier_terrorblade_dark_unity",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_naga_siren_eelskin",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    ("modifier_naga_siren_ensnare", EffectVisibilitySpec::Public),
    ("modifier_naga_siren_reel_in", EffectVisibilitySpec::Public),
    ("modifier_naga_siren_rip_tide", EffectVisibilitySpec::Public),
    (
        "modifier_naga_siren_song_of_the_siren_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_naga_siren_song_of_the_siren",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_naga_siren_song_of_the_siren_healing",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lycan_pack_hunter_marked",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lycan_summon_wolves", EffectVisibilitySpec::Public),
    (
        "modifier_lycan_summon_wolves_invis",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lycan_howl", EffectVisibilitySpec::Public),
    ("modifier_lycan_feral_impulse", EffectVisibilitySpec::Public),
    ("modifier_lycan_shapeshift", EffectVisibilitySpec::Public),
    (
        "modifier_lycan_shapeshift_speed",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lycan_wolf_bite", EffectVisibilitySpec::Public),
    (
        "modifier_lycan_summon_wolves_hightail",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lycan_summon_wolves_critical_strike",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_axe_stack_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_boar_poison_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_hawk_dive_root",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_inner_beast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_thunderhide_drum_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_thunderhide_slam",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_primal_roar_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_beastmaster_primal_roar_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_insatiable_hunger",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_spin_web",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_incapacitating_bite_orb",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_sticky_snare_root",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_spiders_milk_heal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_spawn_spiderlings",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_spawn_spiderlings_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_poison_sting_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_broodmother_spawn_spiderite_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_techies_sticky_bomb_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_techies_sticky_bomb_slow_secondary",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_techies_reactive_tazer",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_techies_reactive_tazer_disarmed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_techies_suicide_leap",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_techies_land_mine",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_techies_land_mine_burn",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tinker_laser_blind", EffectVisibilitySpec::Public),
    ("modifier_tinker_shrink_ray", EffectVisibilitySpec::Public),
    ("modifier_tinker_repair_bots", EffectVisibilitySpec::Public),
    ("modifier_tinker_warp_grenade", EffectVisibilitySpec::Public),
    ("modifier_tinker_rearm", EffectVisibilitySpec::Public),
    (
        "modifier_keeper_of_the_light_blinding_light",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_keeper_of_the_light_radiant_bind",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_keeper_of_the_light_spirit_form",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_keeper_of_the_light_will_o_wisp",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_echo_stomp",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_ancestral_spirit_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_natural_order_armor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_natural_order_magic_resistance",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_earth_splitter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_tame_the_beasts_fear",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_tame_the_beasts",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_ringmaster_the_box_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_impalement_bleed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_impalement_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_spotlight_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_wheel_mesmerize_facing",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_wheel_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_strongman_tonic_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_whoopee_cushion_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_unicycle_movement",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_souvenir_charges",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_catchy_lick_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_frogstomp_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_croak_of_genius_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_croak_of_genius_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_amphibian_rhapsody_self",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_largo_groovin", EffectVisibilitySpec::Public),
    (
        "modifier_largo_amphibian_rhapsody_ambient_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_song_attack_burst",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_song_speed_burst",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_largo_song_speed_burst_slowres",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_fortunes_end_purge",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_oracle_fates_edict", EffectVisibilitySpec::Public),
    (
        "modifier_oracle_purifying_flames",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_rain_of_destiny",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_false_promise_timer",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_prognosticate",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_oracle_diviners_deck_death",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_diviners_deck_the_fool",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_diviners_deck_the_world",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_diviners_deck_the_lovers",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_diviners_deck_the_tower",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_fates_edict_resistance",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_boulder_smash_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_rolling_boulder_caster",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_earth_spirit_geomagnetic_grip_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_petrify",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_magnetize",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_magnetize_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_grave_chill_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_grave_chill_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_gravekeepers_cloak",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_gravekeepers_cloak_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_stone_form_self_cast",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_silent_as_the_grave",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_silent_as_the_grave_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_summon_familiars_stone_form_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_visage_armor_reduction",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_miniboss_unyielding_shield",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_miniboss_reflect", EffectVisibilitySpec::Public),
    (
        "modifier_miniboss_alleviation_active",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_miniboss_radiance", EffectVisibilitySpec::Public),
    (
        "modifier_kez_echo_slash_tag_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_kez_falcon_rush", EffectVisibilitySpec::Public),
    (
        "modifier_kez_talon_toss_silence",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_kez_shodo_sai_mark", EffectVisibilitySpec::Public),
    ("modifier_kez_shodo_sai_parry", EffectVisibilitySpec::Public),
    (
        "modifier_kez_ravens_veil_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kez_ravens_veil_blind",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_morphling_waveform",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_morphling_morph", EffectVisibilitySpec::Public),
    ("modifier_morphling_morph_agi", EffectVisibilitySpec::Public),
    ("modifier_morphling_morph_str", EffectVisibilitySpec::Public),
    (
        "modifier_morphling_replicate_manager",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rubick_telekinesis", EffectVisibilitySpec::Public),
    (
        "modifier_rubick_telekinesis_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_rubick_fade_bolt_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rubick_curiosity", EffectVisibilitySpec::Public),
    ("modifier_arc_warden_flux", EffectVisibilitySpec::Public),
    (
        "modifier_arc_warden_spark_wraith_purge",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_arc_warden_tempest_double",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_arc_warden_runic_infusion",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_spirit_bear_entangle_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_entangle_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_savage_roar",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_spirit_link",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_true_form",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_spirit_bear_return",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_chen_penitence", EffectVisibilitySpec::Public),
    (
        "modifier_chen_penitence_attack_speed_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chen_divine_favor_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chen_divine_favor_armor",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_chen_hand_of_god", EffectVisibilitySpec::Public),
    (
        "modifier_chen_hand_of_god_debuff_immune",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chen_holy_persuasion",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chen_holy_persuasion_teleport",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_chen_anoint", EffectVisibilitySpec::Public),
    (
        "modifier_brewmaster_thunder_clap",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_cinder_brew",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_cinder_brew_ignite",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_drunken_brawler",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_drunken_brawler_brewed_up",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_earth_spell_immunity",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_brewmaster_storm_cyclone",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_storm_wind_walk",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_meepo_earthbind", EffectVisibilitySpec::Public),
    ("modifier_meepo_petrify", EffectVisibilitySpec::Public),
    (
        "modifier_meepo_fling_release_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_meepo_divided_we_stand_carrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_meepo_divided_we_stand_carried",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tango_heal", EffectVisibilitySpec::Public),
    (
        "modifier_item_balmhook_protection",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_seeds_of_serenity_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_temp_attack_speed_boosted",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    ("modifier_kez_katana", EffectVisibilitySpec::Hidden),
    ("modifier_largo_frogling", EffectVisibilitySpec::Public),
    (
        "modifier_largo_amphibian_rhapsody_encore",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_silencer_brain_drain_permanent_debuff",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    (
        "modifier_ringmaster_dark_carnival_souvenirs",
        EffectVisibilitySpec::Hidden,
    ),
    ("modifier_foragers_kit", EffectVisibilitySpec::Public),
    (
        "modifier_frogmen_arm_of_the_deep_stun",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dawnbreaker_luminosity",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_skypiercer_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_item_helm_of_the_hivemind",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_jidi_pollen_bag",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_idol_of_screeauk", EffectVisibilitySpec::Public),
    (
        "modifier_black_dragon_fireball_burn",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_stacked_neutral", EffectVisibilitySpec::Public),
    ("modifier_fel_beast_haunt", EffectVisibilitySpec::Public),
    (
        "modifier_item_vile_phial_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_gungnir_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_ceremonial_robe_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_metamorphic_mandible_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_crippling_crossbow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_vile_phial_poison",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_bite",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_kez_switch_weapons_aghs",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necronomicon_archer_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_disruptor_electromagnetic_repulsion_touch_lockout",
        EffectVisibilitySpec::Hidden,
    ),
    (
        "modifier_lone_druid_summon_druid_death_deferral",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    (
        "modifier_harpy_scout_take_off",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_stormcrafter_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_rattlecage_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ogre_magi_frost_armor_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_meepo_geostrike_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_creep_slow", EffectVisibilitySpec::Hidden),
    ("modifier_creep_haste", EffectVisibilitySpec::Hidden),
    ("modifier_phased", EffectVisibilitySpec::Public),
    (
        "modifier_ice_shaman_incendiary_bomb",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_muted", EffectVisibilitySpec::Public),
    (
        "modifier_xp_fountain_aura",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_bex_madness_tracker", EffectVisibilitySpec::Public),
    ("modifier_bex_madness_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_bex_cosmic_horrors_rooted",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bex_eldritch_grasp", EffectVisibilitySpec::Public),
    (
        "modifier_bex_eldritch_grasp_latch",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_bex_eldritch_grasp_pull",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bex_shriek", EffectVisibilitySpec::Public),
    (
        "modifier_bex_shriek_radial",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_bex_howling_mass_transform",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_bex_howling_mass", EffectVisibilitySpec::Public),
    ("modifier_bex_engorge", EffectVisibilitySpec::Public),
    ("modifier_bex_engorge_victim", EffectVisibilitySpec::Public),
    (
        "modifier_bex_howling_mass_ejection_knockback",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_bex_tendril_slow", EffectVisibilitySpec::Public),
    (
        "modifier_lone_druid_spirit_bear_fetch",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_spirit_bear_fetch_self",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_foragers_health_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_monkey_king_transfiguration_hidden",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_moon_shard_consumed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_obsidian_destroyer_objurgation_cd",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_necronomicon_archer_purge",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ogre_magi_frost_armor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_radigull_eggstremism_slow",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_forest_troll_high_priest_heal_amp_bonus",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kobold_tunneler_prospecting_aura_money",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enraged_wildkin_hurricane",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_ring_of_basilius_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_assault_positive",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_witch_doctor_voodoo_switcheroo",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_orb_of_corrosion_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_devastator_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_holy_locket_active_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_consecrated_wraps_auto_barrier",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_meteor_hammer_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_necrolyte_reapers_scythe_respawn_time",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_death_seeker_out_of_world",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_slark_essence_shift", EffectVisibilitySpec::Public),
    (
        "modifier_mars_dauntless_effect",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mars_arena_of_blood_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_tombstone_zombie_deathstrike_slow_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_undying_tombstone_zombie_deathlust",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_chaos_knight_armageddon",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_drow_ranger_glacier_hilltop",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_drow_ranger_marksmanship",
        EffectVisibilitySpec::Hidden,
    ),
    ("modifier_tusk_frozen_sigil", EffectVisibilitySpec::Public),
    (
        "modifier_centaur_hitched_into_cart",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    ("modifier_centaur_mounted", EffectVisibilitySpec::Public),
    (
        "modifier_leshrac_decrepify_aura",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_leshrac_decrepify", EffectVisibilitySpec::Public),
    (
        "modifier_bristleback_active_conical_quill_spray",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_alchemist_scepter_bonus_damage",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_disruptor_thunderstrike_slow",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_hoodwink_hunters_mark",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_shredder_reactive_armor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_eldwurms_edda",
        EffectVisibilitySpec::HiddenWearerSide,
    ),
    (
        "modifier_rattletrap_overheated",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_rattletrap_junk_mail",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_grimstroke_scepter_buff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_troll_warlord_fervor",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_phantomlancer_dopplewalk_phase",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_naga_siren_mirror_image",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_keeper_of_the_light_will_o_wisp_aura",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_elder_titan_echo_stomp_magic_immune",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_earth_spirit_stone_caller_innate",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_earthspirit_petrify", EffectVisibilitySpec::Public),
    (
        "modifier_kez_sai",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_kez_switch_weapons_flutter_katana",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kez_switch_weapons_flutter_sai",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_kez_grappling_claw_slow",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_kez_katana_bleed", EffectVisibilitySpec::Public),
    (
        "modifier_kez_raptor_dance_immune",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_arc_warden_magnetic_field_attack_speed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_arc_warden_magnetic_field_evasion",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_liquid_courage_passive",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_brewmaster_primal_split_fire_phase",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_royale_with_cheese",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_mana_draught_regeneration",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_ethereal_blade_ethereal",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_foragers_nuts_consumed",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_berserkers_sabatons_active",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_polliwog_charm_buff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_harpoon_slow", EffectVisibilitySpec::Public),
    (
        "modifier_item_fallen_sky_burn",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_minotaur_horn_immune",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_silver_edge_debuff", EffectVisibilitySpec::Public),
    (
        "modifier_item_caduceus_enemy_cooldown",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_item_caduceus_ally_cooldown",
        EffectVisibilitySpec::WearerSide,
    ),
    ("modifier_item_harmonizer", EffectVisibilitySpec::Public),
    (
        "modifier_spellslinger_restore",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_pogostick_active",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_prophets_pendulum",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_item_red_ledger_bounty",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ogre_seal_flop",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_black_dragon_fireball_dive",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_item_forcestaff_active",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_item_harpoon_pull", EffectVisibilitySpec::Public),
    (
        "modifier_alchemist_chemical_rage_transform",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_bane_fiends_grip_cast_illusion",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_dragon_knight_black_dragon_tooltip",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_fire_remnant_timer",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ember_spirit_flame_guard_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_enigma_black_hole_pull_scepter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_lone_druid_true_form_transform",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_lone_druid_entangle_counter",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_lone_druid_rabid", EffectVisibilitySpec::Public),
    (
        "modifier_naga_riptide_counter",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_oracle_diviners_deck_death_next",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_oracle_diviners_deck_the_fool_next",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_oracle_diviners_deck_the_world_next",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_oracle_diviners_deck_the_lovers_next",
        EffectVisibilitySpec::WearerSide,
    ),
    (
        "modifier_oracle_diviners_deck_the_tower_next",
        EffectVisibilitySpec::WearerSide,
    ),
    ("modifier_pudge_meat_hook", EffectVisibilitySpec::Public),
    (
        "modifier_rattletrap_jetpack_tracker",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_ringmaster_wheel_mesmerize_pull",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_rubick_spell_steal", EffectVisibilitySpec::Public),
    ("modifier_slark_depth_shroud", EffectVisibilitySpec::Public),
    (
        "modifier_slark_essence_shift_permanent_debuff",
        EffectVisibilitySpec::Public,
    ),
    ("modifier_tusk_tag_team_aura", EffectVisibilitySpec::Public),
    (
        "modifier_tusk_snowball_target",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_tusk_snowball_visible",
        EffectVisibilitySpec::HiddenShownInWorldPublic,
    ),
    (
        "modifier_visage_soul_assumption",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_warlock_golem_permanent_immolation_debuff",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_weaver_threads_of_fate",
        EffectVisibilitySpec::Public,
    ),
    (
        "modifier_windrunner_gale_force",
        EffectVisibilitySpec::Public,
    ),
];

/// Every effect, indexed by [`EffectId`].
pub static EFFECTS: [EffectDef; EFFECT_COUNT] = {
    let mut table = [COMMON_EFFECT_ROWS[0]; EFFECT_COUNT];
    let mut placed = [false; EFFECT_COUNT];
    let mut at = 0;
    while at < COMMON_EFFECT_ROWS.len() {
        let row = COMMON_EFFECT_ROWS[at];
        let id = row.id.0 as usize;
        assert!(id < EFFECT_COUNT, "an id runs past the table");
        assert!(!placed[id], "two rows share an id");
        placed[id] = true;
        table[id] = row;
        at += 1;
    }
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        let effects = REGISTERED_HEROES[hero].effects;
        let mut slot = 0;
        while slot < effects.len() {
            let row = effects[slot];
            let id = row.id.0 as usize;
            assert!(id < EFFECT_COUNT, "an id runs past the table");
            assert!(!placed[id], "two rows share an id");
            placed[id] = true;
            table[id] = row;
            slot += 1;
        }
        hero += 1;
    }
    // Armageddon runs its caster along, and whoever Pudge has swallowed goes where he goes.
    table[EffectId::ARMAGEDDON_WINDUP.0 as usize].steers_movement = true;
    table[EffectId::ARMAGEDDON_CHARGE.0 as usize].steers_movement = true;
    table[EffectId::PUDGE_SWALLOW_HIDE.0 as usize].steers_movement = true;
    // Lunar Blessing and Precision Aura give the hero who lays them more than its allies.
    table[EffectId::LUNAR_BLESSING.0 as usize].stats_read_source = true;
    table[EffectId::PRECISION_AURA_BUFF.0 as usize].stats_read_source = true;
    // Explicit visibility declarations (no silent default audience).
    let mut vis_idx = 0;
    let mut id = 0;
    while id < EFFECT_COUNT {
        if placed[id] && !table[id].retired && !table[id].audience_declared {
            assert!(
                vis_idx < EFFECT_VISIBILITY_BY_KEY.len(),
                "missing explicit visibility entry for live effect"
            );
            let (expected_key, spec) = EFFECT_VISIBILITY_BY_KEY[vis_idx];
            let a = expected_key.as_bytes();
            let b = table[id].key.as_bytes();
            assert!(
                a.len() == b.len(),
                "visibility table key order mismatch for live effect"
            );
            let mut k = 0;
            while k < a.len() {
                assert!(
                    a[k] == b[k],
                    "visibility table key mismatch for live effect"
                );
                k += 1;
            }
            let (audience, hidden, shown_in_world) = match spec {
                EffectVisibilitySpec::Public => (EffectAudience::Public, false, false),
                EffectVisibilitySpec::WearerSide => (EffectAudience::WearerSide, false, false),
                EffectVisibilitySpec::CasterSide => (EffectAudience::CasterSide, false, false),
                EffectVisibilitySpec::Hidden => (EffectAudience::Hidden, true, false),
                EffectVisibilitySpec::HiddenWearerSide => (EffectAudience::WearerSide, true, false),
                EffectVisibilitySpec::HiddenShownInWorldPublic => {
                    (EffectAudience::Public, true, true)
                }
                EffectVisibilitySpec::HiddenShownInWorldCasterSide => {
                    (EffectAudience::CasterSide, true, true)
                }
                EffectVisibilitySpec::HiddenShownInWorldWearerOrCasterSide => {
                    (EffectAudience::WearerOrCasterSide, true, true)
                }
            };
            table[id].audience = audience;
            table[id].hidden = hidden;
            table[id].shown_in_world = shown_in_world;
            table[id].audience_declared = true;
            vis_idx += 1;
        }
        id += 1;
    }
    assert!(
        vis_idx == EFFECT_VISIBILITY_BY_KEY.len(),
        "unused or duplicate visibility table entry"
    );
    let mut check_id = 0;
    while check_id < EFFECT_COUNT {
        if placed[check_id] && !table[check_id].retired {
            assert!(
                table[check_id].audience_declared,
                "every live effect must explicitly declare its visibility audience (no default)"
            );
            assert!(
                !table[check_id].shown_in_world || table[check_id].hidden,
                "shown_in_world applies only to hidden modifiers"
            );
            assert!(
                !table[check_id].hidden
                    || table[check_id].shown_in_world
                    || matches!(
                        table[check_id].audience,
                        EffectAudience::Hidden | EffectAudience::WearerSide
                    ),
                "hidden effects not shown in the world must never be disclosed to opponents"
            );
        }
        check_id += 1;
    }
    let mut nohb = 0;
    while nohb < NO_HEALTH_BAR_EFFECT_KEYS.len() {
        let key = NO_HEALTH_BAR_EFFECT_KEYS[nohb].as_bytes();
        let mut found = false;
        let mut id = 0;
        while id < EFFECT_COUNT {
            if placed[id] && !table[id].retired {
                let row_key = table[id].key.as_bytes();
                if row_key.len() == key.len() {
                    let mut byte = 0;
                    let mut eq = true;
                    while byte < key.len() {
                        if row_key[byte] != key[byte] {
                            eq = false;
                            break;
                        }
                        byte += 1;
                    }
                    if eq {
                        assert!(!found, "duplicate modifier key in EFFECTS");
                        assert!(
                            !table[id].no_health_bar,
                            "duplicate key in NO_HEALTH_BAR_EFFECT_KEYS"
                        );
                        table[id].no_health_bar = true;
                        found = true;
                    }
                }
            }
            id += 1;
        }
        assert!(
            found,
            "every NO_HEALTH_BAR_EFFECT_KEYS entry must match a live effect"
        );
        nohb += 1;
    }
    table
};

/// All live [`EffectId`]s whose [`EffectDef::no_health_bar`] column is `true`.
pub const NO_HEALTH_BAR_EFFECTS: [EffectId; NO_HEALTH_BAR_EFFECT_KEYS.len()] = {
    let mut ids = [EffectId::STUNNED; NO_HEALTH_BAR_EFFECT_KEYS.len()];
    let mut out = usize::MIN;
    let mut rest: &[EffectDef] = &EFFECTS;
    while let Some((def, tail)) = rest.split_first() {
        if !def.retired && def.no_health_bar {
            ids[out] = def.id;
            out += true as usize;
        }
        rest = tail;
    }
    assert!(
        out == NO_HEALTH_BAR_EFFECT_KEYS.len(),
        "NO_HEALTH_BAR_EFFECTS count must match NO_HEALTH_BAR_EFFECT_KEYS"
    );
    ids
};

/// What one effect is, or nothing if the id is retired or was never handed
/// out.
#[inline]
pub fn effect_def(id: EffectId) -> Option<&'static EffectDef> {
    EFFECTS.get(usize::from(id.0)).filter(|def| !def.retired)
}

/// Whether an effect's declarative definition hides its wearer's overhead health bar.
#[inline]
#[must_use]
pub fn effect_hides_health_bar(id: EffectId) -> bool {
    effect_def(id).is_some_and(|def| def.no_health_bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_effect_with_no_row_holds_no_state() {
        let policy = EffectPolicy {
            stack: StackPolicy::Replace,
            count: Count::None,
            clock: Clock::Timed,
            illusions: Inherit::No,
            breaks: BreakPolicy::GateTrigger,
            resist: Resist::Scaled,
            immunity: ImmunityPolicy::AsInflictor,
            beat: TickSchedule::AfterInterval,
        };
        assert_eq!(buff(1, "modifier_test", policy).states, StateRow::NONE);
    }

    #[test]
    fn clock_step_applies_all_four_clock_operations() {
        assert_eq!(
            ClockStep::Set(Ticks::new(90)).advance(Some(Ticks::new(15)), Some(Ticks::new(60))),
            (Some(Ticks::new(90)), Some(Ticks::new(90)))
        );
        assert_eq!(
            ClockStep::Refresh.advance(Some(Ticks::new(15)), Some(Ticks::new(60))),
            (Some(Ticks::new(60)), Some(Ticks::new(60)))
        );
        assert_eq!(ClockStep::Refresh.advance(None, None), (None, None));
        assert_eq!(
            ClockStep::Extend(Ticks::new(30)).advance(Some(Ticks::new(15)), Some(Ticks::new(60))),
            (Some(Ticks::new(45)), Some(Ticks::new(90)))
        );
        assert_eq!(
            ClockStep::Extend(Ticks::new(30)).advance(None, None),
            (None, None)
        );
        assert_eq!(
            ClockStep::Hold.advance(Some(Ticks::new(15)), Some(Ticks::new(60))),
            (Some(Ticks::new(15)), Some(Ticks::new(60)))
        );
    }

    #[test]
    fn every_live_effect_row_exposes_explicit_origin_and_policies() {
        for def in EFFECTS.iter().filter(|row| !row.retired) {
            let row = def.row();
            assert_eq!(row.id, def.id);
            assert_eq!(row.stack, def.stack_policy());
            assert_eq!(row.illusions, def.illusions);
            assert_eq!(row.breaks, def.break_policy);
            assert_eq!(row.resist, def.resist);
            assert_eq!(row.immunity, def.immunity);
            assert_eq!(row.beat, def.tick_schedule);
            assert_eq!(row.no_health_bar, def.no_health_bar);
            if def.key.starts_with("bota_") {
                assert_eq!(row.origin, Origin::Ours(def.key));
            } else {
                assert_eq!(row.origin, Origin::Game(def.key));
            }
        }
        // Audited multi-policy rows preserve exact runtime behavior.
        assert_eq!(
            effect_def(EffectId::BATTLE_HUNGER)
                .expect("battle_hunger")
                .stack_policy(),
            StackPolicy::PerSource
        );
        assert_eq!(
            effect_def(EffectId(3))
                .expect("fountain_aura")
                .stack_policy(),
            StackPolicy::Replace
        );
        assert_eq!(
            effect_def(EffectId::VILE_PHIAL_COUNTER)
                .expect("vile_phial")
                .stack_policy(),
            StackPolicy::Replace
        );
        assert_eq!(
            effect_def(EffectId::FATAL_BONDS)
                .expect("fatal_bonds")
                .stack_policy(),
            StackPolicy::Multiple
        );
    }

    #[test]
    fn a_plain_debuff_has_its_duration_scaled() {
        let stun = effect_def(EffectId::STUNNED).expect("the generic stun is an effect");
        assert_eq!(stun.resist, Resist::Scaled);
    }

    #[test]
    fn winters_curse_has_its_duration_scaled() {
        let curse = effect_def(EffectId::WINTERS_CURSE_AURA).expect("the curse is an effect");
        assert_eq!(curse.resist, Resist::Scaled);
    }

    #[test]
    fn a_countdown_a_lifetime_and_a_pulse_carrier_keep_their_duration() {
        for carrier in [
            EffectId::CURSED_CROWN,
            EffectId::LAST_WORD,
            EffectId::COLD_FEET,
            EffectId::DREAM_COIL,
            EffectId::DOOM,
            EffectId::COLD_SNAP,
            EffectId::POISON_TOUCH,
            EffectId::VENOMANCER_VENOMOUS_GALE,
            EffectId::QOP_SHADOW_STRIKE,
            EffectId::THUNDER_STRIKE,
            EffectId::ENIGMA_MALEFICE,
            EffectId::CYCLONE,
            EffectId::DUST_OF_APPEARANCE,
        ] {
            let row = effect_def(carrier).expect("the carrier is an effect");
            assert_eq!((carrier, row.resist), (carrier, Resist::Fixed));
        }
    }

    #[test]
    fn no_hidden_effect_without_shown_in_world_is_ever_disclosed_to_an_opponent() {
        for def in EFFECTS.iter().filter(|row| !row.retired) {
            assert!(
                def.audience_declared,
                "{} ({:?}) must explicitly declare visibility",
                def.key, def.id
            );
            if def.hidden && !def.shown_in_world {
                assert!(
                    !def.audience
                        .includes(Team::Dire, Some(Team::Radiant), || Some(Team::Radiant)),
                    "hidden non-world effect {} ({:?}) must never be disclosed to an opponent wearing team",
                    def.key,
                    def.id
                );
                assert!(
                    !def.audience
                        .includes(Team::Dire, Some(Team::Radiant), || Some(Team::Dire)),
                    "hidden non-world effect {} ({:?}) must never be disclosed to an opposing caster",
                    def.key,
                    def.id
                );
            }
        }
        assert_eq!(
            effect_def(EffectId::ASSASSINATE_TARGET).unwrap().audience,
            EffectAudience::CasterSide
        );
        let tether_cd = effect_def(EffectId::WISP_TETHER_COOLDOWN).expect("tether cd exists");
        assert!(
            tether_cd.hidden
                && !tether_cd.shown_in_world
                && tether_cd.audience == EffectAudience::WearerSide
        );
        for cooldown in [
            EffectId::CADUCEUS_ENEMY_COOLDOWN,
            EffectId::CADUCEUS_ALLY_COOLDOWN,
            EffectId::OBJURGATION_CD,
        ] {
            let def = effect_def(cooldown).expect("cooldown effect exists");
            assert!(
                !def.hidden
                    && !def.shown_in_world
                    && def.audience == EffectAudience::WearerSide
                    && !def
                        .audience
                        .includes(Team::Dire, Some(Team::Radiant), || Some(Team::Radiant)),
                "{} must show on its wearer's HUD without disclosing cooldowns to opponents",
                def.key
            );
        }
        for public_stack in [
            EffectId::FORAGERS_NUTS_CONSUMED,
            EffectId::ESSENCE_SHIFT_PERMANENT_DEBUFF,
        ] {
            let def = effect_def(public_stack).expect("visible stack effect exists");
            assert!(!def.hidden && def.audience == EffectAudience::Public);
        }
    }

    #[test]
    fn what_a_carrier_fires_is_resisted_when_it_fires() {
        for fired in [
            EffectId::STUNNED,
            EffectId::COLD_FEET_FREEZE,
            EffectId::LAST_WORD_SILENCE,
            EffectId::DREAM_COIL_BREAK_STUN,
            EffectId::THUNDER_STRIKE_SLOW,
            EffectId::PHANTOMS_EMBRACE_DEBUFF,
        ] {
            let row = effect_def(fired).expect("the sub-effect is an effect");
            assert_eq!((fired, row.resist), (fired, Resist::Scaled));
        }
    }
}
