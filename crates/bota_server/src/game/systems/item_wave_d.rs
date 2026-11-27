//! Item Wave D: Urn of Shadows, Spirit Vessel, Holy Locket, Phylactery,
//! Bloodslinger, Essence Distiller, and Consecrated Wraps.

use bota_core::{
    Bloodslinger, HolyLocket, ModifierKind, SoulRelease, clamp_to_map, item_def, kind_def,
    move_towards, per_tick, rules,
};
use bota_proto::{
    DamageKind, EffectId, EventKind, Inflictor, ItemId, Target, Team, UnitKind, Vec2,
};

use super::item_cast::push_bounded;
use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, Event, Landed, World, wire_id};

const MAX_GROUND_DISTILLERS: usize = 32;
const MAX_BLOODSLINGERS: usize = 32;

/// Dormant or vision-lingering ground soul bottle dropped by Essence Distiller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct GroundDistiller {
    pub owner: Entity,
    pub team: Team,
    pub item: ItemId,
    pub at: Vec2,
    pub ticks_left: u32,
    pub latched: bool,
    pub latch_range: i32,
    pub latch_vision: i32,
    pub linger_ticks: u32,
    pub damage_per_second: i32,
    pub duration_ticks: u32,
    pub damage_effect: EffectId,
    pub damage_amp_bp: i32,
}

/// In-flight Bloodslinger projectile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct BloodslingerShot {
    pub owner: Entity,
    pub team: Team,
    pub item: ItemId,
    pub pos: Vec2,
    pub aim: Vec2,
    pub speed: i32,
    pub radius: i32,
    pub impact_damage: i32,
    pub dps: i32,
    pub slow_min_pct: u8,
    pub slow_max_pct: u8,
    pub debuff_ticks: u32,
    pub damage_amp_bp: i32,
}

/// World-level state for Item Wave D mechanics. Contributes zero bytes to the
/// world fingerprint when empty so existing match digests stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct ItemWaveDState {
    pub ground_distillers: Vec<GroundDistiller>,
    pub bloodslingers: Vec<BloodslingerShot>,
}

impl StateHash for GroundDistiller {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.owner.state_hash(fnv);
        self.team.state_hash(fnv);
        self.item.state_hash(fnv);
        self.at.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.latched.state_hash(fnv);
        self.latch_range.state_hash(fnv);
        self.latch_vision.state_hash(fnv);
        self.linger_ticks.state_hash(fnv);
        self.damage_per_second.state_hash(fnv);
        self.duration_ticks.state_hash(fnv);
        self.damage_effect.0.state_hash(fnv);
        self.damage_amp_bp.state_hash(fnv);
    }
}

impl StateHash for ItemWaveDState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.ground_distillers.is_empty() {
            fnv.u8(0xa0);
            self.ground_distillers.state_hash(fnv);
        }
        if !self.bloodslingers.is_empty() {
            fnv.u8(0xa1);
            self.bloodslingers.state_hash(fnv);
        }
    }
}

impl World {
    /// Active handler for Urn of Shadows, Spirit Vessel, and Essence Distiller.
    pub(crate) fn use_soul_release(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SoulRelease,
    ) -> bool {
        let Some((from, side)) = self.item_origin(user) else {
            return false;
        };
        if !self.alive(user) {
            return false;
        }
        let reach = self.item_cast_reach(user, item);
        match target {
            Target::Unit(id) => self.release_soul_to_unit(user, item, id, spec, side, reach),
            Target::Pos(aim) if spec.ground_duration_ticks > 0 => {
                let aim = clamp_to_map(aim);
                if !from.within(aim, rules::units(reach)) {
                    return false;
                }
                let amp_bp = self.item_magic_amp(user);
                push_bounded(
                    &mut self.item_wave_d.ground_distillers,
                    MAX_GROUND_DISTILLERS,
                    GroundDistiller {
                        owner: user,
                        team: side,
                        item,
                        at: aim,
                        ticks_left: spec.ground_duration_ticks,
                        latched: false,
                        latch_range: spec.latch_range,
                        latch_vision: spec.latch_vision,
                        linger_ticks: spec.linger_vision_ticks,
                        damage_per_second: spec.damage_per_second,
                        duration_ticks: spec.duration_ticks,
                        damage_effect: spec.damage_effect,
                        damage_amp_bp: amp_bp,
                    },
                );
                true
            }
            _ => false,
        }
    }

