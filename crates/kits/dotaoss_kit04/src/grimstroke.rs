use dotaoss_core::heroes::grimstroke::data::{
    GRIMSTROKE_DARK_ARTISTRY_V, GRIMSTROKE_DARK_PORTRAIT_V, GRIMSTROKE_INK_CREATURE_V,
    GRIMSTROKE_INK_TRAIL_V, GRIMSTROKE_SOUL_CHAIN_V, GRIMSTROKE_SPIRIT_WALK_V,
};
use dotaoss_core::heroes::grimstroke::{PHANTOM_START, PHANTOM_UNIT};
use dotaoss_core::{
    ItemPotency, Lv, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, move_towards, percent_to_bp,
    point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};
use dotaoss_sim::game::systems::grimstroke::{
    DarkPortraitRecord, EmbracePhantom, InkSwellState, MAX_GRIMSTROKE_WAVES,
    MAX_PHANTOMS_PER_OWNER, MAX_PORTRAITS_PER_OWNER, PhantomPhase, SoulbindPair, StrokeWave,
};
use dotaoss_sim::game::systems::illusion::{IllusionLifetime, IllusionSpec};
use dotaoss_sim::game::systems::modifiers::ApplyCtx;
use dotaoss_sim::game::{
    AbilityModifier, CastCx, CastResult, DamageBasis, Dispel, DispelPower, Entity, Landed,
    RemovalReason, UnitCast, UnitOrder, WENT_OFF, World, retain_state, wire_id,
};

#[dotaoss_derive::kit(GrimstrokeKit)]
impl World {
    /// Marks an enemy hero for tracking by the source's team.
    pub fn apply_ink_trail(&mut self, caster: Entity, victim: Entity) {
        if !self.passive_active(caster, Ab::INK_TRAIL)
            || self.wears_illusion(caster)
            || self.carried_level(caster, Ab::INK_TRAIL) == 0
            || !self.is_hero(victim)
            || !self.alive(victim)
            || !self.foes(caster, victim)
        {
            return;
        }
        let dur = self.lv_ticks(caster, &GRIMSTROKE_INK_TRAIL_V.debuff_duration, 0);
        let trail = Mk::state(Ef::INK_TRAIL_DEBUFF, ModFlags::NONE);
        self.lay_mod(victim, trail, caster, Ab::INK_TRAIL, dur);
    }

