//! The states a unit can be in, as one set: what controls it, what protects it, what hides it.
//!
//! Dota names these as `MODIFIER_STATE_*` and lets each modifier declare which it holds. A [`State`] is
//! such a set, so every rule that asks "is this unit stunned, phased, hidden" reads one vocabulary instead of
//! its own flag type, and the conversions to the wire's [`StatusFlags`] and from a modifier's [`ModFlags`]
//! live in one place.

use dotaoss_proto::StatusFlags;

use crate::{Control, ModFlags};

macro_rules! states {
    ($($name:ident = $bit:literal),+ $(,)?) => {
        impl State {
            $(pub const $name: Self = Self(1 << $bit);)+

            /// Number of state bits currently defined (bits `0..BIT_COUNT`).
            pub const BIT_COUNT: u32 = {
                let bits: &[u32] = &[$($bit),+];
                let mut max = 0u32;
                let mut i = 0;
                while i < bits.len() {
                    if bits[i] >= max {
                        max = bits[i] + 1;
                    }
                    i += 1;
                }
                max
            };
        }

        const _: () = crate::assert_distinct_bits_u64(&[$(State::$name.0),+]);
    };
}

/// A set of unit states: a unit holds each state or does not, however many effects give it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct State(u64);

states! {
    STUNNED = 0,
    FEARED = 1,
    SILENCED = 2,
    ROOTED = 3,
    DISARMED = 4,
    MUTED = 5,
    HEXED = 6,
    BROKEN = 7,
    TAUNTED = 8,
    LEASHED = 9,
    PHASED = 10,
    ETHEREAL = 11,
    INVULNERABLE = 12,
    DEBUFF_IMMUNE = 13,
    MAGIC_IMMUNE = 14,
    INVISIBLE = 15,
    CONCEALED = 16,
    OUT_OF_GAME = 17,
    HIDDEN_BODY = 18,
    UNTARGETABLE = 19,
    FLYING_MOVEMENT = 20,
    FLYING_VISION = 21,
    TRUESIGHT_IMMUNE = 22,
}

/// The states the wire tells of, each with the [`StatusFlags`] bit that carries it. [`State::CONCEALED`] has
/// none: a concealed unit is told of through the sight rules, not as a status.
const WIRE: [(State, u32); 22] = [
    (State::STUNNED, StatusFlags::STUNNED),
    (State::FEARED, StatusFlags::FEARED),
    (State::SILENCED, StatusFlags::SILENCED),
    (State::ROOTED, StatusFlags::ROOTED),
    (State::DISARMED, StatusFlags::DISARMED),
    (State::MUTED, StatusFlags::MUTED),
    (State::HEXED, StatusFlags::HEXED),
    (State::BROKEN, StatusFlags::BROKEN),
    (State::TAUNTED, StatusFlags::TAUNTED),
    (State::LEASHED, StatusFlags::LEASHED),
    (State::PHASED, StatusFlags::PHASED),
    (State::ETHEREAL, StatusFlags::ETHEREAL),
    (State::INVULNERABLE, StatusFlags::INVULNERABLE),
    (State::DEBUFF_IMMUNE, StatusFlags::DEBUFF_IMMUNE),
    (State::MAGIC_IMMUNE, StatusFlags::MAGIC_IMMUNE),
    (State::INVISIBLE, StatusFlags::INVISIBLE),
    (State::OUT_OF_GAME, StatusFlags::OUT_OF_GAME),
    (State::HIDDEN_BODY, StatusFlags::HIDDEN_BODY),
    (State::UNTARGETABLE, StatusFlags::UNTARGETABLE),
    (State::FLYING_MOVEMENT, StatusFlags::FLYING_MOVEMENT),
    (State::FLYING_VISION, StatusFlags::FLYING_VISION),
    (State::TRUESIGHT_IMMUNE, StatusFlags::TRUESIGHT_IMMUNE),
];

