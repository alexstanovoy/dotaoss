//! What a unit's modifiers hold it in: the controls (stun, silence, root, ...) and the states other rules
//! read, all through [`World::unit_states`].

use dotaoss_core::passive_policy::{IllusionPolicy, illusion_policy, is_breakable};
use dotaoss_core::{AbilityData, Holding, ModifierKind, State};
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::{Modifier, World, disabled_in};

/// Whether a modifier holds its bearer helpless: stunned, hexed, feared, taunted or out of the world.
pub fn is_hard_disable_kind(kind: ModifierKind) -> bool {
    kind.held_states().intersects(
        State::STUNNED
            .union(State::HEXED)
            .union(State::FEARED)
            .union(State::OUT_OF_GAME),
    ) || dotaoss_core::control::is_taunt_effect(kind.effect_id())
        || kind
            .declarative_flags()
            .has(dotaoss_core::ModFlags::VISIBLE_OUT_OF_WORLD)
}

/// Whether `kind` explicitly sets the Dota `MODIFIER_STATE_TAUNTED` flag (as opposed to Duel on
/// its caster or Ringmaster's Wheel mesmerize, which force actions/movement without `TAUNTED`).
pub fn kind_taunts(kind: ModifierKind) -> bool {
    kind.held_states().contains(State::TAUNTED)
}

impl World {
    /// What one modifier holds its bearer in: the states of its kind and effect row, a leash it was put on
    /// as, and a taunt only while its taunter can still be attacked. `immune` is the bearer's debuff immunity.
    fn holding(&self, held: &Modifier, immune: bool) -> Holding {
        let mut holding = held.holding();
        if held.is_leashed() {
            holding.states |= State::LEASHED;
        }
        if holding.states.contains(State::TAUNTED) && self.taunt_source(held, immune).is_none() {
            holding.states = holding.states.without(State::TAUNTED);
        }
        holding.dormant = immune && held.states_yield_to_immunity();
        holding
    }

