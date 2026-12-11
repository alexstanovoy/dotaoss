//! What a modifier holds on its bearer: the controls (stun, silence, root, ...) and the states other rules read.

use bota_core::ModifierKind;
use bota_proto::AbilityId;

use crate::engine::Entity;
use crate::game::{Modifier, World, disabled_in};

pub(super) fn is_hard_disable_kind(kind: ModifierKind) -> bool {
    kind.controls(bota_core::Control::Stun)
        || kind.hexes()
        || bota_core::control::is_taunt_effect(kind.effect_id())
        || matches!(kind, ModifierKind::Cyclone { .. } | ModifierKind::Feared)
        || matches!(
            kind,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                if flags.has(bota_core::ModFlags::FEARED)
                    || flags.has(bota_core::ModFlags::OUT_OF_WORLD)
                    || flags.has(bota_core::ModFlags::VISIBLE_OUT_OF_WORLD)
        )
}

/// Whether `kind` explicitly sets the Dota `MODIFIER_STATE_TAUNTED` flag (as opposed to Duel on
/// its caster or Ringmaster's Wheel mesmerize, which force actions/movement without `TAUNTED`).
pub(crate) fn kind_taunts(kind: ModifierKind) -> bool {
    matches!(kind, ModifierKind::Taunted { .. })
        || matches!(
            kind,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                if flags.has(bota_core::ModFlags::TAUNTED)
        )
}

impl World {
    pub fn controlled(&self, entity: Entity, control: bota_core::Control) -> bool {
        self.working_modifiers(entity)
            .any(|m| m.kind.controls(control))
    }

