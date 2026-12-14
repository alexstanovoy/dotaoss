//! Snowball Shot: a hit that bounces from unit to unit, of either side.

use dotaoss_core::{Act, NeutralAbility, Spell, at_level, rules, ticks_of_ms};
use dotaoss_proto::{Angle, DamageKind, Fixed, Team, Vec2};

use crate::game::{Bouncer, Entity, Purpose, World, wire_id};

use super::spell::Cast;

impl World {
    pub(super) fn start_ricochet(
        &mut self,
        cast: Cast,
        on: Entity,
        at: Vec2,
        side: Team,
        left: i32,
        delay_ms: i32,
    ) {
        self.seed_hit(cast, on);
        if left > 0 {
            let marker = self.spawn_placed(at, Angle::default(), side);
            self.bouncer.insert(
                marker,
                Bouncer {
                    source: cast.caster,
                    ability: cast.ability.id(),
                    level: cast.level,
                    last: on,
                    left: left.clamp(0, i32::from(u8::MAX)) as u8,
                    due: self.tick + ticks_of_ms(delay_ms).max(1),
                },
            );
        }
    }

    /// What the shot does to a unit it reaches: damage and a slow to a foe of the caster, a heal
    /// to any other.
    fn seed_hit(&mut self, cast: Cast, on: Entity) {
        let Spell::Cast {
            act: Act::Ricochet {
                damage, slow_ms, ..
            },
            ..
        } = *cast.ability.spell()
        else {
            return;
        };
        let amount = at_level(&damage, cast.level);
        if self.is_foe(cast.caster, on) {
            self.wear(cast, on, slow_ms, 0);
            self.push_hit(
                Some(cast.caster),
                on,
                amount,
                DamageKind::Magical,
                cast.inflictor(),
            );
        } else {
            self.mend_part(cast.caster, on, Fixed::from_int(amount));
        }
    }

    /// The units a shot may bounce to from `last`, the unit it hit: heroes and creeps of either side that stand
    /// within `range` of it, in slot order, but for `last` itself.
    fn bounce_candidates(
        &self,
        ability: dotaoss_proto::AbilityId,
        last: Entity,
        range: i32,
    ) -> Vec<Entity> {
        let Some(at) = self.pos(last) else {
            return Vec::new();
        };
        let reach = rules::units(range);
        self.entities
            .iter()
            .filter(|other| {
                *other != last
                    && self.alive(*other)
                    && self.targetable_unit(ability, *other)
                    && self.pos(*other).is_some_and(|pos| pos.within(at, reach))
            })
            .collect()
    }

    /// Whether a unit is one a bouncing shot lands on: a hero or a creep, not a building, a ward,
    /// a spell-immune courier, or anything damage passes by.
    fn targetable_unit(&self, ability: dotaoss_proto::AbilityId, unit: Entity) -> bool {
        self.kind.get(unit).is_some_and(|kind| {
            let def = dotaoss_core::kind_def(*kind);
            !def.structure && !def.fixed
        }) && self.spell_can_hit(ability, unit)
    }

    /// Bounces each shot that is due: to a unit picked uniformly at random from the candidates,
    /// and no further when there is none.
    pub(super) fn tick_bouncers(&mut self) {
        let entities = self.take_entity_snapshot();
        for marker in entities.iter().copied() {
            let Some(mut shot) = self.bouncer.get(marker).copied() else {
                continue;
            };
            if self.tick < shot.due {
                continue;
            }
            let next = NeutralAbility::of(shot.ability).and_then(|ability| {
                let Spell::Cast {
                    act:
                        Act::Ricochet {
                            range, delay_ms, ..
                        },
                    ..
                } = *ability.spell()
                else {
                    return None;
                };
                let range = self.devour_ability_radius(
                    shot.source,
                    Some(dotaoss_proto::Inflictor::Ability(shot.ability)),
                    range,
                );
                let found = self.bounce_candidates(shot.ability, shot.last, range);
                let count = u32::try_from(found.len()).ok().filter(|count| *count > 0)?;
                let mut draw = self
                    .rng
                    .for_unit(Purpose::SeedShot, wire_id(marker), shot.left);
                let on = found[draw.below(count) as usize];
                Some((ability, on, ticks_of_ms(delay_ms).max(1)))
            });
            let Some((ability, on, delay)) = next else {
                self.bouncer.remove(marker);
                self.discard(marker);
                continue;
            };
            let cast = Cast {
                caster: shot.source,
                ability,
                level: shot.level,
            };
            self.seed_hit(cast, on);
            shot.last = on;
            shot.left -= 1;
            shot.due += delay;
            if shot.left == 0 {
                self.bouncer.remove(marker);
                self.discard(marker);
            } else {
                self.bouncer.insert(marker, shot);
            }
        }
        self.recycle_entity_snapshot(entities);
    }
}
