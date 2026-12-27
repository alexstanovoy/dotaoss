//! Effect, modifier, and damage-barrier projection.

use dotaoss_core::{ModifierKind, effect_def};
use dotaoss_proto::{BarrierView, CooldownView, EffectView, StatusFlags, Team, Ticks};

use super::wire_id;
use crate::game::{Entity, World};

impl World {
    /// Everything showing on one entity: its active modifiers but those Dota
    /// hides, each with who put it on, while the viewer's units carry that
    /// one, and with what. One a Break disables shows a count of zero, as
    /// Dota's HUD shows a broken aura's icon.
    pub fn effects_on(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        effects: &mut Vec<EffectView>,
        barriers: &mut Vec<dotaoss_proto::BarrierView>,
    ) {
        effects.clear();
        barriers.clear();
        let spell_immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        let debuff_immune = self.is_debuff_immune(entity);
        let journey = self
            .lairs
            .iter()
            .find(|l| l.unit == Some(entity))
            .and_then(|l| l.journey)
            .map(|j| j.modifier(entity));
        let visible = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.active_with_ids())
            .chain(journey.iter().map(|held| (held, 0)))
            .filter(|(held, _)| !held.kind.seal_slow_suppressed(spell_immune));
        for (held, instance_id) in visible {
            let id = held.effect_id();
            if effect_def(id).is_some_and(|def| {
                def.hidden
                    || viewer.is_some_and(|team| {
                        !def.audience
                            .includes(team, self.team.get(entity).copied(), || {
                                crate::game::effect_caster_team(held, &self.team, &self.entities)
                            })
                            && !dotaoss_core::disclosure::public_illusion_effect(id, held.inflictor)
                    })
            }) || (dotaoss_core::control::is_taunt_effect(id)
                && Self::kind_taunts(held.kind)
                && self.taunt_source(held, debuff_immune).is_none())
            {
                continue;
            }
            let raw_key = if instance_id != 0 {
                instance_id
            } else {
                0x8000_0000 | u32::from(id.0)
            };
            let mut effect = self.project_effect(viewer, held, id, raw_key, debuff_immune);
            barriers.extend(self.barrier_of(entity, held));
            let count = match held.kind {
                dotaoss_core::ModifierKind::BoneChill { stacks, .. } => Some(u32::from(stacks)),
                kind => Self::decay_counter_strength(kind, self.modifiers.delta(held)),
            };
            if let Some(strength) = count {
                effect.stacks = Some(strength);
                if let Some(counter) = effects.iter_mut().find(|counter| counter.id == id) {
                    let stacks = counter.stacks.unwrap_or(0) + strength;
                    let controls = counter.effective_controls | effect.effective_controls;
                    let keep_key = counter.key;
                    if effect.time.map(|t| t.left) >= counter.time.map(|t| t.left) {
                        *counter = effect;
                        counter.key = keep_key;
                    }
                    counter.stacks = Some(stacks);
                    counter.effective_controls = controls;
                    continue;
                }
            }
            effects.push(effect);
        }
        let absorb = dotaoss_proto::EffectId::REFRACTION_ABSORB;
        if let Some(first) = effects.iter().position(|effect| effect.id == absorb) {
            let mut count = 0;
            effects.retain(|effect| {
                if effect.id == absorb {
                    count += 1;
                    return count == 1;
                }
                true
            });
            effects[first].stacks = Some(count);
        }
        if let Some(push) = self.push.get(entity)
            && let Some(effect) = push.effect
        {
            effects.push(EffectView {
                id: effect,
                key: 0xC000_0000 | u32::from(effect.0),
                time: None,
                stacks: None,
                caster: Some(push.source)
                    .filter(|by| self.carried(viewer, *by))
                    .map(wire_id),
                inflictor: Some(push.inflictor),
                effective_controls: push.states().status_flags().bits & StatusFlags::CONTROLS,
            });
        }
        assert!(effects.len() <= dotaoss_core::rules::MAX_EFFECTS_PER_UNIT);
        let room = barriers.len() < dotaoss_proto::limits::MAX_BARRIERS_PER_UNIT;
        if room && (viewer.is_none() || self.own_to(viewer, entity)) {
            barriers.extend(self.safety_bubble_barrier(entity));
        }
        assert!(barriers.len() <= dotaoss_proto::limits::MAX_BARRIERS_PER_UNIT);
    }

    /// The damage barrier `held` is on `entity`, told with the effect that shows it: a barrier
    /// is told to exactly the sides the effect behind it is, with the figures of its `stacks`.
    /// Nothing while it is spent.
    fn barrier_of(&self, entity: Entity, held: &crate::game::Modifier) -> Option<BarrierView> {
        let (kind, remaining, maximum) = match self.shared_barrier_of(entity, held) {
            Some((remaining, maximum)) => (dotaoss_core::BarrierKind::All, remaining, maximum),
            None => {
                let (kind, remaining) = held.barrier()?;
                (kind, remaining, self.modifiers.extra(held).barrier_maximum)
            }
        };
        (remaining > 0).then(|| BarrierView {
            kind: match kind {
                dotaoss_core::BarrierKind::Physical | dotaoss_core::BarrierKind::PhysicalAttack => {
                    dotaoss_proto::BarrierKind::Physical
                }
                dotaoss_core::BarrierKind::Magical => dotaoss_proto::BarrierKind::Magical,
                dotaoss_core::BarrierKind::All => dotaoss_proto::BarrierKind::All,
            },
            remaining: remaining as u32,
            maximum: maximum.max(remaining) as u32,
            effect: Some(held.effect_id()),
            inflictor: held.inflictor,
        })
    }

    pub fn project_effect(
        &self,
        viewer: Option<Team>,
        held: &crate::game::Modifier,
        id: dotaoss_proto::EffectId,
        key: u32,
        bearer_immune: bool,
    ) -> EffectView {
        EffectView {
            effective_controls: self.held_controls(held, bearer_immune),
            id,
            key,
            time: effect_clock(held),
            stacks: if self.disabled(held) {
                Some(0)
            } else {
                held.kind.stacks()
            },
            caster: held
                .source
                .filter(|&by| {
                    self.carried(viewer, by)
                        && (id != dotaoss_proto::EffectId::NAGA_EELSKIN || self.own_to(viewer, by))
                })
                .map(wire_id),
            inflictor: held
                .inflictor
                .or_else(|| fallback_effect_inflictor(held.kind)),
        }
    }
}