    /// Whether an entity is silenced.
    pub fn silenced(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Silence)
    }

    /// Whether an entity is hexed (unsuppressed by Debuff Immunity).
    pub fn hexed(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::hexes)
    }

    /// Whether an entity is leashed (blocks TP/Blink without cancelling non-TP channels).
    pub fn leashed(&self, entity: Entity) -> bool {
        self.working_modifiers(entity).any(Modifier::is_leashed)
    }

    pub fn held(&self, entity: Entity) -> bool {
        self.held_without_push(entity)
            || self
                .motion_states(entity)
                .contains(bota_core::State::STUNNED)
    }

    fn has_hookshot_grip(&self, entity: Entity) -> bool {
        self.wears_effect(entity, bota_proto::EffectId::HOOKSHOT)
    }

    /// Whether `entity` is held in a way that also stops walking (every stun/push/grip except a
    /// self-cast movable Cyclone such as Wind Waker, which carries `StatusFlags::STUNNED` while
    /// allowing movement at its `movable_speed`).
    pub(crate) fn held_cannot_walk(&self, entity: Entity) -> bool {
        if self.push.get(entity).is_some_and(|push| push.carries())
            || self.has_hookshot_grip(entity)
            || self.landing_hold.binary_search(&entity).is_ok()
        {
            return true;
        }
        self.working_modifiers(entity).any(|held| {
            held.kind.controls(bota_core::Control::Stun)
                && !matches!(
                    held.kind,
                    ModifierKind::Cyclone { movable_speed, .. } if movable_speed > 0
                )
        })
    }

    pub(in crate::game::systems) fn channel_held(&self, entity: Entity) -> bool {
        self.held_without_push(entity)
            || self
                .push
                .get(entity)
                .is_some_and(|push| push.kind == crate::game::PushKind::Carry)
    }

    fn held_without_push(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Stun)
            || self.has_hookshot_grip(entity)
            || self.landing_hold.binary_search(&entity).is_ok()
    }

    /// Whether an entity is rooted: it cannot walk, nor turn to walk, but
    /// still swings and casts.
    pub fn rooted(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Root)
    }

    /// Whether an entity is disarmed: it cannot begin a swing.
    /// Ghost Form and other ethereal effects also disarm.
    pub fn disarmed(&self, entity: Entity) -> bool {
        self.demo_hidden.contains(entity)
            || self.controlled(entity, bota_core::Control::Disarm)
            || (self.attack_immune(entity) && !self.can_attack_ethereal(entity))
            || self.beyond_attack_leash(entity)
    }

    /// Whether no attack reaches an entity: an ethereal one (Dota's Ghost
    /// Form: "cannot attack or be attacked"), whether the attack is an
    /// enemy's or an ally's.
    pub fn attack_immune(&self, entity: Entity) -> bool {
        self.stats.get(entity).is_some_and(|stats| stats.ethereal)
    }

    /// Whether an entity is muted: it uses no item.
    pub fn muted(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::mutes)
    }

    /// Whether an entity wears an active, unsuppressed modifier of a kind `state` holds for.
    fn wears_state(&self, entity: Entity, state: fn(ModifierKind) -> bool) -> bool {
        self.working_modifiers(entity).any(|held| state(held.kind))
    }

    /// Whether `entity` is broken (passives disabled).
    pub fn broken(&self, entity: Entity) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(crate::game::has_break)
    }

    /// Whether `unit` is currently Broken and `ability` is breakable per its [`bota_core::AbilityDef`].
    #[must_use]
    pub fn is_passive_broken(&self, unit: Entity, ability: AbilityId) -> bool {
        self.broken(unit) && bota_core::ability_def(ability).is_some_and(|def| def.breakable)
    }

    /// Whether a modifier on a unit is disabled: [`disabled_in`].
    pub fn disabled(&self, held: &Modifier) -> bool {
        disabled_in(&self.modifiers, held)
    }

    /// Whether an entity is feared: it runs from whoever put the fear on,
    /// and neither swings nor casts until it lifts.
    pub fn feared(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::fears)
    }

    /// Whether this entity's seat explicitly suppresses idle/hold auto-attack acquisition
    /// (created dummy hero or test-harness `no_auto_attack`).
    pub fn seat_auto_attack_disabled(&self, entity: Entity) -> bool {
        self.seats
            .iter()
            .any(|seat| (seat.created || seat.no_auto_attack) && seat.unit == Some(entity))
    }

    /// Whether an entity wears what keeps it from taking anybody on of its
    /// own accord ([`ModifierKind::disables_auto_attack`]).
    pub fn auto_attack_disabled(&self, entity: Entity) -> bool {
        self.demo_shared.contains(entity)
            || self.seat_auto_attack_disabled(entity)
            || self
                .modifiers
                .get(entity)
                .is_some_and(|on_it| on_it.active().any(|held| held.kind.disables_auto_attack()))
    }

    /// Whoever a feared entity runs from, while that one is still known.
    pub fn flees_from(&self, entity: Entity) -> Option<Entity> {
        self.working_modifiers(entity)
            .filter(|held| held.kind.fears())
            .find_map(|held| held.source)
    }

    /// Whoever is currently taunting `entity`, if that taunter is still alive and targetable.
    pub fn taunted_by(&self, entity: Entity) -> Option<Entity> {
        let immune = self.is_debuff_immune(entity);
        self.modifiers
            .get(entity)?
            .active()
            .find_map(|held| self.taunt_source(held, immune))
    }

    pub(crate) fn kind_taunts(kind: ModifierKind) -> bool {
        kind_taunts(kind)
    }

    pub(crate) fn taunt_source(&self, held: &Modifier, immune: bool) -> Option<Entity> {
        if !bota_core::control::is_taunt_effect(held.kind.effect_id())
            || !kind_taunts(held.kind)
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

    /// The [`StatusFlags::CONTROLS`] one modifier holds on its bearer this tick: what each of
    /// [`World::held`], [`World::feared`], [`World::silenced`], [`World::rooted`],
    /// [`World::disarmed`], [`World::muted`], [`World::hexed`], [`World::broken`],
    /// [`World::taunted`] and [`World::leashed`] reads of this modifier, so that a control is
    /// told on exactly the effects that cause it. A hostile debuff `bearer_immune` keeps dormant
    /// holds nothing: its timer runs and nothing else of it does.
    pub(crate) fn held_controls(&self, held: &Modifier, bearer_immune: bool) -> u32 {
        use bota_core::Control;
        use bota_proto::StatusFlags as Flag;
        if held.ticks_left == Some(0)
            || crate::game::modifier_suppressed_by_immunity(held, bearer_immune)
        {
            return 0;
        }
        let kind = held.kind;
        let control = |control| kind.controls(control);
        [
            (
                kind.statuses() & Flag::STUNNED != 0
                    || control(Control::Stun)
                    || bota_core::control::is_grip_effect(kind.effect_id()),
                Flag::STUNNED,
            ),
            (
                kind.statuses() & Flag::FEARED != 0 || kind.fears(),
                Flag::FEARED,
            ),
            (control(Control::Silence), Flag::SILENCED),
            (control(Control::Root), Flag::ROOTED),
            (control(Control::Disarm), Flag::DISARMED),
            (kind.mutes(), Flag::MUTED),
            (kind.hexes(), Flag::HEXED),
            (kind.breaks(), Flag::BROKEN),
            (
                self.taunt_source(held, bearer_immune).is_some(),
                Flag::TAUNTED,
            ),
            (held.is_leashed(), Flag::LEASHED),
        ]
        .into_iter()
        .filter(|&(holds, _)| holds)
        .fold(0, |bits, (_, flag)| bits | flag)
    }
}
