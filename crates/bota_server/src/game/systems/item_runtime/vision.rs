//! Item invisibility, detection zones, and smoke spread.

use bota_core::{InvisSpec, ModifierKind, item_def, rules};
use bota_proto::{EffectId, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2};

use super::push_bounded;
use crate::game::{Entity, Modifier, World};

/// Glimmer Cape's fade back after its holder attacks or casts: `secondary_fade_delay`.
fn glimmer_secondary_fade_ticks() -> u16 {
    let def = item_def(ItemId::GLIMMER_CAPE).expect("Glimmer Cape is catalogued");
    u16::try_from(def.value_ticks("secondary_fade_delay")).unwrap_or(u16::MAX)
}
/// Vision radius granted by a dropped Gem of True Sight on the ground.
pub(crate) const DROPPED_GEM_VISION_RADIUS: i32 = 300;

/// Maximum concurrent Dust of Appearance ground zones across a match (bounded DoS cap).
pub const MAX_DUST_ZONES: usize = 64;
/// Maximum concurrent Smoke of Deceit secondary-spread windows across a match (bounded DoS cap).
pub const MAX_SMOKE_SPREADS: usize = 64;

/// A lingering Dust of Appearance zone on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DustZone {
    pub team: Team,
    pub source: Entity,
    pub item: ItemId,
    pub at: Vec2,
    pub radius: i32,
    pub slow_pct: i32,
    pub damage: i32,
    pub linger: u32,
    pub ticks_left: u32,
}

/// A Smoke of Deceit cast that still spreads: while its caster is disguised, an ally coming
/// within `radius` (300u) of the caster is smoked too, once per cast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmokeSpread {
    pub team: Team,
    pub source: Entity,
    pub item: ItemId,
    pub radius: i32,
    pub break_radius: i32,
    pub move_pct: i32,
    pub affected: Vec<Entity>,
}

#[derive(Clone, Default)]
pub(crate) struct SmokeScratch {
    disguised: Vec<(Entity, i32)>,
    breakers: Vec<Entity>,
    recipients: Vec<Entity>,
    newcomers: Vec<Entity>,
}

fn is_smoke(held: &Modifier) -> bool {
    matches!(held.kind, ModifierKind::SmokeOfDeceit { .. })
}

impl World {
    pub(crate) fn use_invisibility(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: InvisSpec,
        reach: i32,
    ) -> bool {
        let on = if spec.ally_castable {
            let Some(on) = self.item_unit_or_self(user, target) else {
                return false;
            };
            on
        } else {
            user
        };
        if !self.living_unit(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        // Reveal prior invisibility before putting the new one so self-cast items do not strip themselves.
        let encore_repeat = on != user
            && self.modifiers.get(user).is_some_and(|mods| {
                mods.0
                    .iter()
                    .any(|h| h.ticks_left == h.ticks_total && h.kind.effect_id() == spec.effect)
            });
        if !encore_repeat {
            self.break_silent_as_the_grave(user);
            self.reveal(user, false);
            self.note_invis_broken(user);
        }
        self.put_item_modifier(
            user,
            item,
            on,
            ModifierKind::ItemInvis {
                effect: spec.effect,
                fade_left: spec.fade_ticks as u16,
                move_pct: spec.move_pct,
                backstab_damage: spec.backstab_damage,
                break_ticks: spec.break_ticks as u16,
                magic_barrier_left: spec.magic_barrier,
                phased: spec.phased,
            },
            spec.duration,
        );
        self.ensure_stats(on);
        true
    }

    /// Breaks item invisibility when `unit` casts an ability or item.
    /// Glimmer Cape restarts its secondary fade delay so the magic barrier stays intact.
    pub(crate) fn reveal_item_invis(&mut self, unit: Entity) {
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(unit) {
            for m in &mut mods.0 {
                if let ModifierKind::ItemInvis {
                    effect, fade_left, ..
                } = &mut m.kind
                    && *effect == EffectId::GLIMMER_CAPE_FADE
                    && *fade_left == 0
                {
                    *fade_left = glimmer_secondary_fade_ticks();
                    changed = true;
                }
            }
        }
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |m| {
            matches!(
                m.kind,
                ModifierKind::ItemInvis { effect, .. } if effect != EffectId::GLIMMER_CAPE_FADE
            )
        }) > 0
        {
            changed = true;
        }
        if changed {
            self.ensure_stats(unit);
        }
        self.reveal_wind_walk(unit);
    }

