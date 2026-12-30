use dotaoss_core::heroes::antimage::data::{
    ANTIMAGE_BLINK_V as BLINK_V, ANTIMAGE_COUNTERSPELL_V as CS_V, ANTIMAGE_MANA_VOID_V as MV_V,
    ANTIMAGE_PERSECTUR_V as PER_V,
};
use dotaoss_core::rules::units;
use dotaoss_core::{
    Control, ItemPotency, Laying, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, move_towards, point_ahead,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, Fixed, Inflictor, UnitKind,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::antimage::MAX_COUNTERSPELL_ILLUSIONS;
use dotaoss_sim::game::systems::illusion::{IllusionLifetime, IllusionSpec};
use dotaoss_sim::game::{CastCx, CastResult, Hit, UnitOrder, WENT_OFF, World};

#[dotaoss_derive::kit(AntimageKit)]
impl World {
    pub fn cast_antimage_blink(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (from, raw, _) = self.point_aimed(cast)?;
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
        self.blink_on_line(caster, from, aim)?;
        let emp_ticks = self.lv_ticks(caster, &BLINK_V.empowered_mana_break_duration, lvl);
        if emp_ticks > 0 {
            let kind = Mk::stat_mod(Ef::EMPOWERED_MANA_BREAK, StatDelta::ZERO, ModFlags::NONE);
            self.lay_mod(caster, kind, caster, Ab::ANTIMAGE_BLINK, emp_ticks);
        }
        WENT_OFF
    }

    pub fn cast_counterspell(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let dur = self.lv_ticks(caster, &CS_V.duration, lvl);
        let kind = Mk::stat_mod(Ef::COUNTERSPELL, StatDelta::ZERO, ModFlags::NONE);
        self.lay_stat_mod(caster, kind, caster, Ab::COUNTERSPELL, dur);
        WENT_OFF
    }

    pub fn on_counterspell_reflect(&mut self, am: Entity, attacker: Entity) {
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
                        .is_some_and(|m| m.iter().any(|h| h.inflictor == cs_inf))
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

    pub fn cast_mana_void(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let on = uc.target;
        let stun_ticks = self.lv_ticks(caster, &MV_V.mana_void_ministun, lvl);
        let radius = self.lv_int(caster, &MV_V.mana_void_aoe_radius, lvl);
        let max_mp = self.stats.get(on).map_or(Fixed::ZERO, |s| s.max_mana);
        let cur_mp = self.mana.get(on).map_or(Fixed::ZERO, |m| m.mana);
        let missing = (max_mp - cur_mp).max(Fixed::ZERO);
        let dmg = missing * self.lv_fixed(caster, &MV_V.mana_void_damage_per_mana, lvl);
        let source = Some(caster);
        let enemies =
            self.enemy_area_targets(caster, uc.to, dotaoss_sim::game::Radius::aoe(radius), true);
        for enemy in enemies {
            if stun_ticks > 0 {
                let stun = Mk::Control {
                    control: Control::Stun,
                    effect: Ef::STUNNED,
                };
                self.lay_stat_mod(enemy, stun, caster, Ab::MANA_VOID, stun_ticks);
            }
            if dmg > Fixed::ZERO {
                self.hits.push_back(Hit::spell_damage(
                    source,
                    dotaoss_core::Credit::Ability(Ab::MANA_VOID),
                    enemy,
                    dmg,
                    DamageKind::Magical,
                ));
            }
        }
        WENT_OFF
    }

    pub fn on_attack_landed_antimage(&mut self, by: Entity, on: Entity) {
        if self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.is_spell_blocked(on, false)
        {
            return;
        }
        let max_mana = self.stats.get(on).map_or(Fixed::ZERO, |s| s.max_mana);
        if max_mana <= Fixed::ZERO || self.mana.get(on).is_none() {
            return;
        }
        let src = self.illusion.get(by).map_or(by, |i| i.owner());

        // A debuff-immune target wears the slow dormant.
        if self.has_ability_or_innate(src, Ab::PERSECUTOR)
            && self.passive_active(by, Ab::PERSECUTOR)
            && self.alive(on)
        {
            let now_mana = self.mana.get(on).map_or(Fixed::ZERO, |m| m.mana);
            let slow = {
                let values = self.caster_values(src);
                let laying = Laying::new(0, &values).with_wearer_mana(now_mana, max_mana);
                Self::effect_stat(Ef::PERSECUTOR_SLOW, &laying)
            };
            let dur = self.lv_ticks(src, &PER_V.slow_duration, 0);
            if slow.delta.move_speed_bp < 0 && dur > 0 {
                let slow = Mk::stat_mod(Ef::PERSECUTOR_SLOW, slow.delta, ModFlags::NONE);
                self.lay_stat_mod(on, slow, by, Ab::PERSECUTOR, dur);
            }
        }
    }
}
