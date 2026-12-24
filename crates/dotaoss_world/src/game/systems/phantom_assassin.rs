//! Phantom Assassin: Stifling Dagger, Phantom Strike, Immaterial, Coup de Grace, Blur, and Fan of Knives.

use dotaoss_core::rules::units;
use dotaoss_core::{
    ModFlags as Fl, ModifierKind as Mk, Odds, StatDelta as Sd, facing_towards, move_towards,
    percent_to_bp,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, RelocationCause, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::specialist::AttackPrd;
use crate::game::{CooldownAdjust, Hit, RemovalReason as Rm, TrackingProjectile, UnitOrder, World};

use super::strike::InstantAttackSpec;
use dotaoss_core::heroes::phantom_assassin::PHANTOM_STRIKE_GAP;
use dotaoss_core::heroes::phantom_assassin::data::{
    PHANTOM_ASSASSIN_BLUR_V as BLUR_V, PHANTOM_ASSASSIN_COUP_DE_GRACE_V as COUP_V,
    PHANTOM_ASSASSIN_FAN_OF_KNIVES_V as FAN_V, PHANTOM_ASSASSIN_PHANTOM_STRIKE_V as STRIKE_V,
    PHANTOM_ASSASSIN_STIFLING_DAGGER_V as DAGGER_V,
};

const MAX_FAN_OF_KNIVES_RINGS: usize = 16;
const MAX_FAN_OF_KNIVES_HITS: usize = 64;

/// Active expanding Fan of Knives ring emitted from Phantom Assassin's cast position.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FanOfKnivesRing {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub max_radius: Fixed,
    pub speed_per_tick: Fixed,
    pub pct_health_damage: i32,
    pub max_damage: i32,
    pub duration: u32,
    pub hit: Vec<Entity>,
}

/// Match-scoped Phantom Assassin runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x5D)]
pub struct PhantomAssassinState {
    pub rings: Vec<FanOfKnivesRing>,
}

impl PhantomAssassinState {
    pub fn is_idle(&self) -> bool {
        self.rings.is_empty()
    }
}

impl World {
    fn spawn_dagger(&mut self, c: Entity, on: Entity, spd: i32, blockable: bool) {
        self.spawn_spell_projectile(
            c,
            on,
            Ab::STIFLING_DAGGER,
            spd,
            true,
            0,
            DamageKind::Physical,
            0,
            None,
            0,
            0,
            false,
            blockable,
        );
    }

    pub(crate) fn cast_stifling_dagger(&mut self, c: Entity, lvl: usize, t: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(c, Ab::STIFLING_DAGGER, t, None, false) else {
            return false;
        };
        let spd = self.lv_int(c, &DAGGER_V.dagger_speed, lvl);
        self.spawn_dagger(c, uc.target, spd, true);
        let extra = self.lv_int(c, &DAGGER_V.extra_daggers, lvl);
        if extra > 0 {
            let base_r = self.ability_cast_range(c, Ab::STIFLING_DAGGER, (lvl + 1) as u8, false);
            let r = self.reach_of(c, base_r);
            let mut others: Vec<(bool, i64, Entity)> = self
                .enemy_area_targets(c, uc.from, crate::game::Radius::aoe(r), true)
                .into_iter()
                .filter(|&e| e != uc.target && self.can_see_of(c, e))
                .filter_map(|e| {
                    let d2 = self.pos(e)?.distance_squared(uc.from);
                    Some((self.kind.get(e) != Some(&UnitKind::Hero), d2, e))
                })
                .collect();
            others.sort();
            for (_, _, o) in others.into_iter().take(extra as usize) {
                self.spawn_dagger(c, o, spd, false);
            }
        }
        true
    }

    pub(crate) fn stifling_dagger_impact(&mut self, proj: TrackingProjectile) {
        let (owner, on) = (proj.owner, proj.target);
        if !self.alive(on)
            || self.is_out_of_world(on)
            || self.stats.get(on).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        if let Some(side) = self.team.get(owner).copied() {
            self.add_ground_fow_viewer(side, proj.last_pos, 400, 100);
        }
        let lvl = usize::from(self.carried_level(owner, Ab::STIFLING_DAGGER).max(1) - 1);
        if !self.is_spell_blocked(on, false) {
            let slow = self.lv_int(owner, &DAGGER_V.move_slow, lvl) as i16;
            let dur = self.lv_ticks(owner, &DAGGER_V.duration, lvl);
            if dur > 0 {
                let d = Sd {
                    move_speed_bp: percent_to_bp(slow),
                    ..Sd::ZERO
                };
                let kind = Mk::stat_mod(Ef::STIFLING_DAGGER_SLOW, d, Fl::NONE);
                self.apply_ability_stat_mod(on, kind, Some(owner), Ab::STIFLING_DAGGER, Some(dur));
            }
        }
        let factor = (100 + self.lv_int(owner, &DAGGER_V.attack_factor, lvl)).max(0);
        let base_dmg = self.lv_int(owner, &DAGGER_V.base_damage, lvl);
        let scaled = self.stats.get(owner).map_or(0, |s| s.damage) * factor / 100;
        self.perform_instant_attack(InstantAttackSpec {
            is_dagger: true,
            true_strike: true,
            can_miss: false,
            damage_override: Some(scaled),
            bonus_flat_damage: base_dmg,
            reveal_attacker: false,
            ..InstantAttackSpec::with_procs(owner, on)
        });
    }

