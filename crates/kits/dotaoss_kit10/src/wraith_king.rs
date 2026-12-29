use dotaoss_core::heroes::wraith_king::data::{
    SKELETON_KING_BONE_GUARD_V as BONE_GUARD_V, SKELETON_KING_HELLFIRE_BLAST_V as HELLFIRE_BLAST_V,
    SKELETON_KING_MORTAL_STRIKE_V as MORTAL_STRIKE_V,
    SKELETON_KING_REINCARNATION_V as REINCARNATION_V,
    SKELETON_KING_VAMPIRIC_SPIRIT_V as VAMPIRIC_SPIRIT_V,
};
use dotaoss_core::heroes::wraith_king::{
    MAX_RISING_GUARDS, MAX_SKELETONS_PER_OWNER, SKELETON_WARRIOR_REINCARNATED_UNIT,
    SKELETON_WARRIOR_UNIT,
};
use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, kind_def, point_ahead, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Period, Target,
    UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::modifiers::ApplyCtx;
use dotaoss_sim::game::systems::wraith_king::{
    MAX_WRAITH_AURA_ENTRIES, RisingGuard, WraithAuraLinger,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, Landed, Level, Modifier, ModifierAllegiance,
    ModifierExtra, Prefer, Radius, RemovalReason, StatBonus, UnitOrder, WENT_OFF, World, plain,
    push_bounded, retain_state, wire_id,
};

