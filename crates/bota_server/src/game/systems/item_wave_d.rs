//! Item Wave D: Urn of Shadows, Spirit Vessel, Holy Locket, Phylactery,
//! Bloodslinger, Essence Distiller, and Consecrated Wraps.

use bota_core::{
    Bloodslinger, HolyLocket, ModifierKind, SoulRelease, clamp_to_map, item_def, kind_def,
    move_towards, per_tick, rules,
};
use bota_proto::{
    DamageKind, EffectId, EventKind, Inflictor, ItemId, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash};
use crate::game::{Entity, Event, Landed, Modifier, World, wire_id};

const MAX_GROUND_DISTILLERS: usize = 32;
const MAX_BLOODSLINGERS: usize = 32;

/// Dormant or vision-lingering ground soul bottle dropped by Essence Distiller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Periodic charge recharge timer for Holy Locket and Consecrated Wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeTimer {
    pub unit: Entity,
    pub item: ItemId,
    pub ticks_left: u32,
}

/// World-level state for Item Wave D mechanics. Contributes zero bytes to the
/// world fingerprint when empty so existing match digests stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveDState {
    pub ground_distillers: Vec<GroundDistiller>,
    pub bloodslingers: Vec<BloodslingerShot>,
    pub charge_timers: Vec<ChargeTimer>,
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

impl StateHash for BloodslingerShot {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.owner.state_hash(fnv);
        self.team.state_hash(fnv);
        self.item.state_hash(fnv);
        self.pos.state_hash(fnv);
        self.aim.state_hash(fnv);
        self.speed.state_hash(fnv);
        self.radius.state_hash(fnv);
        self.impact_damage.state_hash(fnv);
        self.dps.state_hash(fnv);
        self.slow_min_pct.state_hash(fnv);
        self.slow_max_pct.state_hash(fnv);
        self.debuff_ticks.state_hash(fnv);
        self.damage_amp_bp.state_hash(fnv);
    }
}

impl StateHash for ChargeTimer {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.unit.state_hash(fnv);
        self.item.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
    }
}

