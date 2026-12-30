use dotaoss_core::heroes::tidehunter::stats;
use dotaoss_core::{ModifierKind as Mk, Stat, kind_def, point_along, rules as r};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dmg, EffectId as Eff, Inflictor, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::systems::tidehunter::sb;
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, DeadInTheWaterLink, Dispel, DispelPower, GroundWave,
    GushPayload, Hit, InstantAttackSpec, Landed, LeviathanFish, Modifier, Pierce, TrackingPayload,
    TrackingProjectile, WENT_OFF, WavePayload, WaveShape, World, accumulate_kraken_damage,
    is_tide_debuff_inflictor, plain, set_anchor_dragging,
};

#[dotaoss_derive::kit(TidehunterKit)]
impl World {
    fn tide_frame(&self, u: Entity) -> Option<(Vec2, Angle, Team)> {
        let t = self.transform.get(u)?;
        Some((t.pos, t.facing, *self.team.get(u)?))
    }

    fn tide_proj(
        &mut self,
        o: Entity,
        t: Entity,
        spd: i32,
        dj: bool,
        pay: TrackingPayload,
    ) -> bool {
        let (Some((from, _, side)), Some(lp)) = (self.tide_frame(o), self.pos(t)) else {
            return false;
        };
        let p = TrackingProjectile {
            owner: o,
            target: t,
            last_pos: lp,
            speed: spd,
            disjointable: dj,
            payload: pay,
        };
        self.spawn_tracking_projectile(from, side, p);
        true
    }

    fn apply_gush(&mut self, caster: Entity, v: Entity, g: GushPayload) {
        let kept = [g.slow_pct, g.armor_reduction];
        let k = dotaoss_sim::game::StatBuff {
            effect: Eff::TIDEHUNTER_GUSH,
            buff: stats::gush_buff(&dotaoss_core::Laying::unbonused(0).with_kept(&kept)),
            undispellable: false,
        };
        self.tide_mod(v, k, caster, Ab::GUSH, Some(g.duration_ticks));
        self.push_spell_hit(Some(caster), Ab::GUSH, v, g.damage, Dmg::Magical);
    }

