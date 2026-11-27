//! Anti-Mage: Mana Break, Blink, Counterspell, Mana Void, and innate Persecutor.

use bota_core::rules::units;
use bota_core::{
    Control, Dispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, move_towards, point_ahead,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
};

use crate::engine::Entity;
use crate::game::{Hit, RemovalReason, UnitOrder, World};

use super::illusion::{IllusionLifetime, IllusionSpec};
use bota_core::heroes::antimage::data::{
    ANTIMAGE_BLINK_V as BLINK_V, ANTIMAGE_COUNTERSPELL_V as CS_V, ANTIMAGE_MANA_BREAK_V as MB_V,
    ANTIMAGE_MANA_VOID_V as MV_V, ANTIMAGE_PERSECTUR_V as PER_V,
};

pub(crate) const MAX_COUNTERSPELL_ILLUSIONS: usize = 8;

const fn stat_mod(effect: Ef, dispel: Dispel, delta: StatDelta) -> Mk {
    Mk::StatMod {
        effect,
        dispel,
        stackable: false,
        delta,
        flags: ModFlags::NONE,
    }
}

impl World {
    pub(crate) fn has_effect(&self, entity: Entity, effect: Ef) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
    }

    pub(crate) fn cast_antimage_blink(&mut self, caster: Entity, lvl: usize, t: Target) -> bool {
        let Some((from, raw, _)) = self.validate_point_cast(caster, Ab::ANTIMAGE_BLINK, t, None)
        else {
            return false;
        };
        let min_r = units(self.lv_int(caster, &BLINK_V.min_blink_range, lvl));
        let max_r = units(self.reach_of(
            caster,
            self.lv_int(caster, &BLINK_V.ability_cast_range, lvl),
        ));
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle { brads: 0 }, |t| t.facing);
        let aim = clamp_to_map(if from == raw {
            point_ahead(from, facing, min_r)
        } else if !from.within(raw, max_r) {
            move_towards(from, raw, max_r)
        } else if from.within(raw, min_r) {
            point_ahead(from, facing_towards(from, raw), min_r)
        } else {
            raw
        });
        let dest = self.open_ground_back(caster, from, aim).unwrap_or(aim);
        self.disjoint(caster);
        if let Some(tf) = self.transform.get_mut(caster) {
            if dest != from {
                tf.facing = facing_towards(from, dest);
            }
            tf.pos = dest;
        }
        let emp_ticks = self.lv_ticks(caster, &BLINK_V.empowered_mana_break_duration, lvl);
        if emp_ticks > 0 {
            let kind = stat_mod(Ef::EMPOWERED_MANA_BREAK, Dispel::Basic, StatDelta::ZERO);
            self.apply_ability_mod(
                caster,
                kind,
                Some(caster),
                Ab::ANTIMAGE_BLINK,
                Some(emp_ticks),
            );
        }
        true
    }

    pub(crate) fn cast_counterspell(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self.lv_ticks(caster, &CS_V.duration, lvl);
        let kind = stat_mod(Ef::COUNTERSPELL, Dispel::Basic, StatDelta::ZERO);
        self.apply_ability_mod(caster, kind, Some(caster), Ab::COUNTERSPELL, Some(dur));
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn on_counterspell_reflect(&mut self, am: Entity, attacker: Entity) {
        if !self.has_shard(am) || !self.alive(am) || !self.alive(attacker) {
            return;
        }
        let dur = self.lv_ticks(am, &CS_V.duration_illusion, 0);
        if dur == 0 {
            return;
        }
        let cs_inf = Some(Inflictor::Ability(Ab::COUNTERSPELL));
        let active_cs_illusions: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.illusion.get(e).is_some_and(|i| i.owner() == am)
                    && self
                        .modifiers
                        .get(e)
                        .is_some_and(|m| m.0.iter().any(|h| h.inflictor == cs_inf))
            })
            .collect();
        if active_cs_illusions.len() >= MAX_COUNTERSPELL_ILLUSIONS {
            for &old in
                &active_cs_illusions[..=active_cs_illusions.len() - MAX_COUNTERSPELL_ILLUSIONS]
            {
                self.despawn(old);
            }
        }
        let dealt_bp = (100 + self.lv_int(am, &CS_V.outgoing_damage, 0)).max(0) * 100;
        let taken_bp = (100 + self.lv_int(am, &CS_V.incoming_damage, 0)).max(0) * 100;
        let Some(attacker_tf) = self.transform.get(attacker).copied() else {
            return;
        };
        let pos = clamp_to_map(point_ahead(attacker_tf.pos, attacker_tf.facing, units(64)));
        let facing = facing_towards(pos, attacker_tf.pos);
        if let Some(illusion) = self.spawn_illusion(IllusionSpec {
            owner: am,
            template_unit: am,
            pos,
            facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: cs_inf,
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: true,
        }) {
            self.set_order(
                illusion,
                UnitOrder::Attack {
                    target: attacker,
                    last_seen: attacker_tf.pos,
                },
            );
            self.set_target(illusion, attacker);
        }
    }

    pub(crate) fn cast_mana_void(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::MANA_VOID, target, None, false) else {
            return false;
        };
        let on = uc.target;
        let reflecting = self.item_wave_c.reflecting;
        if !self.resolve_unit_spell_target(caster, on, Ab::MANA_VOID, reflecting) {
            return true;
        }
        let stun_ticks = self.lv_ticks(caster, &MV_V.mana_void_ministun, lvl);
        if stun_ticks > 0
            && !self.is_debuff_immune(on)
            && !self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            let stun = Mk::Control {
                control: Control::Stun,
                effect: Ef::STUNNED,
            };
            self.apply_ability_mod(on, stun, Some(caster), Ab::MANA_VOID, Some(stun_ticks));
            self.refresh_stats_of(on);
        }
        let max_mp = self.stats.get(on).map_or(Fixed::ZERO, |s| s.max_mana);
        let cur_mp = self.mana.get(on).map_or(Fixed::ZERO, |m| m.mana);
        let missing = (max_mp - cur_mp).max(Fixed::ZERO);
        let dmg = (missing * self.lv_fixed(caster, &MV_V.mana_void_damage_per_mana, lvl)).to_int();
        if dmg > 0 {
            let radius = self.lv_int(caster, &MV_V.mana_void_aoe_radius, lvl);
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            for enemy in self.enemy_area_targets(caster, uc.to, radius, true) {
                self.push_spell_hit(
                    Some(caster),
                    Ab::MANA_VOID,
                    enemy,
                    dmg,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
        true
    }

    pub(crate) fn on_attack_landed_antimage(&mut self, by: Entity, on: Entity) {
        if self.broken(by)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.is_spell_blocked(on, false)
            || self.is_debuff_immune(on)
            || self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        let max_mana = self.stats.get(on).map_or(Fixed::ZERO, |s| s.max_mana);
        let Some(cur_mana) = self
            .mana
            .get(on)
            .map(|m| m.mana)
            .filter(|_| max_mana > Fixed::ZERO)
        else {
            return;
        };
        let src = self.illusion.get(by).map_or(by, |i| i.owner());
        let mb_lvl = self.carried_level(by, Ab::MANA_BREAK);
        if mb_lvl > 0 {
            let idx = usize::from(mb_lvl - 1);
            let flat = Fixed::from_int(self.lv_int(src, &MB_V.mana_per_hit, idx));
            let mut pct_milli = self.lv(src, &MB_V.mana_per_hit_pct, idx).0;
            if self.has_effect(by, Ef::EMPOWERED_MANA_BREAK) {
                pct_milli += self.lv(src, &MB_V.empowered_max_burn_pct, idx).0;
                self.remove_modifiers_where(by, RemovalReason::Consumed, |h| {
                    h.kind.effect_id() == Ef::EMPOWERED_MANA_BREAK
                });
                let debuff_t = self.lv_ticks(src, &MB_V.empowered_mana_break_debuff_duration, idx);
                if debuff_t > 0 && self.alive(on) {
                    let lock =
                        stat_mod(Ef::EMPOWERED_MANA_BREAK_DEBUFF, Dispel::No, StatDelta::ZERO);
                    self.apply_ability_mod(on, lock, Some(by), Ab::MANA_BREAK, Some(debuff_t));
                    self.refresh_stats_of(on);
                }
            }
            let pct_burn = Fixed {
                raw: (i64::from(max_mana.raw) * i64::from(pct_milli) / 100_000) as i32,
            };
            let mut burn = flat + pct_burn;
            if self.wears_illusion(by) {
                let ill_pct = i64::from(self.lv_int(src, &MB_V.illusion_percentage, idx));
                burn = Fixed {
                    raw: (i64::from(burn.raw) * ill_pct / 100) as i32,
                };
            }
            let actual =
                super::applied::mana_loss_after(burn, self.mana_loss_rate(on)).min(cur_mana);
            if actual > Fixed::ZERO {
                if let Some(m) = self.mana.get_mut(on) {
                    m.mana = (m.mana - actual).max(Fixed::ZERO);
                }
                let dmg_pct = self.lv_int(src, &MB_V.percent_damage_per_burn, idx);
                let dmg = (actual * Fixed::from_int(dmg_pct) / Fixed::from_int(100)).to_int();
                if dmg > 0 && self.alive(on) {
                    let amp = self.outgoing_damage_amp_bp(Some(by), DamageKind::Physical);
                    let inf = Some(Inflictor::Ability(Ab::MANA_BREAK));
                    let mut hit = Hit::spell(Some(by), inf, on, dmg, DamageKind::Physical, amp);
                    hit.spell = false;
                    self.hits.push_back(hit);
                }
            }
        }

        if self.has_ability_or_innate(src, Ab::PERSECUTOR) && self.alive(on) {
            let now_mana = self.mana.get(on).map_or(Fixed::ZERO, |m| m.mana);
            let thresh_pct = i64::from(self.lv_int(src, &PER_V.mana_threshold, 0));
            let thresh_raw = i64::from(max_mana.raw) * thresh_pct / 100;
            if thresh_raw > 0 && i64::from(now_mana.raw) < thresh_raw {
                let min_milli = i64::from(self.lv(src, &PER_V.move_slow_min, 0).0);
                let max_milli = i64::from(self.lv(src, &PER_V.move_slow_max, 0).0);
                let below = thresh_raw - i64::from(now_mana.raw).max(0);
                let slow_pct =
                    ((min_milli + (max_milli - min_milli) * below / thresh_raw) / 1000) as i16;
                let dur = self.lv_ticks(src, &PER_V.slow_duration, 0);
                if slow_pct > 0 && dur > 0 {
                    let delta = StatDelta {
                        move_speed_pct: -slow_pct,
                        ..StatDelta::ZERO
                    };
                    let slow = stat_mod(Ef::PERSECUTOR_SLOW, Dispel::Basic, delta);
                    self.apply_ability_mod(on, slow, Some(by), Ab::PERSECUTOR, Some(dur));
                    self.refresh_stats_of(on);
                }
            }
        }
    }
}