    /// Uncached reference computation of unit states matching `keep`.
    fn states_where(
        &self,
        entity: Entity,
        motion: State,
        keep: impl Fn(&Modifier) -> bool,
    ) -> State {
        let immune = self.is_debuff_immune(entity);
        let effects = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.active())
            .filter(|held| keep(held))
            .map(|held| self.holding(held, immune));
        dotaoss_core::unit_states(effects, motion, immune)
    }

    /// Cached `(held, cleared)` modifier states for `entity`, resolving live taunt sources only
    /// when a working taunt modifier is present.
    #[inline]
    fn cached_effect_parts(&self, entity: Entity) -> (State, State, bool) {
        let Some(on_it) = self.modifiers.get(entity) else {
            return (State::NONE, State::NONE, false);
        };
        let cache = on_it.state_cache();
        let mut held = cache.held;
        if cache.has_taunt && self.taunted_by_in(on_it, cache.debuff_immune).is_some() {
            held |= State::TAUNTED;
        }
        (held, cache.cleared, cache.has_wearer_only_stun)
    }

    /// Unit states granted by an ability's cast-point windup, if `entity` is currently in one.
    pub fn cast_windup_states(&self, entity: Entity) -> State {
        let Some(crate::game::ActionState::CastAbility {
            slot,
            phase: crate::game::ActionPhase::Before { .. },
            ..
        }) = self.action.get(entity).map(|action| action.state)
        else {
            return State::NONE;
        };
        dotaoss_core::ability_def(self.ability_in(entity, slot))
            .map_or(State::NONE, |def| def.windup_states)
    }

    /// Every state `entity` is in: what its modifiers hold it in, what a push carrying it does,
    /// and any cast-point windup states.
    pub fn unit_states(&self, entity: Entity) -> State {
        let motion = self
            .motion_states(entity)
            .union(self.cast_windup_states(entity));
        let (held, cleared, _) = self.cached_effect_parts(entity);
        let state = held.union(motion).without(cleared);
        #[cfg(debug_assertions)]
        {
            let expected = self.states_where(entity, motion, |_| true);
            debug_assert_eq!(state, expected, "cached unit_states diverged");
        }
        state
    }

    /// The states of `entity` a viewer of another side is told of: the wearer alone knows of a stun that
    /// only its own effect tells ([`dotaoss_core::disclosure::wearer_only_stun`]).
    pub fn public_unit_states(&self, entity: Entity) -> State {
        let motion = self
            .motion_states(entity)
            .union(self.cast_windup_states(entity));
        let (held, cleared, has_wearer_only_stun) = self.cached_effect_parts(entity);
        if !has_wearer_only_stun {
            let state = held.union(motion).without(cleared);
            #[cfg(debug_assertions)]
            {
                let expected = self.states_where(entity, motion, |held| {
                    !dotaoss_core::disclosure::wearer_only_stun(held.effect_id())
                });
                debug_assert_eq!(state, expected, "cached public_unit_states diverged");
            }
            return state;
        }
        self.states_where(entity, motion, |held| {
            !dotaoss_core::disclosure::wearer_only_stun(held.effect_id())
        })
    }

    /// The states the modifiers of `entity` alone hold it in.
    #[inline]
    fn effect_states(&self, entity: Entity) -> State {
        let (held, cleared, _) = self.cached_effect_parts(entity);
        let state = held.without(cleared);
        #[cfg(debug_assertions)]
        {
            let expected = self.states_where(entity, State::NONE, |_| true);
            debug_assert_eq!(state, expected, "cached effect_states diverged");
        }
        state
    }

    pub fn controlled(&self, entity: Entity, control: dotaoss_core::Control) -> bool {
        self.effect_states(entity)
            .contains(State::of_control(control))
    }

    /// Whether an entity is silenced.
    pub fn silenced(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Silence)
    }

    /// Whether an entity is hexed (unsuppressed by Debuff Immunity).
    pub fn hexed(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Hex)
    }

    /// Whether an entity is leashed (blocks TP/Blink without cancelling non-TP channels).
    pub fn leashed(&self, entity: Entity) -> bool {
        self.effect_states(entity).contains(State::LEASHED)
    }

    pub fn held(&self, entity: Entity) -> bool {
        self.held_without_push(entity) || self.motion_states(entity).contains(State::STUNNED)
    }

    fn has_hookshot_grip(&self, entity: Entity) -> bool {
        self.has_effect(entity, dotaoss_proto::EffectId::HOOKSHOT)
    }

    /// Whether `entity` is held by any `State::STUNNED` source other than a generic plain stun
    /// (`ModifierKind::Stunned` or `ModifierKind::Control { control: Control::Stun, .. }`):
    /// motion holds, landing holds, suspension/displacement/grip effects (Chronosphere, Black Hole,
    /// Telekinesis, Reverse Polarity, Flaming Lasso, Cyclone, Hookshot, etc.), and bespoke or
    /// effect-row stun modifiers (such as Earth Spike, Impale, and Avalanche) whose interaction
    /// with uninterruptible leaps has not been measured live yet.
    pub fn held_beyond_plain_stun(&self, entity: Entity) -> bool {
        if self.motion_states(entity).contains(State::STUNNED)
            || self.landing_hold.binary_search(&entity).is_ok()
        {
            return true;
        }
        let Some(on_it) = self.modifiers.get(entity) else {
            return false;
        };
        let cache = on_it.state_cache();
        if !cache.held.contains(State::STUNNED) {
            return false;
        }
        on_it.working(cache.debuff_immune).any(|held| {
            held.held_states().contains(State::STUNNED)
                && !matches!(
                    held.kind,
                    ModifierKind::Stunned
                        | ModifierKind::Control {
                            control: dotaoss_core::Control::Stun,
                            ..
                        }
                )
        })
    }

    /// Whether `entity` is held in a way that also stops walking (every stun/push/grip except a
    /// self-cast movable Cyclone such as Wind Waker, which carries `StatusFlags::STUNNED` while
    /// allowing movement at its `movable_speed`).
    pub fn held_cannot_walk(&self, entity: Entity) -> bool {
        if self.motion_states(entity).contains(State::STUNNED)
            || self.has_hookshot_grip(entity)
            || self.landing_hold.binary_search(&entity).is_ok()
            || self.is_burrowing(entity)
        {
            return true;
        }
        let Some(on_it) = self.modifiers.get(entity) else {
            return false;
        };
        let cache = on_it.state_cache();
        if !cache.held.contains(State::STUNNED) {
            return false;
        }
        on_it.working(cache.debuff_immune).any(|held| {
            held.held_states().contains(State::STUNNED)
                && !matches!(
                    held.kind,
                    ModifierKind::Cyclone { movable_speed, .. } if movable_speed > 0
                )
        })
    }

    pub fn channel_held(&self, entity: Entity) -> bool {
        self.held_without_push(entity)
            || self
                .push
                .get(entity)
                .is_some_and(|push| push.kind == crate::game::PushKind::Carry)
    }

    fn held_without_push(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Stun)
            || self.landing_hold.binary_search(&entity).is_ok()
            || self.is_burrowing(entity)
    }

    /// Whether an entity is rooted: it cannot walk, nor turn to walk, but
    /// still swings and casts.
    pub fn rooted(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Root)
    }

    /// Whether an entity is disarmed: it cannot begin a swing.
    /// Ghost Form, other ethereal effects (except Centaur's Hitch a Ride cart, where the passenger
    /// remains attack-immune yet able to attack normally), and secondary (reflected or Soulbound)
    /// channels also disarm (Dota 7.42a build 6997).
    pub fn disarmed(&self, entity: Entity) -> bool {
        self.demo_hidden.contains(entity)
            || self.controlled(entity, dotaoss_core::Control::Disarm)
            || (self.attack_immune(entity)
                && !self.can_attack_ethereal(entity)
                && !self.cart_only_ethereal(entity))
            || self.holds_instance_channel(entity)
    }

    /// Whether no attack reaches an entity: an ethereal one (Dota's Ghost
    /// Form: "cannot attack or be attacked"), whether the attack is an
    /// enemy's or an ally's.
    pub fn attack_immune(&self, entity: Entity) -> bool {
        self.stats.get(entity).is_some_and(|stats| stats.ethereal)
    }

    /// Whether an entity is muted: it uses no item.
    pub fn muted(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Mute)
    }

    /// Whether `entity` is broken (passives disabled).
    pub fn broken(&self, entity: Entity) -> bool {
        self.controlled(entity, dotaoss_core::Control::Break)
    }

    /// Whether `ability` works for `unit` as it stands: Break has not disabled it
    /// ([`is_breakable`]), and an illusion has it at all ([`illusion_policy`]). Its rank is the
    /// caller's to read.
    #[must_use]
    pub fn passive_active(&self, unit: Entity, ability: AbilityId) -> bool {
        !(is_breakable(ability) && self.broken(unit))
            && (illusion_policy(ability) == IllusionPolicy::Inherits || !self.wears_illusion(unit))
    }

    /// [`World::passive_active`] for a passive of a summon that has a script and no id of its own.
    #[must_use]
    pub fn summon_passive_active(&self, summon: Entity, script: &AbilityData) -> bool {
        script.breakable != Some(true) || !self.broken(summon)
    }

    /// Whether a modifier on a unit is disabled: [`disabled_in`].
    pub fn disabled(&self, held: &Modifier) -> bool {
        disabled_in(&self.modifiers, held)
    }

    /// Whether an entity is feared: it runs from whoever put the fear on,
    /// and neither swings nor casts until it lifts.
    pub fn feared(&self, entity: Entity) -> bool {
        self.effect_states(entity).contains(State::FEARED)
    }

    /// Whether this entity's seat keeps it from acquiring anybody while idle or on hold: a created
    /// dummy hero, or the hero of a player who turned auto-attack off and the illusions of it. A
    /// ward or a summon fights on its own either way.
    pub fn seat_auto_attack_disabled(&self, entity: Entity) -> bool {
        let illusion_of = self
            .owner
            .get(entity)
            .filter(|_| self.illusion.contains(entity));
        self.seats.iter().any(|seat| {
            let hero = seat.unit == Some(entity);
            (seat.created && hero)
                || (seat.no_auto_attack && (hero || illusion_of == Some(&seat.slot)))
        })
    }

    pub fn demo_shared_auto_attack_disabled(&self, entity: Entity) -> bool {
        if !self.demo_shared.contains(entity) {
            return false;
        }
        match self.owner.get(entity) {
            None => true,
            Some(&slot) => self
                .seats
                .iter()
                .any(|seat| seat.slot == slot && seat.no_auto_attack),
        }
    }

    /// Whether an entity wears what keeps it from taking anybody on of its
    /// own accord ([`ModifierKind::disables_auto_attack`]).
    pub fn auto_attack_disabled(&self, entity: Entity) -> bool {
        self.demo_shared_auto_attack_disabled(entity)
            || self.seat_auto_attack_disabled(entity)
            || self
                .modifiers
                .get(entity)
                .is_some_and(|on_it| on_it.active().any(|held| held.kind.disables_auto_attack()))
    }

    /// Whoever a feared entity runs from, while that one is still known.
    pub fn flees_from(&self, entity: Entity) -> Option<Entity> {
        let on_it = self.modifiers.get(entity)?;
        let cache = on_it.state_cache();
        if !cache.held.contains(State::FEARED) {
            return None;
        }
        on_it
            .working(cache.debuff_immune)
            .filter(|held| held.held_states().contains(State::FEARED))
            .find_map(|held| held.source)
    }

    /// Whoever is currently taunting `entity`, if that taunter is still alive and targetable.
    pub fn taunted_by(&self, entity: Entity) -> Option<Entity> {
        let on_it = self.modifiers.get(entity)?;
        let cache = on_it.state_cache();
        if !cache.has_taunt {
            return None;
        }
        self.taunted_by_in(on_it, cache.debuff_immune)
    }

    fn taunted_by_in(&self, on_it: &crate::game::Modifiers, immune: bool) -> Option<Entity> {
        on_it
            .active()
            .find_map(|held| self.taunt_source(held, immune))
    }

    pub fn kind_taunts(kind: ModifierKind) -> bool {
        kind_taunts(kind)
    }

    pub fn taunt_source(&self, held: &Modifier, immune: bool) -> Option<Entity> {
        if !held.held_states().contains(State::TAUNTED)
            || crate::game::modifier_suppressed_by_immunity(held, immune)
        {
            return None;
        }
        held.source.filter(|&taunter| {
            self.alive(taunter)
                && !self.is_out_of_world(taunter)
                && !self.stats.get(taunter).is_some_and(|s| s.invulnerable)
        })
    }

    /// Whether `entity` is currently taunted (forced to attack its taunter, cannot issue manual orders).
    pub fn taunted(&self, entity: Entity) -> bool {
        self.taunted_by(entity).is_some()
    }

    /// The [`StatusFlags::CONTROLS`](dotaoss_proto::StatusFlags::CONTROLS) one modifier holds on its
    /// bearer this tick, as [`World::unit_states`] reads it, so that a control is told on exactly the
    /// effects that cause it. A hostile debuff `bearer_immune` keeps dormant holds nothing: its timer runs
    /// and nothing else of it does.
    pub fn held_controls(&self, held: &Modifier, bearer_immune: bool) -> u32 {
        if held.ticks_left == Some(0) {
            return 0;
        }
        let states = dotaoss_core::unit_states(
            [self.holding(held, bearer_immune)],
            State::NONE,
            bearer_immune,
        );
        states.status_flags().bits & dotaoss_proto::StatusFlags::CONTROLS
    }
}