/// Fallback inflictor for map-rule modifiers and item-backed modifier kinds that carry no stored
/// `held.inflictor`.
fn fallback_effect_inflictor(kind: ModifierKind) -> Option<dotaoss_proto::Inflictor> {
    use dotaoss_proto::{Inflictor, MapRuleSource};
    match kind {
        ModifierKind::Fountain { .. } => Some(Inflictor::MapRule(MapRuleSource::FountainAura)),
        ModifierKind::Guarded { .. } => Some(Inflictor::MapRule(MapRuleSource::TowerGuard)),
        ModifierKind::BackdoorProtection => {
            Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
        }
        ModifierKind::Fortified => Some(Inflictor::MapRule(MapRuleSource::Fortified)),
        ModifierKind::CaptureGuard => Some(Inflictor::MapRule(MapRuleSource::OutpostGuard)),
        ModifierKind::Laid { item, .. }
        | ModifierKind::ItemBuff { item, .. }
        | ModifierKind::LaidMagicResist { item, .. }
        | ModifierKind::UnholyStrength { item, .. } => Some(Inflictor::Item(item)),
        _ => None,
    }
}

/// An effect's time left and full length as clients accept them: both or
/// neither, and never more left than the full length. Whatever lengthens a held
/// modifier raises its full length with it: an extension or a pause through
/// [`Modifier::prolong`](crate::game::Modifier::prolong), a refresh by setting
/// both. The widening below only keeps a view publishable should a new path
/// forget that; tests assert it never has to.
fn effect_clock(held: &crate::game::Modifier) -> Option<CooldownView> {
    debug_assert!(
        held.ticks_left.is_none()
            || matches!(
                (held.ticks_left.get(), held.ticks_total.get()),
                (Some(left), Some(total)) if left <= total
            ),
        "{:?} has more time left than its full length: {held:?}",
        held.effect_id(),
    );
    let left = held.ticks_left.get()?;
    Some(CooldownView {
        left: Ticks::new(left),
        total: Ticks::new(held.ticks_total.unwrap_or(left).max(left)),
    })
}