    fn release_soul_to_unit(
        &mut self,
        user: Entity,
        item: ItemId,
        id: bota_proto::EntityId,
        spec: SoulRelease,
        side: Team,
        reach: i32,
    ) -> bool {
        let Some(mark) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(mark)
            || self.kind.get(mark) != Some(&UnitKind::Hero)
            || self.stats.get(mark).is_some_and(|s| s.invulnerable)
            || (mark != user
                && !self.unrestricted_cast_target()
                && !self.item_in_reach(user, mark, reach))
        {
            return false;
        }
        let (kind, duration) = if self.team.get(mark) == Some(&side) {
            (
                ModifierKind::SoulHeal {
                    effect: spec.heal_effect,
                    heal_per_second: spec.heal_per_second,
                },
                spec.duration_ticks,
            )
        } else {
            if self.stats.get(mark).is_some_and(|s| s.spell_immune) {
                return false;
            }
            if self.check_item_spell_shield(user, mark, item) {
                return true;
            }
            (
                ModifierKind::SoulDamage {
                    effect: spec.damage_effect,
                    dps: spec.damage_per_second,
                    current_hp_pct: spec.current_hp_drain_pct,
                    restoration_cut_pct: spec.restoration_cut_pct,
                    true_sight_and_vision: spec.true_sight_and_vision,
                    since: self.tick,
                    damage_amp_bp: self.item_magic_amp(user),
                },
                spec.duration_ticks + 1,
            )
        };
        self.put_item_modifier(user, item, mark, kind, duration);
        true
    }

    /// Active handler for Holy Locket: castable on self or any living allied hero within cast range.
    pub(crate) fn use_holy_locket(
        &mut self,
        user: Entity,
        slot: usize,
        item: ItemId,
        target: Target,
        spec: HolyLocket,
    ) -> bool {
        let Some(mark) = self.item_unit_target(target) else {
            return false;
        };
        let reach = self.item_cast_reach(user, item);
        if !self.alive(user)
            || !self.alive(mark)
            || !self.is_real_hero(mark)
            || !self.item_ally_in_reach(user, mark, reach)
        {
            return false;
        }
        let charges = i32::from(self.charges_in(user, slot));
        if charges <= 0 {
            return false;
        }
        if spec.active_heal_amp_pct > 0 && spec.active_buff_ticks > 0 {
            let kind = ModifierKind::HealAmpBuff {
                effect: EffectId::HOLY_LOCKET_BUFF,
                amp_pct: spec.active_heal_amp_pct,
            };
            self.put_item_modifier(user, item, mark, kind, spec.active_buff_ticks);
            self.refresh_stats_of(mark);
        }
        let hp = charges * spec.hp_per_charge;
        let mana = charges * spec.mana_per_charge;
        let (restored, refilled) = self.refill_pools(user, mark, hp, mana);
        if restored > 0 || refilled > 0 {
            self.tell_healed((user, Inflictor::Item(item)), mark, restored, refilled);
        }
        true
    }

    /// Active handler for Bloodslinger: reusable projectile grenade.
    pub(crate) fn throw_bloodslinger(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: Bloodslinger,
    ) -> bool {
        let Target::Pos(aim) = target else {
            return false;
        };
        let Some((from, side)) = self.item_origin(user) else {
            return false;
        };
        let aim = clamp_to_map(aim);
        let reach = self.item_cast_reach(user, item);
        if !self.alive(user) || !from.within(aim, rules::units(reach)) {
            return false;
        }
        let amp_bp = self.item_magic_amp(user);
        push_bounded(
            &mut self.item_wave_d.bloodslingers,
            MAX_BLOODSLINGERS,
            BloodslingerShot {
                owner: user,
                team: side,
                item,
                pos: from,
                aim,
                speed: spec.speed,
                radius: spec.radius,
                impact_damage: spec.impact_damage,
                dps: spec.damage_per_second,
                slow_min_pct: spec.slow_min_pct.clamp(0, 100) as u8,
                slow_max_pct: spec.slow_max_pct.clamp(0, 100) as u8,
                debuff_ticks: spec.debuff_ticks,
                damage_amp_bp: amp_bp,
            },
        );
        true
    }