impl StateHash for ItemWaveDState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.ground_distillers.is_empty() {
            fnv.u8(0xc4);
            self.ground_distillers.state_hash(fnv);
        }
        if !self.bloodslingers.is_empty() {
            fnv.u8(0xc5);
            self.bloodslingers.state_hash(fnv);
        }
        if !self.charge_timers.is_empty() {
            fnv.u8(0xc6);
            self.charge_timers.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ItemWaveDState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            ground_distillers: vec![GroundDistiller {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                item: ItemId::ESSENCE_DISTILLER,
                at: Vec2::ZERO,
                ticks_left: 150,
                latched: false,
                latch_range: 450,
                latch_vision: 450,
                linger_ticks: 15,
                damage_per_second: 25,
                duration_ticks: 240,
                damage_effect: EffectId::ESSENCE_DISTILLER_DAMAGE,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            bloodslingers: vec![BloodslingerShot {
                owner: crate::engine::Specimen::high(),
                team: Team::Dire,
                item: ItemId::BLOODSLINGER,
                pos: Vec2::ZERO,
                aim: Vec2::from_ints(500, 0),
                speed: 1400,
                radius: 300,
                impact_damage: 50,
                dps: 15,
                slow_min_pct: 15,
                slow_max_pct: 30,
                debuff_ticks: 151,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            charge_timers: vec![ChargeTimer {
                unit: crate::engine::Specimen::high(),
                item: ItemId::HOLY_LOCKET,
                ticks_left: 90,
            }],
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
        let (Some(from), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        if !self.alive(user) {
            return false;
        }
        let reach = self.reach_of(user, item_def(item).map_or(0, |def| def.cast_range));
        let with = Inflictor::Item(item);
        match target {
            Target::Unit(id) => {
                let Some(mark) = self.of_wire(id) else {
                    return false;
                };
                if !self.alive(mark)
                    || self.kind.get(mark).copied() != Some(UnitKind::Hero)
                    || self.stats.get(mark).is_some_and(|s| s.invulnerable)
                {
                    return false;
                }
                if mark != user
                    && !self.item_wave_c.reflecting
                    && !self.within_reach(user, mark, rules::units(reach))
                {
                    return false;
                }
                let mark_team = self.team.get(mark).copied();
                if mark_team == Some(side) {
                    self.put_modifier(
                        mark,
                        Modifier::new(
                            ModifierKind::SoulHeal {
                                effect: spec.heal_effect,
                                heal_per_second: spec.heal_per_second,
                            },
                            Some(user),
                            Some(with),
                            Some(spec.duration_ticks),
                        ),
                    );
                    true
                } else {
                    if self.stats.get(mark).is_some_and(|s| s.spell_immune) {
                        return false;
                    }
                    if self.check_item_spell_shield(user, mark, item) {
                        return true;
                    }
                    let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
                    self.put_modifier(
                        mark,
                        Modifier::new(
                            ModifierKind::SoulDamage {
                                effect: spec.damage_effect,
                                dps: spec.damage_per_second,
                                current_hp_pct: spec.current_hp_drain_pct,
                                restoration_cut_pct: spec.restoration_cut_pct,
                                true_sight_and_vision: spec.true_sight_and_vision,
                                since: self.tick,
                                damage_amp_bp: amp_bp,
                            },
                            Some(user),
                            Some(with),
                            Some(spec.duration_ticks + 1),
                        ),
                    );
                    true
                }
            }
            Target::Pos(aim) if spec.ground_duration_ticks > 0 => {
                let aim = clamp_to_map(aim);
                if !from.within(aim, rules::units(reach)) {
                    return false;
                }
                let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
                if self.item_wave_d.ground_distillers.len() >= MAX_GROUND_DISTILLERS {
                    self.item_wave_d.ground_distillers.remove(0);
                }
                self.item_wave_d.ground_distillers.push(GroundDistiller {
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
                });
                true
            }
            _ => false,
        }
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
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(mark) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(user)
            || !self.alive(mark)
            || self.team.get(mark) != self.team.get(user)
            || self.kind.get(mark).copied() != Some(UnitKind::Hero)
        {
            return false;
        }
        let reach = self.reach_of(user, item_def(item).map_or(0, |def| def.cast_range));
        if mark != user && !self.within_reach(user, mark, rules::units(reach)) {
            return false;
        }
        let charges = i32::from(self.charges_in(user, slot));
        if charges <= 0 {
            return false;
        }
        let with = Inflictor::Item(item);
        if spec.active_heal_amp_pct > 0 && spec.active_buff_ticks > 0 {
            self.put_modifier(
                mark,
                Modifier::new(
                    ModifierKind::HealAmpBuff {
                        effect: EffectId::HOLY_LOCKET_BUFF,
                        amp_pct: spec.active_heal_amp_pct,
                    },
                    Some(user),
                    Some(with),
                    Some(spec.active_buff_ticks),
                ),
            );
            self.refresh_stats_of(mark);
        }
        let hp = charges * spec.hp_per_charge;
        let mana = charges * spec.mana_per_charge;
        let (restored, refilled) = self.refill_pools(mark, hp, mana);
        if restored > 0 || refilled > 0 {
            self.tell_healed((user, with), mark, restored, refilled);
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
        let (Some(from), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let aim = clamp_to_map(aim);
        let reach = self.reach_of(user, item_def(item).map_or(0, |def| def.cast_range));
        if !self.alive(user) || !from.within(aim, rules::units(reach)) {
            return false;
        }
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        if self.item_wave_d.bloodslingers.len() >= MAX_BLOODSLINGERS {
            self.item_wave_d.bloodslingers.remove(0);
        }
        self.item_wave_d.bloodslingers.push(BloodslingerShot {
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
        });
        true
    }

    /// Grants death charges on nearby enemy hero death to the SINGLE closest active
    /// Urn of Shadows / Spirit Vessel / Essence Distiller holder on the opposing team.
    pub(crate) fn feed_death_charges(&mut self, fallen: Entity) {
        if !self.is_real_hero(fallen) {
            return;
        }
        let (Some(at), Some(fallen_team)) = (self.pos(fallen), self.team.get(fallen).copied())
        else {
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
            let Some(bag) = self.inventory.get(holder) else {
                continue;
            };
            let Some((slot, dc)) = bag
                .slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .find_map(|(idx, held)| {
                    let stack = held.as_ref()?;
                    if stack.mute > 0 {
                        return None;
                    }
                    let dc = item_def(stack.id)?.death_charge?;
                    let reach = bota_core::widened(dc.radius, bonus);
                    pos.within(at, rules::units(reach)).then_some((idx, dc))
                })
            else {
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
        let found = self.inventory.get(blow.target).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .find_map(|(slot, held)| {
                    let stack = held.as_ref()?;
                    if stack.mute > 0 {
                        return None;
                    }
                    let cb = item_def(stack.id)?.charge_barrier?;
                    Some((slot, stack.id, stack.charges, cb))
                })
        });
        let Some((slot, item, charges, cb)) = found else {
            return;
        };
        // Reset recharge countdown on player/Roshan damage (Note0).
        self.set_charge_timer(blow.target, item, cb.recharge_ticks);
        if charges == 0 {
            return;
        }
        if let Some(bag) = self.inventory.get_mut(blow.target)
            && let Some(stack) = bag.slots[slot].as_mut()
        {
            stack.charges = 0;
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
        self.put_modifier(
            blow.target,
            Modifier::new(
                ModifierKind::ConsecratedBarrier {
                    left: new_left,
                    stacks: charges,
                },
                Some(blow.target),
                Some(Inflictor::Item(item)),
                Some(cb.duration_ticks),
            ),
        );
    }

    /// Periodic tick for Bloodslinger shots, Essence Distiller ground bottles,
    /// and Holy Locket / Consecrated Wraps charge recharge timers.
    pub(crate) fn tick_item_wave_d(&mut self) {
        self.tick_bloodslingers();
        self.tick_ground_distillers();
        self.tick_charge_timers();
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
            .entities
            .iter()
            .filter(|&other| {
                self.alive(other)
                    && self.team.get(other).copied() != Some(shot.team)
                    && !self.stats.get(other).is_some_and(|s| s.invulnerable)
                    && self
                        .kind
                        .get(other)
                        .copied()
                        .is_some_and(|kind| kind == UnitKind::Hero || kind_def(kind).creep)
                    && self
                        .pos(other)
                        .is_some_and(|pos| pos.within(shot.aim, reach))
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
            self.put_modifier(
                other,
                Modifier::new(
                    ModifierKind::BloodslingerDebuff {
                        slow_min_pct: shot.slow_min_pct,
                        slow_max_pct: shot.slow_max_pct,
                        total_ticks: shot.debuff_ticks.min(u32::from(u16::MAX)) as u16,
                        dps: shot.dps,
                        since,
                        damage_amp_bp: shot.damage_amp_bp,
                    },
                    Some(shot.owner),
                    Some(with),
                    Some(shot.debuff_ticks),
                ),
            );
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
            if !bottle.latched {
                let mut target: Option<(i64, Entity)> = None;
                let reach = rules::units(bottle.latch_range);
                for other in self.entities.iter() {
                    if !self.alive(other)
                        || !self.is_real_hero(other)
                        || self.team.get(other).copied() != Some(bottle.team.enemy())
                        || self
                            .stats
                            .get(other)
                            .is_some_and(|s| s.invulnerable || s.spell_immune)
                    {
                        continue;
                    }
                    let Some(pos) = self.pos(other) else {
                        continue;
                    };
                    if !pos.within(bottle.at, reach) {
                        continue;
                    }
                    let d = pos.distance_squared(bottle.at);
                    if target.is_none_or(|(bd, be)| {
                        d < bd || (d == bd && other.index().0 < be.index().0)
                    }) {
                        target = Some((d, other));
                    }
                }
                if let Some((_, victim)) = target {
                    self.put_modifier(
                        victim,
                        Modifier::new(
                            ModifierKind::SoulDamage {
                                effect: bottle.damage_effect,
                                dps: bottle.damage_per_second,
                                current_hp_pct: 0,
                                restoration_cut_pct: 0,
                                true_sight_and_vision: true,
                                since: self.tick,
                                damage_amp_bp: bottle.damage_amp_bp,
                            },
                            Some(bottle.owner),
                            Some(Inflictor::Item(bottle.item)),
                            Some(bottle.duration_ticks + 1),
                        ),
                    );
                    bottle.latched = true;
                    bottle.ticks_left = bottle.linger_ticks;
                }
            }
            if bottle.ticks_left > 0 {
                remaining.push(bottle);
            }
        }
        self.item_wave_d.ground_distillers = remaining;
    }

    fn tick_charge_timers(&mut self) {
        let heroes: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.alive(e) && self.is_real_hero(e))
            .collect();
        let mut active_pairs: Vec<(Entity, ItemId)> = Vec::new();
        for hero in heroes {
            let Some(bag) = self.inventory.get(hero) else {
                continue;
            };
            let mut locket_slot: Option<(usize, u8, u32)> = None;
            let mut wraps_slot: Option<(usize, u8, u32, u8, u32)> = None;
            for (idx, held) in bag.slots.iter().take(rules::INVENTORY_SLOTS).enumerate() {
                let Some(stack) = held.as_ref() else {
                    continue;
                };
                if stack.mute > 0 {
                    continue;
                }
                let Some(def) = item_def(stack.id) else {
                    continue;
                };
                if let bota_core::UseSpec::HolyLocket(spec) = def.effect
                    && locket_slot.is_none()
                    && stack.charges < def.cast_charges
                {
                    locket_slot = Some((idx, def.cast_charges, spec.recharge_ticks));
                }
                if let Some(cb) = def.charge_barrier
                    && wraps_slot.is_none()
                    && stack.charges < cb.max_charges
                {
                    wraps_slot = Some((
                        idx,
                        cb.max_charges,
                        cb.recharge_ticks,
                        cb.move_speed_pct,
                        cb.duration_ticks,
                    ));
                }
            }
            if let Some((slot, max_charges, period)) = locket_slot {
                active_pairs.push((hero, ItemId::HOLY_LOCKET));
                if self.advance_charge_timer(hero, ItemId::HOLY_LOCKET, period)
                    && let Some(bag) = self.inventory.get_mut(hero)
                    && let Some(stack) = bag.slots[slot].as_mut()
                {
                    stack.charges = stack.charges.saturating_add(1).min(max_charges);
                }
            }
            if let Some((slot, max_charges, period, move_pct, duration_ticks)) = wraps_slot {
                active_pairs.push((hero, ItemId::CONSECRATED_WRAPS));
                if self.advance_charge_timer(hero, ItemId::CONSECRATED_WRAPS, period) {
                    if let Some(bag) = self.inventory.get_mut(hero)
                        && let Some(stack) = bag.slots[slot].as_mut()
                    {
                        stack.charges = stack.charges.saturating_add(1).min(max_charges);
                    }
                    self.put_modifier(
                        hero,
                        Modifier::new(
                            ModifierKind::ConsecratedSpeed { move_pct },
                            Some(hero),
                            Some(Inflictor::Item(ItemId::CONSECRATED_WRAPS)),
                            Some(duration_ticks),
                        ),
                    );
                }
            }
        }
        self.item_wave_d.charge_timers.retain(|t| {
            active_pairs
                .iter()
                .any(|&(u, i)| u == t.unit && i == t.item)
        });
    }

    fn charge_timer_mut(
        &mut self,
        unit: Entity,
        item: ItemId,
        initial_ticks: u32,
    ) -> (&mut ChargeTimer, bool) {
        if let Some(idx) = self
            .item_wave_d
            .charge_timers
            .iter()
            .position(|t| t.unit == unit && t.item == item)
        {
            (&mut self.item_wave_d.charge_timers[idx], false)
        } else {
            self.item_wave_d.charge_timers.push(ChargeTimer {
                unit,
                item,
                ticks_left: initial_ticks,
            });
            let last = self.item_wave_d.charge_timers.len() - 1;
            (&mut self.item_wave_d.charge_timers[last], true)
        }
    }

    fn set_charge_timer(&mut self, unit: Entity, item: ItemId, ticks: u32) {
        let (timer, inserted) = self.charge_timer_mut(unit, item, ticks);
        if !inserted {
            timer.ticks_left = ticks;
        }
    }

    fn advance_charge_timer(&mut self, unit: Entity, item: ItemId, period: u32) -> bool {
        if period == 0 {
            return false;
        }
        let (timer, inserted) = self.charge_timer_mut(unit, item, period.saturating_sub(1));
        if inserted {
            return false;
        }
        if timer.ticks_left <= 1 {
            timer.ticks_left = period;
            return true;
        }
        timer.ticks_left -= 1;
        false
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
