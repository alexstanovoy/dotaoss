//! Slark's abilities (Dota 7.42): Dark Pact, Pounce, Saltwater Shiv,
//! Depth Shroud (Shard), Essence Shift (Innate), and Shadow Dance (Barracuda + Active).

use bota_core::{AbilityValue, ModifierKind, kind_def, move_towards, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, DepthShroudCloud, Dispel, DispelPower, Landed, SlarkState, World,
};

impl World {
    pub(crate) fn cast_dark_pact(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let total = self.tal_i32(c, rules::DARK_PACT_TOTAL_DAMAGE_VALUE, lvl);
        let rad = self.widened_of(c, rules::DARK_PACT_RADIUS).to_int().max(0) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(c), DamageKind::Magical);
        let kind = SlarkState::dark_pact_mod(total, rad, amp);
        self.put_mod(c, kind, c, AbilityId::DARK_PACT, None);
        true
    }

    pub(crate) fn cast_pounce(&mut self, c: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if !self.alive(c) || self.rooted(c) || self.leashed(c) {
            return None;
        }
        let (at, facing, scepter) = (
            self.pos(c)?,
            self.transform.get(c)?.facing,
            self.has_scepter(c),
        );
        let adjust = if scepter {
            let max_c = self
                .tal_i32(c, rules::POUNCE_SCEPTER_MAX_CHARGES_VALUE, lvl)
                .max(1) as u8;
            let raw = self.tal_ticks(c, rules::POUNCE_SCEPTER_RESTORE_VALUE, lvl);
            let restore = self.cooldown_after_rate(c, raw) as u16;
            CooldownAdjust::Set(self.slark.spend_pounce_charge(c, max_c, restore)?)
        } else {
            CooldownAdjust::None
        };
        let dist = if scepter {
            self.tal_i32(c, rules::POUNCE_SCEPTER_DISTANCE_VALUE, lvl)
        } else {
            rules::POUNCE_DISTANCE
        };
        let to = SlarkState::pounce_dest(at, facing, dist);
        let kind = ModifierKind::Pounce {
            target_x: to.x.raw,
            target_y: to.y.raw,
            level: lvl as u8,
        };
        self.put_mod(c, kind, c, AbilityId::POUNCE, None);
        self.forget_walk(c);
        Some(adjust)
    }

    pub(crate) fn cast_saltwater_shiv(&mut self, c: Entity, lvl: usize, target: Target) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let Some(st) = self.stats.get(c).copied() else {
            return false;
        };
        let reach = st.attack_range
            + rules::units(rules::SALTWATER_SHIV_MELEE_BUFFER + rules::CAST_RANGE_MOTION_BUFFER);
        if lvl >= rules::SALTWATER_SHIV_MS_STEAL.len()
            || !self.alive(c)
            || self.disarmed(c)
            || !self.is_hero(on)
            || !self.foes(c, on)
            || !self.can_see_of(c, on)
            || !self.within_reach(c, on, reach)
        {
            return false;
        }
        self.strike(c, on, &st);
        self.apply_saltwater_shiv(c, on, lvl);
        true
    }

    pub(crate) fn apply_saltwater_shiv(&mut self, c: Entity, v: Entity, lvl: usize) {
        if self.is_spell_blocked(v, false) {
            return;
        }
        let (debuff, buff) = SlarkState::saltwater_shiv_mods(lvl);
        let (ab, dur) = (
            AbilityId::SALTWATER_SHIV,
            Some(rules::SALTWATER_SHIV_DURATION_TICKS),
        );
        self.put_mod(v, debuff, c, ab, dur);
        self.put_mod(c, buff, c, ab, dur);
        self.refresh_stats_of(v);
        self.refresh_stats_of(c);
    }

    pub(crate) fn apply_essence_shift(&mut self, s: Entity, v: Entity, stacks: u8) {
        if stacks == 0
            || !self.alive(s)
            || self.wears_illusion(s)
            || self.broken(s)
            || !self.is_real_hero(v)
            || !self.foes(s, v)
            || self.is_spell_blocked(v, true)
        {
            return;
        }
        let agi = self
            .tal_i32(s, rules::ESSENCE_SHIFT_AGI_GAIN_VALUE, 0)
            .max(1) as u8;
        let base_ms = self
            .talented(s, rules::ESSENCE_SHIFT_DURATION_VALUE, 0)
            .secs()
            .0;
        let lvl = self.level.get(s).map_or(1, |l| l.0);
        let dur = Some(bota_core::essence_shift_duration_ticks(base_ms, lvl));
        let (ab, b, d) = (
            AbilityId::ESSENCE_SHIFT,
            ModifierKind::EssenceShiftBuff { agi },
            ModifierKind::EssenceShiftDebuff,
        );
        for _ in 0..stacks {
            self.put_mod(s, b, s, ab, dur);
            self.put_mod(v, d, s, ab, dur);
        }
        self.refresh_stats_of(s);
        self.refresh_stats_of(v);
    }

    pub(crate) fn on_attack_landed_slark(&mut self, by: Entity, on: Entity) {
        if self.wears_illusion(by) || !self.alive(by) || !self.foes(by, on) {
            return;
        }
        if self.is_slark(by) && self.is_real_hero(on) {
            self.apply_essence_shift(by, on, 1);
        }
        let ab = AbilityId::SALTWATER_SHIV;
        if !self.is_hero(on) || self.silenced(by) || !self.ability_auto_cast(by, ab) {
            return;
        }
        let Some((idx, lvl)) = self.abilities.get(by).and_then(|b| {
            b.slots.iter().enumerate().find_map(|(i, s)| {
                (s.id == ab && s.level > 0 && s.cooldown == 0).then_some((i, s.level))
            })
        }) else {
            return;
        };
        let cost = self.ability_mana_cost(by, ab, lvl);
        if self.mana.get(by).map_or(0, |m| m.mana.to_int()) < cost {
            return;
        }
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(m) = self.mana.get_mut(by) {
            m.mana -= Fixed::from_int(cost);
        }
        if let Some(b) = self.abilities.get_mut(by)
            && let Some(s) = b.slots.get_mut(idx)
        {
            s.cooldown = cd;
        }
        self.apply_saltwater_shiv(by, on, usize::from(lvl - 1));
    }

    pub(crate) fn on_hero_death_slark(&mut self, fallen: Entity, killer: Option<Entity>) {
        if !self.is_real_hero(fallen) {
            return;
        }
        let fpos = self.pos(fallen);
        let slarks = self
            .modifiers
            .get(fallen)
            .map_or_else(Vec::new, SlarkState::essence_sources);
        for s in slarks {
            let rad = self.widened_of(s, rules::ESSENCE_SHIFT_STEAL_RADIUS);
            let near =
                self.alive(s) && fpos.zip(self.pos(s)).is_some_and(|(a, b)| a.within(b, rad));
            if killer != Some(s) && !near {
                continue;
            }
            let count = self
                .modifiers
                .get(s)
                .map_or(0, SlarkState::permanent_essence)
                .saturating_add(1);
            let kind = ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            };
            self.put_mod(s, kind, s, AbilityId::ESSENCE_SHIFT, None);
            self.refresh_stats_of(s);
        }
    }

    pub(crate) fn cast_shadow_dance(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let dur = self.tal_ticks(c, rules::SHADOW_DANCE_DURATION_VALUE, lvl);
        let bonus_as = self
            .tal_i32(c, rules::SHADOW_DANCE_ATTACK_SPEED_VALUE, lvl)
            .max(0) as u16;
        self.put_mod(
            c,
            ModifierKind::ShadowDance { bonus_as },
            c,
            AbilityId::SHADOW_DANCE,
            Some(dur),
        );
        self.refresh_stats_of(c);
        true
    }

    pub(crate) fn cast_depth_shroud(&mut self, c: Entity, target: Target) -> bool {
        let Target::Pos(at) = target else {
            return false;
        };
        let (Some(from), Some(team)) = (self.pos(c), self.team.get(c).copied()) else {
            return false;
        };
        let reach = rules::units(self.reach_of(c, rules::DEPTH_SHROUD_RANGE));
        if !self.alive(c) || !from.within(at, reach) {
            return false;
        }
        let cloud = DepthShroudCloud {
            owner: c,
            team,
            pos: at,
            radius: self.widened_of(c, rules::DEPTH_SHROUD_RADIUS).to_int(),
            ticks_left: rules::DEPTH_SHROUD_DURATION_TICKS,
            bonus_as: self
                .tal_i32(c, rules::SHADOW_DANCE_ATTACK_SPEED_VALUE, 0)
                .max(0) as u16,
        };
        if self.slark.shrouds.len() >= crate::game::MAX_DEPTH_SHROUDS {
            self.slark.shrouds.remove(0);
        }
        self.slark.shrouds.push(cloud);
        self.apply_shroud_aura(cloud);
        true
    }

    pub(crate) fn on_neutral_damage_slark(&mut self, felt: &[Landed]) {
        for blow in felt {
            let neutral =
                blow.source.and_then(|s| self.team.get(s).copied()) == Some(Team::Neutral);
            if blow.amount > 0 && self.is_slark(blow.target) && neutral {
                self.slark.barracuda_mut(blow.target).neutral_disable_ticks =
                    rules::SHADOW_DANCE_NEUTRAL_DISABLE_TICKS;
            }
        }
    }

    /// Extra distance beyond `leash_radius` at which a displaced victim breaks Pounce Leash
    /// (e.g., completing an already-channeling TP, Meat Hook, Force Staff, or Blink).
    const POUNCE_LEASH_BREAK_MARGIN: i32 = 100;

    pub(crate) fn enforce_pounce_leashes(&mut self) {
        enum LeashAction {
            Clamp(Entity, Vec2, Fixed),
            Break(Entity),
        }
        let margin = rules::units(Self::POUNCE_LEASH_BREAK_MARGIN);
        let actions: Vec<LeashAction> = self
            .entities
            .iter()
            .filter_map(|e| {
                let (a, lim) = self
                    .alive(e)
                    .then(|| self.modifiers.get(e).and_then(SlarkState::pounce_leash))
                    .flatten()?;
                let pos = self.pos(e)?;
                if pos.within(a, lim) {
                    return None;
                }
                if !pos.within(a, lim + margin) {
                    Some(LeashAction::Break(e))
                } else {
                    Some(LeashAction::Clamp(e, a, lim))
                }
            })
            .collect();
        for action in actions {
            match action {
                LeashAction::Clamp(e, a, lim) => {
                    if let Some(t) = self.transform.get_mut(e) {
                        t.pos = move_towards(a, t.pos, lim);
                    }
                }
                LeashAction::Break(e) => {
                    self.clear_mod(e, |k| matches!(k, ModifierKind::PounceLeash { .. }));
                    self.refresh_stats_of(e);
                }
            }
        }
    }

    pub(crate) fn tick_slark(&mut self) {
        self.tick_dark_pacts();
        self.tick_pounces();
        let mut i = 0;
        while i < self.slark.pounce_charges.len() {
            let u = self.slark.pounce_charges[i].unit;
            if !self.entities.contains(u) || !self.has_scepter(u) {
                self.slark.pounce_charges.remove(i);
                continue;
            }
            let max_c = self
                .tal_i32(u, rules::POUNCE_SCEPTER_MAX_CHARGES_VALUE, 0)
                .max(1) as u8;
            let raw = self.tal_ticks(u, rules::POUNCE_SCEPTER_RESTORE_VALUE, 0);
            let restore = self.cooldown_after_rate(u, raw) as u16;
            if SlarkState::tick_charge_entry(&mut self.slark.pounce_charges[i], max_c, restore)
                && let Some(b) = self.abilities.get_mut(u)
                && let Some(s) = b.slots.iter_mut().find(|s| s.id == AbilityId::POUNCE)
            {
                s.cooldown = 0;
            }
            i += 1;
        }
        let mut shrouds = std::mem::take(&mut self.slark.shrouds);
        shrouds.retain_mut(|c| {
            if c.ticks_left == 0 {
                return false;
            }
            c.ticks_left -= 1;
            self.apply_shroud_aura(*c);
            c.ticks_left > 0
        });
        self.slark.shrouds = shrouds;
        self.tick_barracudas();
    }

    fn tick_dark_pacts(&mut self) {
        let casters =
            self.entities_by(|e| self.has_mod(e, |k| matches!(k, ModifierKind::DarkPact { .. })));
        for c in casters {
            if !self.alive(c) {
                self.clear_mod(c, |k| matches!(k, ModifierKind::DarkPact { .. }));
                continue;
            }
            let Some((edmg, sdmg, rad, amp)) = self
                .modifiers
                .get_mut(c)
                .and_then(SlarkState::step_dark_pact)
            else {
                continue;
            };
            self.dispel(c, Dispel::Debuffs, DispelPower::Strong);
            if let (Some(at), Some(side)) = (self.pos(c), self.team.get(c).copied()) {
                let ab = AbilityId::DARK_PACT;
                for v in self.area_enemies(at, side, Fixed::from_int(i32::from(rad)), false) {
                    if self.spell_can_hit(ab, v) {
                        self.push_spell_hit(
                            Some(c),
                            ab,
                            v,
                            i32::from(edmg),
                            DamageKind::Magical,
                            amp,
                        );
                    }
                }
            }
            if sdmg > 0 {
                let inf = Some(Inflictor::Ability(AbilityId::DARK_PACT));
                self.push_sparing(Some(c), c, i32::from(sdmg), DamageKind::Magical, inf, false);
            }
        }
    }

    fn tick_pounces(&mut self) {
        let leapers: Vec<_> = self
            .entities
            .iter()
            .filter_map(|e| {
                let p = self.modifiers.get(e).and_then(SlarkState::active_pounce)?;
                Some((e, p.0, p.1))
            })
            .collect();
        let base_latch_r = rules::units(rules::POUNCE_RADIUS);
        for (s, dest, level) in leapers {
            let interrupted = self.held(s)
                || self.held_by_hook(s)
                || self.push.contains(s)
                || self.is_out_of_world(s)
                || self.is_cycloned(s);
            let Some(from) = self.pos(s).filter(|_| self.alive(s) && !interrupted) else {
                self.clear_mod(s, |k| matches!(k, ModifierKind::Pounce { .. }));
                continue;
            };
            let step = bota_core::pounce_step_per_tick(self.has_scepter(s));
            let next = move_towards(from, dest, step);
            if let Some(t) = self.transform.get_mut(s) {
                t.pos = next;
            }
            let victim = self
                .entities
                .iter()
                .filter(|&e| self.is_hero(e) && self.foes(s, e) && !self.is_spell_blocked(e, false))
                .filter_map(|e| {
                    let bound = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                    self.pos(e)
                        .filter(|p| p.within(next, base_latch_r + bound))
                        .map(|p| (e, p))
                })
                .min_by_key(|&(e, p)| SlarkState::pounce_key(p, next, self.wears_illusion(e)))
                .map(|(e, _)| e);
            if victim.is_some() || next == dest {
                self.clear_mod(s, |k| matches!(k, ModifierKind::Pounce { .. }));
                self.fell_trees_along(next, next, rules::POUNCE_TREE_RADIUS, s);
            }
            if let Some(v) = victim {
                let idx = usize::from(level).min(rules::POUNCE_ESSENCE_STACKS.len() - 1);
                self.apply_essence_shift(s, v, rules::POUNCE_ESSENCE_STACKS[idx] as u8);
                let ticks = self.tal_ticks(s, rules::POUNCE_LEASH_DURATION_VALUE, idx);
                let leash = SlarkState::pounce_leash_mod(self.pos(v).unwrap_or(next));
                self.put_mod(v, leash, s, AbilityId::POUNCE, Some(ticks));
            }
        }
    }

    fn apply_shroud_aura(&mut self, cloud: DepthShroudCloud) {
        let reach = rules::units(cloud.radius);
        let kind = ModifierKind::ShadowDance {
            bonus_as: cloud.bonus_as,
        };
        for ally in self.entities_by(|e| {
            self.alive(e)
                && self.team.get(e) == Some(&cloud.team)
                && self.kind.get(e).is_some_and(|&k| !kind_def(k).structure)
                && self.pos(e).is_some_and(|p| p.within(cloud.pos, reach))
        }) {
            let skip = self
                .modifiers
                .get(ally)
                .is_some_and(SlarkState::has_longer_shadow_dance);
            if !skip {
                self.put_mod(ally, kind, cloud.owner, AbilityId::DEPTH_SHROUD, Some(2));
                self.refresh_stats_of(ally);
            }
        }
    }

    fn tick_barracudas(&mut self) {
        let delay = rules::SHADOW_DANCE_ACTIVATION_DELAY_TICKS;
        for s in self.entities_by(|e| {
            self.is_slark(e)
                && !self.wears_illusion(e)
                && self.carried_level(e, AbilityId::SHADOW_DANCE) > 0
        }) {
            let Some(&team) = self.team.get(s) else {
                continue;
            };
            let idx = usize::from(self.carried_level(s, AbilityId::SHADOW_DANCE) - 1);
            let active = self.has_mod(s, |k| matches!(k, ModifierKind::ShadowDance { .. }));
            let ok = self.alive(s) && !self.broken(s);
            if self
                .slark
                .step_barracuda(s, ok, active, !self.can_see(team.enemy(), s), delay)
            {
                let regen = self.tal_i32(s, rules::SHADOW_DANCE_REGEN_VALUE, idx);
                let kind = SlarkState::barracuda_mod(idx, regen);
                self.put_mod(s, kind, s, AbilityId::SHADOW_DANCE, None);
            } else {
                self.clear_mod(s, |k| k.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN);
            }
        }
        self.slark
            .barracudas
            .retain(|b| self.entities.contains(b.unit));
    }

    fn entities_by(&self, pred: impl Fn(Entity) -> bool) -> Vec<Entity> {
        self.entities.iter().filter(|&e| pred(e)).collect()
    }
    fn put_mod(&mut self, on: Entity, k: ModifierKind, src: Entity, ab: AbilityId, d: Option<u32>) {
        self.apply_ability_mod(on, k, Some(src), ab, d);
    }
    fn tal_i32(&self, u: Entity, v: &AbilityValue, lvl: usize) -> i32 {
        self.talented(u, v, lvl).int()
    }
    fn tal_ticks(&self, u: Entity, v: &AbilityValue, lvl: usize) -> u32 {
        self.talented(u, v, lvl).secs().ticks()
    }
    fn clear_mod(&mut self, e: Entity, pred: impl Fn(ModifierKind) -> bool) {
        if let Some(m) = self.modifiers.get_mut(e) {
            m.0.retain(|h| !pred(h.kind));
        }
    }
    fn has_mod(&self, e: Entity, pred: impl Fn(ModifierKind) -> bool) -> bool {
        self.modifiers
            .get(e)
            .is_some_and(|m| m.active().any(|h| pred(h.kind)))
    }
    fn is_slark(&self, e: Entity) -> bool {
        self.abilities.get(e).is_some_and(|b| {
            b.slots
                .iter()
                .any(|s| s.id == AbilityId::DARK_PACT || s.id == AbilityId::SHADOW_DANCE)
        })
    }
}