/// What a modifier's flag sets, one state per flag: the flags that are no state (a haste that cannot be
/// slowed, a heal that is blocked) have none.
const FROM_MODIFIER: [(ModFlags, State); 20] = [
    (ModFlags::STUNNED, State::STUNNED),
    (ModFlags::FEARED, State::FEARED),
    (ModFlags::SILENCED, State::SILENCED),
    (ModFlags::ROOTED, State::ROOTED),
    (ModFlags::DISARMED, State::DISARMED),
    (ModFlags::MUTED, State::MUTED),
    (ModFlags::HEXED, State::HEXED),
    (ModFlags::BROKEN, State::BROKEN),
    (ModFlags::TAUNTED, State::TAUNTED),
    (ModFlags::LEASHED, State::LEASHED),
    (ModFlags::PHASED, State::PHASED),
    (ModFlags::ETHEREAL, State::ETHEREAL),
    (ModFlags::INVULNERABLE, State::INVULNERABLE),
    (ModFlags::DEBUFF_IMMUNE, State::DEBUFF_IMMUNE),
    (ModFlags::INVISIBLE, State::INVISIBLE),
    (ModFlags::OUT_OF_WORLD, State::OUT_OF_GAME),
    (ModFlags::UNTARGETABLE, State::UNTARGETABLE),
    (ModFlags::FLIES, State::FLYING_MOVEMENT),
    (ModFlags::FLYING_VISION, State::FLYING_VISION),
    (ModFlags::TRUE_SIGHT_IMMUNE, State::TRUESIGHT_IMMUNE),
];

impl State {
    /// No state at all.
    pub const NONE: Self = Self(0);

    /// The ten controls: what an effect holds on its bearer for a time of its own, as
    /// [`StatusFlags::CONTROLS`] tells them on the wire.
    pub const CONTROLS: Self = Self(
        Self::STUNNED.0
            | Self::FEARED.0
            | Self::SILENCED.0
            | Self::ROOTED.0
            | Self::DISARMED.0
            | Self::MUTED.0
            | Self::HEXED.0
            | Self::BROKEN.0
            | Self::TAUNTED.0
            | Self::LEASHED.0,
    );

    /// The state a control holds, as a generic control modifier applies it.
    #[must_use]
    pub const fn of_control(control: Control) -> Self {
        match control {
            Control::Stun => Self::STUNNED,
            Control::Root => Self::ROOTED,
            Control::Disarm => Self::DISARMED,
            Control::Silence => Self::SILENCED,
            Control::Break => Self::BROKEN,
            Control::Mute => Self::MUTED,
            Control::Hex => Self::HEXED,
            Control::Ethereal => Self::ETHEREAL,
        }
    }

    /// These states if `condition` holds, else none.
    #[must_use]
    pub const fn when(self, condition: bool) -> Self {
        if condition { self } else { Self::NONE }
    }

    /// These states with the controls a hex or a fear brings along: a hexed or feared unit neither casts,
    /// swings nor uses an item.
    #[must_use]
    pub const fn with_implied(self) -> Self {
        if self.intersects(Self(Self::HEXED.0 | Self::FEARED.0)) {
            Self(self.0 | Self::SILENCED.0 | Self::DISARMED.0 | Self::MUTED.0)
        } else {
            self
        }
    }

    /// The raw bits.
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// The raw bits packed into a `u32` (all defined states fit in [`Self::BIT_COUNT`] bits).
    #[must_use]
    pub const fn bits_u32(self) -> u32 {
        self.0 as u32
    }

    /// Reconstructs a [`State`] from packed `u32` state bits.
    #[must_use]
    pub const fn from_bits_u32(bits: u32) -> Self {
        Self(bits as u64)
    }

    /// Whether no state is held.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether every state of `other` is held.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether at least one state of `other` is held.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Every state held by either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The states held here and not in `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The states the wire tells of, as the status flags that carry them.
    #[must_use]
    pub const fn status_flags(self) -> StatusFlags {
        let mut bits = 0;
        let mut at = 0;
        while at < WIRE.len() {
            if self.contains(WIRE[at].0) {
                bits |= WIRE[at].1;
            }
            at += 1;
        }
        StatusFlags { bits }
    }

    /// The states a modifier's flags set.
    #[must_use]
    pub const fn from_modifier_flags(flags: ModFlags) -> Self {
        let mut held = Self::NONE;
        let mut at = 0;
        while at < FROM_MODIFIER.len() {
            if flags.has(FROM_MODIFIER[at].0) {
                held = held.union(FROM_MODIFIER[at].1);
            }
            at += 1;
        }
        held
    }
}

