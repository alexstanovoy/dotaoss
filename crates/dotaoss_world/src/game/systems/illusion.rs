//! What making an illusion of a hero, or handing a unit to another side,
//! does to the aims at it.

use dotaoss_core::{
    GoldRange, ILLUSION_DEALT_BP, ILLUSION_MELEE_TAKEN_BP, ILLUSION_RANGED_TAKEN_BP,
    ILLUSION_RUNE_COUNT, ILLUSION_RUNE_TICKS, ItemPotency, ModifierKind, effect_def, point_ahead,
};
use dotaoss_proto::{Angle, Fixed, Inflictor, Team, Vec2};

use crate::game::{
    Bounty, Entity, Illusion, Modifier, PendingCast, Transform, UnitOrder, World, wire_id,
};

/// How an illusion's lifetime is tracked on its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IllusionLifetime {
    /// Duration lives directly on `ModifierKind::Illusion` (Illusion Rune, Manta Style).
    OnIllusion(u32),
    /// Permanent `ModifierKind::Illusion` paired with a `ModifierKind::TimedLife` timer
    /// (Riftshadow Prism).
    TimedLife(u32),
}

/// Parameters for spawning a single hero illusion via [`World::spawn_illusion`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct IllusionSpec {
    /// Hero credited with the summon and recorded as the modifier source.
    pub owner: Entity,
    /// Hero entity whose kind, level, abilities, inventory, and kept modifiers are snapshotted.
    pub template_unit: Entity,
    /// Spawn position in world space.
    pub pos: Vec2,
    /// Initial facing angle.
    pub facing: Angle,
    /// Outgoing attack damage multiplier in basis points (`10_000 = 100%`).
    pub dealt_bp: i32,
    /// Incoming damage multiplier in basis points (`10_000 = 100%`).
    pub taken_bp: i32,
    /// Item modifier potency captured on the illusion.
    pub item_potency: ItemPotency,
    /// Optional inflictor attached to the illusion modifier(s).
    pub inflictor: Option<Inflictor>,
    /// Lifetime modifier configuration.
    pub lifetime: IllusionLifetime,
    /// Optional fixed `(gold, xp)` bounty; `None` uses Dota's `2 * level` hero illusion bounty.
    pub bounty_override: Option<(i32, i32)>,
    /// Whether to refresh stats immediately and copy current HP/mana from `template_unit`.
    pub copy_hp_mana: bool,
}

/// Whether an illusion shows what the hero it copies wears: what the hero keeps for good (its
/// souls, its heap), and what its row says illusions copy. An effect that merely runs on through
/// death has a clock, and stays the hero's alone.
fn shows_on_illusions(held: &Modifier) -> bool {
    effect_def(held.kind.effect_id()).is_some_and(|def| {
        def.inherited_by_illusions || (def.kept_through_death && held.ticks_left.is_none())
    })
}

impl World {
    /// Computes the `nth` evenly-spaced formation spot around `hero` for `count` illusions,
    /// falling back to `from.pos` if the offset spot is blocked.
    pub(crate) fn illusion_ring_pos(
        &self,
        hero: Entity,
        from: Transform,
        nth: usize,
        count: usize,
    ) -> Vec2 {
        let rings = i32::try_from(count).map_or(i32::MAX, |count| count.saturating_add(2));
        let reach = self
            .hull
            .get(hero)
            .map_or(Fixed::ZERO, |hull| hull.collision)
            .mul_ratio(rings, 1);
        let facing = Angle {
            brads: from
                .facing
                .brads
                .wrapping_add(((nth + 1) * 65_536 / (count + 1)) as u16),
        };
        let at = point_ahead(from.pos, facing, reach);
        if self.clearance.stands_clear(at) {
            at
        } else {
            from.pos
        }
    }

    /// Spawns a single hero illusion from `spec`: snapshots level, abilities, inventory (stripping
    /// bottled runes), and death-persisted modifiers, configures `Illusion`, `Bounty`, and lifetime
    /// modifiers, and optionally copies current HP/mana percentage.
    pub(crate) fn spawn_illusion(&mut self, spec: IllusionSpec) -> Option<Entity> {
        self.spawn_illusion_with(spec, false)
    }

    /// Spawns a Strong Illusion (survives instant-kill Hex/Dagon/etc.) from `spec`.
    pub(crate) fn spawn_strong_illusion(&mut self, spec: IllusionSpec) -> Option<Entity> {
        self.spawn_illusion_with(spec, true)
    }

