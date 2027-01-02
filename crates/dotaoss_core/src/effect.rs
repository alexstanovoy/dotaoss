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
    hidden(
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
    hidden(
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

/// Visible effects explicitly declared public to both sides.
const PUBLIC_EFFECT_IDS: &[u16] = &[
    1, 2, 3, 4, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 28,
    29, 30, 31, 32, 33, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53,
    54, 55, 56, 57, 58, 59, 64, 66, 67, 68, 69, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 86,
    87, 90, 91, 92, 93, 94, 95, 96, 98, 101, 103, 104, 105, 106, 107, 108, 109, 110, 111, 114, 115,
    116, 117, 118, 119, 120, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 134, 135, 137, 138,
    140, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 157, 158, 159, 160, 161,
    162, 163, 164, 165, 167, 168, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184,
    185, 186, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 200, 201, 202, 203, 204, 205, 206,
    207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 223, 224, 225, 226,
    229, 230, 233, 234, 235, 236, 238, 241, 242, 243, 244, 245, 247, 254, 255, 256, 257, 258, 259,
    261, 262, 263, 264, 266, 267, 268, 269, 270, 272, 273, 275, 280, 281, 282, 284, 285, 286, 287,
    288, 290, 291, 292, 293, 294, 295, 296, 297, 298, 300, 301, 302, 303, 304, 305, 307, 308, 309,
    310, 311, 312, 313, 314, 315, 316, 317, 318, 319, 320, 321, 322, 323, 324, 325, 327, 330, 331,
    332, 333, 334, 335, 336, 337, 338, 339, 340, 341, 342, 343, 344, 345, 346, 347, 348, 349, 350,
    351, 354, 355, 356, 357, 360, 361, 362, 363, 364, 365, 366, 367, 368, 369, 370, 371, 373, 374,
    375, 376, 378, 379, 380, 381, 382, 383, 385, 386, 387, 388, 389, 390, 391, 392, 393, 394, 395,
    396, 397, 401, 402, 403, 404, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 417, 419, 420,
    421, 422, 423, 424, 425, 426, 427, 428, 429, 430, 431, 433, 434, 435, 436, 437, 438, 439, 440,
    441, 442, 443, 444, 445, 448, 449, 450, 451, 452, 453, 454, 455, 457, 458, 459, 460, 461, 462,
    463, 464, 465, 466, 467, 468, 469, 470, 471, 472, 473, 474, 477, 478, 479, 480, 481, 482, 483,
    484, 485, 486, 487, 488, 489, 490, 491, 492, 493, 494, 495, 497, 498, 499, 500, 501, 502, 503,
    504, 505, 506, 507, 509, 510, 511, 512, 513, 514, 515, 516, 517, 518, 519, 520, 522, 523, 524,
    525, 526, 527, 528, 529, 530, 533, 534, 535, 536, 537, 538, 539, 540, 541, 542, 543, 546, 547,
    548, 550, 551, 552, 553, 554, 555, 556, 557, 558, 559, 560, 561, 562, 563, 565, 566, 567, 568,
    569, 570, 571, 572, 573, 575, 576, 577, 578, 579, 580, 582, 583, 584, 585, 586, 587, 588, 589,
    590, 591, 592, 593, 594, 595, 596, 597, 598, 600, 601, 603, 604, 605, 606, 607, 608, 611, 612,
    614, 615, 616, 617, 618, 619, 620, 621, 622, 623, 624, 625, 626, 627, 628, 629, 631, 632, 633,
    634, 635, 636, 637, 638, 640, 641, 642, 643, 644, 645, 646, 647, 648, 649, 650, 651, 653, 654,
    656, 657, 658, 659, 660, 661, 662, 664, 665, 666, 667, 668, 669, 670, 671, 672, 673, 674, 676,
    677, 678, 679, 680, 681, 682, 683, 684, 685, 686, 687, 689, 690, 691, 692, 693, 694, 695, 696,
    697, 698, 699, 701, 702, 703, 704, 705, 706, 707, 708, 709, 710, 712, 713, 714, 715, 716, 718,
    720, 721, 722, 724, 725, 727, 728, 729, 730, 731, 732, 733, 734, 735, 736, 738, 739, 740, 741,
    743, 744, 745, 746, 747, 748, 749, 750, 751, 752, 753, 754, 755, 756, 757, 758, 759, 760, 761,
    762, 763, 765, 766, 767, 768, 769, 770, 771, 772, 773, 774, 775, 776, 777, 778, 779, 780, 781,
    783, 784, 786, 788, 789, 790, 791, 792, 793, 794, 795, 796, 798, 799, 800, 801, 802, 803, 805,
    806, 807, 808, 809, 810, 811, 812, 813, 814, 815, 816, 818, 819, 820, 822, 823, 824, 825, 826,
    827, 830, 831, 832, 833, 835, 836, 837, 839, 840, 842, 844, 845, 846, 850, 851, 852, 853, 854,
    855, 856, 857, 858, 859, 860, 861, 862, 863, 864, 868, 869, 870, 871, 872, 873, 874, 875, 876,
    877, 878, 879, 880, 881, 882, 883, 884, 885, 886, 887, 888, 891, 892, 893, 894, 895, 896, 897,
    898, 899, 900, 902, 903, 905, 906, 907, 908, 910, 911, 912, 913, 914, 915, 916, 917, 918, 919,
    920, 921, 922, 923, 924, 925, 926, 927, 928, 929, 930, 931, 932, 933, 934, 936, 937, 938, 939,
    940, 948, 949, 951, 953, 954, 955, 956, 957, 958, 959, 960, 961, 962, 963, 964, 966, 967, 968,
    969, 985, 989, 990, 991, 992, 993, 994, 996, 997, 998, 999, 1000, 1001, 1002, 1004, 1005, 1007,
    1008, 1009, 1010, 1011, 1012, 1013, 1014, 1015, 1016, 1017, 1019, 1020, 1021, 1022, 1023, 1024,
    1025, 1026, 1027, 1028, 1029, 1032, 1033, 1035, 1036, 1037, 1038, 1039, 1040, 1041, 1043, 1046,
    1047, 1050, 1051, 1052, 1053, 1054, 1055, 1056, 1057, 1058, 1059, 1060, 1061, 1062, 1063, 1064,
    1065, 1067, 1068, 1072, 1074, 1075, 1076, 1077, 1080, 1081, 1082, 1089, 1090, 1091, 1093, 1094,
    1095, 1096, 1099, 1101, 1102, 1103, 1105, 1106, 1107, 1108, 1110, 1112, 1113, 1114, 1115, 1116,
    1117, 1118, 1119, 1121, 1122, 1123, 1124, 1125, 1126, 1127, 1128, 1129, 1130, 1131, 1132, 1133,
    1136, 1138, 1139, 1140, 1142, 1144, 1145, 1147, 1148, 1149, 1150, 1153, 1154, 1155, 1156, 1158,
    1159, 1160, 1161, 1162, 1163, 1164, 1165, 1167, 1168, 1169, 1171, 1172, 1173, 1174, 1175, 1176,
    1179, 1180, 1182, 1183, 1186, 1187, 1189, 1190, 1191, 1192, 1193, 1195, 1196, 1197, 1203, 1204,
    1205, 1206, 1207, 1209, 1212, 1213, 1214, 1215,
];

/// Visible effects explicitly restricted to the wearer side.
const WEARER_SIDE_EFFECT_IDS: &[u16] = &[60, 133, 170, 847, 935, 1198, 1199, 1200, 1201, 1202];

/// Visible effects explicitly restricted to the caster side.
const CASTER_SIDE_EFFECT_IDS: &[u16] = &[377, 432];

/// Modifiers hidden from both sides on the wire.
const HIDDEN_EFFECT_IDS: &[u16] = &[
    34, 237, 240, 260, 276, 328, 456, 1018, 1045, 1049, 1069, 1078, 1079, 1111, 1134, 1135, 1141,
    1170, 1208,
];

/// Hidden non-visual modifiers restricted strictly to the wearer side.
const HIDDEN_OWN_SIDE_EFFECT_IDS: &[u16] = &[299, 508, 711, 848, 865, 1044, 1048, 1070, 1146];

/// Modifiers hidden from the buff bar but rendered in the world for both sides.
const HIDDEN_SHOWN_IN_WORLD_PUBLIC_IDS: &[u16] = &[
    61, 63, 99, 139, 142, 166, 228, 231, 239, 265, 274, 278, 279, 306, 326, 329, 352, 353, 372,
    384, 415, 416, 476, 496, 521, 581, 602, 609, 613, 630, 652, 655, 700, 717, 719, 742, 764, 782,
    787, 797, 804, 821, 828, 829, 841, 843, 889, 890, 909, 950, 995, 1031, 1066, 1083, 1097, 1098,
    1109, 1120, 1137, 1143, 1151, 1152, 1157, 1166, 1181, 1184, 1185, 1188, 1194, 1210, 1211,
];

/// Modifiers hidden from the buff bar but rendered in the world for the caster side.
const HIDDEN_SHOWN_IN_WORLD_CASTER_SIDE_IDS: &[u16] = &[289];

/// Modifiers hidden from the buff bar but rendered in the world for wearer or caster side.
const HIDDEN_SHOWN_IN_WORLD_WEARER_OR_CASTER_SIDE_IDS: &[u16] = &[574];

const fn apply_effect_visibility(
    table: &mut [EffectDef; EFFECT_COUNT],
    placed: &[bool; EFFECT_COUNT],
    ids: &[u16],
    audience: EffectAudience,
    hidden: bool,
    shown_in_world: bool,
) {
    let mut i = 0;
    while i < ids.len() {
        let id = ids[i] as usize;
        assert!(id < EFFECT_COUNT, "visibility table id runs past EFFECTS");
        assert!(
            placed[id] && !table[id].retired,
            "visibility table must reference only live effects"
        );
        assert!(
            !table[id].audience_declared,
            "duplicate or conflicting visibility declaration for live effect"
        );
        table[id].audience = audience;
        table[id].hidden = hidden;
        table[id].shown_in_world = shown_in_world;
        table[id].audience_declared = true;
        i += 1;
    }
}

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
    apply_effect_visibility(
        &mut table,
        &placed,
        PUBLIC_EFFECT_IDS,
        EffectAudience::Public,
        false,
        false,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        WEARER_SIDE_EFFECT_IDS,
        EffectAudience::WearerSide,
        false,
        false,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        CASTER_SIDE_EFFECT_IDS,
        EffectAudience::CasterSide,
        false,
        false,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        HIDDEN_EFFECT_IDS,
        EffectAudience::Hidden,
        true,
        false,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        HIDDEN_OWN_SIDE_EFFECT_IDS,
        EffectAudience::WearerSide,
        true,
        false,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        HIDDEN_SHOWN_IN_WORLD_PUBLIC_IDS,
        EffectAudience::Public,
        true,
        true,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        HIDDEN_SHOWN_IN_WORLD_CASTER_SIDE_IDS,
        EffectAudience::CasterSide,
        true,
        true,
    );
    apply_effect_visibility(
        &mut table,
        &placed,
        HIDDEN_SHOWN_IN_WORLD_WEARER_OR_CASTER_SIDE_IDS,
        EffectAudience::WearerOrCasterSide,
        true,
        true,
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
            assert!(def.hidden && !def.shown_in_world && def.audience == EffectAudience::Hidden);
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