    pub(crate) fn cast_phantom_strike(
        &mut self,
        c: Entity,
        lvl: usize,
        t: Target,
    ) -> Option<CooldownAdjust> {
        if !self.wtf
            && !self.item_wave_c.reflecting
            && self.remaining_charges(c, Ab::PHANTOM_STRIKE) == Some(0)
        {
            return None;
        }
        let range = self.ability_cast_range(c, Ab::PHANTOM_STRIKE, (lvl + 1) as u8, false);
        let (on, ally) =
            self.resolve_ability_unit_target(c, Ab::PHANTOM_STRIKE, t, Some(range), true)?;
        if on == c {
            return None;
        }
        let adjust = self.consume_ability_charge(c, Ab::PHANTOM_STRIKE)?;
        let (from, tpos) = (self.pos(c)?, self.pos(on)?);
        // She comes out body to body with her target.
        let collision = |unit| {
            self.hull
                .get(unit)
                .map_or(Fixed::ZERO, |hull| hull.collision)
        };
        let gap = collision(c) + collision(on) + units(PHANTOM_STRIKE_GAP);
        let offset = move_towards(tpos, from, gap);
        let dest = if self.clearance.walkable(offset) {
            offset
        } else {
            tpos
        };
        self.place_unit(c, dest, RelocationCause::Blink);
        if let Some(tf) = self.transform.get_mut(c)
            && dest != tpos
        {
            tf.facing = facing_towards(dest, tpos);
        }
        if !ally {
            let dur = self.lv_ticks(c, &STRIKE_V.duration, lvl);
            let d = Sd {
                attack_speed: self.lv_int(c, &STRIKE_V.bonus_attack_speed, lvl) as i16,
                ..Sd::ZERO
            };
            let kind = Mk::stat_mod(Ef::PHANTOM_STRIKE, d, Fl::NONE);
            self.apply_ability_stat_mod(c, kind, Some(c), Ab::PHANTOM_STRIKE, Some(dur));
            self.set_order(
                c,
                UnitOrder::Attack {
                    target: on,
                    last_seen: tpos,
                },
            );
            self.set_target(c, on);
        } else {
            self.target.remove(c);
        }
        Some(adjust)
    }

    pub(crate) fn cast_blur(&mut self, c: Entity, _lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        self.disjoint(c);
        let dur = self.lv_ticks(c, &BLUR_V.duration, 0);
        let d = Sd {
            move_speed_bp: self.lv(c, &BLUR_V.active_movespeed_bonus, 0).hundredths(),
            ..Sd::ZERO
        };
        let active = Mk::stat_mod(Ef::BLUR_ACTIVE, d, Fl::NONE);
        let blurred = Mk::stat_mod(
            Ef::BLURRED,
            Sd::ZERO,
            Fl::INVISIBLE.and(Fl::TRUE_SIGHT_IMMUNE),
        );
        self.apply_ability_mod(c, active, Some(c), Ab::BLUR, Some(dur));
        self.apply_ability_stat_mod(c, blurred, Some(c), Ab::BLUR, None);
        true
    }

    /// Ends Blur with an attack on `target`, unless that is one whose nearness makes Blur vanish
    /// anyway: it then goes on through its vanish buffer (Dota 7.42a, build 7029).
    pub(crate) fn break_blur_on_attack(&mut self, unit: Entity, target: Entity) {
        let hero = self.is_hero_or_creep_hero(target);
        if (hero && !self.is_non_illusion_hero(target)) || self.structure(target) {
            self.break_blur(unit);
        }
    }

    fn break_blur(&mut self, unit: Entity) {
        let n = self.remove_modifiers_where(unit, Rm::Consumed, |h| {
            matches!(h.kind.effect_id(), Ef::BLUR_ACTIVE | Ef::BLURRED)
        });
        if n > 0 {
            self.ensure_stats(unit);
        }
    }