    fn spawn_illusion_with(&mut self, spec: IllusionSpec, strong: bool) -> Option<Entity> {
        let (team, slot, kind) = (
            self.team.get(spec.owner).copied()?,
            self.owner.get(spec.owner).copied()?,
            self.hero.get(spec.template_unit).copied()?,
        );
        let illusion = self.spawn_hero(team, spec.pos, slot, kind);
        let level = self.copy_illusion_sheet(illusion, spec.template_unit, slot);
        self.set_up_illusion(illusion, level, spec, strong);
        self.tell_unit_spawned(illusion, Some(spec.owner), spec.inflictor);
        Some(illusion)
    }

    fn copy_illusion_sheet(
        &mut self,
        illusion: Entity,
        template: Entity,
        owner: dotaoss_proto::SlotId,
    ) -> crate::game::Level {
        let level = self
            .level
            .get(template)
            .copied()
            .unwrap_or(crate::game::Level(1));
        let book = self.abilities.get(template).cloned();
        let mut bag = self.inventory.get(template).cloned();
        for stack in bag.iter_mut().flat_map(|bag| bag.every_stack_mut()) {
            *stack = stack.cloned_for_illusion(owner);
        }
        self.level.insert(illusion, level);
        if let Some(book) = book {
            self.abilities.insert(illusion, book);
        }
        if let Some(bag) = bag {
            self.inventory.insert(illusion, bag);
        }
        let shown: Vec<_> = self
            .modifiers
            .get(template)
            .into_iter()
            .flat_map(|on_it| on_it.active().copied())
            .filter(shows_on_illusions)
            .map(|held| self.modifiers.input_from(held))
            .collect();
        for mut held in shown {
            // The strength an item lends grows on the illusion from nothing, as it did on the hero.
            if let ModifierKind::UnholyStrength {
                ramp_ticks, since, ..
            } = &mut held.modifier.kind
            {
                (*ramp_ticks, *since) = (0, self.tick);
            }
            self.put_modifier(illusion, held);
        }
        level
    }

    fn set_up_illusion(
        &mut self,
        illusion: Entity,
        level: crate::game::Level,
        spec: IllusionSpec,
        strong: bool,
    ) {
        if let Some(transform) = self.transform.get_mut(illusion) {
            transform.facing = spec.facing;
        }
        self.set_order(illusion, UnitOrder::Stand);
        self.illusion.insert(
            illusion,
            Illusion {
                of: spec.template_unit,
                controller: (spec.owner != spec.template_unit).then_some(spec.owner),
                made: self.tick,
                dealt_bp: spec.dealt_bp,
                taken_bp: spec.taken_bp,
                item_potency: spec.item_potency,
                strong,
                full_vision: false,
            },
        );
        let (gold, xp) = spec.bounty_override.unwrap_or_else(|| {
            let price = 2 * i32::from(level.0);
            (price, price)
        });
        self.bounty.insert(
            illusion,
            Bounty {
                gold: GoldRange::exactly(gold),
                bonus: 0,
                team: 0,
                xp,
            },
        );
        self.set_illusion_lifetime(illusion, spec);
        if spec.owner == spec.template_unit {
            self.snapshot_illusory_armaments(illusion, spec.owner, spec.dealt_bp);
        }
        if spec.copy_hp_mana {
            self.copy_illusion_vitals(illusion, spec.template_unit);
        }
    }

    /// Marks an illusion to retain full hero day/night vision (Stage-4 hook for Dark Portrait
    /// and Vengeful Spirit Scepter Vengeance illusion).
    #[allow(dead_code)]
    pub(crate) fn set_illusion_full_vision(&mut self, illusion: Entity) {
        if let Some(entry) = self.illusion.get_mut(illusion) {
            entry.full_vision = true;
        }
    }

    fn set_illusion_lifetime(&mut self, illusion: Entity, spec: IllusionSpec) {
        match spec.lifetime {
            IllusionLifetime::OnIllusion(ticks) => {
                self.put_modifier(
                    illusion,
                    Modifier::new(
                        ModifierKind::Illusion,
                        Some(spec.owner),
                        spec.inflictor,
                        Some(ticks),
                    ),
                );
            }
            IllusionLifetime::TimedLife(ticks) => {
                self.put_modifier(
                    illusion,
                    Modifier::new(
                        ModifierKind::Illusion,
                        Some(spec.owner),
                        spec.inflictor,
                        None,
                    ),
                );
                self.put_modifier(
                    illusion,
                    Modifier::new(
                        ModifierKind::TimedLife,
                        Some(spec.owner),
                        spec.inflictor,
                        Some(ticks),
                    ),
                );
            }
        }
    }