    /// Consumes item invisibility (and Smoke of Deceit) on attack, returning optional
    pub(in crate::game::systems) fn apply_item_backstab(
        &mut self,
        attacker: Entity,
        target: Entity,
        backstab: Option<(i32, u32, Option<ItemId>)>,
        potency: bota_core::ItemPotency,
    ) -> i32 {
        let Some((damage, break_ticks, item)) = backstab
            .filter(|_| !self.structure(target) && self.kind.get(target) != Some(&UnitKind::Ward))
        else {
            return 0;
        };
        if break_ticks > 0 && self.living_unit(target) {
            let duration = potency.scale(break_ticks as i32).max(1) as u32;
            self.put_modifier(
                target,
                Modifier::new(
                    ModifierKind::SilverEdgeBreak,
                    Some(attacker),
                    item.map(Inflictor::Item),
                    Some(duration),
                ),
            );
            self.ensure_stats(target);
        }
        damage
    }

    /// `(backstab_damage, break_ticks, inflictor_item)` for Shadow Blade / Silver Edge.
    pub(crate) fn consume_invis_on_attack(
        &mut self,
        attacker: Entity,
    ) -> Option<(i32, u32, Option<ItemId>)> {
        let mut result: Option<(i32, u32, Option<ItemId>)> = None;
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
                if let ModifierKind::ItemInvis {
                    effect,
                    fade_left,
                    backstab_damage,
                    break_ticks,
                    ..
                } = &mut m.kind
                {
                    if *effect == EffectId::GLIMMER_CAPE_FADE {
                        if *fade_left == 0 {
                            *fade_left = glimmer_secondary_fade_ticks();
                            changed = true;
                        }
                    } else if *fade_left == 0 && (*backstab_damage > 0 || *break_ticks > 0) {
                        let item = match m.inflictor {
                            Some(Inflictor::Item(id)) => Some(id),
                            _ => None,
                        };
                        result = Some((*backstab_damage, u32::from(*break_ticks), item));
                    }
                }
            }
        }
        if self.remove_modifiers_where(attacker, crate::game::RemovalReason::Consumed, |m| {
            matches!(m.kind, ModifierKind::SmokeOfDeceit { .. })
                || matches!(
                    m.kind,
                    ModifierKind::ItemInvis { effect, .. } if effect != EffectId::GLIMMER_CAPE_FADE
                )
        }) > 0
        {
            changed = true;
        }
        if changed {
            self.ensure_stats(attacker);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn use_dust(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        duration: u32,
        linger: u32,
        slow_pct: i32,
        damage: i32,
    ) -> bool {
        let Some((at, team)) = self.item_origin(user) else {
            return false;
        };
        let zone = DustZone {
            team,
            source: user,
            item,
            at,
            radius: self.widened_units_of(user, radius),
            slow_pct,
            damage,
            linger,
            ticks_left: duration,
        };
        for foe in self.foes_within(user, at, rules::units(zone.radius)) {
            self.dust_reveal(zone, foe);
        }
        push_bounded(&mut self.item_wave_c.dust_zones, MAX_DUST_ZONES, zone);
        true
    }

    fn dust_reveal(&mut self, zone: DustZone, foe: Entity) {
        let Some(stats) = self.stats.get(foe).filter(|stats| !stats.invulnerable) else {
            return;
        };
        if zone.damage > 0
            && stats.hides
            && !stats.true_sight_immune
            && !self.has_effect(foe, EffectId::DUST_OF_APPEARANCE)
        {
            let amp = self.item_magic_amp(zone.source);
            self.push_item_magic_hit(zone.source, zone.item, foe, zone.damage, amp);
        }
        self.put_item_modifier(
            zone.source,
            zone.item,
            foe,
            ModifierKind::DustRevealed {
                slow_pct: zone.slow_pct,
            },
            zone.linger,
        );
        self.ensure_stats(foe);
    }

    pub(crate) fn use_gem_scan(
        &mut self,
        user: Entity,
        target: Target,
        active_radius: i32,
        duration: u32,
        reach: i32,
    ) -> bool {
        let Target::Pos(at) = target else {
            return false;
        };
        let Some((from, team)) = self.item_origin(user) else {
            return false;
        };
        if !from.within(at, rules::units(reach)) {
            return false;
        }
        let radius = self.widened_units_of(user, active_radius);
        // Live Dota 7.42a: Gem active (`modifier_truesight_fow`) reveals units without lighting terrain FoW.
        self.add_fow_viewer_with_truesight(team, at, 0, rules::units(radius), duration);
        if let Some((&owner, &viewer)) = self.owner.get(user).zip(self.fow_viewers.last()) {
            self.prune_gem_scans();
            push_bounded(
                &mut self.item_wave_c.gem_scans,
                crate::game::MAX_FOW_VIEWERS,
                (viewer, owner),
            );
        }
        true
    }

    pub(in crate::game::systems) fn evict_gem_scan_for_viewer(
        &mut self,
        evicted: crate::game::FowViewer,
    ) {
        if let Some(pos) = self
            .item_wave_c
            .gem_scans
            .iter()
            .position(|(viewer, _)| *viewer == evicted)
        {
            let (_, owner) = self.item_wave_c.gem_scans.remove(pos);
            self.true_sight_lingers
                .0
                .retain(|e| !(e.side == evicted.side && e.provider == Some(owner)));
        }
    }

    pub(in crate::game::systems) fn prune_gem_scans(&mut self) {
        self.item_wave_c
            .gem_scans
            .retain(|(viewer, _)| viewer.until > self.tick && self.fow_viewers.contains(viewer));
    }

    /// Seats whose active Gem scan reveals a ward at this position to their side
    /// (matching [`crate::game::systems::visibility::SightViewer::detects`] with `WARD_TRUE_SIGHT_BOUND`).
    pub(in crate::game::systems) fn gem_scan_providers(
        &self,
        side: Team,
        at: Vec2,
    ) -> impl Iterator<Item = SlotId> + '_ {
        let bound = rules::units(rules::WARD_TRUE_SIGHT_BOUND);
        self.item_wave_c
            .gem_scans
            .iter()
            .filter_map(move |(viewer, owner)| {
                (viewer.side == side
                    && viewer.until > self.tick
                    && at.within(viewer.at, viewer.true_sight_radius + bound)
                    && self.fow_viewers.contains(viewer))
                .then_some(*owner)
            })
    }

    fn apply_smoke(
        &mut self,
        user: Entity,
        item: ItemId,
        ally: Entity,
        (move_pct, break_radius): (i32, i32),
        ticks: u32,
    ) {
        let kind = ModifierKind::SmokeOfDeceit {
            move_pct,
            break_radius,
        };
        self.put_item_modifier(user, item, ally, kind, ticks);
        self.ensure_stats(ally);
    }

    fn can_receive_smoke(&self, unit: Entity, team: Team) -> bool {
        self.team.get(unit) == Some(&team)
            && self.alive(unit)
            && (self.is_hero(unit)
                || (self.owner.contains(unit)
                    && self
                        .kind
                        .get(unit)
                        .is_some_and(|&kind| bota_core::kind_def(kind).creep)))
    }

    pub(crate) fn use_smoke(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        break_radius: i32,
        move_pct: i32,
        ticks: u32,
    ) -> bool {
        let Some((at, team)) = self.item_origin(user) else {
            return false;
        };
        let reach = self.widened_of(user, radius);
        let break_range = rules::units(break_radius);
        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.can_receive_smoke(e, team) && self.pos(e).is_some_and(|p| p.within(at, reach))
            })
            .collect();
        let mut affected = Vec::new();
        for ally in allies {
            if let Some(pos) = self.pos(ally)
                && !self.enemy_breaks_disguise(team, pos, break_range)
            {
                self.apply_smoke(user, item, ally, (move_pct, break_radius), ticks);
                affected.push(ally);
            }
        }
        if !affected.is_empty() {
            let spread_radius = item_def(item)
                .map(|d| d.value_int("secondary_application_radius"))
                .filter(|&r| r > 0)
                .unwrap_or(300);
            push_bounded(
                &mut self.item_wave_c.smoke_spreads,
                MAX_SMOKE_SPREADS,
                SmokeSpread {
                    team,
                    source: user,
                    item,
                    radius: spread_radius,
                    break_radius,
                    move_pct,
                    affected,
                },
            );
        }
        true
    }

    /// Drops any `drops_on_death` item (Gem of True Sight) carried by a real hero upon death.
    pub(crate) fn on_death_drop_gem(&mut self, entity: Entity) {
        if !self.drops_owned_items(entity) {
            return;
        }
        debug_assert!(
            self.inventory_role.get(entity).is_none() || self.inventory.contains(entity),
            "a body whose bag drops on death still holds it when it falls"
        );
        let Some(spot) = self.pos(entity) else {
            return;
        };
        let mut dropped = Vec::new();
        if let Some(bag) = self.inventory.get_mut(entity) {
            for slot in bag.slots.iter_mut().take(rules::INVENTORY_SLOTS) {
                if let Some(stack) = *slot
                    && item_def(stack.id).is_some_and(|d| d.drops_on_death)
                {
                    *slot = None;
                    dropped.push(stack);
                }
            }
        }
        for stack in dropped {
            self.lay_loot_from(entity, stack, spot);
        }
    }

    /// Ordinary sight a Gem on the ground gives the side that dropped it, without True Sight
    /// (build 6997: a Gem Radiant bought and Dire dropped lights Dire's ground and detects none
    /// of four invisible probes). A Gem laid by no unit lights its buyer's side.
    pub(crate) fn dropped_gem_sight(
        &self,
        entity: Entity,
        at: Vec2,
    ) -> Option<(Team, Vec2, i32, bool)> {
        let crate::game::Loot(stack, dropper) = self.loot.get(entity)?;
        item_def(stack.id).filter(|d| d.passive_true_sight > 0)?;
        let side = dropper.or_else(|| {
            let buyer = self.seats.iter().find(|s| s.slot == stack.owner)?;
            Some(buyer.team)
        })?;
        Some((side, at, DROPPED_GEM_VISION_RADIUS, false))
    }

    pub(super) fn tick_dust_zones(&mut self) {
        self.retain_item_records(
            |world| &mut world.item_wave_c.dust_zones,
            |world, z| {
                z.ticks_left = z.ticks_left.saturating_sub(1);
                if z.ticks_left == 0 {
                    return false;
                }
                let reach = rules::units(z.radius);
                let victims: Vec<Entity> = world
                    .entities
                    .iter()
                    .filter(|&e| {
                        world.team.get(e).is_some_and(|&t| t != z.team)
                            && world.living_unit(e)
                            && world.pos(e).is_some_and(|p| p.within(z.at, reach))
                    })
                    .collect();
                for foe in victims {
                    world.dust_reveal(*z, foe);
                }
                true
            },
        );
    }

    /// Breaks and spreads Smoke of Deceit after movement.
    pub(crate) fn tick_smoke_disguise(&mut self) {
        let mut scratch = std::mem::take(&mut self.smoke_scratch);
        scratch.disguised.clear();
        scratch
            .disguised
            .extend(self.modifiers.iter().filter_map(|(entity, mods)| {
                let radius = mods.active().find_map(|held| match held.kind {
                    ModifierKind::SmokeOfDeceit { break_radius, .. } => Some(break_radius),
                    _ => None,
                })?;
                self.alive(entity).then_some((entity, radius))
            }));
        if self.backwards {
            scratch.disguised.reverse();
        }
        if !scratch.disguised.is_empty() || !self.item_wave_c.smoke_spreads.is_empty() {
            scratch.breakers.clear();
            scratch
                .breakers
                .extend(self.entities.iter().filter(|&entity| {
                    self.is_real_hero(entity)
                        || matches!(
                            self.kind.get(entity),
                            Some(UnitKind::Tower | UnitKind::Fountain)
                        )
                }));
            self.break_smoke(&scratch);
            if !self.item_wave_c.smoke_spreads.is_empty() {
                self.tick_smoke_spreads(&mut scratch);
            }
        }
        self.smoke_scratch = scratch;
    }

    fn break_smoke(&mut self, scratch: &SmokeScratch) {
        for &(entity, radius) in &scratch.disguised {
            let (Some(&team), Some(at)) = (self.team.get(entity), self.pos(entity)) else {
                continue;
            };
            let range = rules::units(radius);
            if scratch
                .breakers
                .iter()
                .any(|&enemy| self.breaks_disguise(enemy, team, at, range))
            {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Consumed, is_smoke);
                self.ensure_stats(entity);
            }
        }
    }

    fn tick_smoke_spreads(&mut self, scratch: &mut SmokeScratch) {
        scratch.recipients.clear();
        scratch
            .recipients
            .extend(self.entities.iter().filter(|&unit| {
                self.team
                    .get(unit)
                    .is_some_and(|&team| self.can_receive_smoke(unit, team))
            }));
        // Newcomers are appended to the spread's hashed roster in tick order.
        if self.backwards {
            scratch.recipients.reverse();
        }
        self.retain_item_records(
            |world| &mut world.item_wave_c.smoke_spreads,
            |world, spread| world.advance_smoke_spread(spread, scratch),
        );
    }

    fn advance_smoke_spread(
        &mut self,
        spread: &mut SmokeSpread,
        scratch: &mut SmokeScratch,
    ) -> bool {
        // A smoke spreads from its caster alone, for as long as the caster is still disguised.
        let caster = spread.source;
        let (Some(at), Some(ticks)) = (
            self.pos(caster).filter(|_| self.alive(caster)),
            self.smoke_ticks_left(caster),
        ) else {
            return false;
        };
        self.spread_smoke(spread, scratch, at, ticks);
        true
    }

    /// Ticks left of the Smoke of Deceit a unit wears, if it wears one.
    fn smoke_ticks_left(&self, unit: Entity) -> Option<u32> {
        self.modifiers
            .get(unit)?
            .active()
            .find(|held| is_smoke(held))?
            .ticks_left
            .filter(|&left| left > 0)
    }

    fn spread_smoke(
        &mut self,
        spread: &mut SmokeSpread,
        scratch: &mut SmokeScratch,
        caster_at: Vec2,
        ticks: u32,
    ) {
        let reach = rules::units(spread.radius);
        let break_range = rules::units(spread.break_radius);
        scratch.newcomers.clear();
        scratch
            .newcomers
            .extend(scratch.recipients.iter().copied().filter(|&unit| {
                self.team.get(unit) == Some(&spread.team)
                    && !spread.affected.contains(&unit)
                    && !self.is_smoked(unit)
                    && self.pos(unit).is_some_and(|pos| {
                        pos.within(caster_at, reach)
                            && !scratch.breakers.iter().any(|&enemy| {
                                self.breaks_disguise(enemy, spread.team, pos, break_range)
                            })
                    })
            }));
        for &ally in &scratch.newcomers {
            self.apply_smoke(
                spread.source,
                spread.item,
                ally,
                (spread.move_pct, spread.break_radius),
                ticks,
            );
            spread.affected.push(ally);
        }
    }

    fn is_smoked(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|mods| mods.active().any(is_smoke))
    }
}