    pub(crate) fn cast_fan_of_knives(&mut self, c: Entity, _lvl: usize) -> bool {
        if !self.alive(c) || !self.has_scepter(c) {
            return false;
        }
        let (Some(center), Some(&team)) = (self.pos(c), self.team.get(c)) else {
            return false;
        };
        let radius = self.lv_int(c, &FAN_V.radius, 0).max(1);
        let max_radius = self.ability_reach(c, Ab::FAN_OF_KNIVES, radius);
        let speed = self.lv_int(c, &FAN_V.projectile_speed, 0).max(1);
        let speed_per_tick = Fixed {
            raw: (units(speed).raw
                / i32::try_from(dotaoss_core::rules::TICKS_PER_SECOND).unwrap_or(30))
            .max(1),
        };
        let pct_health_damage = self.lv_int(c, &FAN_V.pct_health_damage_initial, 0);
        let max_damage = self.lv_int(c, &FAN_V.max_damage_initial, 0);
        let duration = self.lv_ticks(c, &FAN_V.duration, 0);
        if self.phantom_assassin.rings.len() >= MAX_FAN_OF_KNIVES_RINGS {
            self.phantom_assassin.rings.remove(0);
        }
        self.phantom_assassin.rings.push(FanOfKnivesRing {
            owner: c,
            team,
            center,
            radius: Fixed::ZERO,
            max_radius,
            speed_per_tick,
            pct_health_damage,
            max_damage,
            duration,
            hit: Vec::new(),
        });
        true
    }

    fn tick_fan_of_knives(&mut self) {
        if self.phantom_assassin.rings.is_empty() {
            return;
        }
        let rings = std::mem::take(&mut self.phantom_assassin.rings);
        let mut active = Vec::with_capacity(rings.len());
        for mut ring in rings {
            ring.radius = (ring.radius + ring.speed_per_tick).min(ring.max_radius);
            let victims = self.area_targets(crate::game::AreaQuery::enemies(
                ring.team,
                ring.center,
                ring.radius,
                crate::game::Pierce::Bkb,
            ));
            for enemy in victims {
                if ring.hit.contains(&enemy) || ring.hit.len() >= MAX_FAN_OF_KNIVES_HITS {
                    continue;
                }
                ring.hit.push(enemy);
                let max_hp = self
                    .stats
                    .get(enemy)
                    .map_or(0, |s| s.max_hp.to_int().max(0));
                let mut dmg = (i64::from(max_hp) * i64::from(ring.pct_health_damage) / 100) as i32;
                if ring.max_damage > 0 {
                    dmg = dmg.min(ring.max_damage);
                }
                if dmg > 0 {
                    let inf = Some(Inflictor::Ability(Ab::FAN_OF_KNIVES));
                    let mut hit =
                        Hit::spell_damage(Some(ring.owner), inf, enemy, dmg, DamageKind::Physical);
                    hit.pierces_immunity = true;
                    self.hits.push_back(hit);
                }
                if ring.duration > 0 {
                    // 7.42a: Fan of Knives deals only initial burst + Break (no DoT or heal reduction).
                    let debuff = Mk::stat_mod(Ef::FAN_OF_KNIVES, Sd::ZERO, Fl::BROKEN);
                    self.apply_ability_stat_mod(
                        enemy,
                        debuff,
                        Some(ring.owner),
                        Ab::FAN_OF_KNIVES,
                        Some(ring.duration),
                    );
                }
            }
            if ring.radius < ring.max_radius {
                active.push(ring);
            }
        }
        self.phantom_assassin.rings = active;
    }

    #[inline(never)]
    pub(crate) fn teardown_phantom_assassin(&mut self, entity: Entity, full: bool) {
        if full {
            self.phantom_assassin
                .rings
                .retain(|ring| ring.owner != entity);
        }
    }