    fn copy_illusion_vitals(&mut self, illusion: Entity, template: Entity) {
        self.ensure_stats(template);
        self.ensure_stats(illusion);
        let src_stats = self.stats.get(template).copied();
        let ill_stats = self.stats.get(illusion).copied();
        let scale_pool = |cur: Fixed, src_max: Fixed, dst_max: Fixed, floor: Fixed| -> Fixed {
            if src_max > Fixed::ZERO && dst_max > Fixed::ZERO {
                let raw = (i64::from(cur.raw) * i64::from(dst_max.raw) / i64::from(src_max.raw))
                    .clamp(0, i64::from(i32::MAX)) as i32;
                Fixed { raw }.clamp(floor, dst_max)
            } else {
                cur.min(dst_max)
            }
        };
        if let (Some(src_hp), Some(dst_hp)) = (
            self.health.get(template).copied(),
            self.health.get_mut(illusion),
        ) {
            dst_hp.hp = match (src_stats, ill_stats) {
                (Some(s), Some(i)) if src_hp.hp > Fixed::ZERO => {
                    scale_pool(src_hp.hp, s.max_hp, i.max_hp, Fixed::ONE)
                }
                (_, Some(i)) => src_hp.hp.min(i.max_hp),
                _ => src_hp.hp,
            };
        }
        if let (Some(src_mp), Some(dst_mp)) = (
            self.mana.get(template).copied(),
            self.mana.get_mut(illusion),
        ) {
            dst_mp.mana = match (src_stats, ill_stats) {
                (Some(s), Some(i)) => scale_pool(src_mp.mana, s.max_mana, i.max_mana, Fixed::ZERO),
                (_, Some(i)) => src_mp.mana.min(i.max_mana),
                _ => src_mp.mana,
            };
        }
    }

    pub(super) fn owned_illusions(&self, owner: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.illusion.iter().filter_map(move |(unit, illusion)| {
            (illusion.owner() == owner && self.entities.contains(unit)).then_some(unit)
        })
    }

    pub(super) fn cap_owned_illusions(
        &mut self,
        owner: Entity,
        ability: dotaoss_proto::AbilityId,
        cap: usize,
    ) {
        let mut live: Vec<_> = self
            .owned_illusions(owner)
            .filter(|&unit| self.alive(unit) && self.illusion_from(unit, ability))
            .map(|unit| (self.illusion.get(unit).expect("owned illusion").made, unit))
            .collect();
        live.sort_unstable();
        let evict = live.len().saturating_sub(cap - 1);
        for (_, unit) in live.into_iter().take(evict) {
            self.despawn(unit);
        }
    }

