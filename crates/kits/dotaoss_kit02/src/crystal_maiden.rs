use dotaoss_core::heroes::crystal_maiden::stats;
use dotaoss_core::{ModifierKind as Mk, Stat, facing_towards, kind_def, point_ahead, rules as r};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::area_scratch::AreaTargets;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::{
    ActionPhase, ActionState, AreaQuery, CastCx, CastResult, GlacialGuardChunk, Level,
    MAX_GLACIAL_GUARD_CHUNKS, Modifier, Pierce, PushKind, RemovalReason, StatBuff, WENT_OFF, World,
    cm_stat_buff, freezing_field_mod, frostbite_mod, glacial_guard_barrier, push_bounded,
};

#[dotaoss_derive::kit(CrystalMaidenKit)]
impl World {
    pub fn freezing_field_holds(&mut self, caster: Entity, _: Target) -> bool {
        self.alive(caster) && self.has_freezing_field(caster)
    }

    fn is_own_clone(&self, cm: Entity, u: Entity) -> bool {
        self.alive(u)
            && self.modifiers.get(u).is_some_and(|m| {
                m.active().any(|h| {
                    h.source == Some(cm) && matches!(h.kind, Mk::CrystalCloneStatue { .. })
                })
            })
    }

    fn blast(&mut self, cm: Entity, at: Vec2, rad: Fixed, ab: Ab, dmg: i32) -> AreaTargets {
        let Some(side) = self.team.get(cm).copied() else {
            return self.area_scratch.take();
        };
        let enemies = self.area_targets(AreaQuery::enemies(side, at, rad, Pierce::NoBkb));
        for &v in &enemies {
            self.magic_hit(cm, ab, v, dmg);
        }
        for e in self.positioned_within(at, rad) {
            if self.is_own_clone(cm, e) {
                self.magic_hit(cm, ab, e, dmg);
            }
        }
        enemies
    }

    /// Q — Crystal Nova: instant Magical AoE damage, MS/AS slow, and `6.0s` flying vision.
    pub fn cast_crystal_nova(&mut self, cast: CastCx) -> CastResult {
        let (cm, lvl, target) = (cast.caster, cast.level, cast.target);
        assert!(lvl <= r::CRYSTAL_NOVA_MOVE_SLOW_PCT.len());
        let (Target::Pos(at), Some(side)) = (target, self.team.get(cm).copied()) else {
            return None;
        };
        if !self.alive(cm) {
            return None;
        }
        let ru = self.ability_reach_units(cm, Ab::CRYSTAL_NOVA, r::CRYSTAL_NOVA_RADIUS);
        let dmg = self.talented(cm, r::CRYSTAL_NOVA_DAMAGE_VALUE, lvl).trunc();
        let debuff = StatBuff {
            effect: Ef::CRYSTAL_NOVA,
            buff: self.laid_buff(stats::crystal_nova_buff, cm, lvl, 1),
            undispellable: false,
        };
        for v in self.blast(cm, at, r::units(ru), Ab::CRYSTAL_NOVA, dmg) {
            self.put_cm(
                v,
                debuff,
                cm,
                Ab::CRYSTAL_NOVA,
                r::CRYSTAL_NOVA_DURATION_TICKS,
            );
        }
        self.add_fow_viewer(side, at, ru, r::CRYSTAL_NOVA_VISION_TICKS);
        WENT_OFF
    }

    /// W — Frostbite: unit-target enemy (or own Crystal Clone) root, disarm, True Sight, and DoT.
    pub fn cast_frostbite(&mut self, cast: CastCx) -> CastResult {
        let (cm, lvl, target) = (cast.caster, cast.level, cast.target);
        let range = self.ability_cast_range(cm, Ab::FROSTBITE, (lvl + 1) as u8, false);
        if let Target::Unit(id) = target
            && let Some(c) = self.of_wire(id)
            && self.is_own_clone(cm, c)
            && self.within_reach(
                cm,
                c,
                r::units(self.reach_of(cm, range) + r::CAST_RANGE_MOTION_BUFFER),
            )
        {
            self.apply_frostbite(cm, c, lvl);
            return WENT_OFF;
        }
        let r = self.resolve_ability_unit_target(cm, Ab::FROSTBITE, target, Some(range), false);
        let Some((on, false)) = r else { return None };
        self.apply_frostbite(cm, on, lvl);
        WENT_OFF
    }