impl core::ops::BitOr for State {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl core::ops::BitOrAssign for State {
    fn bitor_assign(&mut self, other: Self) {
        *self = self.union(other);
    }
}

impl From<State> for StatusFlags {
    fn from(state: State) -> Self {
        state.status_flags()
    }
}

impl From<ModFlags> for State {
    fn from(flags: ModFlags) -> Self {
        Self::from_modifier_flags(flags)
    }
}

/// The states an effect holds on its bearer, by when it holds them: Dota's `CheckState` of a modifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateRow {
    /// Held as long as the effect is on.
    pub always: State,
    /// Held once the effect's fade time has run.
    pub after_fade: State,
    /// Held only while the effect winds up, before it takes hold.
    pub windup: State,
    /// Denied as long as the effect is on, whatever else gives them: Dota's `CheckState` of a state set
    /// false at a higher priority, as Dust of Appearance ends invisibility.
    pub cleared: State,
}

impl StateRow {
    /// An effect that holds no state.
    pub const NONE: Self = Self {
        always: State::NONE,
        after_fade: State::NONE,
        windup: State::NONE,
        cleared: State::NONE,
    };

    /// An effect that holds `states` for as long as it is on.
    #[must_use]
    pub const fn always(states: State) -> Self {
        Self {
            always: states,
            ..Self::NONE
        }
    }

    /// This row, holding `states` as well once the effect's fade time has run.
    #[must_use]
    pub const fn after_fade(self, states: State) -> Self {
        Self {
            after_fade: self.after_fade.union(states),
            ..self
        }
    }

    /// Both rows at once: what either holds, each at its own time.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            always: self.always.union(other.always),
            after_fade: self.after_fade.union(other.after_fade),
            windup: self.windup.union(other.windup),
            cleared: self.cleared.union(other.cleared),
        }
    }

    /// What it holds while its effect is in `phase`.
    #[must_use]
    pub const fn at(self, phase: Phase) -> State {
        match phase {
            Phase::Windup => self.always.union(self.windup),
            Phase::Fading => self.always,
            Phase::Held => self.always.union(self.after_fade),
        }
    }
}

/// How far an effect on a unit has come, which decides the part of its [`StateRow`] it holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// It winds up and has not taken hold yet.
    Windup,
    /// It has taken hold, and its fade time is still running.
    Fading,
    /// It has taken hold for good: no fade time, or its fade time has run.
    #[default]
    Held,
}

/// What one effect on a unit holds, as [`unit_states`] folds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holding {
    /// The states it holds at its phase.
    pub states: State,
    /// The states it denies, whatever else gives them.
    pub cleared: State,
    /// Whether debuff immunity keeps it dormant: a hostile debuff that does not pierce immunity. Its timer
    /// runs and nothing else of it does.
    pub dormant: bool,
}