    /// Q — Stroke of Fate: linear ink wave dealing escalating Magical damage per unit hit + slow.
    pub fn cast_stroke_of_fate(&mut self, cast: CastCx) -> CastResult {
        let (grim, lvl) = (cast.caster, cast.level);
        let (from, to, side) = self.point_aimed(cast)?;
        let d = &GRIMSTROKE_DARK_ARTISTRY_V;
        let range = self.lv_int(grim, &d.ability_cast_range, lvl).max(1);
        let speed = self.lv_int(grim, &d.projectile_speed, lvl).max(1);
        let start_radius = self.lv_int(grim, &d.start_radius, lvl);
        let end_radius = self.lv_int(grim, &d.end_radius, lvl);
        let base_damage = self.lv_int(grim, &d.damage, lvl);
        let bonus_hero = self.lv_int(grim, &d.bonus_damage_per_hero, lvl);
        let bonus_creep = self.lv_int(grim, &d.bonus_damage_per_creep, lvl);
        let slow_pct = -i32::from(
            self.laid_stat(Ef::STROKE_OF_FATE_SLOW, grim, lvl)
                .delta
                .move_speed_pct(),
        );
        let slow_ticks = self.lv_ticks(grim, &d.slow_duration, lvl);
        let dir = if to == from {
            let facing = self.facing_of(grim);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        let aim_distance = Fixed {
            raw: isqrt64(from.distance_squared(to)) as i32,
        };
        if self.grimstroke.strokes.len() >= MAX_GRIMSTROKE_WAVES {
            self.grimstroke.strokes.remove(0);
        }
        let stroke = StrokeWave {
            owner: grim,
            team: side,
            pos: from,
            origin: from,
            aim_distance,
            curve: if self.ability_auto_cast(grim, Ab::STROKE_OF_FATE) {
                Fixed::ZERO
            } else {
                aim_distance.mul_ratio(d.vector_strength.at(lvl).0, 4000)
            },
            vision_ticks: self.lv_ticks(grim, &d.vision_duration, lvl),
            dir,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            distance_left: Fixed::from_int(range),
            total_distance: Fixed::from_int(range),
            start_radius,
            end_radius,
            base_damage,
            bonus_hero,
            bonus_creep,
            slow_pct,
            slow_ticks,
            heroes_hit: 0,
            creeps_hit: 0,
            hit: Vec::new(),
        };
        self.grimstroke.strokes.push(stroke);
        WENT_OFF
    }

    fn enforce_phantom_cap(&mut self, grim: Entity) {
        let mut owned = self
            .grimstroke
            .phantoms
            .iter()
            .enumerate()
            .filter(|(_, p)| p.owner == grim);
        if owned.clone().count() < MAX_PHANTOMS_PER_OWNER {
            return;
        }
        if let Some((index, _)) = owned.next() {
            let old = self.grimstroke.phantoms.remove(index);
            if old.phase == PhantomPhase::Latched {
                self.remove_phantom_debuff(old.target, old.owner);
            }
            if self.entities.contains(old.phantom) {
                self.despawn(old.phantom);
            }
        }
    }

    /// W — Phantom's Embrace: launches a destroyable hit-count phantom that latches, silences,
    /// deals Magical DoT, and rends + refreshes cooldown if unbroken.
    pub fn cast_phantoms_embrace(&mut self, cast: CastCx) -> CastResult {
        let (grim, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let &t_kind = self.kind.get(uc.target)?;
        if dotaoss_core::kind_def(t_kind).structure
            || matches!(t_kind, UnitKind::Ward | UnitKind::Courier)
        {
            return None;
        }
        self.enforce_phantom_cap(grim);
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let pips = self.lv_int(grim, &d.destroy_attacks, lvl).max(1) as u16;
        let latch_ticks = self.lv_ticks(grim, &d.latch_duration, lvl).max(1);
        let phantom = self.spawn_timed_summon(
            grim,
            Ab::PHANTOMS_EMBRACE,
            &PHANTOM_UNIT,
            move_towards(uc.from, uc.to, r::units(PHANTOM_START)),
            latch_ticks.saturating_add(300),
            Some(pips),
            MAX_PHANTOMS_PER_OWNER,
        );
        let origin = self.running_cast_origin(Some(grim));
        self.grimstroke.phantoms.push(EmbracePhantom {
            owner: grim,
            phantom,
            target: uc.target,
            level: lvl as u8,
            phase: PhantomPhase::Outbound,
            ticks_left: latch_ticks,
            // Its first bite comes as it latches.
            next_tick_in: 1,
            origin,
        });
        WENT_OFF
    }

    /// E — Ink Swell: friendly-only MS + periodic AoE Magical tendrils that explode on expiry
    /// for scaling AoE Magical damage + Stun (Shard: Basic Dispel on cast, +40% damage, heal).
    pub fn cast_ink_swell(&mut self, cast: CastCx) -> CastResult {
        let (grim, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if self.team.get(uc.target) != Some(&uc.side) {
            return None;
        }
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let dur = self.lv_ticks(grim, &d.buff_duration, lvl).max(1);
        let tick_rate = self.lv_ticks(grim, &d.tick_rate, lvl).max(1) as u16;
        if self.has_shard(grim) {
            self.dispel(uc.target, Dispel::Debuffs, DispelPower::Basic);
        }
        let buff = self.laid_mod(Ef::INK_SWELL_BUFF, grim, lvl);
        self.lay_stat_mod(uc.target, buff, grim, Ab::INK_SWELL, dur.saturating_add(1));
        self.grimstroke.swells.retain(|s| s.target != uc.target);
        if self.grimstroke.swells.len() >= MAX_GRIMSTROKE_WAVES {
            let removed = self.grimstroke.swells.remove(0);
            self.remove_stat_effect(removed.target, RemovalReason::Expired, Ef::INK_SWELL_BUFF);
        }
        let origin = self.running_cast_origin(Some(grim));
        self.grimstroke.swells.push(InkSwellState {
            caster: grim,
            target: uc.target,
            level: lvl as u8,
            remaining_ticks: dur,
            next_tick_in: tick_rate,
            charge_ticks: 0,
            origin,
        });
        WENT_OFF
    }

    fn enforce_portrait_cap(&mut self, grim: Entity) {
        self.prune_dark_portraits();
        let mut owned = self
            .grimstroke
            .portraits
            .iter()
            .enumerate()
            .filter(|(_, p)| p.owner == grim);
        if owned.clone().count() >= MAX_PORTRAITS_PER_OWNER
            && let Some((index, _)) = owned.next()
        {
            let old = self.grimstroke.portraits.remove(index);
            self.despawn(old.illusion);
        }
    }

    fn prune_dark_portraits(&mut self) {
        let entities = &self.entities;
        let health = &self.health;
        self.grimstroke.portraits.retain(|p| {
            entities.contains(p.illusion)
                && health.get(p.illusion).is_some_and(|h| h.hp > Fixed::ZERO)
        });
    }

    fn finish_dark_portrait(&mut self, grim: Entity, illusion: Entity, uc: UnitCast, dur: u32) {
        let buff = Mk::stat_mod(
            Ef::DARK_PORTRAIT_BUFF,
            self.laid_stat(Ef::DARK_PORTRAIT_BUFF, grim, 0).delta,
            ModFlags::DEBUFF_IMMUNE,
        );
        self.lay_mod(illusion, buff, grim, Ab::DARK_PORTRAIT, dur);
        if self.carried_level(grim, Ab::INK_TRAIL) > 0
            && self.carried_level(illusion, Ab::INK_TRAIL) == 0
            && let Some(book) = self.abilities.get_mut(illusion)
        {
            book.slots.push(dotaoss_sim::game::AbilityState {
                id: Ab::INK_TRAIL,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
        self.set_illusion_full_vision(illusion);
        self.ensure_stats(illusion);
        self.set_target(illusion, uc.target);
        self.set_order(
            illusion,
            UnitOrder::Attack {
                target: uc.target,
                last_seen: uc.to,
            },
        );
        self.grimstroke.portraits.push(DarkPortraitRecord {
            owner: grim,
            illusion,
        });
    }

    /// D (Scepter) — Dark Portrait: spawns a Debuff-Immune illusion of target enemy hero with
    /// 125% outgoing damage, 275% incoming damage, +25% MS, and 90% magic resistance.
    pub fn cast_dark_portrait(&mut self, cast: CastCx) -> CastResult {
        let grim = cast.caster;
        if !self.has_scepter(grim) && !self.grimstroke.reflected_dark_portrait {
            return None;
        }
        let uc = self.unit_aimed(cast)?;
        if self.team.get(uc.target) == Some(&uc.side) || !self.is_hero(uc.target) {
            return None;
        }
        self.enforce_portrait_cap(grim);
        let d = &GRIMSTROKE_DARK_PORTRAIT_V;
        let dur = self.lv_ticks(grim, &d.illusion_duration, 0).max(1);
        let dealt_bp = (100 + self.lv_int(grim, &d.images_do_damage_percent, 0)) * 100;
        let taken_bp = (100 + self.lv_int(grim, &d.images_take_damage_percent, 0)) * 100;
        let spawn_pos = self.resolve_landing_for(uc.target, uc.to).at;
        let facing = self.facing_of(uc.target);
        let illusion = self.spawn_illusion(IllusionSpec {
            owner: grim,
            template_unit: uc.target,
            pos: spawn_pos,
            facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::from_percent(
                self.lv_int(grim, &d.illusion_effectiveness, 0) as u8,
            ),
            inflictor: Some(Inflictor::Ability(Ab::DARK_PORTRAIT)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: false,
        })?;
        self.finish_dark_portrait(grim, illusion, uc, dur);
        WENT_OFF
    }

    /// single-target spells cast on either hero duplicate onto the other.
    pub fn cast_soulbind(&mut self, cast: CastCx) -> CastResult {
        let (grim, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if self.team.get(uc.target) == Some(&uc.side) || !self.is_hero(uc.target) {
            return None;
        }
        let d = &GRIMSTROKE_SOUL_CHAIN_V;
        let base_dur = self.lv_ticks(grim, &d.chain_duration, lvl).max(1);
        let mut sample = dotaoss_sim::game::Modifier::from_delta(
            Self::soulbind_leash_kind(),
            Some(grim),
            Some(Inflictor::Ability(Ab::SOULBIND)),
            Some(base_dur),
        )
        .modifier;
        self.adjust_modifier_duration(uc.target, &mut sample);
        let dur = sample.ticks_left.unwrap_or(base_dur).max(1);
        let latch_r = self.lv_int(grim, &d.chain_latch_radius, lvl);
        let latch_radius = self.resolve_radius(grim, dotaoss_sim::game::Radius::aoe(latch_r));
        let bonus_reflect = self.lv_int(grim, &d.bonus_reflected_spell_damage, lvl);
        self.replace_soulbinds_touching(uc.target);
        let mut pair = SoulbindPair {
            caster: grim,
            primary: uc.target,
            secondary: None,
            level: lvl as u8,
            remaining_ticks: dur,
            bonus_reflect_pct: bonus_reflect,
            latch_radius,
        };
        if self.grimstroke.soulbinds.len() >= MAX_GRIMSTROKE_WAVES {
            let old = self.grimstroke.soulbinds.remove(0);
            self.clear_soulbind(old);
        }
        // The chain is on its target from the start, and looks for another to bind him to.
        self.chain_soulbound(&pair, pair.primary);
        self.bind_soulbind_partner(&mut pair, uc.to, latch_r);
        self.grimstroke.soulbinds.push(pair);
        WENT_OFF
    }

    fn replace_soulbinds_touching(&mut self, target: Entity) {
        for index in (0..self.grimstroke.soulbinds.len()).rev() {
            let pair = self.grimstroke.soulbinds[index];
            if pair.primary == target || pair.secondary == Some(target) {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            }
        }
    }

    fn bind_soulbind_partner(&mut self, pair: &mut SoulbindPair, center: Vec2, radius: i32) {
        let Some(secondary) = self.find_soulbind_partner(pair.caster, pair.primary, center, radius)
        else {
            return;
        };
        pair.secondary = Some(secondary);
        self.chain_soulbound(pair, secondary);
    }

    fn chain_soulbound(&mut self, pair: &SoulbindPair, on: Entity) {
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(on),
            dotaoss_sim::game::Modifier::from_delta(
                Self::soulbind_leash_kind(),
                Some(pair.caster),
                Some(Inflictor::Ability(Ab::SOULBIND)),
                Some(pair.remaining_ticks.saturating_add(1)),
            ),
        );
        self.ensure_stats(on);
    }

    fn clear_soulbind(&mut self, pair: SoulbindPair) {
        self.unchain_soulbound(&pair, pair.primary);
        if let Some(secondary) = pair.secondary {
            self.unchain_soulbound(&pair, secondary);
        }
    }

    fn unchain_soulbound(&mut self, pair: &SoulbindPair, on: Entity) {
        self.remove_stat_modifiers_where(on, RemovalReason::Expired, |modifier| {
            modifier.kind.effect_id() == Ef::SOULBIND && modifier.source == Some(pair.caster)
        });
    }

    /// The bound pair `unit` is of, and whom it binds him to.
    fn soulbind_of(&self, unit: Entity) -> Option<(SoulbindPair, Entity)> {
        self.grimstroke.soulbinds.iter().find_map(|&pair| {
            let secondary = pair.secondary?;
            if pair.primary == unit {
                Some((pair, secondary))
            } else {
                (secondary == unit).then_some((pair, pair.primary))
            }
        })
    }

    fn find_soulbind_partner(
        &self,
        caster: Entity,
        primary: Entity,
        center: Vec2,
        latch_radius: i32,
    ) -> Option<Entity> {
        self.enemy_area_targets(
            caster,
            center,
            dotaoss_sim::game::Radius::aoe(latch_radius),
            true,
        )
        .into_iter()
        .filter(|&e| {
            e != primary
                && self.is_non_illusion_hero(e)
                && self.team.get(e) == self.team.get(primary)
                && !self
                    .grimstroke
                    .soulbinds
                    .iter()
                    .any(|pair| pair.primary == e || pair.secondary == Some(e))
        })
        .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| center.distance_squared(p)))
    }

    fn soulbind_copy_target(&self, caster: Entity, target: Target) -> Option<(Target, u8)> {
        if self.grimstroke.soulbound_copy.is_some() {
            return None;
        }
        let Target::Unit(wire) = target else {
            return None;
        };
        let victim = self.of_wire(wire)?;
        if !self.foes(caster, victim) {
            return None;
        }
        self.grimstroke.soulbinds.iter().find_map(|pair| {
            let secondary = pair.secondary?;
            let partner = if pair.primary == victim {
                secondary
            } else if secondary == victim {
                pair.primary
            } else {
                return None;
            };
            (self.alive(partner)
                && !self.is_out_of_world(partner)
                && self
                    .stats
                    .get(partner)
                    .is_some_and(|stats| !stats.invulnerable))
            .then(|| {
                // The talent raises it on the partner as it does on the target.
                (Target::Unit(wire_id(partner)), 0)
            })
        })
    }

    pub fn maybe_duplicate_soulbind_ability(
        &mut self,
        caster: Entity,
        ability: Ab,
        level: u8,
        target: Target,
    ) {
        let Some(def) = dotaoss_core::ability_def(ability) else {
            return;
        };
        if matches!(ability, Ab::SOULBIND | Ab::MARCI_REBOUND)
            || !(def.aim == dotaoss_proto::Aim::Unit || def.point_or_unit())
        {
            return;
        }
        self.with_soulbind_copy(caster, target, |world, partner| {
            if let Some(shield) = world.block_aimed_ability(caster, def, partner, false) {
                if let Some(reflection) = shield.reflection {
                    world.reflect_ability(caster, ability, level, partner, reflection);
                }
                if !shield.blocked {
                    world.cast_soulbound_ability(caster, ability, level, partner);
                }
            }
        });
    }

    fn remove_phantom_debuff(&mut self, target: Entity, owner: Entity) {
        self.remove_stat_modifiers_where(target, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::PHANTOMS_EMBRACE_DEBUFF && h.source == Some(owner)
        });
    }

    /// Advances Stroke of Fate waves, Phantom's Embrace phantoms, Ink Swell buffs, and Soulbind
    /// tethers each tick.
    #[inline(never)]
    pub fn tick_grimstroke(&mut self) {
        self.tick_strokes();
        self.tick_phantoms();
        self.tick_ink_swells();
        self.tick_soulbinds();
        self.prune_dark_portraits();
    }

    fn tick_strokes(&mut self) {
        retain_state!(self.grimstroke.strokes, |wave| {
            self.advance_stroke(wave);
            wave.distance_left > Fixed::ZERO
        });
    }

    fn advance_stroke(&mut self, wave: &mut StrokeWave) {
        let from = wave.pos;
        wave.distance_left -= wave.speed_per_tick.min(wave.distance_left);
        let traveled = wave.total_distance - wave.distance_left;
        let progress = Fixed::from_ratio(traveled.raw, wave.total_distance.raw);
        let straight = point_along(wave.origin, wave.origin + wave.dir, traveled);
        let side = Vec2 {
            x: -wave.dir.y,
            y: wave.dir.x,
        };
        let bend = if traveled < wave.aim_distance {
            let way = Fixed::from_ratio(traveled.raw, wave.aim_distance.raw);
            wave.curve * way * (Fixed::ONE - way) * Fixed::from_int(4)
        } else {
            Fixed::ZERO
        };
        wave.pos = point_along(straight, straight + side, bend);
        let radius = wave.start_radius
            + (Fixed::from_int(wave.end_radius - wave.start_radius) * progress).to_int();
        self.add_fow_viewer(wave.team, wave.pos, radius, wave.vision_ticks);
        let mut victims = self.enemies_in_line(wave.owner, from, wave.pos, radius, true);
        victims.sort_by_key(|&unit| {
            self.pos(unit)
                .map_or(i64::MAX, |pos| pos.distance_squared(from))
        });
        for victim in victims {
            if wave.hit.len() == dotaoss_sim::game::MAX_WAVE_STRUCK {
                break;
            }
            if !wave.hit.contains(&victim) {
                self.stroke_hit(wave, victim);
            }
        }
    }

    fn stroke_hit(&mut self, wave: &mut StrokeWave, victim: Entity) {
        wave.hit.push(victim);
        let damage = wave.base_damage
            + i32::from(wave.heroes_hit) * wave.bonus_hero
            + i32::from(wave.creeps_hit) * wave.bonus_creep;
        if self.is_non_illusion_hero(victim) || self.is_creep_hero(victim) {
            wave.heroes_hit += 1;
        } else {
            wave.creeps_hit += 1;
        }
        self.resolve_single_hit_now(dotaoss_sim::game::Hit::spell_damage(
            Some(wave.owner),
            dotaoss_core::Credit::Ability(Ab::STROKE_OF_FATE),
            victim,
            damage,
            Dk::Magical,
        ));
        if self.alive(victim) {
            let slow = Mk::stat_mod(
                Ef::STROKE_OF_FATE_SLOW,
                StatDelta {
                    move_speed_bp: percent_to_bp(-(wave.slow_pct as i16)),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            );
            self.lay_mod(
                victim,
                slow,
                wave.owner,
                Ab::STROKE_OF_FATE,
                wave.slow_ticks,
            );
            self.ensure_stats(victim);
        }
    }

    fn tick_latched_phantom(&mut self, ph: &mut EmbracePhantom, t_pos: Vec2) {
        let lvl = usize::from(ph.level);
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let offset = r::units(self.lv_int(ph.owner, &d.latched_unit_offset, lvl));
        let ahead = self
            .transform
            .get(ph.target)
            .map_or(t_pos, |target| point_ahead(t_pos, target.facing, offset));
        if let Some(tr) = self.transform.get_mut(ph.phantom) {
            tr.step_to(ahead);
        }
        ph.ticks_left = ph.ticks_left.saturating_sub(1);
        ph.next_tick_in = ph.next_tick_in.saturating_sub(1);
        if ph.next_tick_in == 0 {
            let interval = self.lv_ticks(ph.owner, &d.tick_interval, lvl).max(1);
            ph.next_tick_in = interval as u16;
            let dps = self.lv_int(ph.owner, &d.damage_per_second, lvl);
            let damage = dps * interval as i32 / r::TICKS_PER_SECOND as i32;
            self.phantom_damage(*ph, damage);
        }
        if ph.ticks_left == 0 {
            self.phantom_damage(*ph, self.lv_int(ph.owner, &d.pop_damage, lvl));
            self.return_phantom(ph, true);
        }
    }

    fn phantom_damage(&mut self, ph: EmbracePhantom, damage: i32) {
        if damage > 0 {
            self.push_late_spell_hit(
                ph.origin,
                Some(ph.owner),
                Ab::PHANTOMS_EMBRACE,
                ph.target,
                damage,
                Dk::Magical,
            );
        }
    }

    fn return_phantom(&mut self, ph: &mut EmbracePhantom, refresh: bool) {
        if ph.phase == PhantomPhase::Latched {
            self.remove_phantom_debuff(ph.target, ph.owner);
        }
        ph.phase = PhantomPhase::Returning { refresh };
    }

    fn tick_phantoms(&mut self) {
        retain_state!(self.grimstroke.phantoms, |ph| self.advance_phantom(ph));
    }

    fn advance_phantom(&mut self, ph: &mut EmbracePhantom) -> bool {
        if !self.alive(ph.phantom) {
            if ph.phase == PhantomPhase::Latched {
                self.remove_phantom_debuff(ph.target, ph.owner);
            }
            return false;
        }
        if !matches!(ph.phase, PhantomPhase::Returning { .. }) {
            let dead = !self.alive(ph.target);
            if dead
                || self
                    .stats
                    .get(ph.target)
                    .is_none_or(|stat| stat.invulnerable || stat.out_of_world || stat.hides)
            {
                self.return_phantom(ph, dead);
            }
        }
        if let PhantomPhase::Returning { refresh } = ph.phase {
            if self.alive(ph.owner)
                && !self.is_out_of_world(ph.owner)
                && let Some(to) = self.pos(ph.owner)
            {
                let speed = &GRIMSTROKE_INK_CREATURE_V.return_projectile_speed;
                if !self.fly_phantom(*ph, to, speed, Fixed::ZERO) {
                    return true;
                }
                if refresh && let Some(book) = self.abilities.get_mut(ph.owner) {
                    for slot in book
                        .slots
                        .iter_mut()
                        .filter(|slot| slot.id == Ab::PHANTOMS_EMBRACE)
                    {
                        slot.cooldown = 0;
                    }
                }
            }
            self.despawn(ph.phantom);
            return false;
        }
        let Some(to) = self.pos(ph.target) else {
            self.return_phantom(ph, false);
            return true;
        };
        if ph.phase == PhantomPhase::Latched {
            self.tick_latched_phantom(ph, to);
            return true;
        }
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let reach = self.lv_int(ph.owner, &d.latched_unit_offset, usize::from(ph.level));
        if self.fly_phantom(*ph, to, &d.speed, r::units(reach)) {
            self.latch_phantom(ph);
        }
        true
    }

    /// Flies a phantom a tick on, and answers whether it has come within `reach` of `to`.
    fn fly_phantom(&mut self, ph: EmbracePhantom, to: Vec2, speed: &Lv, reach: Fixed) -> bool {
        let speed = self.lv_int(ph.owner, speed, usize::from(ph.level));
        let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
        let Some(tr) = self.transform.get_mut(ph.phantom) else {
            return true;
        };
        tr.step_to(move_towards(tr.pos, to, step));
        tr.pos.within(to, reach)
    }

    fn latch_phantom(&mut self, ph: &mut EmbracePhantom) {
        ph.phase = PhantomPhase::Latched;
        let silence = Mk::state(Ef::PHANTOMS_EMBRACE_DEBUFF, ModFlags::SILENCED);
        // The phantom holds on as long as the silence does: it is resisted once, here, where it latches.
        ph.ticks_left =
            self.resisted_ticks_on(ph.target, Some(ph.owner), silence.kind, ph.ticks_left);
        self.apply_modifier(
            ApplyCtx::fixed(ph.target),
            silence.input(Some(ph.owner), Ab::PHANTOMS_EMBRACE, Some(ph.ticks_left)),
        );
        self.ensure_stats(ph.target);
    }

    pub fn heal_ink_swell_ally(&mut self, blow: &Landed) {
        let dotaoss_sim::game::HitEffect::InkSwellHeal { ally, heal_bp } = blow.effect else {
            return;
        };
        let Some(caster) = blow.source.filter(|_| self.alive(ally)) else {
            return;
        };
        self.heal_from_ability(
            caster,
            ally,
            Ab::INK_SWELL,
            blow.amount(DamageBasis::Raw)
                .ratio(i64::from(heal_bp), i64::from(r::NOMINAL_BP))
                .health(),
        );
    }

    fn ink_swell_hit(
        &self,
        sw: InkSwellState,
        victim: Entity,
        damage: i32,
    ) -> Option<dotaoss_sim::game::Hit> {
        if damage <= 0 {
            return None;
        }
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let bonus = self.lv_int(sw.caster, &d.shard_bonus_damage_pct, lvl);
        let heal = self.lv_int(sw.caster, &d.shard_heal_pct, lvl);
        let heal_bp = if self.is_hero(victim) {
            heal * 100
        } else {
            heal * self.lv_talented(sw.caster, &d.shard_creep_penalty, lvl).0 / 10
        };
        let mut hit = dotaoss_sim::game::Hit::spell_damage(
            Some(sw.caster),
            dotaoss_core::Credit::Ability(Ab::INK_SWELL),
            victim,
            damage * (100 + bonus) / 100,
            Dk::Magical,
        )
        .with_origin(sw.origin);
        if heal_bp > 0 {
            hit.effect = dotaoss_sim::game::HitEffect::InkSwellHeal {
                ally: sw.target,
                heal_bp,
            };
        }
        Some(hit)
    }

    fn ink_swell_damage(&mut self, sw: InkSwellState, victim: Entity, damage: i32) {
        if let Some(hit) = self.ink_swell_hit(sw, victim, damage) {
            self.hits.push_back(hit);
        }
    }

    fn tick_ink_swells(&mut self) {
        retain_state!(self.grimstroke.swells, |sw| self.advance_ink_swell(sw));
    }

    fn advance_ink_swell(&mut self, sw: &mut InkSwellState) -> bool {
        if !self.alive(sw.target) {
            return false;
        }
        let Some(center) = self.pos(sw.target) else {
            return false;
        };
        let lost_buff = !self.has_effect(sw.target, Ef::INK_SWELL_BUFF);
        if !lost_buff {
            sw.remaining_ticks -= 1;
            sw.next_tick_in -= 1;
            if sw.next_tick_in != 0 && sw.remaining_ticks != 0 {
                return true;
            }
        }
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let radius = self.lv_int(sw.caster, &d.radius, lvl);
        let enemies = self.enemy_area_targets(
            sw.caster,
            center,
            dotaoss_sim::game::Radius::aoe(radius),
            true,
        );
        let threshold = self
            .lv_ticks(sw.caster, &d.max_threshold_duration, lvl)
            .max(1);
        if !lost_buff && sw.next_tick_in == 0 {
            let interval = self.lv_ticks(sw.caster, &d.tick_rate, lvl).max(1);
            sw.next_tick_in = interval as u16;
            if enemies.iter().any(|&victim| self.is_hero(victim)) {
                sw.charge_ticks = (sw.charge_ticks + interval).min(threshold);
            }
            for &victim in &enemies {
                self.ink_swell_damage(*sw, victim, self.lv_int(sw.caster, &d.damage_per_tick, lvl));
            }
        }
        if lost_buff || sw.remaining_ticks == 0 {
            if !lost_buff {
                self.remove_effect(sw.target, RemovalReason::Expired, Ef::INK_SWELL_BUFF);
            }
            self.explode_ink_swell(*sw, &enemies, threshold);
            return false;
        }
        true
    }

    fn explode_ink_swell(&mut self, sw: InkSwellState, enemies: &[Entity], threshold: u32) {
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let damage =
            self.lv_int(sw.caster, &d.max_damage, lvl) * sw.charge_ticks as i32 / threshold as i32;
        let stun = self.lv_ticks(sw.caster, &d.max_stun, lvl) * sw.charge_ticks / threshold;
        for &victim in enemies {
            if let Some(hit) = self.ink_swell_hit(sw, victim, damage) {
                self.resolve_single_hit_now(hit);
            }
            if stun > 0 && self.alive(victim) {
                self.lay_stat_mod(victim, Mk::Stunned, sw.caster, Ab::INK_SWELL, stun);
            }
        }
    }

    fn tick_soulbinds(&mut self) {
        let len = self.grimstroke.soulbinds.len();
        for index in (0..len).rev() {
            let mut pair = self.grimstroke.soulbinds[index];
            if self.advance_soulbind(&mut pair) {
                self.grimstroke.soulbinds[index] = pair;
            } else {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            }
        }
    }

    fn advance_soulbind(&mut self, pair: &mut SoulbindPair) -> bool {
        pair.remaining_ticks = pair.remaining_ticks.saturating_sub(1);
        if pair.remaining_ticks == 0
            || !self.alive(pair.primary)
            || !self.entities.contains(pair.caster)
        {
            return false;
        }
        let Some(primary) = self.pos(pair.primary) else {
            return false;
        };
        let d = &GRIMSTROKE_SOUL_CHAIN_V;
        let lvl = usize::from(pair.level);
        let radius = self.lv_int(pair.caster, &d.chain_latch_radius, lvl);
        pair.latch_radius =
            self.resolve_radius(pair.caster, dotaoss_sim::game::Radius::aoe(radius));
        let max_gap = pair
            .latch_radius
            .mul_ratio(self.lv(pair.caster, &d.leash_limit_multiplier, lvl).0, 1000);
        if let Some(secondary) = pair.secondary {
            if self.alive(secondary)
                && !self.is_out_of_world(secondary)
                && !self.is_out_of_world(pair.primary)
                && (self.pos(secondary)).is_some_and(|other| primary.within(other, max_gap))
            {
                return true;
            }
            self.unchain_soulbound(pair, secondary);
            pair.secondary = None;
        }
        if !self.is_out_of_world(pair.primary) {
            self.bind_soulbind_partner(pair, primary, radius);
        }
        true
    }

    #[inline(never)]
    pub fn on_damage_grimstroke(&mut self, blow: &Landed) {
        self.heal_ink_swell_ally(blow);
        // Only what his abilities deal leaves a trail: no attack, no item, and no cast without
        // damage does (measured on build 7029).
        if blow.is_ability_damage()
            && !blow.attack
            && blow.amount > 0
            && !blow.removal
            && let Some(by) = blow.source
        {
            self.apply_ink_trail(by, blow.target);
        }
    }

    /// Cleans up Grimstroke runtime state across Death, Reincarnation, Reset, and Despawn.
    #[inline(never)]
    pub fn teardown_grimstroke(&mut self, entity: Entity, full: bool) {
        if full {
            self.grimstroke.strokes.retain(|w| w.owner != entity);
        }
        self.teardown_phantoms(entity, full);
        self.grimstroke
            .swells
            .retain(|s| s.target != entity && (!full || s.caster != entity));
        self.teardown_soulbinds(entity, full);
        if full {
            let mut drop_portraits = Vec::new();
            self.grimstroke.portraits.retain(|p| {
                let drop = p.owner == entity || p.illusion == entity;
                if drop {
                    drop_portraits.push(*p);
                }
                !drop
            });
            for p in drop_portraits {
                if p.illusion != entity && self.entities.contains(p.illusion) {
                    self.despawn(p.illusion);
                }
            }
        }
    }
    fn teardown_phantoms(&mut self, entity: Entity, full: bool) {
        for index in (0..self.grimstroke.phantoms.len()).rev() {
            let mut ph = self.grimstroke.phantoms[index];
            if ph.phantom == entity || (full && ph.owner == entity) {
                self.grimstroke.phantoms.remove(index);
                if ph.phase == PhantomPhase::Latched {
                    self.remove_phantom_debuff(ph.target, ph.owner);
                }
                if ph.phantom != entity && self.entities.contains(ph.phantom) {
                    self.despawn(ph.phantom);
                }
            } else if ph.target == entity && !matches!(ph.phase, PhantomPhase::Returning { .. }) {
                self.return_phantom(&mut ph, true);
                self.grimstroke.phantoms[index] = ph;
            }
        }
    }

    fn teardown_soulbinds(&mut self, entity: Entity, full: bool) {
        for index in (0..self.grimstroke.soulbinds.len()).rev() {
            let pair = self.grimstroke.soulbinds[index];
            if pair.primary == entity || (full && pair.caster == entity) {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            } else if pair.secondary == Some(entity) {
                self.grimstroke.soulbinds[index].secondary = None;
                self.unchain_soulbound(&pair, entity);
            }
        }
    }
}
