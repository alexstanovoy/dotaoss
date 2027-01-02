use dotaoss_core::heroes::elder_titan::NATURAL_ORDER_LINGER;
use dotaoss_core::heroes::elder_titan::data::{
    ELDER_TITAN_ANCESTRAL_SPIRIT_V, ELDER_TITAN_EARTH_SPLITTER_V, ELDER_TITAN_ECHO_STOMP_V,
    ELDER_TITAN_NATURAL_ORDER_V,
};
use dotaoss_core::{
    Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, move_towards, percent_to_bp, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, RelocationCause, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::cadence::{beats, period_of_ms};
use dotaoss_sim::game::systems::elder_titan::{
    AstralSpirit, EarthSplitterCrack, EchoStompNumbers, MAX_ET_RECORDS, MAX_SPIRIT_TOUCHED,
    closest_point_on_segment,
};
use dotaoss_sim::game::systems::ground_wave::{offset_by_milli, unit_dir_milli};
use dotaoss_sim::game::{
    CastCx, CastResult, EchoStompSleep, Landed, Modifier, RemovalReason, UnitOrder, WENT_OFF,
    World, retain_state,
};

#[dotaoss_derive::kit(ElderTitanKit)]
impl World {
    pub fn astral_spirit_unit(&self, caster: Entity) -> Option<Entity> {
        self.elder_titan
            .spirits
            .iter()
            .find(|spirit| spirit.caster == caster)
            .map(|spirit| spirit.unit)
    }

    #[inline(never)]
    pub fn cleanup_elder_titan_entity(&mut self, entity: Entity, full: bool) {
        self.on_unit_death_elder_titan(entity);
        if full {
            self.elder_titan
                .splitters
                .retain(|crack| crack.caster != entity);
        }
    }

    #[inline(never)]
    pub fn on_unit_death_elder_titan(&mut self, entity: Entity) {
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

    fn elder_titan_owner_of(&self, unit: Entity) -> Entity {
        self.elder_titan
            .spirits
            .iter()
            .find(|spirit| spirit.unit == unit)
            .map_or(unit, |spirit| spirit.caster)
    }

    pub fn cast_echo_stomp(&mut self, cast: CastCx) -> CastResult {
        let caster = self.elder_titan_owner_of(cast.caster);
        if !self.alive(caster) {
            return None;
        }
        if cast.caster != caster {
            return self.cast_echo_stomp_from_spirit(cast.caster, caster);
        }
        if let Some(spirit) = self.set_spirit_stomping(caster, true) {
            self.forget_walk(spirit);
            self.set_order(spirit, UnitOrder::Idle);
        }
        WENT_OFF
    }

    /// Mirrors live `EchoStomp_Spirit::OnSpellStart`: orders Elder Titan himself to cast Echo
    /// Stomp so the hero pays mana, channels, and synchronizes cooldown across both bars.
    fn cast_echo_stomp_from_spirit(&mut self, spirit: Entity, owner: Entity) -> CastResult {
        let can_stomp = self
            .elder_titan
            .spirits
            .iter()
            .any(|row| row.unit == spirit && !row.returning);
        if !can_stomp || self.elder_titan_echo_stomp_active(owner) {
            return None;
        }
        let (index, held) = self.abilities.get(owner).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find(|(_, slot)| slot.id == AbilityId::ECHO_STOMP)
                .map(|(i, slot)| (i, *slot))
        })?;
        let def = dotaoss_core::ability_def(AbilityId::ECHO_STOMP)?;
        if self.cast_blocked(owner, held, def).is_some() || self.short_of_mana_for_cast(owner, held)
        {
            return None;
        }
        self.cancel_action(owner);
        self.forget_walk(owner);
        self.set_order(owner, UnitOrder::Idle);
        self.order_cast(
            owner,
            dotaoss_sim::game::PendingCast::Ability {
                slot: dotaoss_sim::game::BookSlot::new(index as u8),
                target: Target::None,
            },
        );
        if let Some(unit) = self.set_spirit_stomping(owner, true) {
            self.forget_walk(unit);
            self.set_order(unit, UnitOrder::Idle);
        }
        Some(dotaoss_sim::game::CooldownAdjust::Skip)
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

    pub fn echo_stomp_cancel(&mut self, caster: Entity, _target: Target) {
        let owner = self.elder_titan_owner_of(caster);
        if caster != owner {
            if !self.elder_titan_echo_stomp_active(owner) {
                self.set_spirit_stomping(owner, false);
            }
            return;
        }
        if let Some(unit) = self.set_spirit_stomping(owner, false)
            && self.is_channelling(unit)
        {
            self.cancel_action(unit);
        }
    }

    pub fn echo_stomp_complete(&mut self, caster: Entity, _target: Target) {
        let owner = self.elder_titan_owner_of(caster);
        if caster != owner {
            if !self.elder_titan_echo_stomp_active(owner) {
                self.set_spirit_stomping(owner, false);
            }
            return;
        }
        let level = usize::from(
            self.carried_level(owner, AbilityId::ECHO_STOMP)
                .saturating_sub(1),
        )
        .min(3);
        let spirit_pos = self.set_spirit_stomping(owner, false).and_then(|unit| {
            if self.is_channelling(unit) {
                self.cancel_action(unit);
            }
            self.pos(unit)
        });
        let Some(origin) = self.pos(owner) else {
            return;
        };
        self.echo_stomp_at(
            owner,
            origin,
            level,
            &EchoStompNumbers::physical(),
            DamageKind::Physical,
        );
        if let Some(at) = spirit_pos {
            self.echo_stomp_at(
                owner,
                at,
                level,
                &EchoStompNumbers::spirit(),
                DamageKind::Magical,
            );
            self.echo_stomp_swap(owner, at, level);
        } else {
            self.echo_stomp_at(
                owner,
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
            let landed = self
                .relocate_unit(
                    caster,
                    at,
                    dotaoss_sim::game::RelocateSpec {
                        blocked_by_root_or_leash: true,
                        ..Default::default()
                    },
                )
                .landing()
                .is_some();
            if landed
                && let Some(spirit) = self
                    .elder_titan
                    .spirits
                    .iter_mut()
                    .find(|spirit| spirit.caster == caster && !spirit.returning)
            {
                spirit.returning = true;
                spirit.stomping = false;
                let unit = spirit.unit;
                self.forget_walk(unit);
                self.set_order(unit, UnitOrder::Idle);
            }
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
        for enemy in
            self.enemy_area_targets(caster, origin, dotaoss_sim::game::Radius::aoe(radius), true)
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
                .with_extra(dotaoss_sim::game::ModifierExtra {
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
    pub fn on_damage_elder_titan(&mut self, felt: &[Landed]) {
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

    fn give_astral_spirit_book(&mut self, caster: Entity, unit: Entity) {
        let slots = if self.drafted_kits.enabled {
            vec![dotaoss_sim::game::AbilityState {
                id: AbilityId::MOVE_SPIRIT,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            }]
        } else {
            let echo_level = self.carried_level(caster, AbilityId::ECHO_STOMP);
            let echo_cd = self
                .abilities
                .get(caster)
                .and_then(|book| {
                    book.slots
                        .iter()
                        .find(|slot| slot.id == AbilityId::ECHO_STOMP)
                        .map(|slot| slot.cooldown)
                })
                .unwrap_or(0);
            let order_level = self.carried_level(caster, AbilityId::NATURAL_ORDER);
            vec![
                dotaoss_sim::game::AbilityState {
                    id: AbilityId::ECHO_STOMP_SPIRIT,
                    level: echo_level,
                    cooldown: echo_cd,
                    auto_cast: false,
                },
                dotaoss_sim::game::AbilityState {
                    id: AbilityId::RETURN_SPIRIT,
                    level: 1,
                    cooldown: 0,
                    auto_cast: false,
                },
                dotaoss_sim::game::AbilityState {
                    id: AbilityId::NATURAL_ORDER_SPIRIT,
                    level: order_level,
                    cooldown: 0,
                    auto_cast: false,
                },
            ]
        };
        if !self.action.contains(unit) {
            self.give_action(unit);
        }
        self.abilities.insert(
            unit,
            dotaoss_sim::game::AbilityBook {
                slots,
                ..dotaoss_sim::game::AbilityBook::default()
            },
        );
    }

    /// W — Astral Spirit: launches a controllable invulnerable spirit that deals Magical pass
    /// damage and grants Elder Titan damage, MS%, armor (+Scepter Debuff Immunity) on return.
    pub fn cast_ancestral_spirit(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if self.has_active_astral_spirit(caster) {
            return None;
        }
        let (_, aim, _) = self.point_aimed(cast)?;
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
            dotaoss_sim::game::systems::spawn::SummonSpec {
                mirror: dotaoss_sim::game::specialist::SummonMirror::Pace,
                ..Default::default()
            },
        );
        self.give_astral_spirit_book(caster, unit);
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

        WENT_OFF
    }

    /// Sub-ability — Move Astral Spirit (`MOVE_SPIRIT`): directs active spirit to a point.
    pub fn cast_move_spirit(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let Target::Pos(aim) = target else {
            return None;
        };
        let unit = self.astral_spirit_to_move(caster)?;
        self.set_order(
            unit,
            UnitOrder::Move {
                pos: clamp_to_map(aim),
            },
        );
        WENT_OFF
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

    pub fn cast_return_spirit(&mut self, cast: CastCx) -> CastResult {
        let caster = self.elder_titan_owner_of(cast.caster);
        let spirit = self
            .elder_titan
            .spirits
            .iter_mut()
            .find(|spirit| spirit.caster == caster && !spirit.returning)?;
        spirit.returning = true;
        spirit.stomping = false;
        let unit = spirit.unit;
        if self.is_channelling(unit) {
            self.cancel_action(unit);
        }
        self.forget_walk(unit);
        self.set_order(unit, UnitOrder::Idle);
        WENT_OFF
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
        let reach = self.resolve_radius(caster, dotaoss_sim::game::Radius::aoe(radius));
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
            self.magic_hit(
                spirit.caster,
                AbilityId::ANCESTRAL_SPIRIT,
                enemy,
                spirit.pass_damage,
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
            .with_extra(dotaoss_sim::game::ModifierExtra {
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
        // Live-measured: Scepter Astral Spirit return applies a Basic Dispel to Elder Titan
        // (e.g., removing Crystal Nova) alongside granting Debuff Immunity.
        self.dispel(
            caster,
            dotaoss_sim::game::Dispel::Debuffs,
            dotaoss_sim::game::DispelPower::Basic,
        );
        let imm_ticks = scepter_per_hero.saturating_mul(u32::from(heroes_hit));
        let imm_mod = self.laid_mod(EffectId::ANCESTRAL_SPIRIT_IMMUNITY, caster, idx);
        self.lay_mod(
            caster,
            imm_mod,
            caster,
            AbilityId::ANCESTRAL_SPIRIT,
            imm_ticks,
        );
    }

    /// R — Earth Splitter: spawns a delayed BKB-piercing crack pulling enemies to center,
    /// slowing them, and dealing half Physical + half Magical % max-HP damage.
    pub fn cast_earth_splitter(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (_, aim, _) = self.point_aimed(cast)?;
        let origin = self.pos(caster)?;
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
        let fallback = self.facing_of(caster);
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
            zone_id: self.alloc_zone_id(),
        };
        self.elder_titan.splitters.push(crack);
        WENT_OFF
    }

    #[inline(never)]
    pub fn tick_elder_titan(&mut self) {
        self.tick_elder_titan_spirits();
        self.tick_elder_titan_natural_order();
        self.tick_elder_titan_splitters();
    }

    fn tick_elder_titan_spirits(&mut self) {
        retain_state!(self.elder_titan.spirits, |spirit| self
            .step_astral_spirit(spirit));
    }

    fn step_astral_spirit(&mut self, spirit: &mut AstralSpirit) -> bool {
        let Some(at) = self.pos(spirit.unit).filter(|_| self.alive(spirit.caster)) else {
            if self.entities.contains(spirit.unit) {
                self.despawn(spirit.unit);
            }
            return false;
        };
        self.scan_astral_spirit_touches(spirit, at);
        if spirit.stomping && !self.elder_titan_echo_stomp_active(spirit.caster) {
            spirit.stomping = false;
            if self.is_channelling(spirit.unit) {
                self.cancel_action(spirit.unit);
            }
        }
        if !spirit.returning {
            spirit.ticks_left = spirit.ticks_left.saturating_sub(1);
            if spirit.ticks_left == 0 {
                spirit.returning = true;
                spirit.stomping = false;
                if self.is_channelling(spirit.unit) {
                    self.cancel_action(spirit.unit);
                }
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
        // Tick-phase alignment margin over the measured 1.1 s (33-tick) linger so leaving victims
        // stay debuffed through tick 33 (across tick order and 2-tick teleport+stop settle) and
        // release before tick 36.
        let aura_tick_align_ticks = 2;
        for enemy in self.nearby_spirit_enemies(caster, origin, radius, true) {
            if self.is_ancient(enemy) {
                continue;
            }
            self.put_stat_modifier(
                enemy,
                Modifier::new(
                    kind,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::NATURAL_ORDER)),
                    Some(NATURAL_ORDER_LINGER.ticks() + aura_tick_align_ticks),
                )
                .with_breakable(self.kind.get(caster) == Some(&UnitKind::Hero))
                .with_cached_radius(Some(pct)),
            );
        }
    }

    fn tick_elder_titan_splitters(&mut self) {
        retain_state!(self.elder_titan.splitters, |crack| {
            self.earth_splitter_vision(crack);
            crack.elapsed += 1;
            crack.ticks_left -= 1;
            if crack.ticks_left == 0 {
                self.detonate_earth_splitter(*crack);
            }
            crack.ticks_left > 0
        });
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
        self.emit_spot_landed(
            Inflictor::Ability(AbilityId::EARTH_SPLITTER),
            crack.caster,
            crack.start,
        );
        let enemies = self.enemies_in_line(crack.caster, crack.start, crack.end, crack.width, true);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::EARTH_SPLITTER,
            StatDelta {
                move_speed_bp: percent_to_bp(-crack.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        for enemy in enemies
            .into_iter()
            .filter(|&enemy| !self.is_ancient(enemy))
            .collect::<Vec<_>>()
        {
            if let Some(epos) = self.pos(enemy)
                && self.stats.get(enemy).is_some_and(|s| !s.forced_move_immune)
            {
                if self.is_channelling(enemy) {
                    self.cancel_action(enemy);
                }
                self.break_teleport(enemy);
                let center = closest_point_on_segment(epos, crack.start, crack.end);
                let landed = self.settle_landing_for(enemy, center).at;
                self.place_unit(enemy, landed, RelocationCause::Forced);
            }
            self.lay_stat_mod(
                enemy,
                slow_mod,
                crack.caster,
                AbilityId::EARTH_SPLITTER,
                crack.slow_ticks,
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
                self.magic_hit(crack.caster, AbilityId::EARTH_SPLITTER, enemy, half_mag);
            }
        }
    }
}