    pub fn apply_frostbite(&mut self, cm: Entity, on: Entity, lvl: usize) {
        if !self.alive(on) || self.is_spell_blocked(on, false) {
            return;
        }
        let dur = self
            .talented(cm, r::FROSTBITE_DURATION_VALUE, lvl)
            .secs()
            .ticks();
        let creep = self.kind.get(on).is_some_and(|&k| kind_def(k).creep)
            && !self.is_ancient(on)
            && !self.is_hero_or_creep_hero(on);
        let td = dotaoss_core::frostbite_tick_damage(creep);
        self.put_cm(on, frostbite_mod(td, self.tick), cm, Ab::FROSTBITE, dur);
    }

    /// Ticks Frostbite every `0.25s` (`elapsed * 4 / 30`, alternating `8`/`7` ticks at 30 Hz).
    pub fn tick_frostbite(&mut self, on: Entity, m: Modifier) {
        let Mk::Frostbite {
            tick_damage: td,
            beats_done: done,
            since,
        } = m.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        let due = dotaoss_core::frostbite_beats_due(elapsed, m.ticks_left == Some(1));
        if !self.alive(on) || due <= done {
            return;
        }
        let dmg = td.saturating_mul(i32::from(due - done));
        if !self.is_spell_blocked(on, false) && dmg > 0 {
            self.push_spell_hit(m.source, Ab::FROSTBITE, on, dmg, Dk::Magical);
        }
        if let Some(mods) = self.modifiers.get_mut(on)
            && let Some(h) = mods
                .iter_mut()
                .find(|h| h.kind == m.kind && h.source == m.source)
            && let Mk::Frostbite { beats_done, .. } = &mut h.kind
        {
            *beats_done = due;
        }
    }

    /// Innate Glacial Guard: converts `(30 + 2*lvl + 20?)%` of mana spent into an `8.0s` barrier.
    pub fn on_ability_mana_spent_glacial_guard(&mut self, cm: Entity, mana: i32) {
        let is_cm =
            self.is_non_illusion_hero(cm) && self.has_ability_or_innate(cm, Ab::GLACIAL_GUARD);
        if mana <= 0 || !is_cm || !self.alive(cm) || !self.passive_active(cm, Ab::GLACIAL_GUARD) {
            return;
        }
        let base = self
            .talented(cm, r::GLACIAL_GUARD_MANA_MULTIPLIER_VALUE, 0)
            .trunc();
        let pct = dotaoss_core::glacial_guard_barrier_pct(
            base,
            self.level.get(cm).map_or(1, |Level(l)| *l),
        );
        let add = dotaoss_core::glacial_guard_barrier_amount(mana, pct);
        if add <= 0 {
            return;
        }
        let dur = r::GLACIAL_GUARD_BARRIER_TICKS;
        self.sync_glacial_guard_owner(cm);
        push_bounded(
            &mut self.crystal_maiden.barrier_chunks,
            MAX_GLACIAL_GUARD_CHUNKS,
            GlacialGuardChunk {
                owner: cm,
                remaining: add,
                expires_at: self.tick.saturating_add(dur),
            },
        );
        let total: i32 = self
            .crystal_maiden
            .barrier_chunks
            .iter()
            .filter(|chunk| chunk.owner == cm)
            .map(|chunk| chunk.remaining)
            .sum();
        self.remove_effect(cm, RemovalReason::Replaced, Ef::CRYSTAL_NOVA_BARRIER);
        self.put_modifier(
            cm,
            Modifier::new(
                glacial_guard_barrier(total),
                Some(cm),
                Some(Inflictor::Ability(Ab::GLACIAL_GUARD)),
                Some(dur),
            ),
        );
        self.ensure_stats(cm);
    }

