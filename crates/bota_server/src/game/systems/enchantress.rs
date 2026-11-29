//! Enchantress (`npc_dota_hero_enchantress`):
//! - Q — Impetus (`enchantress_impetus`)
//! - W — Enchant (`enchantress_enchant`)
//! - E — Nature's Attendants (`enchantress_natures_attendants`)
//! - D (Shard) — Sproink (`enchantress_bunny_hop`)
//! - F (Scepter) — Little Friends (`enchantress_little_friends`)
//! - R — Untouchable (`enchantress_untouchable`)
//! - Innate — Rabble-Rouser (`enchantress_rabblerouser`)

use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, beats, clamp_to_map, isqrt64,
    kind_def, point_ahead, rules as r,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use crate::engine::{Specimen, StateHash};
use crate::game::{
    ActionPhase, ActionState, Dispel, DispelPower, Entity, HitEffect, Purpose, RemovalReason,
    TimedSummon, UnitOrder, World,
};
use bota_core::heroes::enchantress::data::{
    ENCHANTRESS_BUNNY_HOP_V, ENCHANTRESS_ENCHANT_V, ENCHANTRESS_IMPETUS_V,
    ENCHANTRESS_LITTLE_FRIENDS_V, ENCHANTRESS_NATURES_ATTENDANTS_V, ENCHANTRESS_RABBLEROUSER_V,
    ENCHANTRESS_UNTOUCHABLE_V,
};

/// Bounded caps for Enchantress runtime state.
pub const MAX_ENCHANTED_CREEPS: usize = 32;
pub const MAX_ATTENDANTS_CLOUDS: usize = 16;
pub const MAX_LITTLE_FRIENDS: usize = 64;

/// One creep currently dominated by Enchant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EnchantedCreep {
    pub owner: Entity,
    pub creep: Entity,
    pub bonus_hp: i32,
}

/// Active Nature's Attendants wisp cloud orbiting its caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AttendantsCloud {
    pub owner: Entity,
    pub level: u8,
    pub next_tick: u32,
}

/// Active Little Friends forced-attack creep order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LittleFriendOrder {
    pub owner: Entity,
    pub creep: Entity,
    pub target: Entity,
    pub until_tick: u32,
    pub last_seen: Option<Vec2>,
}

/// Match-scoped Enchantress runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x2a)]
pub struct EnchantressState {
    pub enchanted: Vec<EnchantedCreep>,
    pub attendants: Vec<AttendantsCloud>,
    pub little_friends: Vec<LittleFriendOrder>,
}

impl EnchantressState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            enchanted,
            attendants,
            little_friends,
        } = self;
        enchanted.is_empty() && attendants.is_empty() && little_friends.is_empty()
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

pub(crate) struct RabbleRouser {
    hero: Entity,
    slot: bota_proto::SlotId,
    team: Team,
    amp_bp: i32,
}

pub(crate) fn rabblerouser_damage_amp(
    holders: &[RabbleRouser],
    attacker: Entity,
    target: Entity,
    kind: &crate::game::Table<UnitKind>,
    team: &crate::game::Table<Team>,
    owner: &crate::game::Table<bota_proto::SlotId>,
) -> i32 {
    if holders.is_empty() || kind.get(target) != Some(&UnitKind::Hero) {
        return 0;
    }
    let (Some(&attacker_kind), Some(&attacker_team), Some(&target_team)) =
        (kind.get(attacker), team.get(attacker), team.get(target))
    else {
        return 0;
    };
    if attacker_team == target_team
        || matches!(attacker_kind, UnitKind::Roshan | UnitKind::Tormentor)
    {
        return 0;
    }
    let wild = attacker_kind == UnitKind::CreepNeutral && attacker_team == Team::Neutral;
    if attacker_kind == UnitKind::CreepNeutral && !wild {
        return 0;
    }
    let controller = owner.get(attacker).copied();
    holders
        .iter()
        .filter_map(|holder| {
            let eligible = wild || (holder.hero != attacker && controller == Some(holder.slot));
            (eligible && holder.team != target_team).then_some(holder.amp_bp)
        })
        .max()
        .unwrap_or(0)
}

