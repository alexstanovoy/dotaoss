//! Effect and modifier projection.

use dotaoss_core::{ModifierKind, effect_def, rules};
use dotaoss_proto::{CooldownView, EffectView, Inflictor, StatusFlags, Team, Ticks};

use super::wire_id;
use crate::game::{Entity, World};

impl World {
    /// Whether `entity` carries [`StatusFlags::NO_HEALTH_BAR`] in this tick's projection.
    ///
    /// Driven by four declarative sources:
    /// 1. Permanent bar-less unit definitions ([`UnitDef::no_health_bar`](dotaoss_core::UnitDef::no_health_bar)),
    ///    Reflections, and out-of-world / hidden bodies.
    /// 2. Invulnerable non-heroes other than couriers (guarded structures, Earth Spirit Stone
    ///    Remnants, MegaMeepo frame, Sticky Bomb countdown, Plague Ward on carrier) and
    ///    invulnerable illusions; vulnerable or Glyphed structures and fountain-invulnerable
    ///    couriers keep their health bars.
    /// 3. Active working modifiers whose `EffectDef::no_health_bar` column is `true`.
    pub(crate) fn hides_health_bar(&self, entity: Entity, stats: &crate::game::Stats) -> bool {
        if self.is_reflection(entity) || stats.out_of_world || stats.hidden_body {
            return true;
        }
        if self.def.get(entity).is_some_and(|def| def.0.no_health_bar) {
            return true;
        }
        if stats.invulnerable {
            let non_hero_non_courier = self.kind.get(entity).is_some_and(|&kind| {
                kind != dotaoss_proto::UnitKind::Hero && kind != dotaoss_proto::UnitKind::Courier
            });
            if non_hero_non_courier || self.illusion.contains(entity) {
                return true;
            }
        }
        let immune = self.is_debuff_immune(entity);
        self.modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.working(immune))
            .any(|held| dotaoss_core::effect_hides_health_bar(held.effect_id()))
    }

    /// Everything showing on one entity: its active modifiers but those Dota
    /// hides, each with who put it on, while the viewer's units carry that
    /// one, and with what. One a Break disables shows a count of zero, as
    /// Dota's HUD shows a broken aura's icon.
    pub fn effects_on(&self, viewer: Option<Team>, entity: Entity, effects: &mut Vec<EffectView>) {
        effects.clear();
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
            let def = effect_def(id);
            if def.is_some_and(|def| {
                def.audience == dotaoss_core::EffectAudience::Hidden
                    || viewer.is_some_and(|team| {
                        let hidden_from_opponent = def.hidden
                            && !def.shown_in_world
                            && self.team.get(entity).copied() != Some(team);
                        (hidden_from_opponent
                            || !def
                                .audience
                                .includes(team, self.team.get(entity).copied(), || {
                                    crate::game::effect_caster_team(
                                        held,
                                        &self.team,
                                        &self.entities,
                                    )
                                }))
                            && !dotaoss_core::disclosure::public_illusion_effect(id, held.inflictor)
                    })
            }) || (dotaoss_core::control::is_taunt_effect(id)
                && Self::kind_taunts(held.kind)
                && self.taunt_source(held, debuff_immune).is_none())
            {
                continue;
            }
            let folds = def.is_some_and(|def| def.count == dotaoss_core::Count::Rows);
            let raw_key = if folds || instance_id == 0 {
                0x8000_0000 | u32::from(id.0)
            } else {
                instance_id
            };
            let mut effect = self.project_effect(viewer, held, id, raw_key, debuff_immune);
            if folds {
                let strength = if self.disabled(held) {
                    0
                } else {
                    Self::decay_counter_strength(held.kind, self.modifiers.delta(held))
                        .unwrap_or_else(|| {
                            if held.barrier().is_some() {
                                1
                            } else {
                                held.kind.stacks().unwrap_or(1)
                            }
                        })
                };
                effect.stacks = Some(strength);
                if let Some(counter) = effects.iter_mut().find(|counter| counter.id == id) {
                    let stacks = counter.stacks.unwrap_or(0) + strength;
                    let controls = counter.effective_controls | effect.effective_controls;
                    if effect.time.map(|t| t.left) >= counter.time.map(|t| t.left) {
                        *counter = effect;
                    }
                    counter.stacks = Some(stacks);
                    counter.effective_controls = controls;
                    continue;
                }
            }
            effects.push(effect);
        }
        // The room for these is counted: one more here does not compile until the limit has room for it.
        let projected: [Option<EffectView>; rules::MAX_PROJECTED_EFFECTS_PER_UNIT] = [
            self.push_effect(viewer, entity),
            self.consumed_moon_shard_effect(viewer, entity),
        ];
        effects.extend(projected.into_iter().flatten());
        assert!(effects.len() <= rules::MAX_EFFECTS_PER_UNIT);
    }

    /// The effect of the push that moves `entity`, where it shows one.
    fn push_effect(&self, viewer: Option<Team>, entity: Entity) -> Option<EffectView> {
        let push = self.push.get(entity)?;
        let id = push.effect?;
        Some(EffectView {
            id,
            key: 0xC000_0000 | u32::from(id.0),
            time: None,
            stacks: None,
            caster: Some(push.source)
                .filter(|by| self.carried(viewer, *by))
                .map(wire_id),
            inflictor: Some(push.inflictor),
            effective_controls: push.states().status_flags().bits & StatusFlags::CONTROLS,
        })
    }

    /// The Moon Shard that the seat of `entity` consumed, on every body of the seat.
    fn consumed_moon_shard_effect(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<EffectView> {
        let role = self.hero_body_role.get(entity);
        crate::game::body_upgrade_seat(&self.seats, role, entity)
            .filter(|seat| seat.upgrades.moon_shard)?;
        let id = dotaoss_core::MOON_SHARD_EFFECT;
        Some(EffectView {
            id,
            key: 0x8000_0000 | u32::from(id.0),
            time: None,
            stacks: None,
            caster: Some(entity)
                .filter(|by| self.carried(viewer, *by))
                .map(wire_id),
            inflictor: Some(Inflictor::Item(dotaoss_core::MOON_SHARD_ITEM)),
            effective_controls: 0,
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
                self.jingu_mastery_stacks(held)
                    .or_else(|| held.kind.stacks())
                    .or_else(|| self.runtime_effect_stacks(held))
            },
            caster: held
                .source
                .filter(|&by| self.carried(viewer, by))
                .map(wire_id),
            inflictor: held
                .inflictor
                .or_else(|| fallback_effect_inflictor(held.kind)),
        }
    }

    fn runtime_effect_stacks(&self, held: &crate::game::Modifier) -> Option<u32> {
        match self.modifiers.runtime(held)? {
            crate::game::ModifierRuntime::TimeDilation(params) => Some(u32::from(params.stacks)),
            crate::game::ModifierRuntime::TimeDilationSelf { stacks } => {
                let left = held.ticks_left.unwrap_or(0);
                let total = held.ticks_total.unwrap_or(0);
                Some(u32::from(
                    dotaoss_core::heroes::faceless_void::stats::time_dilation_selfbuff_stacks(
                        stacks,
                        total.saturating_sub(left),
                        total,
                    ),
                ))
            }
            _ => None,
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
    if effect_def(held.effect_id()).is_some_and(|def| def.clock == dotaoss_core::Clock::Hidden) {
        return None;
    }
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
