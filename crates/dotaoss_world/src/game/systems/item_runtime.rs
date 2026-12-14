//! Item cast and proc runtime. Catalogue descriptors supply effect data to shared operations.

mod active;
mod attacks;
mod charges;
mod movement;
pub(crate) mod neutral;
mod special;
mod spell_shields;
mod state;
mod vision;

pub(super) use attacks::{
    apply_mana_burn, decaying_step_pct, laid_has_true_strike, passive_attack_cooldown,
    true_strike_from_debuffs,
};
pub use charges::{GroundDistiller, ItemWaveDState};
pub(crate) use spell_shields::wears_counterspell;
pub use state::ItemWaveCState;
pub(crate) use state::{GrapplePull, PathingCapState};
pub(crate) use vision::SmokeScratch;
pub use vision::{DustZone, MAX_DUST_ZONES, MAX_SMOKE_SPREADS, SmokeSpread};

use dotaoss_core::{
    ForceKind, ItemDef, ModifierKind, TargetTeam, UnitTargets, UseSpec, item_def, rules,
};
use dotaoss_proto::{DamageKind, Fixed, Inflictor, ItemId, Target, Team, Vec2};

use crate::game::{Entity, ItemStack, Modifier, TrackingPayload, TrackingProjectile, World};

pub(super) struct ItemProjectile {
    pub speed: i32,
    pub disjointable: bool,
    pub blockable: bool,
    pub reflected: bool,
}

pub(super) fn push_bounded<T>(entries: &mut Vec<T>, limit: usize, entry: T) {
    if entries.len() >= limit {
        entries.remove(0);
    }
    entries.push(entry);
}

impl World {
    /// Advances item records in insertion order. Records added by an effect during this pass
    /// follow the survivors and first run on the next pass.
    pub(crate) fn retain_item_records<T>(
        &mut self,
        queue: impl Fn(&mut Self) -> &mut Vec<T>,
        mut keep: impl FnMut(&mut Self, &mut T) -> bool,
    ) {
        let entries = queue(self);
        if entries.is_empty() {
            return;
        }
        let mut held = std::mem::take(entries);
        held.retain_mut(|entry| keep(self, entry));
        let queued = queue(self);
        held.append(queued);
        *queued = held;
    }

    pub(super) fn item_unit_target(&self, target: Target) -> Option<Entity> {
        match target {
            Target::Unit(id) => self.of_wire(id),
            _ => None,
        }
    }

    pub(super) fn item_live_target(&self, target: Target) -> Option<Entity> {
        self.item_unit_target(target).filter(|&on| self.alive(on))
    }

    pub(super) fn item_unit_or_self(&self, user: Entity, target: Target) -> Option<Entity> {
        match target {
            Target::None => Some(user),
            _ => self.item_unit_target(target),
        }
    }

    pub(super) fn item_in_reach(&self, user: Entity, on: Entity, reach: i32) -> bool {
        self.unrestricted_cast_target() || self.within_reach(user, on, rules::units(reach))
    }

    pub(super) fn item_ally_in_reach(&self, user: Entity, on: Entity, reach: i32) -> bool {
        (self.planar_item_redirect || self.team.get(user) == self.team.get(on))
            && (user == on
                || (!self.blocks_ally_targeting(on) && self.item_in_reach(user, on, reach)))
    }

    /// Some casts require known teams on both entities before classifying the target.
    pub(super) fn item_enemies(&self, user: Entity, on: Entity) -> Option<bool> {
        Some(self.team.get(user)? != self.team.get(on)?)
    }