#[dotaoss_derive::kit(WraithKingKit)]
impl World {
    /// Q — Wraithfire Blast: homing projectile dealing Magical damage, stun, and slow + DoT,
    /// ordering Wraith King's living skeletons to attack the target with bonus AS/MS.
    pub fn cast_wraithfire_blast(&mut self, cast: CastCx) -> CastResult {
        let (wk, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        self.fire_wraithfire_blast(wk, uc.target, lvl);
        WENT_OFF
    }

    pub fn fire_wraithfire_blast(&mut self, wk: Entity, on: Entity, lvl: usize) {
        let speed = self.lv_int(wk, &HELLFIRE_BLAST_V.blast_speed, lvl);
        let dmg = self.lv_int(wk, &HELLFIRE_BLAST_V.damage, lvl);
        let stun = self.lv_ticks(wk, &HELLFIRE_BLAST_V.blast_stun_duration, lvl) as u16;
        let dot_ticks = self.lv_ticks(wk, &HELLFIRE_BLAST_V.blast_dot_duration, lvl);
        let dot_dmg = self.lv_int(wk, &HELLFIRE_BLAST_V.blast_dot_damage, lvl);
        let dot_mod = Mk::periodic(
            Ef::WRAITHFIRE_BLAST_DOT,
            Period::SECOND,
            dot_dmg,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::of(
                self.laid_stat(Ef::WRAITHFIRE_BLAST_DOT, wk, lvl).delta,
            ),
            ModFlags::NONE,
        );
        self.spawn_spell_projectile(
            wk,
            on,
            Ab::WRAITHFIRE_BLAST,
            speed,
            true,
            dmg,
            Dk::Magical,
            stun,
            Some(dot_mod),
            dot_ticks,
            0,
            false,
            true,
        );
        let buff_ticks = u32::from(stun).saturating_add(dot_ticks).max(30);
        let skel_buff = self.laid_mod(Ef::WRAITHFIRE_BLAST_SKELETON_BUFF, wk, lvl);
        let to = self.pos(on).unwrap_or(Vec2::ZERO);
        for skel in self.wk_skeletons_of(wk) {
            self.lay_mod(skel, skel_buff, wk, Ab::WRAITHFIRE_BLAST, buff_ticks);
            self.set_target(skel, on);
            self.set_order(
                skel,
                UnitOrder::Attack {
                    target: on,
                    last_seen: to,
                },
            );
            self.ensure_stats(skel);
        }
    }

    fn wk_skeletons_of(&self, wk: Entity) -> Vec<Entity> {
        self.timed_summons
            .iter()
            .filter(|s| s.owner == wk && s.ability == Ab::BONE_GUARD && self.alive(s.entity))
            .filter(|s| {
                self.modifiers.get(s.entity).is_some_and(|m| {
                    m.active().any(|h| {
                        matches!(
                            h.kind,
                            Mk::BoneGuardSummon {
                                respawn_ticks: 0,
                                ..
                            }
                        )
                    })
                })
            })
            .map(|s| s.entity)
            .collect()
    }

    /// Current Bone Guard skeleton charges on `wk`.
    pub fn bone_guard_charges(&self, wk: Entity) -> u16 {
        self.modifiers
            .get(wk)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::BONE_GUARD,
                        stacks,
                        ..
                    } => Some(stacks),
                    Mk::Counter {
                        effect: Ef::BONE_GUARD,
                        count,
                    } => Some(count.min(u32::from(u16::MAX)) as u16),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    fn set_bone_guard_state(&mut self, wk: Entity, charges: u16, half_creep: u16) {
        if charges == 0 && half_creep == 0 {
            self.remove_effect(wk, RemovalReason::Consumed, Ef::BONE_GUARD);
            return;
        }
        let kind = Mk::stacks_mod(
            Ef::BONE_GUARD,
            CoreDispel::No,
            charges,
            half_creep.max(1),
            StatDelta::ZERO,
        );
        self.apply_ability_mod(wk, kind, Some(wk), Ab::BONE_GUARD, None);
    }

    /// W — Bone Guard: consumes all skeleton charges (plus L20 `min_skeleton_spawn`) to summon
    /// Skeleton Warriors that inherit Vampiric Spirit lifesteal and reincarnate once 3.0s after dying.
    pub fn cast_bone_guard(&mut self, cast: CastCx) -> CastResult {
        let (wk, lvl) = (cast.caster, cast.level);
        if !self.alive(wk) {
            return None;
        }
        let center = self.pos(wk)?;
        let charges = i32::from(self.bone_guard_charges(wk));
        let min_spawn = self.lv_int(wk, &BONE_GUARD_V.min_skeleton_spawn, lvl);
        // Dota 7.42a build 6997: Bone Guard is castable at 0 charges (spends mana and goes on
        // cooldown even when 0 skeletons spawn).
        let count = charges
            .saturating_add(min_spawn)
            .clamp(0, i32::from(MAX_SKELETONS_PER_OWNER)) as u16;
        self.set_bone_guard_state(wk, 0, 0);
        push_bounded(
            &mut self.wraith_king.rising,
            MAX_RISING_GUARDS,
            RisingGuard {
                wk,
                level: lvl as u8,
                center,
                count,
                risen: 0,
                wait: 0,
            },
        );
        self.raise_bone_guards();
        WENT_OFF
    }

    /// Raises the skeletons whose turn has come: a Bone Guard's rise one after another.
    fn raise_bone_guards(&mut self) {
        retain_state!(self.wraith_king.rising, |guard| {
            if guard.wait > 0 {
                guard.wait -= 1;
            }
            if guard.wait == 0 && guard.risen < guard.count {
                let lvl = usize::from(guard.level);
                self.spawn_wk_skeleton(
                    guard.wk,
                    guard.center,
                    lvl,
                    (guard.risen, guard.count),
                    None,
                );
                guard.risen += 1;
                guard.wait = self
                    .lv_ticks(guard.wk, &BONE_GUARD_V.spawn_interval, lvl)
                    .clamp(1, u32::from(u16::MAX)) as u16;
            }
            guard.risen < guard.count
        });
    }

    /// Spawns a skeleton of `wk`'s in its place of the ring round `center`: which one, of how many.
    fn spawn_wk_skeleton(
        &mut self,
        wk: Entity,
        center: Vec2,
        lvl: usize,
        (place, count): (u16, u16),
        attack_target: Option<Entity>,
    ) {
        let dur = self.lv_ticks(wk, &BONE_GUARD_V.skeleton_duration, lvl);
        let bonus_dmg = self.lv_int(wk, &BONE_GUARD_V.talent_skeleton_damage, lvl);
        let hero_dmg_pct = self
            .lv_int(wk, &BONE_GUARD_V.skeleton_bonus_hero_damage, lvl)
            .clamp(0, 255) as u8;
        let base_brads = self
            .transform
            .get(wk)
            .map_or(0, |t| i32::from(t.facing.brads));
        let brads = (base_brads + i32::from(place) * 65_536 / i32::from(count.max(1))) as u16;
        let spot = point_ahead(center, Angle { brads }, rules::units(100));
        let skel = self.spawn_timed_summon(
            wk,
            Ab::BONE_GUARD,
            &SKELETON_WARRIOR_UNIT,
            spot,
            dur,
            None,
            usize::from(MAX_SKELETONS_PER_OWNER),
        );
        if bonus_dmg != 0 {
            self.stat_bonus.insert(
                skel,
                StatBonus {
                    max_hp: 0,
                    damage: bonus_dmg,
                    ..Default::default()
                },
            );
        }
        self.apply_ability_stat_mod(
            skel,
            Mk::BoneGuardSummon {
                can_respawn: true,
                respawn_ticks: 0,
                bonus_hero_dmg_pct: hero_dmg_pct,
            },
            Some(wk),
            Ab::BONE_GUARD,
            None,
        );
        self.fill_pools(skel);
        if let Some(target) = attack_target.filter(|&t| self.alive(t))
            && let Some(to) = self.pos(target)
        {
            self.set_target(skel, target);
            self.set_order(
                skel,
                UnitOrder::Attack {
                    target,
                    last_seen: to,
                },
            );
        }
    }

    /// Accumulates Bone Guard charges when Wraith King (or a summon owned by him) kills a unit:
    /// 1 charge per 2 creep kills, 2 charges per enemy hero kill. Suspended while Broken.
    #[inline(never)]
    pub fn on_unit_death_wraith_king(
        &mut self,
        fallen: Entity,
        killer: Option<dotaoss_sim::game::systems::fight::Killer>,
    ) {
        let Some(killer) = killer else { return };
        let Some(fallen_kind) = self.kind.get(fallen).copied() else {
            return;
        };
        if kind_def(fallen_kind).structure
            || matches!(fallen_kind, UnitKind::Ward | UnitKind::Courier)
            || self.wears_illusion(fallen)
        {
            return;
        }
        let wk = if self.carried_level(killer.entity, Ab::BONE_GUARD) > 0 {
            Some(killer.entity)
        } else {
            killer.owner.and_then(|slot| {
                self.seats
                    .iter()
                    .find(|s| s.slot == slot)
                    .and_then(|s| s.unit)
            })
        };
        let Some(wk) = wk else { return };
        let Some(lvl) = self.learned_rank(wk, Ab::BONE_GUARD) else {
            return;
        };
        if !self.alive(wk) || self.wears_illusion(wk) || !self.passive_active(wk, Ab::BONE_GUARD) {
            return;
        }
        let max_charges = self
            .lv_int(wk, &BONE_GUARD_V.max_skeleton_charges, lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let (cur_charges, cur_half) = self
            .modifiers
            .get(wk)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::BONE_GUARD,
                        stacks,
                        max_stacks,
                        ..
                    } => Some((stacks, u16::from(max_stacks == 2))),
                    Mk::Counter {
                        effect: Ef::BONE_GUARD,
                        count,
                    } => Some((count.min(u32::from(u16::MAX)) as u16, 0)),
                    _ => None,
                })
            })
            .unwrap_or((0, 0));
        if cur_charges >= max_charges {
            return;
        }
        let is_enemy_hero =
            fallen_kind == UnitKind::Hero && self.team.get(fallen) != self.team.get(wk);
        let (next_charges, next_half) = if is_enemy_hero {
            (cur_charges.saturating_add(2).min(max_charges), cur_half)
        } else if cur_half > 0 {
            (cur_charges.saturating_add(1).min(max_charges), 0)
        } else {
            (cur_charges, 1)
        };
        let half_tag = if next_charges >= max_charges || next_half == 0 {
            1
        } else {
            2
        };
        self.set_bone_guard_state(wk, next_charges, half_tag);
    }

    /// Applies Mortal Strike Shard curse on `on` when Wraith King lands a Mortal Strike crit,
    /// starting the ability's slot cooldown.
    pub fn on_mortal_strike_landed(&mut self, wk: Entity, on: Entity, blow: &Landed) {
        if !blow.critical || !self.passive_active(wk, Ab::MORTAL_STRIKE) || self.wears_illusion(wk)
        {
            return;
        }
        let Some((slot_idx, level)) = self.abilities.get(wk).and_then(|b| {
            b.slots
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == Ab::MORTAL_STRIKE && s.level > 0 && s.cooldown == 0)
                .map(|(i, s)| (i, s.level))
        }) else {
            return;
        };
        let cd = self.ability_cooldown(wk, Ab::MORTAL_STRIKE, level);
        if let Some(book) = self.abilities.get_mut(wk)
            && let Some(slot) = book.slots.get_mut(slot_idx)
        {
            slot.cooldown = cd;
        }
        if self.has_shard(wk) && self.alive(on) && blow.amount > 0 {
            let lvl = usize::from(level - 1);
            let delay_ticks = self.lv_ticks(wk, &MORTAL_STRIKE_V.curse_delay, lvl).max(1);
            let dmg_pct = self.lv_int(wk, &MORTAL_STRIKE_V.curse_damage_pct, lvl);
            let curse_dmg = blow.health_lost.scale_pct(dmg_pct).max(Fixed::ONE);
            let (curse_dmg, fraction) = dotaoss_sim::game::Modifier::split_damage_amount(
                dotaoss_core::Damage::fixed(curse_dmg),
            );
            let curse = Mk::periodic(
                Ef::MORTAL_STRIKE_CURSE,
                period_of(delay_ticks),
                curse_dmg,
                Dk::Pure,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            );
            self.put_modifier(
                on,
                dotaoss_sim::game::Modifier::from_delta(
                    curse,
                    Some(wk),
                    Some(Inflictor::Ability(Ab::MORTAL_STRIKE)),
                    Some(delay_ticks),
                )
                .with_damage_fraction(fraction),
            );
        }
    }

    /// Vampiric Spirit's lifesteal for `wk` in basis points (`0` when unlearned). Break leaves it.
    pub fn vampiric_spirit_lifesteal_bp(&self, wk: Entity) -> i32 {
        if !self.passive_active(wk, Ab::VAMPIRIC_SPIRIT)
            || self.carried_level(wk, Ab::VAMPIRIC_SPIRIT) == 0
        {
            return 0;
        }
        let val = VAMPIRIC_SPIRIT_V.vampiric_aura.value;
        let base = self.talented(wk, val, 0);
        let hero_lvl = i32::from(self.level.get(wk).map_or(1, |Level(l)| *l));
        (base.0 + 500 * hero_lvl) / 10
    }

    /// Heals Wraith King via Vampiric Spirit lifesteal when his Mortal Strike Shard curse deals damage,
    /// and stages Wraithfire Blast's 2.0s DoT so it burns from the moment the stun ends.
    #[inline(never)]
    pub fn on_damage_wraith_king(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.inflictor == Some(Inflictor::Ability(Ab::WRAITHFIRE_BLAST))
                && self.alive(blow.target)
            {
                let staged = self.modifiers.get(blow.target).and_then(|mods| {
                    let stun_ticks = mods.active().find_map(|h| {
                        (h.kind == Mk::Stunned
                            && h.inflictor == Some(Inflictor::Ability(Ab::WRAITHFIRE_BLAST)))
                        .then_some(h.ticks_left.get())
                        .flatten()
                    })?;
                    let dot = mods.active().find(|h| {
                        h.kind.effect_id() == Ef::WRAITHFIRE_BLAST_DOT
                            && self.modifiers.extra(h).periodic_first_beat == 0
                    })?;
                    let dot_ticks = dot.ticks_left.get()?;
                    Some((*dot, self.modifiers.delta(dot), stun_ticks, dot_ticks))
                });
                if let Some((dot, dot_delta, stun_ticks, dot_ticks)) = staged
                    && stun_ticks > 0
                {
                    let total_ticks = stun_ticks.saturating_add(dot_ticks);
                    let first_beat = stun_ticks.min(u32::from(u16::MAX)) as u16;
                    let delayed = Modifier::from_delta(
                        dotaoss_core::DeltaModifier {
                            kind: dot.kind,
                            delta: dot_delta,
                        },
                        dot.source,
                        dot.inflictor,
                        Some(total_ticks),
                    )
                    .with_allegiance(ModifierAllegiance::Hostile)
                    .with_extra(ModifierExtra {
                        periodic_first_beat: first_beat,
                        ..ModifierExtra::default()
                    });
                    // Both timers were resisted when the blast landed: they are the ticks it is staged for.
                    self.apply_modifier(ApplyCtx::fixed(blow.target), delayed);
                    self.ensure_stats(blow.target);
                }
            }
            if blow.inflictor == Some(Inflictor::Ability(Ab::MORTAL_STRIKE))
                && blow.amount > 0
                && let Some(wk) = blow.source
                && self.alive(wk)
            {
                let lifesteal_bp = self.vampiric_spirit_lifesteal_bp(wk);
                if lifesteal_bp > 0 {
                    let creep_pct = if self.kind.get(blow.target) == Some(&UnitKind::Hero) {
                        100
                    } else {
                        rules::LIFESTEAL_CREEP_PCT
                    };
                    let heal_amt = dotaoss_core::Damage::fixed(blow.health_lost)
                        .ratio(
                            i64::from(lifesteal_bp) * i64::from(creep_pct),
                            i64::from(rules::NOMINAL_BP) * 100,
                        )
                        .health();
                    if heal_amt > Fixed::ZERO {
                        let healed = dotaoss_sim::game::systems::restoration::heal_from(
                            Some(wk),
                            wk,
                            heal_amt,
                            None,
                            &self.stats,
                            &mut self.health,
                            &mut self.modifiers,
                        );
                        if healed > Fixed::ZERO {
                            self.tell_healed(
                                (wk, Inflictor::Ability(Ab::VAMPIRIC_SPIRIT)),
                                wk,
                                healed.to_int(),
                                0,
                            );
                        }
                    }
                }
            }
        }
    }

    pub fn has_wraith_delay(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| matches!(h.kind, Mk::WraithDelay { .. })))
    }

    /// Intercepts fatal damage in `bury` for either a Bone Guard skeleton's 1-time 3.0s
    /// reincarnation or Vampiric Spirit's Wraith Delay on Wraith King (or an allied hero in his
    /// Scepter aura).
    pub fn try_skeleton_respawn_or_wraith_delay(
        &mut self,
        entity: Entity,
        killer: Option<Entity>,
    ) -> bool {
        // 1. Bone Guard skeleton 1-time reincarnation after 3.0s (`reincarnate_time`).
        let can_skel_respawn = self.modifiers.get(entity).is_some_and(|m| {
            m.active().any(|h| {
                matches!(
                    h.kind,
                    Mk::BoneGuardSummon {
                        can_respawn: true,
                        respawn_ticks: 0,
                        ..
                    }
                )
            })
        });
        if can_skel_respawn {
            let wait = self
                .lv_ticks(entity, &BONE_GUARD_V.reincarnate_time, 0)
                .clamp(1, u32::from(u8::MAX)) as u8;
            self.cancel_action(entity);
            self.set_order(entity, UnitOrder::Idle);
            self.target.remove(entity);
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                !matches!(h.kind, Mk::BoneGuardSummon { .. } | Mk::TimedLife)
                    && h.kind.effect_id() != Ef::WRAITHFIRE_BLAST_SKELETON_BUFF
            });
            if let Some(mods) = self.modifiers.get_mut(entity) {
                for h in mods.iter_mut() {
                    if let Mk::BoneGuardSummon {
                        can_respawn,
                        respawn_ticks,
                        ..
                    } = &mut h.kind
                    {
                        *can_respawn = false;
                        *respawn_ticks = wait;
                    }
                }
            }
            if let Some(hp) = self.health.get_mut(entity) {
                hp.hp = Fixed::ONE;
            }
            self.carry_fights_on(entity);
            self.ensure_stats(entity);
            return true;
        }
        self.try_wraith_delay(entity, entity, killer)
    }

    /// Vampiric Spirit's Wraith Delay on a lethal blow to `entity` that Reincarnation and Aegis
    /// let through: on Wraith King, or on an ally in his Scepter aura. Only a fall that is a
    /// seat's hero's death, `root` (a Meepo clone's is its main's), is held; a Tempest Double's
    /// is not.
    pub fn try_wraith_delay(
        &mut self,
        entity: Entity,
        root: Entity,
        killer: Option<Entity>,
    ) -> bool {
        if !self.is_primary_hero(root) || self.has_wraith_delay(entity) {
            return false;
        }
        // Break disables only Vampiric Spirit's lifesteal, never its Wraith Delay.
        let wk_source = if self.carried_level(entity, Ab::VAMPIRIC_SPIRIT) > 0 {
            Some(entity)
        } else {
            let (Some(at), Some(side)) = (self.pos(entity), self.team.get(entity).copied()) else {
                return false;
            };
            self.entities
                .iter()
                .find(|&ally| {
                    ally != entity
                        && self.alive(ally)
                        && self.team.get(ally) == Some(&side)
                        && !self.wears_illusion(ally)
                        && self.carried_level(ally, Ab::VAMPIRIC_SPIRIT) > 0
                        && self.has_scepter(ally)
                        && {
                            let r = self.lv_aoe(ally, &VAMPIRIC_SPIRIT_V.scepter_aura_radius, 0);
                            self.pos(ally)
                                .is_some_and(|p| p.within(at, rules::units(r)))
                        }
                })
                .or_else(|| {
                    self.wraith_king
                        .wraith_aura
                        .iter()
                        .find(|entry| {
                            entry.ally == entity
                                && entry.ticks_left > 0
                                && self.entities.contains(entry.wk)
                        })
                        .map(|entry| entry.wk)
                })
        };
        let Some(wk) = wk_source else {
            return false;
        };
        let dur_ticks = self.lv_ticks(wk, &VAMPIRIC_SPIRIT_V.duration, 0).max(1);
        let bonus_as = self.lv_int(wk, &VAMPIRIC_SPIRIT_V.scepter_attack_speed, 0) as i16;
        let bonus_ms_pct = self.lv_int(wk, &VAMPIRIC_SPIRIT_V.scepter_move_speed_pct, 0) as i16;
        if let Some(hp) = self.health.get_mut(entity) {
            hp.hp = Fixed::ONE;
        }
        self.dispel(entity, Dispel::Debuffs, DispelPower::Basic);
        self.lay_stat_mod(
            entity,
            Mk::WraithDelay {
                killer: killer.map(wire_id),
                attack_speed: bonus_as,
                move_speed_pct: bonus_ms_pct,
            },
            wk,
            Ab::VAMPIRIC_SPIRIT,
            dur_ticks,
        );
        true
    }

    /// Where Reincarnation would bring `unit` back from a lethal blow now: its seat, place,
    /// book slot, rank and mana cost.
    fn wk_reincarnation_ready(&self, unit: Entity) -> Option<(usize, Vec2, usize, u8, i32)> {
        let seat = self.seat_of(unit)?;
        if self.wears_illusion(unit) || self.has_wraith_delay(unit) {
            return None;
        }
        let at = self.pos(unit)?;
        let (slot_idx, level) = self.abilities.get(unit).and_then(|b| {
            b.slots
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == Ab::REINCARNATION && s.level > 0 && s.cooldown == 0)
                .map(|(i, s)| (i, s.level))
        })?;
        let cost = self.ability_mana_cost(unit, Ab::REINCARNATION, level);
        (self.mana.get(unit).map_or(0, |m| m.mana.to_int()) >= cost)
            .then_some((seat, at, slot_idx, level, cost))
    }

    /// Passive Reincarnation trigger on lethal damage (runs before Aegis and before Wraith Delay).
    pub fn try_wk_reincarnation(&mut self, unit: Entity) -> bool {
        let Some((seat, at, slot_idx, level, cost)) = self.wk_reincarnation_ready(unit) else {
            return false;
        };
        let cd = self.ability_cooldown(unit, Ab::REINCARNATION, level);
        self.spend_mana(unit, Fixed::from_int(cost));
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(slot) = book.slots.get_mut(slot_idx)
        {
            slot.cooldown = cd;
        }
        self.tell_ability_triggered(unit, Ab::REINCARNATION);
        let lvl = usize::from(level - 1);
        self.trigger_wk_reincarnation_at(unit, seat, lvl, at);
        true
    }

    /// R — Reincarnation active self-cast: validates self-cast before [`World::pay_for_ability`],
    /// then [`World::finish_wk_reincarnation_cast`] lays Wraith King down.
    pub fn cast_reincarnation(&mut self, cast: CastCx) -> CastResult {
        let (wk, target) = (cast.caster, cast.target);
        plain(
            (matches!(target, Target::None) || target == Target::Unit(wire_id(wk)))
                && self.seat_of(wk).is_some()
                && self.alive(wk)
                && !self.wears_illusion(wk)
                && !self.has_wraith_delay(wk)
                && self.pos(wk).is_some(),
        )
    }

    pub fn finish_wk_reincarnation_cast(&mut self, wk: Entity, lvl: usize) {
        let (Some(seat), Some(at)) = (self.seat_of(wk), self.pos(wk)) else {
            return;
        };
        // He falls without being killed, so nothing that feeds on a kill hears of it.
        self.end_effects_anchored_on(wk);
        self.trigger_wk_reincarnation_at(wk, seat, lvl, at);
    }

    fn trigger_wk_reincarnation_at(&mut self, wk: Entity, seat: usize, lvl: usize, at: Vec2) {
        let radius = self.lv_int(wk, &REINCARNATION_V.slow_radius, lvl);
        let slow_ticks = self.lv_ticks(wk, &REINCARNATION_V.slow_duration, lvl);
        let skel_per_hero = self
            .lv_int(wk, &REINCARNATION_V.shard_skeleton_count, lvl)
            .clamp(0, i32::from(MAX_SKELETONS_PER_OWNER)) as u16;
        let cast_blast = self.lv_int(wk, &REINCARNATION_V.trigger_wraithfire_blast, lvl) > 0;
        let bone_guard = self.learned_rank(wk, Ab::BONE_GUARD);
        let wraithfire = self.learned_rank(wk, Ab::WRAITHFIRE_BLAST);
        let slow_mod = self.laid_mod(Ef::REINCARNATE_SLOW, wk, lvl);
        for enemy in self.enemy_area_targets(wk, at, dotaoss_sim::game::Radius::aoe(radius), false)
        {
            self.lay_stat_mod(enemy, slow_mod, wk, Ab::REINCARNATION, slow_ticks);
            if self.is_non_illusion_hero(enemy) {
                if skel_per_hero > 0
                    && let (Some(bg_lvl), Some(epos)) = (bone_guard, self.pos(enemy))
                {
                    for place in 0..skel_per_hero {
                        let place = (place, skel_per_hero);
                        self.spawn_wk_skeleton(wk, epos, bg_lvl, place, Some(enemy));
                    }
                }
                if cast_blast && let Some(rank) = wraithfire {
                    self.fire_wraithfire_blast(wk, enemy, rank);
                }
            }
        }
        let delay = self
            .lv_ticks(wk, &REINCARNATION_V.reincarnate_time, lvl)
            .max(1);
        self.teardown_unit_combat_state(wk, dotaoss_sim::game::TeardownReason::Reincarnation);
        self.carry_fights_on(wk);
        self.seats[seat].reincarnating_at = Some(at);
        self.lay_hero_down(seat, delay);
    }

    /// Maintains the 0.5s lingering Scepter Wraith Delay aura around allied heroes.
    fn tick_wraith_delay_aura(&mut self) {
        retain_state!(self.wraith_king.wraith_aura, |entry| {
            entry.ticks_left = entry.ticks_left.saturating_sub(1);
            entry.ticks_left > 0 && self.alive(entry.ally) && self.entities.contains(entry.wk)
        });
        let linger = (1 + rules::AURA_LINGER_TICKS) as u16;
        let cap = MAX_WRAITH_AURA_ENTRIES;
        let carriers: Vec<(Entity, Vec2, dotaoss_proto::Team, i32)> = self
            .entities
            .iter()
            .filter_map(|wk| {
                (self.alive(wk)
                    && !self.wears_illusion(wk)
                    && self.carried_level(wk, Ab::VAMPIRIC_SPIRIT) > 0
                    && self.has_scepter(wk))
                .then(|| {
                    let at = self.pos(wk)?;
                    let side = self.team.get(wk).copied()?;
                    let radius = self.lv_aoe(wk, &VAMPIRIC_SPIRIT_V.scepter_aura_radius, 0);
                    Some((wk, at, side, radius))
                })
                .flatten()
            })
            .collect();
        for (wk, at, side, radius) in carriers {
            let reach = rules::units(radius);
            let allies: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&ally| {
                    ally != wk
                        && self.alive(ally)
                        && self.team.get(ally) == Some(&side)
                        && self.kind.get(ally) == Some(&UnitKind::Hero)
                        && !self.wears_illusion(ally)
                        && self.pos(ally).is_some_and(|p| p.within(at, reach))
                })
                .collect();
            for ally in allies {
                if let Some(entry) = self
                    .wraith_king
                    .wraith_aura
                    .iter_mut()
                    .find(|entry| entry.ally == ally)
                {
                    entry.wk = wk;
                    entry.ticks_left = linger;
                } else {
                    push_bounded(
                        &mut self.wraith_king.wraith_aura,
                        cap,
                        WraithAuraLinger {
                            ally,
                            wk,
                            ticks_left: linger,
                        },
                    );
                }
            }
        }
    }

    /// Per-tick Wraith King update: Scepter aura linger, skeletons still to rise, skeleton 3.0s
    /// reincarnation timers and idle target acquisition.
    pub fn tick_wraith_king(&mut self) {
        self.tick_wraith_delay_aura();
        self.raise_bone_guards();
        let summons: Vec<Entity> = self
            .timed_summons
            .iter()
            .filter(|s| s.ability == Ab::BONE_GUARD && self.alive(s.entity))
            .map(|s| s.entity)
            .collect();
        for skel in summons {
            let mut finished_respawn = false;
            let mut active = false;
            if let Some(mods) = self.modifiers.get_mut(skel) {
                for h in mods.iter_mut() {
                    if let Mk::BoneGuardSummon { respawn_ticks, .. } = &mut h.kind {
                        if *respawn_ticks > 0 {
                            *respawn_ticks -= 1;
                            if *respawn_ticks == 0 {
                                finished_respawn = true;
                                active = true;
                            }
                        } else {
                            active = true;
                        }
                    }
                }
            }
            if finished_respawn {
                self.def.insert(
                    skel,
                    dotaoss_sim::game::Def::new(&SKELETON_WARRIOR_REINCARNATED_UNIT),
                );
                self.bounty.insert(
                    skel,
                    dotaoss_sim::game::Bounty {
                        gold: SKELETON_WARRIOR_REINCARNATED_UNIT.bounty_gold,
                        bonus: 0,
                        team: 0,
                        xp: SKELETON_WARRIOR_REINCARNATED_UNIT.bounty_xp,
                    },
                );
                self.ensure_stats(skel);
                self.fill_pools(skel);
            }
            if active
                && self
                    .orders
                    .get(skel)
                    .is_some_and(|o| matches!(o.current, UnitOrder::Idle))
                && self.target_of(skel).is_none_or(|t| !self.alive(t))
                && let Some(pos) = self.pos(skel)
            {
                // Bone Guard's `modifier_skeleton_king_bone_guard_summon` AI actively seeks
                // visible enemies well beyond the unit's 300u `AttackAcquisitionRange`
                // (verified live on Dota 7.42a build 7029 up to 2500u).
                let seek = dotaoss_core::engine_constants::BONE_GUARD_SKELETON_SEEK_RADIUS;
                let foe = self
                    .enemy_area_query(skel, pos, Radius::Widened(seek), true)
                    .and_then(|query| self.acquire(skel, query, Prefer::Nearest));
                if let Some(target) = foe
                    && let Some(to) = self.pos(target)
                {
                    self.set_target(skel, target);
                    self.set_order(
                        skel,
                        UnitOrder::Attack {
                            target,
                            last_seen: to,
                        },
                    );
                }
            }
        }
    }
}