impl World {
    fn valid_impetus_target(&self, caster: Entity, on: Entity) -> bool {
        let enemy = self
            .team
            .get(caster)
            .is_some_and(|t| self.team.get(on) != Some(t));
        enemy
            && self
                .kind
                .get(on)
                .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    pub(super) fn start_impetus_attack(
        &mut self,
        caster: Entity,
        slot: bota_proto::AbilitySlot,
        target: Target,
    ) -> bool {
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        let Some(stats) = self.stats.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster)
            || self.disarmed(caster)
            || !self.valid_impetus_target(caster, on)
            || !self.may_swing(caster, on, &stats)
        {
            return false;
        }
        let Some(action) = self.action.get_mut(caster) else {
            return false;
        };
        if action.attack_cooldown != 0
            || matches!(
                action.state,
                ActionState::CastAbility { .. } | ActionState::UseItem { .. }
            )
        {
            return false;
        }
        action.state = ActionState::Attack {
            target: on,
            phase: ActionPhase::Before { progress: 0 },
        };
        action.orb = Some(slot);
        action.attack_cooldown = beats(stats.attack_time);
        self.begin_attack_hooks(caster, on);
        true
    }

    /// Consumes autocast Impetus mana and cooldown on a normal attack if enabled and ready.
    pub(crate) fn maybe_consume_impetus(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = Ab::IMPETUS;
        let lvl = self.carried_level(by, ab);
        if lvl == 0
            || self.wears_illusion(by)
            || self.silenced(by)
            || !self.ability_auto_cast(by, ab)
            || !self.valid_impetus_target(by, on)
        {
            return HitEffect::None;
        }
        let cd_ready = self
            .abilities
            .get(by)
            .and_then(|b| b.slots.iter().find(|s| s.id == ab))
            .is_some_and(|s| s.cooldown == 0);
        if !cd_ready || !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
        }
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ab)
        {
            slot.cooldown = cd;
        }
        HitEffect::Impetus {
            level: lvl - 1,
            from: self.pos(by).unwrap_or(Vec2::ZERO),
        }
    }

    /// Applies Impetus distance-scaled Pure damage on landed attacks (never on misses).
    pub(crate) fn on_attack_landed_enchantress(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::Impetus { level, from } = fx else {
            return;
        };
        if !self.alive(on) {
            return;
        }
        let d = &ENCHANTRESS_IMPETUS_V;
        let idx = usize::from(level).min(3);
        let cap = self.lv_int(by, &d.distance_cap, idx).max(1);
        let dist = dist_units(self.pos(by).unwrap_or(from), self.pos(on).unwrap_or(from)).min(cap);
        let pct_milli = self.lv(by, &d.distance_damage_pct, idx).0;
        let mut dmg = ((i64::from(dist) * i64::from(pct_milli)) / 100_000) as i32;
        if self.wears_illusion(on) {
            let mult = self.lv_int(by, &d.illusion_damage_multiplier, idx).max(1);
            dmg = dmg.saturating_mul(mult);
        }
        if dmg > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Pure);
            self.push_spell_hit(Some(by), Ab::IMPETUS, on, dmg, Dk::Pure, amp);
        }
    }

    /// W — Enchant: Basic Dispel + slow on enemy hero/creep-hero, or dominate enemy/neutral creep
    /// (and refresh an already-enchanted allied creep).
    pub(crate) fn cast_enchant(&mut self, c: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(c, Ab::ENCHANT, (lvl + 1) as u8, false);
        if let Target::Unit(id) = target
            && let Some(on) = self.of_wire(id).filter(|&u| self.alive(u))
            && let Some(&side) = self.team.get(c)
            && self.team.get(on) == Some(&side)
        {
            if !self.alive(c)
                || !self.enchant_target_eligible(c, on, lvl)
                || (!self.unrestricted_cast_target()
                    && (!self.can_see_of(c, on)
                        || !self.within_reach(
                            c,
                            on,
                            r::units(self.reach_of(c, range) + r::CAST_RANGE_MOTION_BUFFER),
                        )))
            {
                return false;
            }
            self.dominate_enchant_creep(c, on, side, lvl);
            return true;
        }
        let Some(uc) = self.validate_unit_cast(c, Ab::ENCHANT, target, Some(range), true) else {
            return false;
        };
        if !self.enchant_target_eligible(c, uc.target, lvl) {
            return false;
        }
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(c, uc.target, Ab::ENCHANT, true)
        {
            return true;
        }
        if (self.kind.get(uc.target) != Some(&UnitKind::Hero) && !self.is_creep_hero(uc.target))
            || self.wears_illusion(uc.target)
        {
            self.dominate_enchant_creep(c, uc.target, uc.side, lvl);
        } else {
            self.slow_enchanted_hero(c, uc.target, lvl);
        }
        true
    }

    pub(super) fn enchant_target_eligible(&self, caster: Entity, on: Entity, level: usize) -> bool {
        if self.team.get(on) == self.team.get(caster) {
            return self
                .enchantress
                .enchanted
                .iter()
                .any(|e| e.owner == caster && e.creep == on);
        }
        let Some(&kind) = self.kind.get(on) else {
            return false;
        };
        if (kind == UnitKind::Hero || self.is_creep_hero(on)) && !self.wears_illusion(on) {
            return !self.stats.get(on).is_some_and(|s| s.invulnerable);
        }
        if matches!(
            kind,
            UnitKind::CreepSiege | UnitKind::Roshan | UnitKind::Tormentor
        ) || (!self.wears_illusion(on)
            && (!kind_def(kind).creep || self.is_crystal_clone_entity(on)))
        {
            return false;
        }
        if self.blocks_instant_effect(on, false) {
            return false;
        }
        if !self.wears_illusion(on)
            && self
                .neutral
                .get(on)
                .is_some_and(|kind| kind.neutral().def.ancient)
        {
            return false;
        }
        let creep_level = self.neutral.get(on).map_or_else(
            || self.level.get(on).map_or(1, |l| l.0),
            |kind| kind.neutral().creep_level,
        );
        self.wears_illusion(on)
            || i32::from(creep_level)
                <= self.lv_int(caster, &ENCHANTRESS_ENCHANT_V.level_req, level)
    }

    fn slow_enchanted_hero(&mut self, caster: Entity, on: Entity, level: usize) {
        if !self.blocks_instant_effect(on, false) {
            self.dispel(on, Dispel::Buffs, DispelPower::Basic);
        }
        let data = &ENCHANTRESS_ENCHANT_V;
        let slow = self.lv_int(caster, &data.slow_movement_speed, level).abs();
        let duration = self.lv_ticks(caster, &data.slow_duration, level);
        let debuff = Mk::StatMod {
            effect: Ef::ENCHANT_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(slow as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_stat_mod(on, debuff, Some(caster), Ab::ENCHANT, Some(duration));
    }

    fn evict_excess_enchanted_creeps(&mut self, c: Entity, creep: Entity, max_creeps: usize) {
        for _ in 0..self.enchantress.enchanted.len() {
            if self
                .enchantress
                .enchanted
                .iter()
                .filter(|e| e.owner == c && e.creep != creep)
                .count()
                < max_creeps
            {
                break;
            }
            let Some(pos) = self
                .enchantress
                .enchanted
                .iter()
                .position(|e| e.owner == c && e.creep != creep)
            else {
                break;
            };
            let old = self.enchantress.enchanted.remove(pos);
            if self.alive(old.creep) {
                self.kill_by_hp_removal(c, old.creep);
            }
        }
        if self.enchantress.enchanted.len() >= MAX_ENCHANTED_CREEPS {
            let old = self.enchantress.enchanted.remove(0);
            if self.alive(old.creep) {
                self.kill_by_hp_removal(old.owner, old.creep);
            }
        }
    }

    fn dominate_enchant_creep(&mut self, c: Entity, creep: Entity, side: Team, lvl: usize) {
        let d = &ENCHANTRESS_ENCHANT_V;
        let max_creeps = self.lv_int(c, &d.max_creeps, lvl).max(1) as usize;
        let dom_dur = self.lv_ticks(c, &d.dominate_duration, lvl);
        let bonus_hp =
            self.lv_int(c, &d.enchant_health, lvl) + self.lv_int(c, &d.bonus_health, lvl);
        let bonus_dmg =
            self.lv_int(c, &d.enchant_damage, lvl) + self.lv_int(c, &d.bonus_damage, lvl);
        let bonus_armor = self.lv_int(c, &d.bonus_armor, lvl);
        let bonus_as = self.lv_int(c, &d.bonus_attackspeed, lvl);
        self.evict_excess_enchanted_creeps(c, creep, max_creeps);

        let hp_before = self.health.get(creep).map_or(Fixed::ZERO, |h| h.hp);
        let already_mine = self
            .enchantress
            .enchanted
            .iter()
            .any(|e| e.owner == c && e.creep == creep);
        let previous_bonus = self
            .enchantress
            .enchanted
            .iter()
            .find(|e| e.creep == creep)
            .map_or(0, |e| e.bonus_hp);
        self.transfer_enchanted_unit(c, creep, side);
        if !already_mine {
            self.award_enchant_xp(c, creep, lvl);
        }
        self.stat_bonus
            .get_or_insert_with(creep, Default::default)
            .max_hp += bonus_hp - previous_bonus;

        self.enchantress.enchanted.retain(|e| e.creep != creep);
        self.enchantress.enchanted.push(EnchantedCreep {
            owner: c,
            creep,
            bonus_hp,
        });
        let buff = Mk::StatMod {
            effect: Ef::ENCHANT_DOMINATE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                damage: bonus_dmg.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                armor_tenths: (bonus_armor * 10).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                attack_speed: bonus_as.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(creep, buff, Some(c), Ab::ENCHANT, Some(dom_dur));
        self.apply_ability_stat_mod(creep, Mk::TimedLife, Some(c), Ab::ENCHANT, Some(dom_dur));
        if let (Some(h), Some(s)) = (self.health.get_mut(creep), self.stats.get(creep)) {
            h.hp = (hp_before + Fixed::from_int(bonus_hp - previous_bonus))
                .clamp(Fixed::from_int(1), s.max_hp);
        }
        self.refresh_sight();
    }

    fn transfer_enchanted_unit(&mut self, caster: Entity, creep: Entity, side: Team) {
        if self.team.get(creep) != Some(&side) {
            self.clear_caster_tornados(creep);
        }
        self.depart_camp_on_capture(caster, creep);
        self.remove_persuaded_record(creep);
        self.visibility.remove(creep);
        self.set_team(creep, side);
        if let Some(slot) = self.owner.get(caster).copied() {
            self.owner.insert(creep, slot);
        } else {
            self.owner.remove(creep);
        }
        self.lane_ai.remove(creep);
        self.march.remove(creep);
        self.lane.remove(creep);
        self.clear_little_friend(creep);
        self.cancel_action(creep);
        if let Some(action) = self.action.get_mut(creep) {
            action.state = ActionState::Ready;
            action.orb = None;
        }
        self.target.remove(creep);
        self.orders.remove(creep);
        self.waiting.remove(creep);
        self.queue.remove(creep);
        self.handling.remove(creep);
        self.neutral_cast_wait.remove(creep);
        self.set_order(creep, UnitOrder::Stand);
        self.forget_walk(creep);
        self.call_off_aims(creep, |team| team == side);
        self.remove_modifiers_where(creep, RemovalReason::Replaced, |m| {
            matches!(m.kind, Mk::Dominated { .. })
                || m.inflictor == Some(bota_proto::Inflictor::Ability(Ab::ZEALOT))
        });
        if let Some(book) = self.abilities.get_mut(creep) {
            book.slots.retain(|s| s.id != Ab::ANOINT);
        }
        self.timed_summons.0.retain(|s| s.entity != creep);
        self.reserve_timed_summon_slot(caster, side, Ab::ENCHANT, 0);
        self.timed_summons.0.push(TimedSummon {
            entity: creep,
            owner: caster,
            ability: Ab::ENCHANT,
            fixed_hits: None,
            explosion_radius: None,
        });
    }

    fn award_enchant_xp(&mut self, caster: Entity, creep: Entity, level: usize) {
        if self.wears_illusion(creep) {
            return;
        }
        let Some(seat) = self.seat_of(caster) else {
            return;
        };
        let bounty = self.bounty.get(creep).map_or(0, |b| b.xp);
        let pct = self.lv_int(caster, &ENCHANTRESS_ENCHANT_V.xp_gain_pct, level);
        let mut events = Vec::new();
        self.grant_xp(seat, bounty * pct / 100, &mut events);
        self.events.extend(events);
    }

    /// E — Nature's Attendants: spawns healing wisps orbiting the caster.
    pub(crate) fn cast_natures_attendants(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let d = &ENCHANTRESS_NATURES_ATTENDANTS_V;
        let dur = self.lv_ticks(c, &d.heal_duration, lvl);
        let interval = self.lv_ticks(c, &d.heal_interval, lvl).max(1);
        let ms = self.lv_int(c, &d.movespeed, lvl);
        let buff = Mk::StatMod {
            effect: Ef::NATURES_ATTENDANTS,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed: ms as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        // Dota 7.42a: the buff lasts `heal_duration + heal_interval` so the final scheduled pulse
        // fires before the modifier expires.
        self.apply_ability_stat_mod(
            c,
            buff,
            Some(c),
            Ab::NATURES_ATTENDANTS,
            Some(dur.saturating_add(interval)),
        );

        self.enchantress.attendants.retain(|a| a.owner != c);
        if self.enchantress.attendants.len() >= MAX_ATTENDANTS_CLOUDS {
            self.enchantress.attendants.remove(0);
        }
        self.enchantress.attendants.push(AttendantsCloud {
            owner: c,
            level: lvl as u8,
            next_tick: self.tick + interval,
        });
        true
    }

    /// D (Shard) — Sproink: leaps backwards, disjoints projectiles, and fires free Impetus spears.
    pub(crate) fn cast_bunny_hop(&mut self, c: Entity) -> bool {
        if !self.alive(c) || !self.has_shard(c) || self.rooted(c) || self.leashed(c) {
            return false;
        }
        let (Some(start), Some(facing), Some(stats)) = (
            self.pos(c),
            self.transform.get(c).map(|t| t.facing),
            self.stats.get(c).copied(),
        ) else {
            return false;
        };
        let d = &ENCHANTRESS_BUNNY_HOP_V;
        let hop_dist = self.lv_int(c, &d.hop_distance, 0);
        let hop_ticks = self.lv_ticks(c, &d.hop_duration, 0).max(1);
        let attack_targets = self.lv_int(c, &d.attack_targets, 0).max(0) as usize;
        let bonus_range = self.lv_int(c, &d.bonus_attack_range, 0);

        let ahead = point_ahead(start, facing, Fixed::from_int(hop_dist));
        let back = clamp_to_map(Vec2 {
            x: start.x + (start.x - ahead.x),
            y: start.y + (start.y - ahead.y),
        });
        if !self.start_sproink_motion(c, start, back, hop_ticks) {
            return false;
        }
        self.disjoint(c);
        if attack_targets > 0 {
            self.fire_bunny_hop_impetus(
                c,
                start,
                stats.attack_range + r::units(bonus_range),
                attack_targets,
            );
        }
        true
    }

    fn start_sproink_motion(
        &mut self,
        caster: Entity,
        from: Vec2,
        to: Vec2,
        duration: u32,
    ) -> bool {
        use crate::game::{Push, PushPhase};

        let Some(team) = self.team.get(caster).copied() else {
            return false;
        };
        self.start_forced_motion(
            caster,
            Push {
                source: caster,
                inflictor: Inflictor::Ability(Ab::BUNNY_HOP),
                team,
                aim: to,
                speed: Fixed::ZERO,
                clear: from,
                effect: Some(Ef::BUNNY_HOP),
                kind: crate::game::PushKind::Carry,
                phase: PushPhase::Arc {
                    from,
                    started: self.tick,
                    duration,
                    height: 0,
                    tree_radius: 0,
                    landing: None,
                },
            },
        )
    }

    fn fire_bunny_hop_impetus(
        &mut self,
        c: Entity,
        start: Vec2,
        max_reach: Fixed,
        attack_targets: usize,
    ) {
        let mut candidates: Vec<(i64, Entity)> = self
            .entities
            .iter()
            .filter_map(|u| {
                if !self.alive(u)
                    || !self.valid_impetus_target(c, u)
                    || !self.can_see_of(c, u)
                    || self.attack_immune(u)
                    || !self.open_to_attack_from(c, u)
                    || !self.within_reach(c, u, max_reach)
                {
                    return None;
                }
                let dist_sq = self.pos(u)?.distance_squared(start);
                Some((dist_sq, u))
            })
            .collect();
        candidates.sort_by_key(|&(dist_sq, _)| std::cmp::Reverse(dist_sq));
        let effect =
            self.carried_level(c, Ab::IMPETUS)
                .checked_sub(1)
                .map_or(HitEffect::None, |level| HitEffect::Impetus {
                    level,
                    from: start,
                });
        for (_, enemy) in candidates.into_iter().take(attack_targets) {
            self.launch_orb_attack(c, enemy, effect);
        }
    }

    /// F (Scepter) — Little Friends: roots enemy unit and forces all nearby creeps to attack it.
    pub(crate) fn cast_little_friends(&mut self, c: Entity, target: Target) -> bool {
        if !self.item_wave_c.reflecting && !self.has_scepter(c) {
            return false;
        }
        let Some(uc) = self.validate_unit_cast(c, Ab::LITTLE_FRIENDS, target, None, false) else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(c, uc.target, Ab::LITTLE_FRIENDS, true)
        {
            return true;
        }
        let d = &ENCHANTRESS_LITTLE_FRIENDS_V;
        let radius = self.widened_of(c, self.lv_int(c, &d.radius, 0));
        let creeps: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                u != uc.target
                    && self.alive(u)
                    && self.kind.get(u).is_some_and(|&k| {
                        kind_def(k).creep && !matches!(k, UnitKind::Roshan | UnitKind::Tormentor)
                    })
                    && self.pos(u).is_some_and(|p| p.within(uc.to, radius))
            })
            .collect();

        let root_base = self.lv(c, &d.root_base_duration, 0).0;
        let root_per = self.lv(c, &d.root_per_target, 0).0;
        let max_root = self.lv(c, &d.max_root, 0).0;
        let root_ticks =
            bota_core::ticks_of_ms((root_base + root_per * creeps.len() as i32).min(max_root))
                .max(1);
        let root = Mk::StatMod {
            effect: Ef::LITTLE_FRIENDS_ROOT,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::ROOTED,
        };
        self.apply_ability_stat_mod(
            uc.target,
            root,
            Some(c),
            Ab::LITTLE_FRIENDS,
            Some(root_ticks),
        );
        self.frenzy_little_friends_creeps(c, uc.target, creeps);
        true
    }

    fn frenzy_little_friends_creeps(&mut self, c: Entity, target: Entity, creeps: Vec<Entity>) {
        let d = &ENCHANTRESS_LITTLE_FRIENDS_V;
        let dur = self.lv_ticks(c, &d.duration, 0);
        let frenzy = Mk::StatMod {
            effect: Ef::LITTLE_FRIENDS,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: self.lv_int(c, &d.bonus_attack_speed, 0) as i16,
                move_speed: self.lv_int(c, &d.bonus_move_speed, 0) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let until_tick = self.tick + dur;
        for creep in creeps {
            self.clear_little_friend(creep);
            if self.enchantress.little_friends.len() == MAX_LITTLE_FRIENDS {
                let evicted = self.enchantress.little_friends.remove(0);
                self.end_little_friend(evicted);
            }
            self.apply_ability_stat_mod(creep, frenzy, Some(c), Ab::LITTLE_FRIENDS, Some(dur));
            let last_seen = self
                .can_see_of(creep, target)
                .then(|| self.pos(target))
                .flatten();
            self.enchantress.little_friends.push(LittleFriendOrder {
                owner: c,
                creep,
                target,
                until_tick,
                last_seen,
            });
        }
    }

    pub(super) fn little_friend(&self, unit: Entity) -> Option<LittleFriendOrder> {
        self.enchantress
            .little_friends
            .iter()
            .find(|o| o.creep == unit)
            .copied()
    }

    fn clear_little_friend(&mut self, unit: Entity) {
        if let Some(at) = self
            .enchantress
            .little_friends
            .iter()
            .position(|o| o.creep == unit)
        {
            let order = self.enchantress.little_friends.remove(at);
            self.end_little_friend(order);
        }
    }

    fn end_little_friend(&mut self, order: LittleFriendOrder) {
        if self.target_of(order.creep) == Some(order.target) {
            self.target.remove(order.creep);
        }
        if let Some(action) = self.action.get_mut(order.creep)
            && matches!(action.state, ActionState::Attack {
                target, phase: ActionPhase::Before { .. },
            } if target == order.target)
        {
            action.state = ActionState::Ready;
            action.orb = None;
            action.attack_cooldown = 0;
        }
        self.remove_stat_modifiers_where(order.creep, RemovalReason::Teardown, |m| {
            m.source == Some(order.owner) && m.kind.effect_id() == Ef::LITTLE_FRIENDS
        });
        self.forget_walk(order.creep);
    }

    /// R — Untouchable: BKB-piercing attack speed slow applied when an attacker starts swinging.
    pub(crate) fn on_attack_start_enchantress(&mut self, attacker: Entity, target: Entity) {
        if attacker == target
            || !self.alive(attacker)
            || !self.alive(target)
            || self.wears_illusion(target)
            || self.broken(target)
        {
            return;
        }
        let lvl = self.carried_level(target, Ab::UNTOUCHABLE);
        if lvl == 0 {
            return;
        }
        let d = &ENCHANTRESS_UNTOUCHABLE_V;
        let idx = usize::from(lvl - 1).min(2);
        let slow = self.lv_int(target, &d.slow_attack_speed, idx).abs();
        let dur = self.lv_ticks(target, &d.slow_duration, idx);
        let debuff = Mk::StatMod {
            effect: Ef::UNTOUCHABLE_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                attack_speed: -(slow as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_stat_mod(attacker, debuff, Some(target), Ab::UNTOUCHABLE, Some(dur));
    }

    /// Bonus attack range for Enchantress and her enchanted creeps against an Enchant-slowed hero.
    pub(crate) fn enchant_bonus_attack_range(&self, attacker: Entity, target: Entity) -> Fixed {
        let Some(mods) = self.modifiers.get(target) else {
            return Fixed::ZERO;
        };
        let immune = self.is_debuff_immune(target);
        mods.active()
            .filter_map(|held| {
                if held.kind.effect_id() != Ef::ENCHANT_SLOW
                    || crate::game::modifier_suppressed_by_immunity(held, immune)
                {
                    return None;
                }
                let source = held.source?;
                let eligible = attacker == source
                    || self
                        .enchantress
                        .enchanted
                        .iter()
                        .any(|e| e.owner == source && e.creep == attacker);
                let lvl = self.carried_level(source, Ab::ENCHANT);
                (eligible && lvl > 0).then(|| {
                    r::units(self.lv_int(
                        source,
                        &ENCHANTRESS_ENCHANT_V.attack_range_bonus,
                        usize::from(lvl - 1),
                    ))
                })
            })
            .max()
            .unwrap_or(Fixed::ZERO)
    }

    pub(crate) fn rabblerousers(&self) -> Vec<RabbleRouser> {
        self.seats
            .iter()
            .filter_map(|seat| {
                let hero = seat.unit?;
                if !self.alive(hero)
                    || self.broken(hero)
                    || !self.has_ability_or_innate(hero, Ab::RABBLEROUSER)
                {
                    return None;
                }
                Some(RabbleRouser {
                    hero,
                    slot: seat.slot,
                    team: seat.team,
                    amp_bp: self
                        .lv_int(hero, &ENCHANTRESS_RABBLEROUSER_V.damage_amp, 0)
                        .max(0)
                        * 100,
                })
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn rabblerouser_amp_bp(&self, attacker: Entity, target: Entity) -> i32 {
        rabblerouser_damage_amp(
            &self.rabblerousers(),
            attacker,
            target,
            &self.kind,
            &self.team,
            &self.owner,
        )
    }

    /// Advances Enchantress's active state each tick.
    pub(crate) fn tick_enchantress(&mut self) {
        if self.enchantress.is_idle() {
            return;
        }
        let mut enchanted = std::mem::take(&mut self.enchantress.enchanted);
        enchanted.retain(|e| {
            let alive = self.alive(e.creep) && self.entities.contains(e.owner);
            if !alive {
                self.clear_caster_tornados(e.creep);
            }
            alive
        });
        self.enchantress.enchanted = enchanted;
        self.tick_natures_attendants();
        self.tick_little_friends();
    }

    fn tick_natures_attendants(&mut self) {
        let mut clouds = std::mem::take(&mut self.enchantress.attendants);
        let mut kept_clouds = Vec::with_capacity(clouds.len());
        for mut cloud in clouds.drain(..) {
            let active = self.alive(cloud.owner)
                && self.modifiers.get(cloud.owner).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == Ef::NATURES_ATTENDANTS)
                });
            if !active {
                continue;
            }
            if self.tick >= cloud.next_tick {
                self.pulse_natures_attendants(&mut cloud);
            }
            kept_clouds.push(cloud);
        }
        self.enchantress.attendants = kept_clouds;
    }

    fn pulse_natures_attendants(&mut self, cloud: &mut AttendantsCloud) {
        let d = &ENCHANTRESS_NATURES_ATTENDANTS_V;
        let idx = usize::from(cloud.level).min(3);
        let interval = self.lv_ticks(cloud.owner, &d.heal_interval, idx).max(1);
        let heal_ps = self.lv_int(cloud.owner, &d.heal, idx);
        let radius = self.lv_int(cloud.owner, &d.radius, idx);
        let wisps = self.lv_int(cloud.owner, &d.wisp_count, idx).max(0) as usize;
        cloud.next_tick = self.tick + interval;

        let Some(center) = self.pos(cloud.owner) else {
            return;
        };
        let mut damaged: Vec<Entity> = self
            .allies_in_radius(cloud.owner, center, radius, true)
            .into_iter()
            .filter(|&u| {
                self.health
                    .get(u)
                    .zip(self.stats.get(u))
                    .is_some_and(|(h, s)| h.hp > Fixed::ZERO && h.hp < s.max_hp)
            })
            .collect();
        let per_wisp = Fixed::from_ratio(heal_ps * interval as i32, r::TICKS_PER_SECOND as i32);
        for _ in 0..wisps {
            damaged.retain(|&u| {
                self.health
                    .get(u)
                    .zip(self.stats.get(u))
                    .is_some_and(|(h, s)| h.hp > Fixed::ZERO && h.hp < s.max_hp)
            });
            if damaged.is_empty() {
                break;
            }
            let pick = self
                .rng
                .global(Purpose::HitOrder)
                .below(damaged.len() as u32) as usize;
            let unit = damaged[pick];
            let healed = super::restoration::heal(
                unit,
                per_wisp,
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (cloud.owner, Inflictor::Ability(Ab::NATURES_ATTENDANTS)),
                    unit,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    fn tick_little_friends(&mut self) {
        let mut orders = std::mem::take(&mut self.enchantress.little_friends);
        orders.retain_mut(|order| {
            if self.tick >= order.until_tick
                || !self.alive(order.creep)
                || !self.alive(order.target)
            {
                self.end_little_friend(*order);
                return false;
            }
            if self.can_see_of(order.creep, order.target) {
                order.last_seen = self.pos(order.target);
            }
            true
        });
        self.enchantress.little_friends = orders;
    }

    pub(crate) fn teardown_enchantress(&mut self, entity: Entity, full: bool) {
        self.enchantress.attendants.retain(|a| a.owner != entity);
        let mut orders = std::mem::take(&mut self.enchantress.little_friends);
        orders.retain(|order| {
            let keep = order.owner != entity && order.creep != entity && order.target != entity;
            if !keep {
                self.end_little_friend(*order);
            }
            keep
        });
        self.enchantress.little_friends = orders;
        let mut creeps = std::mem::take(&mut self.enchantress.enchanted);
        let mut removed = Vec::new();
        creeps.retain(|e| {
            if full && e.owner == entity && e.creep != entity {
                removed.push(e.creep);
            }
            e.creep != entity && !(full && e.owner == entity)
        });
        self.enchantress.enchanted = creeps;
        for creep in removed {
            self.despawn(creep);
        }
    }
}