    /// Recheck a combatant at the cast point and return whether it is an enemy.
    /// Debuff immunity may suppress what lands without refusing the order.
    fn item_combat_target(
        &self,
        user: Entity,
        item: ItemId,
        on: Entity,
        reach: i32,
    ) -> Option<bool> {
        let def = item_def(item)?;
        let enemy = self.item_enemies(user, on)?;
        if !self.living_unit(on)
            || !dotaoss_core::item_reaches_kind(item, *self.kind.get(on)?)
            || (def.target_types == UnitTargets::HERO && !self.is_hero(on))
            || self.stats.get(on)?.out_of_world
            || self.item_target_refusal(user, def, on).is_some()
        {
            return None;
        }
        if enemy {
            if (def.target_team == Some(TargetTeam::Friendly) && !self.planar_item_redirect)
                || self.magic_immune(on)
                || (!self.unrestricted_cast_target() && !self.can_see_of(user, on))
            {
                return None;
            }
        } else if def.target_team == Some(TargetTeam::Enemy)
            || (user != on && self.blocks_ally_targeting(on))
        {
            return None;
        }
        (user == on || self.item_in_reach(user, on, reach)).then_some(enemy)
    }

    /// The cast range an item aimed at `on` has, before cast range bonuses: Force Staff,
    /// Caduceus and Hurricane Pike reach an enemy by their enemy range, every other use by the
    /// item's cast range. Walking in and the effect both read this, so a walk-in stops where the
    /// effect lands.
    pub(crate) fn item_range_at(&self, user: Entity, def: &ItemDef, on: Entity) -> i32 {
        match def.effect {
            UseSpec::ForcePush(
                ForceKind::Force { enemy_range, .. } | ForceKind::Pike { enemy_range, .. },
            ) if self.item_enemies(user, on) == Some(true) => enemy_range,
            _ => def.cast_range,
        }
    }

    pub(super) fn item_cast_reach(&self, user: Entity, item: ItemId) -> i32 {
        self.reach_of(user, item_def(item).map_or(0, |def| def.cast_range))
    }

    pub(super) fn item_origin(&self, user: Entity) -> Option<(Vec2, Team)> {
        self.pos(user).zip(self.team.get(user).copied())
    }

    /// Collect before applying effects that can move or remove targets.
    pub(super) fn item_foes_at(
        &self,
        team: Team,
        at: Vec2,
        reach: Fixed,
    ) -> impl Iterator<Item = Entity> + '_ {
        self.entities.iter().filter(move |&on| {
            self.alive(on)
                && self.team.get(on) != Some(&team)
                && self.pos(on).is_some_and(|pos| pos.within(at, reach))
        })
    }

    pub(super) fn active_item_stacks(
        &self,
        holder: Entity,
    ) -> impl Iterator<Item = (usize, &ItemStack)> + '_ {
        let owner = self.owner.get(holder).copied();
        self.inventory.get(holder).into_iter().flat_map(move |bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .filter_map(move |(slot, held)| {
                    held.as_ref()
                        .filter(|stack| {
                            stack.mute == 0
                                && !super::gear::item_muted_for_foreign_owner(owner, stack)
                        })
                        .map(|stack| (slot, stack))
                })
        })
    }

    pub(super) fn put_item_modifier(
        &mut self,
        source: Entity,
        item: ItemId,
        on: Entity,
        kind: ModifierKind,
        ticks: impl Into<Option<u32>>,
    ) {
        self.put_modifier(
            on,
            Modifier::new(
                kind,
                Some(source),
                Some(Inflictor::Item(item)),
                ticks.into(),
            ),
        );
    }

    pub(super) fn launch_item_projectile(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        (from, side): (Vec2, Team),
        spec: ItemProjectile,
    ) -> bool {
        let Some(to) = self.pos(on) else {
            return false;
        };
        self.spawn_tracking_projectile(
            from,
            side,
            TrackingProjectile {
                owner: user,
                target: on,
                last_pos: to,
                speed: spec.speed,
                disjointable: spec.disjointable,
                payload: TrackingPayload::ItemEffect {
                    item,
                    source_team: side,
                    blockable: spec.blockable,
                    reflected: spec.reflected,
                },
            },
        );
        true
    }

    pub(super) fn item_magic_amp(&self, source: Entity) -> i32 {
        self.outgoing_spell_amp_bp(Some(source), DamageKind::Magical)
    }

    pub(super) fn push_item_magic_hit(
        &mut self,
        source: Entity,
        item: ItemId,
        on: Entity,
        damage: i32,
        amp: i32,
    ) {
        self.push_item_spell_hit(source, item, on, damage, DamageKind::Magical, amp);
    }
}