/// The states of a unit: every state its effects hold, in modifier order, and those its motion holds it in,
/// less every state one of its effects denies.
///
/// Under debuff immunity (`immune`) a dormant effect holds and denies nothing. A state is held or not,
/// however many effects give it, and a denial outranks every grant, so the order matters to nothing but the
/// reading.
#[must_use]
pub fn unit_states(
    effects: impl IntoIterator<Item = Holding>,
    motion: State,
    immune: bool,
) -> State {
    let (held, cleared) = effects
        .into_iter()
        .filter(|holding| !(immune && holding.dormant))
        .fold((motion, State::NONE), |(held, cleared), holding| {
            (held.union(holding.states), cleared.union(holding.cleared))
        });
    held.without(cleared)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_STATE: [State; 23] = [
        State::STUNNED,
        State::FEARED,
        State::SILENCED,
        State::ROOTED,
        State::DISARMED,
        State::MUTED,
        State::HEXED,
        State::BROKEN,
        State::TAUNTED,
        State::LEASHED,
        State::PHASED,
        State::ETHEREAL,
        State::INVULNERABLE,
        State::DEBUFF_IMMUNE,
        State::MAGIC_IMMUNE,
        State::INVISIBLE,
        State::CONCEALED,
        State::OUT_OF_GAME,
        State::HIDDEN_BODY,
        State::UNTARGETABLE,
        State::FLYING_MOVEMENT,
        State::FLYING_VISION,
        State::TRUESIGHT_IMMUNE,
    ];

    #[test]
    fn the_ten_controls_are_the_controls_of_the_wire() {
        assert_eq!(State::CONTROLS.status_flags().bits, StatusFlags::CONTROLS);
        assert_eq!(State::CONTROLS.bits().count_ones(), 10);
    }

    #[test]
    fn every_state_but_concealed_maps_to_its_own_wire_bit() {
        let mut seen = 0_u32;
        for state in EVERY_STATE.into_iter().filter(|&s| s != State::CONCEALED) {
            let bits = state.status_flags().bits;
            assert_eq!(bits.count_ones(), 1, "{state:?} carries one wire bit");
            assert_eq!(seen & bits, 0, "{state:?} shares its wire bit");
            seen |= bits;
        }
    }

    #[test]
    fn concealed_has_no_wire_bit() {
        assert_eq!(State::CONCEALED.status_flags().bits, 0);
    }

    #[test]
    fn a_set_maps_to_the_union_of_its_wire_bits() {
        let held = State::STUNNED | State::PHASED | State::HIDDEN_BODY;
        assert_eq!(
            held.status_flags().bits,
            StatusFlags::STUNNED | StatusFlags::PHASED | StatusFlags::HIDDEN_BODY
        );
    }

    #[test]
    fn modifier_flags_set_the_state_of_the_same_name() {
        let flags = ModFlags::STUNNED
            .and(ModFlags::PHASED)
            .and(ModFlags::TRUE_SIGHT_IMMUNE)
            .and(ModFlags::OUT_OF_WORLD);
        assert_eq!(
            State::from(flags),
            State::STUNNED | State::PHASED | State::TRUESIGHT_IMMUNE | State::OUT_OF_GAME
        );
    }

    #[test]
    fn modifier_flags_that_are_no_state_set_none() {
        let flags = ModFlags::UNSLOWABLE
            .and(ModFlags::TRUE_STRIKE)
            .and(ModFlags::DISABLE_HEALING)
            .and(ModFlags::ZERO_VISION);
        assert_eq!(State::from(flags), State::NONE);
    }

    #[test]
    fn every_modifier_flag_state_pair_is_distinct() {
        for (at, (flag, state)) in FROM_MODIFIER.iter().enumerate() {
            assert_eq!(State::from_modifier_flags(*flag), *state);
            for (other_flag, other_state) in &FROM_MODIFIER[..at] {
                assert_ne!(flag, other_flag);
                assert_ne!(state, other_state);
            }
        }
    }

    #[test]
    fn a_set_holds_what_it_contains_and_loses_what_it_is_without() {
        let held = State::ROOTED | State::MUTED;
        assert!(held.contains(State::ROOTED));
        assert!(!held.contains(State::ROOTED | State::STUNNED));
        assert!(held.intersects(State::ROOTED | State::STUNNED));
        assert_eq!(held.without(State::ROOTED), State::MUTED);
        assert!(State::NONE.is_empty());
    }

    fn holding(states: State, cleared: State, dormant: bool) -> Holding {
        Holding {
            states,
            cleared,
            dormant,
        }
    }

    #[test]
    fn a_unit_holds_every_state_of_its_effects_and_its_motion() {
        let effects = [
            holding(State::ROOTED, State::NONE, false),
            holding(State::SILENCED, State::NONE, true),
        ];
        assert_eq!(
            unit_states(effects, State::STUNNED, false),
            State::STUNNED | State::ROOTED | State::SILENCED
        );
    }

    #[test]
    fn debuff_immunity_keeps_a_dormant_effect_from_holding_anything() {
        let effects = [
            holding(State::ROOTED, State::NONE, false),
            holding(State::SILENCED, State::INVISIBLE, true),
            holding(State::INVISIBLE, State::NONE, false),
        ];
        assert_eq!(
            unit_states(effects, State::NONE, true),
            State::ROOTED | State::INVISIBLE
        );
    }

    #[test]
    fn a_denied_state_is_not_held_whichever_effect_comes_first() {
        let reveal = holding(State::NONE, State::INVISIBLE, false);
        let fade = holding(State::INVISIBLE | State::PHASED, State::NONE, false);
        assert_eq!(
            unit_states([reveal, fade], State::NONE, false),
            State::PHASED
        );
        assert_eq!(
            unit_states([fade, reveal], State::NONE, false),
            State::PHASED
        );
    }

    #[test]
    fn a_row_holds_its_fade_states_only_once_the_fade_has_run() {
        let row = StateRow::always(State::PHASED).after_fade(State::INVISIBLE);
        assert_eq!(row.at(Phase::Fading), State::PHASED);
        assert_eq!(row.at(Phase::Held), State::PHASED | State::INVISIBLE);
    }

    #[test]
    fn a_hex_or_a_fear_brings_its_controls_along() {
        let bundle = State::SILENCED | State::DISARMED | State::MUTED;
        assert_eq!(State::HEXED.with_implied(), State::HEXED | bundle);
        assert_eq!(State::FEARED.with_implied(), State::FEARED | bundle);
        assert_eq!(State::ROOTED.with_implied(), State::ROOTED);
    }
}