    pub(crate) fn illusion_from(&self, unit: Entity, ability: dotaoss_proto::AbilityId) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active().any(|held| {
                held.kind == ModifierKind::Illusion
                    && held.inflictor == Some(Inflictor::Ability(ability))
            })
        })
    }

    /// Item potency captured at the attack point.
    pub(super) fn item_potency(&self, unit: Entity) -> ItemPotency {
        let base = self.illusion.get(unit).map_or_else(
            || {
                if self.wears_illusion(unit) {
                    ItemPotency::ILLUSION
                } else {
                    ItemPotency::FULL
                }
            },
            |illusion| illusion.item_potency,
        );
        let bonus = self
            .stats
            .get(unit)
            .map_or(0, |stats| stats.bonus_potency_pct);
        let total = i32::from(base.basis_points()) + bonus * 100;
        ItemPotency::from_bp(total.clamp(0, i32::from(u16::MAX)) as u16)
    }

    /// An Illusion Rune: two illusions of the hero stand beside it, dealing a
    /// share of its damage and taking more of what is dealt to them, for
    /// 75 s; the hero is stopped and loses its basic-dispellable debuffs, and the
    /// illusions a rune of the hero made before are gone [LIQ Runes].
    ///
    /// The illusions stand round the hero, evenly, one body-length-and-a-bit
    /// off for each illusion and the hero: Dota's formation puts the hero in
    /// any of its places at random, which only changes who stands where.
    pub(crate) fn make_rune_illusions(&mut self, hero: Entity) {
        let Some(from) = self.transform.get(hero).copied() else {
            return;
        };
        if self.team.get(hero).is_none()
            || self.owner.get(hero).is_none()
            || self.hero.get(hero).is_none()
        {
            return;
        }
        let old: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&other| {
                self.illusion.get(other).is_some_and(|made| {
                    made.owner() == hero && made.item_potency == ItemPotency::ILLUSION_RUNE
                })
            })
            .collect();
        for other in old {
            self.despawn(other);
        }
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.set_order(hero, UnitOrder::Stand);
        self.ensure_stats(hero);
        let ranged = self
            .stats
            .get(hero)
            .is_some_and(|stats| stats.projectile_speed.is_some());
        let taken_bp = if ranged {
            ILLUSION_RANGED_TAKEN_BP
        } else {
            ILLUSION_MELEE_TAKEN_BP
        };
        for nth in 0..ILLUSION_RUNE_COUNT {
            let pos = self.illusion_ring_pos(hero, from, nth, ILLUSION_RUNE_COUNT);
            self.spawn_illusion(IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos,
                facing: from.facing,
                dealt_bp: ILLUSION_DEALT_BP,
                taken_bp,
                item_potency: ItemPotency::ILLUSION_RUNE,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(ILLUSION_RUNE_TICKS),
                bounty_override: None,
                copy_hp_mana: true,
            });
        }
        self.disjoint(hero);
        self.call_off_aims_at(hero);
        self.settle();
    }

    /// Calls off what the other side aims at a hero an illusion of it was
    /// just made of, as Dota's illusion makers do: attack and follow orders
    /// and casts waiting on it, whom its units are set on, and the queued
    /// orders that name it. None of them follows the hero under the name
    /// the other side is told for it afresh.
    pub fn call_off_aims_at(&mut self, hero: Entity) {
        let Some(&side) = self.team.get(hero) else {
            return;
        };
        self.call_off_aims(hero, |team| team != side);
    }

    /// Calls off every aim at a unit of the units whose side `of` takes: the
    /// orders and casts waiting on it, whom they are set on, and the queued
    /// orders that name it.
    pub(crate) fn call_off_aims(&mut self, mark: Entity, of: impl Fn(Team) -> bool) {
        let named = wire_id(mark);
        let entities = self.take_entity_snapshot();
        for unit in entities.iter().copied() {
            if self.team.get(unit).is_none_or(|team| !of(*team)) {
                continue;
            }
            if let Some(orders) = self.orders.get_mut(unit) {
                if matches!(
                    orders.current,
                    UnitOrder::Attack { target, .. } | UnitOrder::Follow { target, .. }
                        if target == mark
                ) {
                    orders.current = UnitOrder::Idle;
                }
                let aimed =
                    |cast: &PendingCast| cast.target() == dotaoss_proto::Target::Unit(named);
                if orders.pending.as_ref().is_some_and(aimed) {
                    orders.pending = None;
                }
            }
            if self.target_of(unit) == Some(mark) {
                self.target.remove(unit);
            }
            if let Some(action) = self.action.get_mut(unit)
                && matches!(
                    action.state,
                    crate::game::ActionState::Attack {
                        target,
                        phase: crate::game::ActionPhase::Before { .. },
                    } if target == mark
                )
            {
                action.state = crate::game::ActionState::Ready;
                action.attack_cooldown = 0;
                action.orb = None;
            }
            for queue in [self.queue.get_mut(unit), self.waiting.get_mut(unit)]
                .into_iter()
                .flatten()
            {
                queue.drop_aimed_at(named);
            }
        }
        self.recycle_entity_snapshot(entities);
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{EffectId, HeroId};

    use super::*;
    use crate::game::tests::support::HeroTestFixture;

    /// Dota 7.42a (build 7029): a Manta image shows the attributes Slark took for good, and neither
    /// those he took for a while, nor Insatiable Hunger, nor the mana Astral Imprisonment took.
    #[test]
    fn an_illusion_copies_what_lasts_for_good_and_no_effect_with_a_clock() {
        let mut fx = HeroTestFixture::new(HeroId::AXE, 600);
        for (effect, ticks) in [
            (EffectId::DUEL_DAMAGE_BOOST, None),
            (EffectId::METAMORPHOSIS, Some(300)),
            (EffectId::INSATIABLE_HUNGER, Some(300)),
            (EffectId::ASTRAL_MANA_STEAL_BUFF, Some(300)),
        ] {
            let kind = ModifierKind::Marker { effect };
            fx.world
                .put_modifier(fx.hero, Modifier::new(kind, Some(fx.hero), None, ticks));
        }
        let illusion = fx
            .world
            .spawn_illusion(IllusionSpec {
                owner: fx.hero,
                template_unit: fx.hero,
                pos: fx.mid,
                facing: Angle::default(),
                dealt_bp: ILLUSION_DEALT_BP,
                taken_bp: ILLUSION_MELEE_TAKEN_BP,
                item_potency: ItemPotency::ILLUSION,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(600),
                bounty_override: None,
                copy_hp_mana: false,
            })
            .expect("a seated hero has illusions");
        for (effect, shown) in [
            (EffectId::DUEL_DAMAGE_BOOST, true),
            (EffectId::METAMORPHOSIS, true),
            (EffectId::INSATIABLE_HUNGER, false),
            (EffectId::ASTRAL_MANA_STEAL_BUFF, false),
        ] {
            assert!(fx.has_effect(fx.hero, effect), "{effect:?}");
            assert_eq!(fx.has_effect(illusion, effect), shown, "{effect:?}");
        }
    }
}