    /// Grants death charges on nearby enemy hero death to the SINGLE closest active
    /// Urn of Shadows / Spirit Vessel / Essence Distiller holder on the opposing team.
    pub(crate) fn feed_death_charges(&mut self, fallen: Entity) {
        if !self.is_real_hero(fallen) {
            return;
        }
        let Some((at, fallen_team)) = self.item_origin(fallen) else {
            return;
        };
        if !matches!(fallen_team, Team::Radiant | Team::Dire) {
            return;
        }
        let mut best: Option<(i64, Entity, usize, u8, u8)> = None;
        for holder in self.entities.iter() {
            if !self.alive(holder)
                || !self.is_real_hero(holder)
                || self.team.get(holder).copied() != Some(fallen_team.enemy())
            {
                continue;
            }
            let Some(pos) = self.pos(holder) else {
                continue;
            };
            let bonus = self.aoe_bonus_of(holder);
            let Some((slot, dc)) = self.active_item_stacks(holder).find_map(|(slot, stack)| {
                let dc = item_def(stack.id)?.death_charge?;
                let reach = bota_core::widened(dc.radius, bonus);
                pos.within(at, rules::units(reach)).then_some((slot, dc))
            }) else {
                continue;
            };
            let dist_sq = pos.distance_squared(at);
            let closer = match best {
                None => true,
                Some((best_d, best_e, _, _, _)) => {
                    dist_sq < best_d || (dist_sq == best_d && holder.index().0 < best_e.index().0)
                }
            };
            if closer {
                best = Some((
                    dist_sq,
                    holder,
                    slot,
                    dc.initial_charges,
                    dc.additional_charges,
                ));
            }
        }
        if let Some((_, holder, slot, initial, additional)) = best
            && let Some(bag) = self.inventory.get_mut(holder)
            && let Some(stack) = bag.slots[slot].as_mut()
        {
            let gain = if stack.charges == 0 {
                initial
            } else {
                additional
            };
            stack.charges = stack.charges.saturating_add(gain);
        }
    }