    /// Casts Gush: unit-target projectile without Scepter, or ground-targeted line wave with Scepter.
    pub fn cast_gush(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl, target) = (cast.caster, cast.level, cast.target);
        assert!(lvl <= r::GUSH_DAMAGE.len());
        let gush = GushPayload {
            damage: self.talented(c, r::GUSH_DAMAGE_VALUE, lvl).trunc(),
            slow_pct: self.talented(c, r::GUSH_SLOW_VALUE, lvl).trunc(),
            armor_reduction: self.talented(c, r::GUSH_ARMOR_VALUE, lvl).trunc(),
            duration_ticks: r::GUSH_DURATION_TICKS,
        };
        if self.has_scepter(c) {
            let spot = match target {
                Target::Pos(p) => Some(p),
                Target::Unit(w) => self.of_wire(w).and_then(|u| self.pos(u)),
                Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
            };
            let (Some(spot), Some((orig, face, side))) = (spot, self.tide_frame(c)) else {
                return None;
            };
            let (dx, dy, wf) = unit_dir_milli(orig, spot, face);
            let aoe = self.ability_reach_units(c, Ab::GUSH, r::GUSH_SCEPTER_AOE);
            let pay = WavePayload::GushWave { gush };
            let sh = WaveShape::Line { half_width: aoe };
            let (dist, spd) = (r::GUSH_SCEPTER_RANGE, r::GUSH_SCEPTER_SPEED);
            let mut w = GroundWave::new(c, orig, (dx, dy), dist, spd, sh, pay);
            w.vision_radius = aoe;
            self.spawn_ground_wave(wf, side, w);
            return WENT_OFF;
        }
        let rng = Some(r::GUSH_RANGE);
        let Some((on, false)) = self.resolve_ability_unit_target(c, Ab::GUSH, target, rng, false)
        else {
            return None;
        };
        let pay = TrackingPayload::Gush(gush);
        plain(self.tide_proj(c, on, r::GUSH_PROJECTILE_SPEED, true, pay))
    }

    pub fn gush_impact(&mut self, missile: Entity, p: TrackingProjectile) {
        let TrackingPayload::Gush(gush) = p.payload else {
            return;
        };
        if !self.alive(p.target) {
            return;
        }
        let at = self.pos(p.target).unwrap_or(p.last_pos);
        self.emit_projectile_landed(missile, &p, at);
        let source_team = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        if self.is_spell_blocked(p.target, false)
            || self.resolve_projectile_spell_shield(
                missile,
                p.owner,
                p.target,
                Ab::GUSH,
                source_team,
                false,
            )
        {
            return;
        }
        self.apply_gush(p.owner, p.target, gush);
    }

    pub fn apply_gush_wave_hit(&mut self, v: Entity, w: &GroundWave) {
        if let WavePayload::GushWave { gush, .. } = w.payload {
            self.apply_gush(w.owner, v, gush);
        }
    }

    /// Casts Kraken Shell active: doubles passive damage block for 4.0s at the cost of -40% MS.
    pub fn cast_kraken_shell(&mut self, cast: CastCx) -> CastResult {
        let c = cast.caster;
        if !self.alive(c) {
            return None;
        }
        let k = dotaoss_sim::game::StatBuff {
            effect: Eff::TIDEHUNTER_KRAKEN_SHELL_BOOST,
            buff: self.laid_buff(stats::kraken_shell_boost_buff, c, 0, 1),
            undispellable: true,
        };
        let dur = Some(r::KRAKEN_SHELL_ACTIVE_DURATION_TICKS);
        self.tide_mod(c, k, c, Ab::KRAKEN_SHELL, dur);
        WENT_OFF
    }

    /// Tracks damage from player units toward Kraken Shell's Strong Dispel.
    #[inline(never)]
    pub fn on_damage_kraken_shell(&mut self, felt: &[Landed]) {
        for b in felt {
            let t = b.target;
            let lvl = self.carried_level(t, Ab::KRAKEN_SHELL);
            let psrc = b.source.is_some_and(|s| {
                self.foes(s, t)
                    && (self.is_hero(s) || self.owner.contains(s))
                    && matches!(self.team.get(s), Some(Team::Radiant | Team::Dire))
            });
            let ok = b.amount > 0 && !b.removal && !b.fatal && lvl > 0 && psrc;
            if !ok
                || !self.alive(t)
                || self.wears_illusion(t)
                || !self.passive_active(t, Ab::KRAKEN_SHELL)
            {
                continue;
            }
            let idx = usize::from(lvl - 1);
            let (thr, tick) = (
                dotaoss_core::ability_rank_value(&r::KRAKEN_SHELL_CLEANSE_THRESHOLD, idx),
                self.tick,
            );
            let hit = self
                .modifiers
                .get_mut(t)
                .is_some_and(|m| accumulate_kraken_damage(m, b.amount, thr, tick));
            if hit {
                self.dispel(t, Dispel::Debuffs, DispelPower::Strong);
                self.ensure_stats(t);
                let pct = self
                    .talented(t, r::KRAKEN_SHELL_SMASH_ON_PURGE_VALUE, idx)
                    .trunc();
                let slvl = self.carried_level(t, Ab::ANCHOR_SMASH);
                if pct > 0 && slvl > 0 && !b.reflected {
                    self.execute_anchor_smash(t, usize::from(slvl - 1), pct, true);
                }
            }
        }
    }

    pub fn cast_anchor_smash(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        assert!(lvl <= r::ANCHOR_SMASH_BONUS_DAMAGE.len());
        plain(self.execute_anchor_smash(c, lvl, 100, false))
    }

    fn push_anchor_hit(&mut self, c: Entity, t: Entity, dmg: i32, reactive: bool) {
        let share_bp = self.outgoing_damage_amp_bp(Some(c), Dmg::Physical);
        let base = Hit::attack_bonus(
            Some(c),
            dotaoss_core::Credit::Ability(Ab::ANCHOR_SMASH),
            t,
            dmg,
            Dmg::Physical,
            share_bp,
        );
        let base = if reactive {
            base.with_reactive().with_pierces_immunity(true)
        } else {
            base
        };
        self.hits.push_back(Hit {
            attack: true,
            striker: Some(dotaoss_core::Striker::MeleeHero),
            pierces: true,
            ..base
        });
    }

    /// Build 6997: a cast smash performs an attack on each victim, so it can
    /// crit and lifesteal like one; it never misses.
    fn anchor_smash_attack(&mut self, c: Entity, v: Entity, bonus: i32) {
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            bonus_flat_damage: bonus,
            ..InstantAttackSpec::with_procs(
                c,
                v,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ANCHOR_SMASH),
            )
        });
    }

    fn execute_anchor_smash(&mut self, c: Entity, lvl: usize, pct: i32, reactive: bool) -> bool {
        let (Some((at, _, side)), Some(st)) = (
            self.alive(c).then(|| self.tide_frame(c)).flatten(),
            self.stats.get(c).copied(),
        ) else {
            return false;
        };
        let aoe = self.aoe_bonus_of(c);
        let rad = r::units(dotaoss_core::anchor_smash_radius(
            st.attack_range.to_int(),
            aoe,
        ));
        let bonus = dotaoss_core::ability_rank_value(&r::ANCHOR_SMASH_BONUS_DAMAGE, lvl);
        let red = self
            .talented(c, r::ANCHOR_SMASH_REDUCTION_VALUE, lvl)
            .trunc();
        let dur = Some(r::ANCHOR_SMASH_DURATION_TICKS);
        for v in self.area_targets(AreaQuery::enemies(side, at, rad, Pierce::Bkb)) {
            if self.kind.get(v) == Some(&UnitKind::Roshan) {
                continue;
            }
            if !self.is_spell_blocked(v, false) {
                let k = sb(
                    Eff::TIDEHUNTER_ANCHOR_SMASH,
                    &[(Stat::DamagePct, red)],
                    false,
                );
                self.tide_mod(v, k, c, Ab::ANCHOR_SMASH, dur);
            }
            if reactive {
                let roll = st.damage + self.roll_damage(st.damage_spread, st.roll_count) + bonus;
                self.push_anchor_hit(c, v, roll * pct / 100, reactive);
            } else {
                self.anchor_smash_attack(c, v, bonus);
            }
        }
        let bp = self
            .talented(c, r::ANCHOR_SMASH_BUILDING_PCT_VALUE, lvl)
            .trunc();
        if bp > 0 {
            let blds: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&o| {
                    let st_ok = self
                        .kind
                        .get(o)
                        .is_some_and(|&k| kind_def(k).structure && k != UnitKind::Fountain);
                    self.alive(o)
                        && st_ok
                        && self.team.get(o).is_some_and(|&t| t != side)
                        && !self.stats.get(o).is_some_and(|s| s.invulnerable)
                        && self.pos(o).is_some_and(|p| p.within(at, rad))
                })
                .collect();
            for b in blds {
                self.anchor_smash_building((c, b), st, (bonus, red, dur), (bp, pct, reactive));
            }
        }
        true
    }

    fn anchor_smash_building(
        &mut self,
        (caster, building): (Entity, Entity),
        stats: dotaoss_sim::game::Stats,
        (bonus, reduction, dur): (i32, i32, Option<u32>),
        (building_pct, pct, reactive): (i32, i32, bool),
    ) {
        if !self.is_spell_blocked(building, false) {
            let k = sb(
                Eff::TIDEHUNTER_ANCHOR_SMASH,
                &[(Stat::DamagePct, reduction)],
                false,
            );
            self.tide_mod(building, k, caster, Ab::ANCHOR_SMASH, dur);
        }
        if reactive {
            let roll =
                stats.damage + self.roll_damage(stats.damage_spread, stats.roll_count) + bonus;
            self.push_anchor_hit(
                caster,
                building,
                roll * building_pct / 100 * pct / 100,
                true,
            );
        } else {
            self.perform_instant_attack(InstantAttackSpec {
                true_strike: true,
                can_miss: false,
                roll_damage: true,
                bonus_flat_damage: bonus,
                damage_scale_bp: (building_pct.clamp(0, 100) * 100) as u16,
                ..InstantAttackSpec::with_procs(
                    caster,
                    building,
                    dotaoss_core::Credit::Ability(Ab::ANCHOR_SMASH),
                )
            });
        }
    }

    /// Casts Ravage: spawns an expanding tentacle ring that stuns and deals delayed Magical damage.
    pub fn cast_ravage(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level.min(2));
        assert!(lvl < r::RAVAGE_DAMAGE.len());
        let (orig, face, side) = self.tide_frame(c)?;
        let pay = WavePayload::Ravage {
            damage: r::RAVAGE_DAMAGE[lvl],
            stun_ticks: self
                .talented(c, r::RAVAGE_DURATION_VALUE, lvl)
                .secs()
                .ticks(),
        };
        let max_d = self.ability_reach_units(c, Ab::RAVAGE, r::RAVAGE_RADIUS);
        let sh = WaveShape::ExpandingRing;
        let mut w = GroundWave::new(c, orig, (1000, 0), max_d, r::RAVAGE_SPEED, sh, pay);
        let start_r = dotaoss_core::heroes::tidehunter::numbers::RAVAGE_START_RADIUS;
        w.traveled = r::units(start_r).min(r::units(max_d));
        self.spawn_ground_wave(face, side, w);
        WENT_OFF
    }

    pub fn apply_ravage_hit(&mut self, v: Entity, w: &GroundWave) {
        let WavePayload::Ravage { damage, stun_ticks } = w.payload else {
            return;
        };
        let land_at = self.tick.saturating_add(r::RAVAGE_AIR_TIME_TICKS);
        let lift = Mk::RavageStun { damage, land_at };
        // Lift (`modifier_tidehunter_ravage`) lasts the fixed air time and phases while airborne;
        // the full status-resistance-scaled stun sits on `modifier_stunned` (Dota 7.42a build 6997).
        self.tide_mod(
            v,
            lift,
            w.owner,
            Ab::RAVAGE,
            Some(r::RAVAGE_AIR_TIME_TICKS + 1),
        );
        let mut stun = Modifier::new(
            Mk::Stunned,
            Some(w.owner),
            Some(Inflictor::Ability(Ab::RAVAGE)),
            Some(stun_ticks),
        );
        stun.flags
            .set(dotaoss_sim::game::ModifierFlags::SECONDARY_CONTROL, true);
        self.put_modifier(v, stun);
        self.ensure_stats(v);
    }

    pub fn land_ravage_damage(&mut self, v: Entity, src: Option<Entity>, dmg: i32, at: u32) {
        if let Some(mods) = self.modifiers.get_mut(v) {
            for h in mods.iter_mut() {
                if let Mk::RavageStun {
                    damage: ref mut d,
                    land_at,
                    ..
                } = h.kind
                    && land_at == at
                    && *d > 0
                {
                    *d = 0;
                    break;
                }
            }
        }
        if !self.is_spell_blocked(v, false) {
            self.push_spell_hit(src, Ab::RAVAGE, v, dmg, Dmg::Magical);
        }
    }

    /// Casts Dead in the Water (Shard): throws a heavy anchor at an enemy hero.
    pub fn cast_dead_in_the_water(&mut self, cast: CastCx) -> CastResult {
        let (c, target) = (cast.caster, cast.target);
        let rng = Some(r::DEAD_IN_THE_WATER_RANGE);
        let Some((on, false)) =
            self.resolve_ability_unit_target(c, Ab::DEAD_IN_THE_WATER, target, rng, false)
        else {
            return None;
        };
        let pay = TrackingPayload::DeadInTheWater {
            duration_ticks: r::DEAD_IN_THE_WATER_DURATION_TICKS,
        };
        plain(self.tide_proj(c, on, r::DEAD_IN_THE_WATER_PROJECTILE_SPEED, true, pay))
    }

    pub fn dead_in_the_water_impact(&mut self, missile: Entity, p: TrackingProjectile) {
        let TrackingPayload::DeadInTheWater {
            duration_ticks: dur,
        } = p.payload
        else {
            return;
        };
        let v = p.target;
        if !self.alive(v) {
            return;
        }
        let at = self.pos(v).unwrap_or(p.last_pos);
        let inf = Inflictor::Ability(Ab::DEAD_IN_THE_WATER);
        self.emit_projectile_landed(missile, &p, at);
        let source_team = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        if self.is_spell_blocked(v, false)
            || self.resolve_projectile_spell_shield(
                missile,
                p.owner,
                v,
                Ab::DEAD_IN_THE_WATER,
                source_team,
                false,
            )
        {
            return;
        }
        // The leash holds back whoever is about to teleport.
        self.break_teleport(v);
        for old in self.tidehunter.take_victim_anchors(v) {
            self.discard(old);
        }
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        let anchor_at = self.pos(p.owner).map_or(at, |owner_pos| {
            let facing = if owner_pos == at {
                self.facing_of(p.owner)
            } else {
                dotaoss_core::facing_towards(owner_pos, at)
            };
            let offset = dotaoss_core::heroes::tidehunter::numbers::DEAD_IN_THE_WATER_ANCHOR_OFFSET;
            dotaoss_core::clamp_to_map(dotaoss_core::point_ahead(
                owner_pos,
                facing,
                r::units(offset),
            ))
        });
        let anchor = self.spawn_body(&dotaoss_core::DEAD_IN_THE_WATER_ANCHOR, side, anchor_at);
        self.give_hull(anchor, &dotaoss_core::DEAD_IN_THE_WATER_ANCHOR);
        self.give_timed_life(anchor, dur, (Some(p.owner), Some(inf)));
        self.ensure_stats(anchor);
        let cl = r::DEAD_IN_THE_WATER_CHAIN_LENGTH;
        let ms = r::DEAD_IN_THE_WATER_MAX_SPEED;
        let k = Mk::DeadInTheWater {
            max_speed: ms,
            chain_length: cl,
            dragging: false,
        };
        self.tide_mod(v, k, p.owner, Ab::DEAD_IN_THE_WATER, Some(dur));
        let link = DeadInTheWaterLink {
            caster: p.owner,
            victim: v,
            anchor,
            chain_length: cl,
        };
        self.tidehunter.anchors.push(link);
    }

    fn has_catch(&self, u: Entity) -> bool {
        let ok = self
            .def
            .get(u)
            .is_some_and(|d| d.0.innate.contains(&Mk::leviathans_catch(0)));
        !self.wears_illusion(u) && ok
    }

    fn add_catch(&mut self, tide: Entity, delta: u32) {
        if delta > 0 && self.entities.contains(tide) {
            let prev = self
                .modifiers
                .get(tide)
                .map_or(0, |m| m.count_of(Mk::leviathans_catch));
            let k = Mk::leviathans_catch(prev.saturating_add(delta));
            self.tide_mod(tide, k, tide, Ab::LEVIATHANS_CATCH, None);
        }
    }

    /// Spawns a Leviathan's Catch fish when an enemy real hero dies to Tidehunter or under his debuffs.
    #[inline(never)]
    pub fn on_hero_death_tidehunter(
        &mut self,
        fall: &dotaoss_sim::game::FallenBody,
        credited: Option<Entity>,
        killer: Option<Entity>,
    ) {
        let fallen = fall.body;
        let (Some(fpos), Some(fside)) = (
            self.is_primary_hero(fall.root)
                .then(|| self.pos(fallen))
                .flatten(),
            self.team.get(fallen).copied(),
        ) else {
            return;
        };
        let mut eligible = Vec::new();
        let mut add = |c: Entity| {
            let enemy = self.team.get(c).is_some_and(|&t| t != fside);
            if self.entities.contains(c) && self.has_catch(c) && enemy && !eligible.contains(&c) {
                eligible.push(c);
            }
        };
        for c in [credited, killer].into_iter().flatten() {
            add(c);
        }
        if let Some(mods) = self.modifiers.get(fallen) {
            for h in mods.active() {
                if let Some(src) = h.source.filter(|_| is_tide_debuff_inflictor(h.inflictor)) {
                    add(src);
                }
            }
        }
        let max_d = r::units(r::LEVIATHANS_CATCH_MAX_SPAWN_DISTANCE);
        for tide in eligible {
            let side = self.team.get(tide).copied().unwrap_or(Team::Neutral);
            let pos = self.pos(tide).map_or(fpos, |tp| {
                if fpos.within(tp, max_d) {
                    fpos
                } else {
                    point_along(fpos, tp, max_d)
                }
            });
            let fish = self.spawn_body(&dotaoss_core::LEVIATHANS_CATCH_FISH, side, pos);
            self.give_timed_life(
                fish,
                r::LEVIATHANS_CATCH_FISH_DURATION_TICKS,
                (Some(tide), Some(Inflictor::Ability(Ab::LEVIATHANS_CATCH))),
            );
            self.ensure_stats(fish);
            self.tidehunter.fish.push(LeviathanFish {
                owner: tide,
                entity: fish,
            });
        }
    }

    /// Per-tick maintenance: anchor leash dragging/cleanup, even-level Catch stacks, and fish pickup.
    #[inline(never)]
    pub fn tick_tidehunter(&mut self) {
        for l in std::mem::take(&mut self.tidehunter.anchors) {
            let has_mod = self.modifiers.get(l.victim).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, Mk::DeadInTheWater { .. }))
            });
            if !self.alive(l.anchor) {
                self.remove_stat_modifiers_where(
                    l.victim,
                    dotaoss_sim::game::RemovalReason::Replaced,
                    |h| matches!(h.kind, Mk::DeadInTheWater { .. }),
                );
            } else if !(self.alive(l.victim) && has_mod) {
                self.discard(l.anchor);
            } else {
                if let (Some(vp), Some(ap)) = (self.pos(l.victim), self.pos(l.anchor)) {
                    let lim = r::units(l.chain_length);
                    let drag = !vp.within(ap, lim);
                    if drag && let Some(t) = self.transform.get_mut(l.anchor) {
                        t.step_to(point_along(vp, ap, lim));
                    }
                    if let Some(m) = self.modifiers.get_mut(l.victim) {
                        set_anchor_dragging(m, drag);
                    }
                }
                self.tidehunter.anchors.push(l);
            }
        }
        let mut gains = Vec::new();
        for h in self.kit_carrying_heroes() {
            if self.has_catch(h) {
                let lvl = self.level.get(h).map_or(1, |l| l.0);
                let d = self.tidehunter.advance_even_pairs(h, lvl);
                if d > 0 {
                    gains.push((h, d));
                }
            }
        }
        for (h, d) in gains {
            self.add_catch(h, d);
        }
        let pickup = r::units(r::LEVIATHANS_CATCH_PICKUP_RADIUS);
        for f in std::mem::take(&mut self.tidehunter.fish) {
            if !self.alive(f.entity) {
                continue;
            }
            let near = self
                .pos(f.owner)
                .zip(self.pos(f.entity))
                .is_some_and(|(o, p)| o.within(p, pickup));
            if self.alive(f.owner) && near {
                self.discard(f.entity);
                self.add_catch(f.owner, 1);
            } else {
                self.tidehunter.fish.push(f);
            }
        }
    }
}
