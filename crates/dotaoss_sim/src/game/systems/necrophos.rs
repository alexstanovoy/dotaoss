//! Necrophos: Death Pulse, Ghost Shroud, Heartstopper Aura, Reaper's Scythe, Death Seeker, Sadist.

use dotaoss_core::{Laying, ModifierKind as Mk, rules as r};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor};

use crate::engine::Entity;
use crate::game::{Modifier, ModifierExtra, ModifierTable, World};

/// Accumulated permanent `(hp, mana)` regen per second from Reaper's Scythe kill stacks,
/// routed through the shared `effect_stat` table with `kept = [accumulated_regen]`.
pub fn reapers_scythe_bonus_regen(
    held: &Modifier,
    modifiers: &ModifierTable,
) -> Option<(Fixed, Fixed)> {
    if held.effect_id() != Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER {
        return None;
    }
    let regen = modifiers.cached_radius(held)?;
    let kept = [regen.max(0)];
    let stat = World::effect_stat(
        Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER,
        &Laying::unbonused(0).with_kept(&kept),
    );
    Some((
        Fixed::from_ratio(stat.delta.hp_regen_hundredths, 100),
        Fixed::from_ratio(i32::from(stat.delta.mana_regen_hundredths), 100),
    ))
}

impl World {
    pub fn is_death_seeker_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, Mk::DeathSeekerHide)
    }
    pub fn reapers_scythe_override(&self, fall: &crate::game::FallenBody) -> Option<(Entity, u8)> {
        if !self.is_primary_hero(fall.root) {
            return None;
        }
        self.modifiers
            .get(fall.body)?
            .active()
            .find_map(|h| match h.kind {
                Mk::ReapersScythe { level, .. } => Some((h.source?, level)),
                _ => None,
            })
    }

    /// Grants Necrophos one permanent Reaper's Scythe kill stack and its rank-scaled HP/MP regen.
    pub fn grant_reapers_scythe_stack(&mut self, necro: Entity, level: u8) {
        if !self.entities.contains(necro) {
            return;
        }
        let add_regen =
            i32::try_from(r::REAPERS_SCYTHE_HP_PER_KILL[usize::from(level).min(2)]).unwrap_or(0);
        let had_kills = self
            .modifiers
            .get(necro)
            .map_or(0, |m| m.count_of(Mk::reapers_scythe_kills));
        let had_regen = self
            .modifiers
            .get(necro)
            .and_then(|m| {
                m.active()
                    .find(|h| h.kind.effect_id() == Ef::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER)
            })
            .and_then(|h| self.modifiers.cached_radius(h))
            .unwrap_or(0);
        let kind = Mk::reapers_scythe_kills(had_kills.saturating_add(1));
        let inf = Some(Inflictor::Ability(Ab::REAPERS_SCYTHE));
        self.put_modifier(
            necro,
            Modifier::new(kind, Some(necro), inf, None).with_extra(ModifierExtra {
                cached_radius: Some(had_regen.saturating_add(add_regen)),
                ..Default::default()
            }),
        );
        self.ensure_stats(necro);
    }
}