    /// Consecrated Wraps damage hook: on enemy player or Roshan damage, resets charge
    /// recharge timer and consumes held charges to grant an all-damage barrier + MS burst.
    pub(crate) fn on_consecrated_wraps_damage(&mut self, blow: &Landed) {
        if blow.removal || blow.amount <= 0 {
            return;
        }
        let target_team = self.team.get(blow.target).copied();
        let from_enemy_player_or_roshan = blow.source.is_some_and(|source| {
            source != blow.target
                && self.team.get(source).copied() != target_team
                && (self.owner.get(source).is_some()
                    || self.kind.get(source) == Some(&UnitKind::Roshan))
        });
        if !from_enemy_player_or_roshan || !self.is_real_hero(blow.target) {
            return;
        }
        let found = self
            .active_item_stacks(blow.target)
            .find_map(|(slot, stack)| {
                let barrier = item_def(stack.id)?.charge_barrier?;
                Some((slot, stack.id, stack.charges, barrier))
            });
        let Some((slot, item, charges, cb)) = found else {
            return;
        };
        // Reset recharge countdown on player/Roshan damage (Note0).
        if let Some(bag) = self.inventory.get_mut(blow.target)
            && let Some(stack) = bag.slots[slot].as_mut()
        {
            stack.recharge_left = cb.recharge_ticks.min(u32::from(u16::MAX)) as u16;
            if charges > 0 {
                stack.charges = 0;
            }
        }
        if charges == 0 {
            return;
        }
        let added = i32::from(charges) * cb.barrier_per_stack;
        let existing_left = self
            .modifiers
            .get(blow.target)
            .and_then(|on_it| {
                on_it.active().find_map(|h| match h.kind {
                    ModifierKind::ConsecratedBarrier { left, .. } => Some(left),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let new_left = (existing_left + added).min(cb.max_barrier);
        self.put_item_modifier(
            blow.target,
            item,
            blow.target,
            ModifierKind::ConsecratedBarrier {
                left: new_left,
                stacks: charges,
            },
            cb.duration_ticks,
        );
    }

    /// Periodic tick for Bloodslinger shots and Essence Distiller ground bottles.
    pub(crate) fn tick_item_wave_d(&mut self) {
        self.tick_bloodslingers();
        self.tick_ground_distillers();
    }

    fn tick_bloodslingers(&mut self) {
        if self.item_wave_d.bloodslingers.is_empty() {
            return;
        }
        let mut shots = std::mem::take(&mut self.item_wave_d.bloodslingers);
        let mut remaining = Vec::with_capacity(shots.len());
        for mut shot in shots.drain(..) {
            let next = move_towards(shot.pos, shot.aim, per_tick(rules::units(shot.speed)));
            shot.pos = next;
            if next == shot.aim {
                self.burst_bloodslinger(&shot);
            } else {
                remaining.push(shot);
            }
        }
        self.item_wave_d.bloodslingers = remaining;
    }

    fn burst_bloodslinger(&mut self, shot: &BloodslingerShot) {
        let with = Inflictor::Item(shot.item);
        self.events.push(Event::Fact {
            kind: EventKind::Landed {
                inflictor: with,
                caster: Some(wire_id(shot.owner)),
                at: shot.aim,
                missile: None,
            },
            visible_to: self.who_sees_spot(shot.aim, shot.team),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(shot.owner)),
        });
        let reach = self.widened_of(shot.owner, shot.radius);
        let struck: Vec<Entity> = self
            .item_foes_at(shot.team, shot.aim, reach)
            .filter(|&other| {
                !self.stats.get(other).is_some_and(|s| s.invulnerable)
                    && self
                        .kind
                        .get(other)
                        .copied()
                        .is_some_and(|kind| kind == UnitKind::Hero || kind_def(kind).creep)
            })
            .collect();
        for other in struck {
            let since = self
                .modifiers
                .get(other)
                .and_then(|on_it| {
                    on_it.active().find_map(|h| match h.kind {
                        ModifierKind::BloodslingerDebuff { since, .. } => Some(since),
                        _ => None,
                    })
                })
                .unwrap_or(self.tick);
            let kind = ModifierKind::BloodslingerDebuff {
                slow_min_pct: shot.slow_min_pct,
                slow_max_pct: shot.slow_max_pct,
                total_ticks: shot.debuff_ticks.min(u32::from(u16::MAX)) as u16,
                dps: shot.dps,
                since,
                damage_amp_bp: shot.damage_amp_bp,
            };
            self.put_item_modifier(shot.owner, shot.item, other, kind, shot.debuff_ticks);
            self.push_hit_with_amp(
                Some(shot.owner),
                other,
                shot.impact_damage,
                DamageKind::Magical,
                shot.damage_amp_bp,
                Some(with),
            );
        }
    }

    fn tick_ground_distillers(&mut self) {
        if self.item_wave_d.ground_distillers.is_empty() {
            return;
        }
        let mut bottles = std::mem::take(&mut self.item_wave_d.ground_distillers);
        let mut remaining = Vec::with_capacity(bottles.len());
        for mut bottle in bottles.drain(..) {
            if bottle.ticks_left == 0 {
                continue;
            }
            bottle.ticks_left -= 1;
            if !bottle.latched
                && let Some(victim) = self.distiller_target(&bottle)
            {
                let kind = ModifierKind::SoulDamage {
                    effect: bottle.damage_effect,
                    dps: bottle.damage_per_second,
                    current_hp_pct: 0,
                    restoration_cut_pct: 0,
                    true_sight_and_vision: true,
                    since: self.tick,
                    damage_amp_bp: bottle.damage_amp_bp,
                };
                self.put_item_modifier(
                    bottle.owner,
                    bottle.item,
                    victim,
                    kind,
                    bottle.duration_ticks + 1,
                );
                bottle.latched = true;
                bottle.ticks_left = bottle.linger_ticks;
            }
            if bottle.ticks_left > 0 {
                remaining.push(bottle);
            }
        }
        self.item_wave_d.ground_distillers = remaining;
    }

    fn distiller_target(&self, bottle: &GroundDistiller) -> Option<Entity> {
        let reach = rules::units(bottle.latch_range);
        self.entities
            .iter()
            .filter_map(|other| {
                if !self.alive(other)
                    || !self.is_real_hero(other)
                    || self.team.get(other).copied() != Some(bottle.team.enemy())
                    || self
                        .stats
                        .get(other)
                        .is_some_and(|s| s.invulnerable || s.spell_immune)
                {
                    return None;
                }
                let pos = self.pos(other)?;
                pos.within(bottle.at, reach)
                    .then(|| (pos.distance_squared(bottle.at), other))
            })
            .min_by_key(|(distance, other)| (*distance, other.index().0))
            .map(|(_, other)| other)
    }

    /// Temporary sight circles contributed by Essence Distiller ground bottles.
    pub(crate) fn item_wave_d_sights(&self) -> Vec<(Team, Vec2, i32, bool)> {
        let mut sights = Vec::new();
        for bottle in &self.item_wave_d.ground_distillers {
            if bottle.ticks_left > 0 && bottle.latch_vision > 0 {
                sights.push((bottle.team, bottle.at, bottle.latch_vision, false));
            }
        }
        sights
    }

    /// Vision + True Sight circles contributed by Essence Distiller debuffs (`true_sight_and_vision`).
    /// Returns `(team, at, vision_radius, true_sight_radius, flying)`.
    pub(crate) fn item_wave_d_true_sights(&self) -> Vec<(Team, Vec2, i32, i32, bool)> {
        let mut sights = Vec::new();
        for entity in self.entities.iter() {
            let Some(on_it) = self.modifiers.get(entity) else {
                continue;
            };
            let Some(pos) = self.pos(entity) else {
                continue;
            };
            for held in on_it.active() {
                if let ModifierKind::SoulDamage {
                    true_sight_and_vision: true,
                    ..
                } = held.kind
                    && let Some(source) = held.source
                    && let Some(team) = self.team.get(source).copied()
                {
                    sights.push((team, pos, 200, 200, false));
                }
            }
        }
        sights
    }
}
