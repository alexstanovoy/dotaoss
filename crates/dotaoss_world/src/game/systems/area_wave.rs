//! Caster-centred expanding waves, independent for every cast.

use dotaoss_core::{AreaWaveSpec, Reach, UseSpec, item_def, rules};
use dotaoss_proto::{DamageKind, Fixed, Inflictor, ItemId, Vec2};

use crate::game::area_scratch::AreaTargets;
use crate::game::{AreaWave, Entity, Modifier, World};

// Bound a debug-mode caster's repeated activations and each cast's persistent history.
const MAX_AREA_WAVES: usize = 128;
const MAX_AREA_WAVE_TARGETS: usize = 16_384;

impl World {
    pub(crate) fn begin_area_wave(&mut self, owner: Entity, item: ItemId) -> bool {
        if self.area_wave.iter().count() >= MAX_AREA_WAVES {
            return false;
        }
        let (Some(at), Some(side)) = (self.pos(owner), self.team.get(owner).copied()) else {
            return false;
        };
        let Some(UseSpec::Wave(spec)) = item_def(item).map(|def| def.effect) else {
            return false;
        };
        let mut wave = AreaWave {
            owner,
            item,
            side,
            at,
            elapsed: 0,
            max_radius: self.widened_of(owner, spec.radius),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical),
            struck: Default::default(),
        };
        self.strike_wave(&mut wave, spec, Fixed::ZERO);
        if spec.vision_radius > 0 && spec.vision_ticks > 0 {
            self.add_fow_viewer(side, at, spec.vision_radius, spec.vision_ticks);
        }
        let entity = self.spawn();
        self.area_wave.insert(entity, wave);
        true
    }

    pub(crate) fn tick_area_waves(&mut self) {
        // At most `MAX_AREA_WAVES`, in slot order as the entity walk had them.
        let waves: Vec<Entity> = self.area_wave.iter().map(|(entity, _)| entity).collect();
        for entity in waves {
            let Some(mut wave) = self.area_wave.remove(entity) else {
                continue;
            };
            let Some(UseSpec::Wave(spec)) = item_def(wave.item).map(|def| def.effect) else {
                self.discard(entity);
                continue;
            };
            wave.elapsed += 1;
            let prev_at = wave.at;
            wave.at = self.pos(wave.owner).unwrap_or(wave.at);
            if spec.vision_radius > 0 && spec.vision_ticks > 0 {
                if let Some(viewer) = self.fow_viewers.iter_mut().find(|v| {
                    v.side == wave.side
                        && v.at == prev_at
                        && v.radius == spec.vision_radius
                        && v.flying
                        && v.true_sight_radius == Fixed::ZERO
                }) {
                    viewer.at = wave.at;
                    viewer.until = self.tick.saturating_add(spec.vision_ticks);
                } else {
                    self.add_fow_viewer(wave.side, wave.at, spec.vision_radius, spec.vision_ticks);
                }
            }
            let maximum = wave.max_radius;
            let travelled = i64::from(rules::units(spec.speed).raw) * i64::from(wave.elapsed)
                / i64::from(rules::TICKS_PER_SECOND);
            let radius = Fixed {
                raw: travelled.min(i64::from(maximum.raw)) as i32,
            };
            self.strike_wave(&mut wave, spec, radius);
            if radius >= maximum || wave.struck.len() >= MAX_AREA_WAVE_TARGETS {
                self.discard(entity);
            } else {
                self.area_wave.insert(entity, wave);
            }
        }
    }

    /// Whether an item's area effect may land on `on` at all: living, in the world and not
    /// invulnerable. Damage admission refuses a blow on any other, so neither its debuff nor
    /// its mark may land either.
    pub(crate) fn item_area_admits(&self, on: Entity) -> bool {
        self.alive(on)
            && self
                .stats
                .get(on)
                .is_some_and(|stats| !stats.invulnerable && !stats.out_of_world)
    }

    /// Every body that may stand within `reach` of `at` edge to edge, in slot order: the body
    /// buckets near the spot, the bodies left out of them and those moved since they were laid.
    pub(super) fn bodies_within(&self, at: Vec2, reach: Fixed) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        self.bodies
            .near_area(at, reach, |body| targets.push_unique(body.entity));
        for &entity in &self.bodies.area_extras {
            targets.push_unique(entity);
        }
        for slot in self
            .transform
            .changed_slots()
            .chain(self.hull.changed_slots())
        {
            if let Some(entity) = self.entities.at_slot(slot) {
                targets.push_unique(entity);
            }
        }
        targets.sort_unstable();
        targets
    }

    fn strike_wave(&mut self, wave: &mut AreaWave, spec: AreaWaveSpec, radius: Fixed) {
        let def = item_def(wave.item).expect("a wave's item remains registered");
        let template = def.modifiers[usize::from(spec.debuff)];
        let with = Inflictor::Item(wave.item);
        for target in self.bodies_within(wave.at, radius) {
            if wave.struck.len() >= MAX_AREA_WAVE_TARGETS {
                break;
            }
            let hull = self.hull.get(target).map_or(Fixed::ZERO, |h| h.bound);
            // A unit out of the world is passed by unmarked, to be struck if it comes back
            // while the wave still covers it.
            if !self.item_area_admits(target)
                || !self.reach_takes(Reach::Combatants, target)
                || self.team.get(target).copied() == Some(wave.side)
                || self
                    .pos(target)
                    .is_none_or(|at| !at.within(wave.at, radius + hull))
                || wave.struck.contains(&target)
            {
                continue;
            }
            wave.struck.insert(target);
            let kind = template.kind(wave.item, spec.debuff, self.tick, false);
            self.put_modifier(
                target,
                Modifier::new(kind, Some(wave.owner), Some(with), Some(template.ticks)),
            );
            self.push_hit_with_amp(
                Some(wave.owner),
                target,
                spec.damage,
                DamageKind::Magical,
                wave.damage_amp_bp,
                Some(with),
            );
        }
    }
}