    /// What an attack let go does to the Mark of Death: one whose critical strike it gave (`used`)
    /// takes it, one that had none may win one, and one beaten by a stronger strike stays. A swing
    /// broken off gets as far as none of it (Dota 7.42a, build 7029).
    pub(crate) fn settle_mark_of_death(
        &mut self,
        atk: Entity,
        on: Entity,
        dagger: bool,
        used: bool,
    ) {
        if used {
            self.remove_modifiers_where(atk, Rm::Consumed, |h| {
                h.kind.effect_id() == Ef::MARK_OF_DEATH
            });
            return;
        }
        let lvl = self.carried_level(atk, Ab::COUP_DE_GRACE);
        if lvl == 0
            || !self.passive_active(atk, Ab::COUP_DE_GRACE)
            || self.has_effect(atk, Ef::MARK_OF_DEATH)
            || !self.foes(atk, on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let src = self.illusion.get(atk).map_or(atk, |i| i.owner());
        let chance = if dagger {
            &COUP_V.dagger_crit_chance
        } else {
            &COUP_V.crit_chance
        };
        let chance_pct = self.lv_int(src, chance, idx).clamp(0, 100) as u8;
        if self.roll_attack_prd(atk, on, AttackPrd::Crit(3, 3), Odds::percent(chance_pct)) {
            let dur = self.lv_ticks(src, &COUP_V.duration, idx);
            if dur > 0 {
                let mark = Mk::stat_mod(Ef::MARK_OF_DEATH, Sd::ZERO, Fl::NONE);
                self.apply_ability_mod(atk, mark, Some(atk), Ab::COUP_DE_GRACE, Some(dur));
            }
        }
    }

    #[inline(never)]
    pub(crate) fn on_hero_death_phantom_assassin(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let Some(pa) = killer.filter(|&k| self.alive(k) && self.foes(k, fallen)) else {
            return;
        };
        if self.carried_level(pa, Ab::BLUR) == 0 {
            return;
        }
        if !self.has_shard(pa) {
            return;
        }
        let refund = self.lv_int(pa, &BLUR_V.cooldown_refund_pct, 0);
        if refund <= 0 {
            return;
        }
        let slots: Vec<(Ab, u8)> = self
            .abilities
            .get(pa)
            .map(|b| b.slots.iter().map(|s| (s.id, s.level)).collect())
            .unwrap_or_default();
        for (id, level) in slots {
            if level > 0 {
                let cut =
                    (u64::from(self.ability_cooldown(pa, id, level)) * refund as u64 / 100) as u32;
                if let Some(b) = self.abilities.get_mut(pa)
                    && let Some(s) = b.slots.iter_mut().find(|s| s.id == id)
                {
                    s.cooldown = s.cooldown.saturating_sub(cut);
                }
            }
        }
        let period = self.ability_recharge_period(pa, Ab::PHANTOM_STRIKE);
        let cut = (u64::from(period) * refund as u64 / 100) as u32;
        self.advance_ability_recharge(pa, Ab::PHANTOM_STRIKE, cut);
    }

    fn enemy_breaks_blur(&self, side: Team, at: Vec2, range: Fixed) -> bool {
        self.entities.iter().any(|e| {
            let Some(&t) = self.team.get(e) else {
                return false;
            };
            if t == side || t == Team::Neutral || !self.alive(e) {
                return false;
            }
            let brk = self.is_non_illusion_hero(e)
                || matches!(
                    self.kind.get(e),
                    Some(UnitKind::Tower | UnitKind::Ancient | UnitKind::Fountain)
                );
            brk && self.pos(e).is_some_and(|p| p.within(at, range))
        })
    }

    #[inline(never)]
    pub(crate) fn tick_phantom_assassin(&mut self) {
        self.tick_fan_of_knives();
        for hero in self.kit_carrying_heroes() {
            if !self.alive(hero) {
                continue;
            }
            let (has_act, has_blr) = (
                self.has_effect(hero, Ef::BLUR_ACTIVE),
                self.has_effect(hero, Ef::BLURRED),
            );
            if !has_act {
                if has_blr {
                    self.remove_stat_modifiers_where(hero, Rm::Expired, |h| {
                        h.kind.effect_id() == Ef::BLURRED
                    });
                }
                continue;
            }
            if !has_blr {
                self.remove_stat_modifiers_where(hero, Rm::Expired, |h| {
                    h.kind.effect_id() == Ef::BLUR_ACTIVE
                });
                continue;
            }
            let Some(at) = self.pos(hero) else { continue };
            let radius = units(self.lv_int(hero, &BLUR_V.radius, 0));
            let fade = self.lv_ticks(hero, &BLUR_V.fade_duration, 0);
            let Some(&side) = self.team.get(hero) else {
                continue;
            };
            let near = self.enemy_breaks_blur(side, at, radius);
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut(hero)
                && let Some(b) = mods.iter_mut().find(|h| h.kind.effect_id() == Ef::BLURRED)
            {
                if near && b.ticks_left.is_none() {
                    b.ticks_left = crate::game::OptTicks::some(fade);
                    b.ticks_total = crate::game::OptTicks::some(fade);
                    b.set_kind(Mk::state(Ef::BLURRED, Fl::UNTARGETABLE).kind);
                    changed = true;
                } else if !near && b.ticks_left.is_some() {
                    b.ticks_left = crate::game::OptTicks::NONE;
                    b.ticks_total = crate::game::OptTicks::NONE;
                    b.set_kind(
                        Mk::state(Ef::BLURRED, Fl::INVISIBLE.and(Fl::TRUE_SIGHT_IMMUNE)).kind,
                    );
                    changed = true;
                }
            }
            if changed {
                self.ensure_stats(hero);
            }
        }
    }
}
