//! Elder Titan (`npc_dota_hero_elder_titan`) abilities:
//! Echo Stomp, Astral Spirit / Move Spirit / Return Spirit,
//! Natural Order, Earth Splitter, and Momentum (innate).

use dotaoss_core::heroes::elder_titan::{ELDER_TITAN_ECHO_STOMP_SPIRIT_V, NATURAL_ORDER_LINGER};
use dotaoss_core::{
    Laying, Lv, ModFlags, ModifierKind, StatDelta, clamp_to_map, move_towards, percent_to_bp, rules,
};
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Period, RelocationCause, Target,
    Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of_ms};
use super::ground_wave::{offset_by_milli, unit_dir_milli};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{EchoStompSleep, Landed, Modifier, RemovalReason, UnitOrder, World};
use dotaoss_core::heroes::elder_titan::data::{
    ELDER_TITAN_ANCESTRAL_SPIRIT_V, ELDER_TITAN_EARTH_SPLITTER_V, ELDER_TITAN_ECHO_STOMP_V,
    ELDER_TITAN_NATURAL_ORDER_V,
};

const MAX_ET_RECORDS: usize = 32;
const MAX_SPIRIT_TOUCHED: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralSpirit {
    pub caster: Entity,
    pub unit: Entity,
    pub level: u8,
    pub ticks_left: u16,
    pub returning: bool,
    pub stomping: bool,
    pub return_step: Fixed,
    pub return_ticks: u16,
    pub radius: i32,
    pub pass_damage: i32,
    pub creeps_hit: u16,
    pub heroes_hit: u16,
    pub touched: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EarthSplitterCrack {
    pub caster: Entity,
    pub side: Team,
    pub vision_step: Vec2,
    pub start: Vec2,
    pub end: Vec2,
    pub elapsed: u16,
    pub ticks_left: u16,
    pub vision_steps: u16,
    pub vision_total_steps: u16,
    pub vision_interval: Period,
    pub vision_ticks: u32,
    pub vision_radius: i32,
    pub width: i32,
    pub damage_pct: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
}

/// Match-scoped Elder Titan runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x59)]
pub struct ElderTitanState {
    pub spirits: Vec<AstralSpirit>,
    pub splitters: Vec<EarthSplitterCrack>,
}

impl ElderTitanState {
    pub fn is_idle(&self) -> bool {
        let Self { spirits, splitters } = self;
        spirits.is_empty() && splitters.is_empty()
    }
}
/// Projects onto a finite segment in fixed-point coordinates.
fn closest_point_on_segment(p: Vec2, start: Vec2, end: Vec2) -> Vec2 {
    let dx = i128::from(end.x.raw) - i128::from(start.x.raw);
    let dy = i128::from(end.y.raw) - i128::from(start.y.raw);
    let squared = dx * dx + dy * dy;
    if squared == 0 {
        return start;
    }
    let x = i128::from(p.x.raw) - i128::from(start.x.raw);
    let y = i128::from(p.y.raw) - i128::from(start.y.raw);
    let along = (x * dx + y * dy).clamp(0, squared);
    Vec2 {
        x: Fixed {
            raw: (i128::from(start.x.raw) + dx * along / squared) as i32,
        },
        y: Fixed {
            raw: (i128::from(start.y.raw) + dy * along / squared) as i32,
        },
    }
}

/// What an Echo Stomp reads: the hero's own and the Astral Spirit's carry the same numbers
/// under different rows.
struct EchoStompNumbers {
    radius: &'static Lv,
    stomp_damage: &'static Lv,
    sleep_duration: &'static Lv,
    wake_damage_limit: &'static Lv,
}

impl EchoStompNumbers {
    const fn physical() -> Self {
        Self {
            radius: &ELDER_TITAN_ECHO_STOMP_V.radius,
            stomp_damage: &ELDER_TITAN_ECHO_STOMP_V.stomp_damage,
            sleep_duration: &ELDER_TITAN_ECHO_STOMP_V.sleep_duration,
            wake_damage_limit: &ELDER_TITAN_ECHO_STOMP_V.wake_damage_limit,
        }
    }

    const fn spirit() -> Self {
        Self {
            radius: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.radius,
            stomp_damage: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.stomp_damage,
            sleep_duration: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.sleep_duration,
            wake_damage_limit: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.wake_damage_limit,
        }
    }
}

impl World {
    /// Whether `unit` currently has an active Astral Spirit out on the map.
    pub fn has_active_astral_spirit(&self, unit: Entity) -> bool {
        self.elder_titan.spirits.iter().any(|s| s.caster == unit)
    }

    pub fn astral_spirit_pos(&self, caster: Entity) -> Option<Vec2> {
        self.astral_spirit_unit(caster)
            .and_then(|unit| self.pos(unit))
    }

    pub(crate) fn astral_spirit_unit(&self, caster: Entity) -> Option<Entity> {
        self.elder_titan
            .spirits
            .iter()
            .find(|spirit| spirit.caster == caster)
            .map(|spirit| spirit.unit)
    }

    pub(crate) fn astral_spirit_can_command(&self, caster: Entity) -> bool {
        self.elder_titan
            .spirits
            .iter()
            .any(|spirit| spirit.caster == caster && !spirit.returning)
    }

    #[inline(never)]
    pub(crate) fn cleanup_elder_titan_entity(&mut self, entity: Entity, full: bool) {
        self.on_unit_death_elder_titan(entity);
        if full {
            self.elder_titan
                .splitters
                .retain(|crack| crack.caster != entity);
        }
    }

    #[inline(never)]
    pub(crate) fn on_unit_death_elder_titan(&mut self, entity: Entity) {
        if let Some(index) = self
            .elder_titan
            .spirits
            .iter()
            .position(|spirit| spirit.caster == entity || spirit.unit == entity)
        {
            let spirit = self.elder_titan.spirits.remove(index);
            if spirit.unit != entity && self.entities.contains(spirit.unit) {
                self.despawn(spirit.unit);
            }
        }
    }

    pub(crate) fn cast_echo_stomp(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if let Some(spirit) = self.set_spirit_stomping(caster, true) {
            self.forget_walk(spirit);
            self.set_order(spirit, UnitOrder::Idle);
        }
        true
    }

    fn set_spirit_stomping(&mut self, caster: Entity, stomping: bool) -> Option<Entity> {
        let spirit = self
            .elder_titan
            .spirits
            .iter_mut()
            .find(|spirit| spirit.caster == caster && !spirit.returning)?;
        let was_stomping = spirit.stomping;
        spirit.stomping = stomping;
        (stomping || was_stomping).then_some(spirit.unit)
    }

    pub(crate) fn echo_stomp_cancel(&mut self, caster: Entity, _target: Target) {
        self.set_spirit_stomping(caster, false);
    }

    pub(crate) fn echo_stomp_complete(&mut self, caster: Entity, _target: Target) {
        let level = usize::from(
            self.carried_level(caster, AbilityId::ECHO_STOMP)
                .saturating_sub(1),
        )
        .min(3);
        let spirit_pos = self
            .set_spirit_stomping(caster, false)
            .and_then(|unit| self.pos(unit));
        let Some(origin) = self.pos(caster) else {
            return;
        };
        self.echo_stomp_at(
            caster,
            origin,
            level,
            &EchoStompNumbers::physical(),
            DamageKind::Physical,
        );
        if let Some(at) = spirit_pos {
            self.echo_stomp_at(
                caster,
                at,
                level,
                &EchoStompNumbers::spirit(),
                DamageKind::Magical,
            );
            self.echo_stomp_swap(caster, at, level);
        } else {
            self.echo_stomp_at(
                caster,
                origin,
                level,
                &EchoStompNumbers::spirit(),
                DamageKind::Magical,
            );
        }
    }

    fn echo_stomp_swap(&mut self, caster: Entity, at: Vec2, level: usize) {
        let allowed = self.lv_int(caster, &ELDER_TITAN_ECHO_STOMP_V.can_swap_places, level) > 0;
        let autocast = self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|ability| ability.id == AbilityId::ECHO_STOMP && ability.auto_cast)
        });
        if allowed && autocast {
            self.relocate_unit(
                caster,
                at,
                crate::game::RelocateSpec {
                    blocked_by_root_or_leash: true,
                    ..Default::default()
                },
            );
        }
    }

    fn echo_stomp_at(
        &mut self,
        caster: Entity,
        origin: Vec2,
        level: usize,
        numbers: &EchoStompNumbers,
        damage_kind: DamageKind,
    ) {
        let radius = self.lv_int(caster, numbers.radius, level);
        let damage = self.lv_int(caster, numbers.stomp_damage, level);
        let duration = self.lv_ticks(caster, numbers.sleep_duration, level);
        let initial_stun = self.lv_ticks(
            caster,
            &ELDER_TITAN_ECHO_STOMP_V.initial_stun_duration,
            level,
        );
        let wake_damage = self.lv_int(caster, numbers.wake_damage_limit, level).max(1);
        let kind = ModifierKind::Marker {
            effect: EffectId::ECHO_STOMP_SLEEP,
        };
        for enemy in self.enemy_area_targets(caster, origin, crate::game::Radius::aoe(radius), true)
        {
            self.push_spell_hit(
                Some(caster),
                AbilityId::ECHO_STOMP,
                enemy,
                damage,
                damage_kind,
            );
            self.put_stat_modifier(
                enemy,
                Modifier::new(
                    kind,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::ECHO_STOMP)),
                    Some(duration),
                )
                .with_extra(crate::game::ModifierExtra {
                    echo_stomp_sleep: Some(EchoStompSleep {
                        wake_damage_left: Fixed::from_int(wake_damage),
                        starts_at: self.tick.saturating_add(initial_stun),
                    }),
                    ..Default::default()
                }),
            );
        }
    }

    #[inline(never)]
    pub(crate) fn on_damage_elder_titan(&mut self, felt: &[Landed]) {
        for hit in felt {
            let Some(source) = hit.source.filter(|source| {
                self.owner
                    .get(*source)
                    .is_some_and(|&slot| self.seat(slot).is_some())
                    || self.is_hero(*source)
            }) else {
                continue;
            };
            let stomp = Some(Inflictor::Ability(AbilityId::ECHO_STOMP));
            if hit.amount <= 0 || hit.inflictor == stomp || !self.foes(source, hit.target) {
                continue;
            }
            if self.damage_echo_stomp_sleep(hit.target, hit.health_lost) {
                self.ensure_stats(hit.target);
            }
        }
    }

    /// Counts `damage` against what a sleeper wakes at. What it takes while the first stun still
    /// runs counts as well, but wakes it only with the next blow after the stun.
    fn damage_echo_stomp_sleep(&mut self, target: Entity, damage: Fixed) -> bool {
        let tick = self.tick;
        self.modifiers.retain_with_extra(target, |modifier, extra| {
            if let Some(sleep) = &mut extra.echo_stomp_sleep
                && modifier.ticks_left != Some(0)
            {
                sleep.wake_damage_left -= damage;
                return tick < sleep.starts_at || sleep.wake_damage_left > Fixed::ZERO;
            }
            true
        })
    }

    /// W — Astral Spirit: launches a controllable invulnerable spirit that deals Magical pass
    /// damage and grants Elder Titan damage, MS%, armor (+Scepter Debuff Immunity) on return.
    pub(crate) fn cast_ancestral_spirit(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if self.has_active_astral_spirit(caster) {
            return false;
        }
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::ANCESTRAL_SPIRIT, target, None)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &ELDER_TITAN_ANCESTRAL_SPIRIT_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let pass_damage = self.lv_int(caster, &data.pass_damage, idx);
        let duration = self
            .lv_ticks(caster, &data.spirit_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        // The recall follows the spell's travel speed. The controllable body's pace
        // comes from Elder Titan's movement stats.
        let return_speed = self.lv_int(caster, &data.speed, idx).max(1);
        if self.elder_titan.spirits.len() >= MAX_ET_RECORDS {
            let oldest = self.elder_titan.spirits.remove(0);
            self.despawn(oldest.unit);
        }
        let unit = self.spawn_summon_with(
            caster,
            AbilityId::ANCESTRAL_SPIRIT,
            &dotaoss_core::heroes::elder_titan::ASTRAL_SPIRIT_UNIT,
            aim,
            0,
            None,
            1,
            super::spawn::SummonSpec {
                mirror: crate::game::specialist::SummonMirror::Pace,
                ..Default::default()
            },
        );
        if self.drafted_kits.enabled {
            self.abilities.insert(
                unit,
                crate::game::AbilityBook {
                    slots: vec![crate::game::AbilityState {
                        id: AbilityId::MOVE_SPIRIT,
                        level: 1,
                        cooldown: 0,
                        auto_cast: false,
                    }],
                    ..crate::game::AbilityBook::default()
                },
            );
        }
        self.hand_natural_order_to_spirit(caster);
        self.elder_titan.spirits.push(AstralSpirit {
            caster,
            unit,
            level: idx as u8,
            ticks_left: duration,
            returning: false,
            stomping: false,
            return_step: Fixed::from_ratio(return_speed, rules::TICKS_PER_SECOND as i32),
            return_ticks: (30 * rules::TICKS_PER_SECOND) as u16,
            radius,
            pass_damage,
            creeps_hit: 0,
            heroes_hit: 0,
            touched: Vec::new(),
        });

        true
    }

    /// Sub-ability — Move Astral Spirit (`MOVE_SPIRIT`): directs active spirit to a point.
    pub(crate) fn cast_move_spirit(&mut self, caster: Entity, target: Target) -> bool {
        let Target::Pos(aim) = target else {
            return false;
        };
        let Some(unit) = self.astral_spirit_to_move(caster) else {
            return false;
        };
        self.set_order(
            unit,
            UnitOrder::Move {
                pos: clamp_to_map(aim),
            },
        );
        true
    }

    pub(crate) fn can_move_astral_spirit(&self, controller: Entity) -> bool {
        self.astral_spirit_to_move(controller).is_some()
    }

    fn astral_spirit_to_move(&self, controller: Entity) -> Option<Entity> {
        self.elder_titan
            .spirits
            .iter()
            .find(|spirit| {
                (spirit.caster == controller || spirit.unit == controller)
                    && !spirit.returning
                    && !spirit.stomping
            })
            .map(|spirit| spirit.unit)
    }

    pub(crate) fn cast_return_spirit(&mut self, caster: Entity) -> bool {
        let Some(spirit) = self
            .elder_titan
            .spirits
            .iter_mut()
            .find(|spirit| spirit.caster == caster && !spirit.returning)
        else {
            return false;
        };
        spirit.returning = true;
        spirit.stomping = false;
        let unit = spirit.unit;
        self.forget_walk(unit);
        self.set_order(unit, UnitOrder::Idle);
        true
    }

    pub(crate) fn astral_spirit_busy(&self, unit: Entity) -> bool {
        self.elder_titan
            .spirits
            .iter()
            .any(|spirit| spirit.unit == unit && (spirit.returning || spirit.stomping))
    }

    fn nearby_spirit_enemies(
        &self,
        caster: Entity,
        at: Vec2,
        radius: i32,
        pierces: bool,
    ) -> Vec<Entity> {
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let reach = self.resolve_radius(caster, crate::game::Radius::aoe(radius));
        let mut enemies = Vec::new();
        self.bodies.near(at, reach, |body| {
            if self.valid_area_enemy(side, body.entity, pierces)
                && self
                    .pos(body.entity)
                    .is_some_and(|pos| pos.within(at, reach + body.bound))
            {
                enemies.push(body.entity);
            }
        });
        enemies.sort_unstable();
        enemies
    }

    fn scan_astral_spirit_touches(&mut self, spirit: &mut AstralSpirit, at: Vec2) {
        for enemy in self.nearby_spirit_enemies(spirit.caster, at, spirit.radius, true) {
            if spirit.touched.len() >= MAX_SPIRIT_TOUCHED {
                break;
            }
            if spirit.touched.contains(&enemy) {
                continue;
            }
            spirit.touched.push(enemy);
            if self.is_non_illusion_hero(enemy) {
                spirit.heroes_hit += 1;
            } else if !self.wears_illusion(enemy) {
                spirit.creeps_hit += 1;
            }
            self.push_spell_hit(
                Some(spirit.caster),
                AbilityId::ANCESTRAL_SPIRIT,
                enemy,
                spirit.pass_damage,
                DamageKind::Magical,
            );
        }
    }

    fn finish_astral_spirit_return(&mut self, sp: &AstralSpirit) {
        if !self.alive(sp.caster) || (sp.creeps_hit == 0 && sp.heroes_hit == 0) {
            return;
        }
        let idx = usize::from(sp.level).min(3);
        let data = &ELDER_TITAN_ANCESTRAL_SPIRIT_V;
        let buff_ticks = self.lv_ticks(sp.caster, &data.buff_duration, idx);
        let mut delta = {
            let kept = [i32::from(sp.creeps_hit), i32::from(sp.heroes_hit)];
            let values = self.caster_values(sp.caster);
            let laying = Laying::new(idx, &values).with_kept(&kept);
            Self::effect_stat(EffectId::ANCESTRAL_SPIRIT_BUFF, &laying).delta
        };
        // The haste rides on the modifier's extra state, as the stat sums read it there.
        let move_speed_bp = std::mem::take(&mut delta.move_speed_bp);
        let buff_mod =
            ModifierKind::stat_mod(EffectId::ANCESTRAL_SPIRIT_BUFF, delta, ModFlags::NONE);
        self.put_modifier(
            sp.caster,
            Modifier::from_delta(
                buff_mod,
                Some(sp.caster),
                Some(Inflictor::Ability(AbilityId::ANCESTRAL_SPIRIT)),
                Some(buff_ticks),
            )
            .with_extra(crate::game::ModifierExtra {
                move_speed_bp,
                ..Default::default()
            }),
        );
        self.apply_astral_spirit_scepter_immunity(sp.caster, sp.heroes_hit, idx);
        self.ensure_stats(sp.caster);
    }

    fn apply_astral_spirit_scepter_immunity(
        &mut self,
        caster: Entity,
        heroes_hit: u16,
        idx: usize,
    ) {
        let data = &ELDER_TITAN_ANCESTRAL_SPIRIT_V;
        let scepter_per_hero = self.lv_ticks(caster, &data.scepter_magic_immune_per_hero, idx);
        if scepter_per_hero == 0 || heroes_hit == 0 {
            return;
        }
        let imm_ticks = scepter_per_hero.saturating_mul(u32::from(heroes_hit));
        let imm_mod = ModifierKind::stat_mod(
            EffectId::ANCESTRAL_SPIRIT_IMMUNITY,
            self.laid_stat(EffectId::ANCESTRAL_SPIRIT_IMMUNITY, caster, idx)
                .delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(
            caster,
            imm_mod,
            Some(caster),
            AbilityId::ANCESTRAL_SPIRIT,
            Some(imm_ticks),
        );
    }

    /// R — Earth Splitter: spawns a delayed BKB-piercing crack pulling enemies to center,
    /// slowing them, and dealing half Physical + half Magical % max-HP damage.
    pub(crate) fn cast_earth_splitter(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::EARTH_SPLITTER, target, None)
        else {
            return false;
        };
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let idx = level.min(2);
        let data = &ELDER_TITAN_EARTH_SPLITTER_V;
        let dist = self.lv_int(caster, &data.crack_distance, idx).max(1);
        let width = self.lv_int(caster, &data.crack_width, idx).max(1);
        let crack_ticks = self
            .lv_ticks(caster, &data.crack_time, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let damage_pct = self.lv_int(caster, &data.damage_pct, idx);
        let slow_pct = -self
            .laid_stat(EffectId::EARTH_SPLITTER, caster, idx)
            .delta
            .move_speed_pct();
        let slow_ticks = self.lv_ticks(caster, &data.slow_duration, idx);
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(origin, aim, fallback);
        let end = offset_by_milli(origin, dx, dy, dist);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        if self.elder_titan.splitters.len() >= MAX_ET_RECORDS {
            self.elder_titan.splitters.remove(0);
        }
        let vision_step = self.lv_int(caster, &data.vision_step, idx);
        let crack = EarthSplitterCrack {
            caster,
            side,
            start: origin,
            end,
            elapsed: 0,
            ticks_left: crack_ticks,
            vision_step: offset_by_milli(Vec2::ZERO, dx, dy, vision_step),
            vision_steps: 0,
            vision_total_steps: self.lv_int(caster, &data.total_steps, idx) as u16,
            vision_interval: period_of_ms(self.lv(caster, &data.vision_interval, idx).secs()),
            vision_ticks: self.lv_ticks(caster, &data.vision_duration, idx),
            vision_radius: self.lv_aoe(caster, &data.vision_width, idx),
            width,
            damage_pct,
            slow_pct,
            slow_ticks,
        };
        self.elder_titan.splitters.push(crack);
        true
    }

    #[inline(never)]
    pub(crate) fn tick_elder_titan(&mut self) {
        self.tick_elder_titan_spirits();
        self.tick_elder_titan_natural_order();
        self.tick_elder_titan_splitters();
    }

    fn tick_elder_titan_spirits(&mut self) {
        let mut spirits = std::mem::take(&mut self.elder_titan.spirits);
        spirits.retain_mut(|spirit| self.step_astral_spirit(spirit));
        self.elder_titan.spirits = spirits;
    }

    fn step_astral_spirit(&mut self, spirit: &mut AstralSpirit) -> bool {
        let Some(at) = self.pos(spirit.unit).filter(|_| self.alive(spirit.caster)) else {
            if self.entities.contains(spirit.unit) {
                self.despawn(spirit.unit);
            }
            return false;
        };
        self.scan_astral_spirit_touches(spirit, at);
        if !spirit.returning {
            spirit.ticks_left = spirit.ticks_left.saturating_sub(1);
            if spirit.ticks_left == 0 {
                spirit.returning = true;
                spirit.stomping = false;
                self.forget_walk(spirit.unit);
                self.set_order(spirit.unit, UnitOrder::Idle);
            }
            return true;
        }
        let home = self.pos(spirit.caster).unwrap_or(at);
        let next = move_towards(at, home, spirit.return_step);
        if next == home || spirit.return_ticks == 0 {
            self.scan_astral_spirit_touches(spirit, next);
            self.despawn(spirit.unit);
            self.finish_astral_spirit_return(spirit);
            return false;
        }
        spirit.return_ticks -= 1;
        if let Some(transform) = self.transform.get_mut(spirit.unit) {
            transform.step_to(next);
        }
        true
    }

    fn tick_elder_titan_natural_order(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(AbilityId::NATURAL_ORDER), false);
        for &caster in &carriers {
            if self.alive(caster) && self.carried_level(caster, AbilityId::NATURAL_ORDER) > 0 {
                self.pulse_natural_order(caster);
            }
        }
        self.entity_scratch.recycle(carriers);
    }

    fn pulse_natural_order(&mut self, caster: Entity) {
        let idx = usize::from(self.carried_level(caster, AbilityId::NATURAL_ORDER) - 1).min(3);
        let data = &ELDER_TITAN_NATURAL_ORDER_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let body = self
            .pos(caster)
            .filter(|_| self.passive_active(caster, AbilityId::NATURAL_ORDER))
            .filter(|_| !self.is_out_of_world(caster));
        if let Some(at) = body {
            let armor = self.lv_int(caster, &data.armor_reduction_pct, idx);
            self.pulse_natural_order_aura(caster, at, radius, EffectId::NATURAL_ORDER_ARMOR, armor);
        }
        if self.has_ability_slot(caster, AbilityId::ANCESTRAL_SPIRIT) {
            let source = self
                .astral_spirit_unit(caster)
                .and_then(|unit| self.pos(unit).map(|at| (unit, at)))
                .or_else(|| body.map(|at| (caster, at)));
            if let Some((source, at)) = source {
                let resist = self.lv_int(caster, &data.magic_resistance_pct, idx);
                self.pulse_natural_order_aura(
                    source,
                    at,
                    radius,
                    EffectId::NATURAL_ORDER_MAGIC_RESIST,
                    resist,
                );
            }
        }
    }

    /// The spirit takes the magic resistance aura along: the hero's own is off its enemies at once.
    fn hand_natural_order_to_spirit(&mut self, caster: Entity) {
        let units = self.take_entity_snapshot();
        for &unit in &units {
            self.remove_stat_modifiers_where(unit, RemovalReason::Removed, |held| {
                held.kind.effect_id() == EffectId::NATURAL_ORDER_MAGIC_RESIST
                    && held.source == Some(caster)
            });
        }
        self.recycle_entity_snapshot(units);
    }

    fn pulse_natural_order_aura(
        &mut self,
        caster: Entity,
        origin: Vec2,
        radius: i32,
        effect: EffectId,
        pct: i32,
    ) {
        let kind = ModifierKind::Marker { effect };
        for enemy in self.nearby_spirit_enemies(caster, origin, radius, true) {
            self.put_stat_modifier(
                enemy,
                Modifier::new(
                    kind,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::NATURAL_ORDER)),
                    Some(NATURAL_ORDER_LINGER.ticks()),
                )
                .with_breakable(self.kind.get(caster) == Some(&UnitKind::Hero))
                .with_cached_radius(Some(pct)),
            );
        }
    }

    fn tick_elder_titan_splitters(&mut self) {
        let mut cracks = std::mem::take(&mut self.elder_titan.splitters);
        cracks.retain_mut(|crack| {
            self.earth_splitter_vision(crack);
            crack.elapsed += 1;
            crack.ticks_left -= 1;
            if crack.ticks_left == 0 {
                self.detonate_earth_splitter(*crack);
            }
            crack.ticks_left > 0
        });
        self.elder_titan.splitters = cracks;
    }

    /// Lights the next step of a crack: the first at once, and one every 0.22 s from there
    /// (Dota 7.42a, build 7029).
    fn earth_splitter_vision(&mut self, crack: &mut EarthSplitterCrack) {
        if crack.vision_steps >= crack.vision_total_steps
            || !beats(u32::from(crack.elapsed), crack.vision_interval)
        {
            return;
        }
        crack.vision_steps += 1;
        let steps = i32::from(crack.vision_steps);
        let at = crack.start
            + Vec2 {
                x: crack.vision_step.x * Fixed::from_int(steps),
                y: crack.vision_step.y * Fixed::from_int(steps),
            };
        self.add_fow_viewer(crack.side, at, crack.vision_radius, crack.vision_ticks);
    }

    fn detonate_earth_splitter(&mut self, crack: EarthSplitterCrack) {
        let enemies = self.enemies_in_line(crack.caster, crack.start, crack.end, crack.width, true);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::EARTH_SPLITTER,
            StatDelta {
                move_speed_bp: percent_to_bp(-crack.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        for enemy in enemies {
            if let Some(epos) = self.pos(enemy)
                && self.stats.get(enemy).is_some_and(|s| !s.forced_move_immune)
            {
                if self.is_channelling(enemy) {
                    self.cancel_action(enemy);
                }
                self.break_teleport(enemy);
                let center = closest_point_on_segment(epos, crack.start, crack.end);
                let landed = self.resolve_landing_for(enemy, center).at;
                self.place_unit(enemy, landed, RelocationCause::Forced);
            }
            self.apply_ability_stat_mod(
                enemy,
                slow_mod,
                Some(crack.caster),
                AbilityId::EARTH_SPLITTER,
                Some(crack.slow_ticks),
            );
            let max_hp = self
                .stats
                .get(enemy)
                .map_or(0, |s| s.max_hp.to_int().max(0));
            let total_dmg = (i64::from(max_hp) * i64::from(crack.damage_pct) / 100) as i32;
            let half_phys = total_dmg / 2;
            let half_mag = total_dmg - half_phys;
            if half_phys > 0 {
                self.push_spell_hit(
                    Some(crack.caster),
                    AbilityId::EARTH_SPLITTER,
                    enemy,
                    half_phys,
                    DamageKind::Physical,
                );
            }
            if half_mag > 0 {
                self.push_spell_hit(
                    Some(crack.caster),
                    AbilityId::EARTH_SPLITTER,
                    enemy,
                    half_mag,
                    DamageKind::Magical,
                );
            }
        }
    }
}