    fn sync_glacial_guard_owner(&mut self, cm: Entity) {
        let now = self.tick;
        let mod_rem = self.alive(cm).then(|| {
            self.modifiers.get(cm).and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    Mk::Barrier {
                        effect: Ef::CRYSTAL_NOVA_BARRIER,
                        remaining,
                        ..
                    } => Some(remaining),
                    _ => None,
                })
            })
        });
        let Some(Some(mod_remaining)) = mod_rem else {
            self.crystal_maiden
                .barrier_chunks
                .retain(|chunk| chunk.owner != cm);
            return;
        };
        let chunk_sum: i32 = self
            .crystal_maiden
            .barrier_chunks
            .iter()
            .filter(|chunk| chunk.owner == cm)
            .map(|chunk| chunk.remaining)
            .sum();
        let mut absorbed = chunk_sum.saturating_sub(mod_remaining);
        self.crystal_maiden.barrier_chunks.retain_mut(|chunk| {
            if chunk.owner != cm {
                return true;
            }
            if absorbed > 0 {
                let take = absorbed.min(chunk.remaining);
                chunk.remaining -= take;
                absorbed -= take;
            }
            chunk.remaining > 0 && now < chunk.expires_at
        });
        let new_sum: i32 = self
            .crystal_maiden
            .barrier_chunks
            .iter()
            .filter(|chunk| chunk.owner == cm)
            .map(|chunk| chunk.remaining)
            .sum();
        if new_sum <= 0 {
            self.remove_effect(cm, RemovalReason::Expired, Ef::CRYSTAL_NOVA_BARRIER);
            self.ensure_stats(cm);
        } else if new_sum != mod_remaining
            && let Some(mods) = self.modifiers.get_mut(cm)
            && let Some(held) = mods
                .iter_mut()
                .find(|h| h.kind.effect_id() == Ef::CRYSTAL_NOVA_BARRIER)
            && let Mk::Barrier { remaining, .. } = &mut held.kind
        {
            *remaining = new_sum;
        }
    }

    fn tick_glacial_guard_chunks(&mut self) {
        if self.crystal_maiden.barrier_chunks.is_empty() {
            return;
        }
        let mut owners: Vec<Entity> = Vec::new();
        for chunk in &self.crystal_maiden.barrier_chunks {
            if !owners.contains(&chunk.owner) {
                owners.push(chunk.owner);
            }
        }
        for owner in owners {
            self.sync_glacial_guard_owner(owner);
        }
    }

    pub fn freezing_field_begins(&mut self, cast: CastCx) -> CastResult {
        let cm = cast.caster;
        if !self.alive(cm) {
            return None;
        }
        let lvl = self.learned_rank(cm, Ab::FREEZING_FIELD)?.min(2);
        let dmg = self
            .talented(cm, r::FREEZING_FIELD_DAMAGE_VALUE, lvl)
            .trunc();
        let scepter = self.has_scepter(cm);
        let kind = freezing_field_mod(lvl as u8, self.tick, scepter, dmg);
        self.crystal_maiden
            .freezing_field_dwell
            .retain(|d| d.caster != cm);
        self.put_cm(
            cm,
            kind,
            cm,
            Ab::FREEZING_FIELD,
            r::FREEZING_FIELD_CHANNEL_TICKS,
        );
        if scepter {
            let stop_cd = self.ability_cooldown(cm, Ab::FREEZING_FIELD_STOP, 1);
            if let Some(book) = self.abilities.get_mut(cm)
                && let Some(slot) = book
                    .slots
                    .iter_mut()
                    .find(|slot| slot.id == Ab::FREEZING_FIELD_STOP)
            {
                slot.cooldown = stop_cd;
            }
        }
        self.ensure_stats(cm);
        WENT_OFF
    }

    pub fn freezing_field_ends(&mut self, cm: Entity, _: Target) {
        self.remove_modifiers_where(cm, dotaoss_sim::game::RemovalReason::Replaced, |h| {
            matches!(h.kind, Mk::FreezingField { .. })
        });
        self.crystal_maiden
            .freezing_field_dwell
            .retain(|d| d.caster != cm);
    }

    pub fn cast_freezing_field_stop(&mut self, cast: CastCx) -> CastResult {
        let cm = cast.caster;
        if !self.has_freezing_field(cm) {
            return None;
        }
        self.freezing_field_ends(cm, Target::None);
        if let Some(a) = self.action.get(cm)
            && let ActionState::CastAbility {
                slot,
                phase: ActionPhase::During { .. },
                ..
            } = a.state
            && self.ability_in(cm, slot) == Ab::FREEZING_FIELD
        {
            self.cancel_action(cm);
        }
        WENT_OFF
    }

    pub fn tick_freezing_field(&mut self, cm: Entity, m: Modifier) {
        let Mk::FreezingField {
            level,
            since,
            explosions_done: mut done,
            scepter,
            damage: dmg,
        } = m.kind
        else {
            return;
        };
        if !self.alive(cm)
            || (scepter && (self.channel_held(cm) || self.silenced(cm) || self.feared(cm)))
        {
            self.freezing_field_ends(cm, Target::None);
            return;
        }
        let (Some(at), Some(side)) = (self.pos(cm), self.team.get(cm).copied()) else {
            return;
        };
        let idx = usize::from(level).min(2);
        self.apply_freezing_field_debuffs(cm, at, side, idx, scepter);
        if m.ticks_left == Some(1) {
            self.crystal_maiden
                .freezing_field_dwell
                .retain(|d| d.caster != cm);
        }
        let val = r::FREEZING_FIELD_SCEPTER_BONUS_EXPLOSIONS_VALUE;
        let bonus = if scepter {
            self.talented(cm, val, idx).trunc()
        } else {
            0
        };
        let due =
            dotaoss_core::freezing_field_explosions_due(self.tick.saturating_sub(since), bonus);
        if due <= done {
            return;
        }
        let exp_r = self.ability_reach(cm, Ab::FREEZING_FIELD, r::FREEZING_FIELD_EXPLOSION_RADIUS);
        let min_d = r::FREEZING_FIELD_MIN_DIST;
        let max_d = self.ability_reach_units(cm, Ab::FREEZING_FIELD, r::FREEZING_FIELD_MAX_DIST);
        let span = (max_d - min_d).max(1) as u32;
        let mut choice = self.spell_choice(cm, 0);
        while done < due {
            let off = choice.below(16_384) as u16;
            let brads = (u16::from(done % 4) * 16_384).wrapping_add(off);
            let dist = min_d + choice.below(span) as i32;
            let spot = point_ahead(at, Angle { brads }, r::units(dist));
            self.emit_channel_spot_landed(Inflictor::Ability(Ab::FREEZING_FIELD), cm, spot);
            self.blast(cm, spot, exp_r, Ab::FREEZING_FIELD, dmg);
            done += 1;
        }
        if let Some(mods) = self.modifiers.get_mut(cm)
            && let Some(h) = mods
                .iter_mut()
                .find(|h| matches!(h.kind, Mk::FreezingField { .. }))
            && let Mk::FreezingField {
                explosions_done, ..
            } = &mut h.kind
        {
            *explosions_done = done;
        }
    }

    fn apply_freezing_field_debuffs(
        &mut self,
        cm: Entity,
        at: Vec2,
        side: Team,
        idx: usize,
        scepter: bool,
    ) {
        let enemies = self.area_targets(AreaQuery::enemies(
            side,
            at,
            self.ability_reach(cm, Ab::FREEZING_FIELD, r::FREEZING_FIELD_RADIUS),
            Pierce::NoBkb,
        ));
        let debuff = StatBuff {
            effect: Ef::FREEZING_FIELD_SLOW,
            buff: self.laid_buff(stats::freezing_field_slow_buff, cm, idx, 1),
            undispellable: false,
        };
        let slow_dur = r::FREEZING_FIELD_SLOW_TICKS;
        for &v in &enemies {
            self.put_cm(v, debuff, cm, Ab::FREEZING_FIELD, slow_dur);
        }
        if scepter && let Some(fb) = self.learned_rank(cm, Ab::FROSTBITE) {
            let d = self.talented(cm, r::FREEZING_FIELD_FROSTBITE_DELAY_VALUE, 0);
            let lim = if d.0 > 0 { d.secs().ticks() as u16 } else { 0 };
            if lim > 0 {
                // `u16::MAX` marks enemies already Frostbitten during this cast (once per cast).
                let dwell = &mut self.crystal_maiden.freezing_field_dwell;
                dwell.retain(|e| {
                    e.caster != cm || e.ticks_inside == u16::MAX || enemies.contains(&e.target)
                });
                let mut due = Vec::new();
                for &target in &enemies {
                    let entry = match dwell
                        .iter_mut()
                        .find(|e| e.caster == cm && e.target == target)
                    {
                        Some(entry) => entry,
                        None => {
                            dwell.push(dotaoss_sim::game::FreezingFieldDwell {
                                caster: cm,
                                target,
                                ticks_inside: 0,
                            });
                            dwell.last_mut().expect("pushed")
                        }
                    };
                    if entry.ticks_inside != u16::MAX {
                        entry.ticks_inside = entry.ticks_inside.saturating_add(1);
                        if entry.ticks_inside >= lim {
                            entry.ticks_inside = u16::MAX;
                            due.push(target);
                        }
                    }
                }
                for v in due {
                    self.apply_frostbite(cm, v, fb);
                }
            }
        }
    }

    /// D (Shard) — Crystal Clone: disjoints, slides `275` units over `0.3s`, leaves `150` HP clone.
    pub fn cast_crystal_clone(&mut self, cast: CastCx) -> CastResult {
        let (cm, target) = (cast.caster, cast.target);
        if !self.alive(cm) || !self.has_shard(cm) {
            return None;
        }
        let (Some(from), Some(side)) = (self.pos(cm), self.team.get(cm).copied()) else {
            return None;
        };
        let brads = match target {
            Target::Pos(aim) if aim != from => facing_towards(from, aim).brads,
            _ => self.transform.get(cm).map_or(0, |t| t.facing.brads),
        };
        self.disjoint(cm);
        let clone = self.spawn_body(&dotaoss_core::CRYSTAL_CLONE_UNIT, side, from);
        self.give_hull(clone, &dotaoss_core::CRYSTAL_CLONE_UNIT);
        let radius =
            self.ability_reach_units(cm, Ab::CRYSTAL_CLONE, r::CRYSTAL_CLONE_FROSTBITE_RADIUS);
        let dur = r::CRYSTAL_CLONE_DURATION_TICKS;
        let statue = Mk::CrystalCloneStatue {
            radius,
            frostbite_level: self.carried_level(cm, Ab::FROSTBITE),
        };
        self.put_cm(clone, statue, cm, Ab::CRYSTAL_CLONE, dur);
        self.put_cm(clone, Mk::TimedLife, cm, Ab::CRYSTAL_CLONE, dur);
        self.ensure_stats(clone);
        let to = point_ahead(
            from,
            Angle { brads },
            r::units(r::CRYSTAL_CLONE_HOP_DISTANCE),
        );
        let mut push = self
            .push_from(
                cm,
                Inflictor::Ability(Ab::CRYSTAL_CLONE),
                [from, dotaoss_core::clamp_to_map(to)],
                Fixed::ZERO,
            )
            .in_arc(self.tick, u32::from(r::CRYSTAL_CLONE_HOP_TICKS), 0, 0, None);
        push.kind = PushKind::Displace;
        self.start_forced_motion(cm, push);
        WENT_OFF
    }

    /// Shatters a Crystal Clone statue (on death or expiry), Frostbiting enemies in radius.
    pub fn shatter_crystal_clone(&mut self, clone: Entity) {
        let Some((cm, radius, fb)) = self.modifiers.get(clone).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                Mk::CrystalCloneStatue {
                    radius,
                    frostbite_level,
                } => Some((h.source?, radius, frostbite_level)),
                _ => None,
            })
        }) else {
            return;
        };
        self.remove_modifiers_where(clone, dotaoss_sim::game::RemovalReason::Consumed, |h| {
            matches!(h.kind, Mk::CrystalCloneStatue { .. })
        });
        if let (Some(at), Some(&side), Some(rank)) =
            (self.pos(clone), self.team.get(cm), fb.checked_sub(1))
        {
            for v in self.area_targets(AreaQuery::enemies(
                side,
                at,
                r::units(radius),
                Pierce::NoBkb,
            )) {
                self.apply_frostbite(cm, v, usize::from(rank));
            }
        }
    }

    /// Per-tick Crystal Maiden update: Arcane Aura and Crystal Clone slide steps.
    #[inline(never)]
    pub fn tick_crystal_maiden(&mut self) {
        self.tick_glacial_guard_chunks();
        self.tick_brilliance_aura();
        if self.crystal_maiden.clone_hops.is_empty() {
            return;
        }
        let hops = std::mem::take(&mut self.crystal_maiden.clone_hops);
        for mut hop in hops {
            let interrupted = self.held(hop.unit)
                || self.held_by_hook(hop.unit)
                || self.push.contains(hop.unit)
                || self.is_out_of_world(hop.unit)
                || self.is_cycloned(hop.unit);
            let Some(delta) = (self.alive(hop.unit) && !interrupted)
                .then(|| hop.next_delta())
                .flatten()
            else {
                continue;
            };
            if delta > 0
                && let Some(pos) = self.pos(hop.unit)
            {
                let to = point_ahead(
                    pos,
                    Angle {
                        brads: hop.dir_brads,
                    },
                    r::units(delta),
                );
                let at = self
                    .landing_clear(hop.unit, to)
                    .then_some(to)
                    .or_else(|| self.open_ground_back(hop.unit, pos, to));
                if let (Some(at), Some(tr)) = (at, self.transform.get_mut(hop.unit)) {
                    tr.step_to(at);
                    self.note_forced_step(hop.unit);
                }
            }
            if hop.step_done < hop.total_ticks {
                self.crystal_maiden.clone_hops.push(hop);
            } else if let Some(at) = self.pos(hop.unit) {
                self.land_forced_move(hop.unit, at);
            }
        }
    }

    /// Applies Arcane Aura (`BRILLIANCE_AURA_EFFECT`) to allied heroes when a living
    /// Crystal Maiden with Arcane Aura learned is present; fast-path returns with zero
    /// allocations when no Crystal Maiden is active.
    fn tick_brilliance_aura(&mut self) {
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::BRILLIANCE_AURA), false);
        let cms: Vec<_> = holders
            .iter()
            .copied()
            .filter_map(|cm| {
                let lvl = self.carried_level(cm, Ab::BRILLIANCE_AURA);
                if lvl == 0 || !self.can_emit_aura(cm) {
                    return None;
                }
                let (at, side) = (self.pos(cm)?, self.team.get(cm).copied()?);
                let prox =
                    self.ability_reach(cm, Ab::BRILLIANCE_AURA, r::BRILLIANCE_AURA_PROX_RADIUS);
                let active = self.passive_active(cm, Ab::BRILLIANCE_AURA);
                Some((cm, lvl, at, side, prox, active))
            })
            .collect();
        self.recycle_entity_snapshot(holders);
        if cms.is_empty() {
            return;
        }
        let inf = Some(Inflictor::Ability(Ab::BRILLIANCE_AURA));
        let allies: Vec<_> = self
            .entities
            .iter()
            .filter(|&a| {
                self.alive(a)
                    && self.reach_takes(dotaoss_core::Reach::Combatants, a)
                    && !self.stats.get(a).is_some_and(|s| s.invulnerable)
            })
            .collect();
        for &a in &allies {
            let Some(&ally_side) = self.team.get(a) else {
                continue;
            };
            let ally_pos = self.pos(a);
            // Live 7029: unbroken emitters (including illusions) strictly outrank Broken emitters,
            // so a Broken real Crystal Maiden never suppresses an unbroken illusion's aura; when
            // all emitters are Broken, the breakable modifier remains muted on the ally.
            let best = cms
                .iter()
                .copied()
                .filter(|&(_, _, _, side, _, _)| side == ally_side)
                .map(|(cm, lvl, at, _, prox, active)| {
                    let near = ally_pos.is_some_and(|p| p.within(at, prox));
                    let regen =
                        dotaoss_core::brilliance_aura_regen_hundredths(usize::from(lvl - 1), near);
                    (active, near, lvl, regen, cm)
                })
                .reduce(|best, cand| {
                    if (cand.0, cand.1, cand.2) > (best.0, best.1, best.2) {
                        cand
                    } else {
                        best
                    }
                });
            if let Some((_, _, _, regen, cm)) = best {
                let kind = cm_stat_buff(
                    Ef::BRILLIANCE_AURA_EFFECT,
                    &[(Stat::ManaRegen, regen)],
                    true,
                );
                let m = kind
                    .modifier(Some(cm), inf, Some(r::AURA_LINGER_TICKS))
                    .with_breakable(true);
                self.apply_modifier(dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(a), m);
            }
        }
    }
}
