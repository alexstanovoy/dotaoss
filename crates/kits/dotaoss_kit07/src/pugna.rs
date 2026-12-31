use dotaoss_core::heroes::pugna::NETHER_WARD_UNIT;
use dotaoss_core::heroes::pugna::data::PUGNA_LIFE_DRAIN;
use dotaoss_core::heroes::pugna::data::{
    PUGNA_DECREPIFY_V, PUGNA_LIFE_DRAIN_V, PUGNA_NETHER_BLAST_V, PUGNA_NETHER_WARD_V,
    PUGNA_OBLIVION_SAVANT_V,
};
use dotaoss_core::{Damage, GoldRange, ModFlags, ModifierKind, kind_def, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemSlot, Period, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_sim::game::systems::cadence::{beats, period_of_ms};
use dotaoss_sim::game::systems::pugna::{
    LifeDrainLink, MAX_LIFE_DRAINS, MAX_NETHER_BLASTS, NetherBlastPending, NetherWardEntry,
    OblivionRecast,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Entity, Event, Hit, Landed, RemovalReason, WENT_OFF, World, push_bounded,
};

#[dotaoss_derive::kit(PugnaKit)]
impl World {
    /// Whether `unit` is a living Nether Ward belonging to `caster`'s team.
    pub fn is_allied_nether_ward(&self, caster: Entity, unit: Entity) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        self.pugna
            .wards
            .iter()
            .any(|w| w.ward == unit && w.side == side && self.alive(unit))
    }

    /// Executes an immediate ability cast while channeling via Oblivion Savant.
    pub fn cast_during_oblivion_drain(
        &mut self,
        unit: Entity,
        slot: dotaoss_sim::game::BookSlot,
        target: Target,
        events: &mut Vec<Event>,
    ) -> bool {
        if self.teleport_of(unit).is_some() && self.ability_in(unit, slot) == AbilityId::LIFE_DRAIN
        {
            return false;
        }
        let went = self.begin_ability(unit, slot, target);
        events.append(&mut self.events);
        went
    }

    /// Executes an immediate item use while channeling Life Drain via Oblivion Savant.
    pub fn use_item_during_channel(
        &mut self,
        unit: Entity,
        slot: ItemSlot,
        target: Target,
        events: &mut Vec<Event>,
    ) -> bool {
        if !self
            .action_control(unit)
            .allows(dotaoss_core::control::Act::Item)
        {
            return false;
        }
        let went = self.use_item(unit, usize::from(slot.index()), target, events);
        events.append(&mut self.events);
        went
    }

    pub fn record_oblivion_cast(&mut self, caster: Entity, ability: AbilityId) {
        if !self.has_ability_or_innate(caster, AbilityId::OBLIVION_SAVANT)
            || !self.has_scepter(caster)
        {
            return;
        }
        let recast_level = self.abilities.get(caster).and_then(|book| {
            book.slots
                .iter()
                .find(|s| s.id == ability && s.cooldown > 0)
                .map(|s| s.level)
        });
        if let Some(level) = recast_level {
            let full_cd = self.ability_cooldown(caster, ability, level);
            if let Some(book) = self.abilities.get_mut(caster)
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ability)
            {
                slot.cooldown = full_cd;
            }
        }
        let buffer = self.lv_ticks(caster, &PUGNA_OBLIVION_SAVANT_V.recast_min_cooldown, 0);
        self.pugna
            .oblivion_recasts
            .retain(|cast| cast.caster != caster || cast.ability != ability);
        self.pugna.oblivion_recasts.push(OblivionRecast {
            caster,
            ability,
            ready_at: self.tick.saturating_add(buffer),
        });
    }

    /// Spends a charge after an accepted cast bypasses its current cooldown.
    pub fn consume_oblivion_savant_charge(&mut self, caster: Entity) {
        let _ = self.consume_ability_charge(caster, AbilityId::OBLIVION_SAVANT);
    }

    /// Current Scepter Oblivion Savant charges for `unit` (0 if no Scepter or innate).
    pub fn oblivion_savant_charges(&self, unit: Entity) -> u8 {
        self.remaining_charges(unit, AbilityId::OBLIVION_SAVANT)
            .unwrap_or(0)
    }

    /// Q — Nether Blast (`pugna_nether_blast`): schedules a delayed AoE Magical explosion
    /// that deals `structure_damage_mod`% damage to enemy structures and full damage to units.
    pub fn cast_nether_blast(&mut self, cast: CastCx) -> CastResult {
        let (caster, idx) = (cast.caster, cast.level);
        let (_from, center, side) = self.point_aimed(cast)?;
        let radius = self.lv_int(caster, &PUGNA_NETHER_BLAST_V.radius, idx);
        let damage = self.lv_int(caster, &PUGNA_NETHER_BLAST_V.blast_damage, idx);
        let structure_pct = self.lv_int(caster, &PUGNA_NETHER_BLAST_V.structure_damage_mod, idx);
        let delay = self
            .lv_ticks(caster, &PUGNA_NETHER_BLAST_V.delay, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;

        push_bounded(
            &mut self.pugna.blasts,
            MAX_NETHER_BLASTS,
            NetherBlastPending {
                caster,
                side,
                center,
                radius,
                damage,
                structure_pct,
                ticks_left: delay,
            },
        );
        WENT_OFF
    }

    fn detonate_nether_blast(&mut self, blast: NetherBlastPending) {
        self.emit_spot_landed(
            dotaoss_proto::Inflictor::Ability(AbilityId::NETHER_BLAST),
            blast.caster,
            blast.center,
        );
        let widened_r = self.ability_reach(blast.caster, AbilityId::NETHER_BLAST, blast.radius);
        // Magical damage hits BKB'd enemies in 7.42.
        let unit_targets = self.enemy_area_targets(
            blast.caster,
            blast.center,
            dotaoss_sim::game::Radius::aoe(blast.radius),
            true,
        );
        for target in unit_targets {
            self.magic_hit(blast.caster, AbilityId::NETHER_BLAST, target, blast.damage);
        }
        // Also damage enemy structures within widened radius at `structure_damage_mod`%.
        let struct_dmg = (i64::from(blast.damage) * i64::from(blast.structure_pct) / 100) as i32;
        if struct_dmg > 0 {
            let structures: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    self.alive(e)
                        && self
                            .team
                            .get(e)
                            .is_some_and(|&t| t != blast.side && t != Team::Neutral)
                        && self.kind.get(e).is_some_and(|&k| kind_def(k).structure)
                        && self
                            .stats
                            .get(e)
                            .is_some_and(|s| !s.invulnerable && !s.out_of_world)
                        && self.pos(e).is_some_and(|p| {
                            let bound = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                            p.within(blast.center, widened_r + bound)
                        })
                })
                .collect();
            for s in structures {
                self.magic_hit(blast.caster, AbilityId::NETHER_BLAST, s, struct_dmg);
            }
        }
    }

    /// W — Decrepify (`pugna_decrepify`): banishes an ally (or allied Nether Ward) or enemy
    /// into Ethereal form (attack immune + disarmed). Allies gain heal amp (and MS with L15R);
    /// enemies are slowed and take bonus Magical damage (`bonus_spell_damage_pct`).
    pub fn cast_decrepify(&mut self, cast: CastCx) -> CastResult {
        let (caster, idx) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let ally = self.team.get(uc.target) == Some(&uc.side);
        let duration = self
            .lv_ticks(caster, &PUGNA_DECREPIFY_V.ability_duration, idx)
            .max(1);
        let effect = EffectId::PUGNA_DECREPIFY;
        let delta = {
            let values = self.caster_values(caster);
            let form = if ally {
                dotaoss_core::heroes::pugna::stats::DecrepifyForm::Ally
            } else {
                dotaoss_core::heroes::pugna::stats::DecrepifyForm::Enemy
            };
            let laying = dotaoss_core::Laying::new(idx, &values).with_form(form);
            Self::effect_stat(effect, &laying).delta
        };
        self.lay_stat_mod(
            uc.target,
            ModifierKind::stat_mod(
                effect,
                delta,
                if ally {
                    ModFlags::NONE
                } else {
                    ModFlags::DISARMED
                },
            ),
            caster,
            AbilityId::DECREPIFY,
            duration,
        );
        WENT_OFF
    }

    /// E — Nether Ward (`pugna_nether_ward`): places an immobile hit-count ward that zaps
    /// enemy casters for Magical damage scaled by mana spent.
    pub fn cast_nether_ward(&mut self, cast: CastCx) -> CastResult {
        let (caster, idx) = (cast.caster, cast.level);
        let (_from, spot, side) = self.point_aimed(cast)?;
        let ward = self.spawn_nether_ward(caster, spot, idx);
        self.prune_nether_wards();
        let entry = NetherWardEntry {
            ward,
            owner: caster,
            side,
            level: idx as u8,
            radius: self.lv_int(caster, &PUGNA_NETHER_WARD_V.radius, idx),
            base_damage: self.lv_int(caster, &PUGNA_NETHER_WARD_V.base_damage, idx),
            mana_mult_milli: self.lv(caster, &PUGNA_NETHER_WARD_V.mana_multiplier, idx).0,
        };
        self.pugna.wards.push(entry);
        WENT_OFF
    }

    fn spawn_nether_ward(&mut self, caster: Entity, spot: Vec2, idx: usize) -> Entity {
        let hits = self
            .lv_int(caster, &PUGNA_NETHER_WARD_V.attacks_to_destroy, idx)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let duration = self
            .lv_ticks(caster, &PUGNA_NETHER_WARD_V.ability_duration, idx)
            .max(1);
        let ward = self.spawn_timed_summon(
            caster,
            AbilityId::NETHER_WARD,
            &NETHER_WARD_UNIT,
            spot,
            duration,
            Some(hits),
            1,
        );
        let gold = self.lv_int(caster, &PUGNA_NETHER_WARD_V.nether_ward_gold_bounty, idx);
        if let Some(bounty) = self.bounty.get_mut(ward) {
            bounty.gold = GoldRange::exactly(gold);
        }
        self.apply_ability_stat_mod(
            ward,
            ModifierKind::state(EffectId::PUGNA_NETHER_WARD, ModFlags::NONE),
            Some(caster),
            AbilityId::NETHER_WARD,
            None,
        );
        self.fill_pools(ward);

        ward
    }

    /// Triggers Nether Ward zaps when `caster` spends `mana_spent > 0` on an ability or item.
    /// Resolves each zap immediately via [`World::resolve_single_hit_now`] so a lethal zap
    /// kills the caster before the spell effect fires (`C21`).
    pub fn on_mana_spent_nether_ward(&mut self, caster: Entity, mana_spent: i32) {
        if mana_spent <= 0 || !self.alive(caster) || self.pugna.wards.is_empty() {
            return;
        }
        let (Some(c_pos), Some(c_side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        if c_side == Team::Neutral {
            return;
        }
        let wards: Vec<NetherWardEntry> = self
            .pugna
            .wards
            .iter()
            .copied()
            .filter(|w| w.side != c_side && self.alive(w.ward))
            .collect();
        for w in wards {
            if !self.alive(caster) {
                break;
            }
            let Some(w_pos) = self.pos(w.ward) else {
                continue;
            };
            let reach = self.ability_reach(w.owner, AbilityId::NETHER_WARD, w.radius);
            if !c_pos.within(w_pos, reach) {
                continue;
            }
            let mana_dmg = (i64::from(mana_spent) * i64::from(w.mana_mult_milli) / 1000) as i32;
            let total = w.base_damage.saturating_add(mana_dmg);
            if total > 0 {
                self.events.push(Event::Fact {
                    kind: dotaoss_proto::EventKind::Landed {
                        missile: None,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::NETHER_WARD),
                        caster: Some(dotaoss_sim::game::wire_id(w.ward)),
                        at: c_pos,
                    },
                    visible_to: self.who_sees_spot(c_pos, w.side),
                    gold_hidden_from: None,
                    source_told_to: self.who_may_name(Some(w.ward)),
                });
                // Magical damage hits BKB'd enemies (mitigated by MR).
                let hit = Hit::spell_damage(
                    Some(w.owner),
                    dotaoss_core::Credit::Ability(AbilityId::NETHER_WARD),
                    caster,
                    total,
                    DamageKind::Magical,
                );
                self.resolve_single_hit_now(hit);
            }
        }
    }

    /// R — Life Drain (`pugna_life_drain`): begins channeling a tether draining HP (and mana
    /// when full HP) from an enemy, transferring HP/mana to an ally, or refracting through an
    /// allied Nether Ward with Aghanim's Shard.
    pub fn life_drain_begins(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let level_1 = self.carried_level(caster, AbilityId::LIFE_DRAIN);
        if level_1 == 0 {
            return None;
        }
        let idx = usize::from(level_1 - 1).min(2);
        let uc = self.unit_aimed(cast)?;
        if uc.target == caster {
            return None;
        }
        let ally = self.team.get(uc.target) == Some(&uc.side);
        let ward_refract = ally && self.is_allied_nether_ward(caster, uc.target);
        let ward_pct = self.lv_int(caster, &PUGNA_LIFE_DRAIN_V.shard_damage_pct_from_ward, idx);
        if ward_refract && ward_pct <= 0 {
            return None;
        }
        let duration = self
            .lv_ticks(caster, &PUGNA_LIFE_DRAIN_V.ability_duration, idx)
            .max(1);
        let dps = self.lv_int(caster, &PUGNA_LIFE_DRAIN_V.life_drain, idx);
        let period = period_of_ms(self.lv(caster, &PUGNA_LIFE_DRAIN_V.tick_rate, idx).secs());
        let cast_range = self.reach_of(
            caster,
            self.ability_cast_range(caster, AbilityId::LIFE_DRAIN, level_1, ally),
        );
        let buffer = self.lv_int(caster, &PUGNA_LIFE_DRAIN_V.drain_buffer, idx);
        let break_distance = cast_range.saturating_add(buffer);

        self.start_life_drain_link(
            LifeDrainLink {
                caster,
                target: uc.target,
                ally,
                ward_refract,
                ward_pct,
                channeled: !self.is_reflecting_cast(),
                break_distance,
                dps,
                period,
                elapsed: 0,
                origin: self.running_cast_origin(Some(caster)),
            },
            duration,
        );
        WENT_OFF
    }

    fn start_life_drain_link(&mut self, link: LifeDrainLink, duration: u32) {
        self.retain_drain_links(|_, held| held.caster != link.caster || held.target != link.target);
        if self.pugna.drains.len() >= MAX_LIFE_DRAINS {
            let oldest = self.pugna.drains.remove(0);
            self.clear_drain_markers(oldest);
        }
        for (unit, effect, flags) in [
            (
                link.caster,
                EffectId::PUGNA_LIFE_DRAIN_CASTER,
                ModFlags::NONE,
            ),
            (
                link.target,
                EffectId::PUGNA_LIFE_DRAIN,
                if link.ally {
                    ModFlags::NONE
                } else {
                    ModFlags::REVEALED
                },
            ),
        ] {
            self.lay_mod(
                unit,
                ModifierKind::state(effect, flags),
                link.caster,
                AbilityId::LIFE_DRAIN,
                // Upkeep ends the marks before the drain beats, and its last beat is on its last tick.
                duration + 1,
            );
        }
        self.pugna.drains.push(link);
    }

    pub fn life_drain_during(&mut self, caster: Entity, _target: Target) -> bool {
        self.retain_drain_links(|world, link| {
            !link.channeled || link.caster != caster || world.tick_life_drain(link)
        });
        self.pugna
            .drains
            .iter()
            .any(|link| link.channeled && link.caster == caster)
    }

    fn tick_life_drain(&mut self, link: &mut LifeDrainLink) -> bool {
        let (caster, target) = (link.caster, link.target);
        if !self.alive(caster)
            || self.is_spell_blocked(target, true)
            || !self
                .pos(caster)
                .zip(self.pos(target))
                .is_some_and(|(a, b)| a.within(b, rules::units(link.break_distance)))
            || !(link.ally || self.can_see_of(caster, target))
            || !self.modifiers.get(target).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == EffectId::PUGNA_LIFE_DRAIN
                        && held.source == Some(caster)
                })
            })
        {
            return false;
        }
        link.elapsed += 1;
        if !beats(link.elapsed, link.period) {
            return true;
        }
        let amount = Damage::whole(link.dps).ratio(
            i64::from(link.period.get()),
            i64::from(Period::SECOND.get()),
        );
        if link.ward_refract {
            let radius = self.reach_of(caster, PUGNA_LIFE_DRAIN.cast_range[0]);
            let refracted = amount.percent(link.ward_pct);
            if let Some(at) = self.pos(target) {
                for enemy in self.enemy_area_targets(
                    caster,
                    at,
                    dotaoss_sim::game::Radius::fixed(radius),
                    true,
                ) {
                    if self.is_hero(enemy) {
                        self.push_late_spell_hit(
                            link.origin,
                            Some(caster),
                            AbilityId::LIFE_DRAIN,
                            enemy,
                            refracted,
                            DamageKind::Magical,
                        );
                    }
                }
            }
        } else if link.ally {
            return self.transfer_life_drain(caster, target, amount);
        } else {
            self.push_late_spell_hit(
                link.origin,
                Some(caster),
                AbilityId::LIFE_DRAIN,
                target,
                amount,
                DamageKind::Magical,
            );
        }
        true
    }

    fn transfer_life_drain(&mut self, caster: Entity, ally: Entity, amount: Damage) -> bool {
        let Some(stats) = self.stats.get(ally) else {
            return false;
        };
        // 7.42a: `health_to_mana_rate = 0`, so draining a full-HP ally transfers nothing and deals
        // no self-damage to Pugna.
        let full_health = self
            .health
            .get(ally)
            .is_some_and(|pool| pool.hp >= stats.max_hp);
        if full_health {
            return true;
        }
        let amp = self.stats.get(caster).map_or(rules::NOMINAL_BP, |stats| {
            rules::NOMINAL_BP
                .saturating_add(stats.spell_amp_bp())
                .saturating_sub(stats.spell_amp_debuff_bp)
                .max(0)
        });
        let amount = dotaoss_sim::game::systems::stats::scaled_bp(amount.health(), amp);
        let transferred = self.heal_life_drain_pugna(caster, ally, amount);
        if transferred > Fixed::ZERO {
            // Damage uses whole points, including for transfers of fractional pools.
            let cost = (transferred.raw as u32).div_ceil(Fixed::ONE.raw as u32) as i32;
            self.push_sparing_hit(
                Hit::spell_damage(
                    Some(caster),
                    dotaoss_core::Credit::Ability(AbilityId::LIFE_DRAIN),
                    caster,
                    cost,
                    DamageKind::Magical,
                )
                .unamplified(),
            );
        }
        true
    }

    pub fn life_drain_ends(&mut self, caster: Entity, _target: Target) {
        self.retain_drain_links(|_, link| link.caster != caster || !link.channeled);
    }

    fn clear_drain_markers(&mut self, link: LifeDrainLink) {
        self.remove_modifiers_where(link.target, RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::PUGNA_LIFE_DRAIN && held.source == Some(link.caster)
        });
        if !self
            .pugna
            .drains
            .iter()
            .any(|held| held.caster == link.caster)
        {
            self.remove_effect(
                link.caster,
                RemovalReason::Removed,
                EffectId::PUGNA_LIFE_DRAIN_CASTER,
            );
        }
    }

    fn heal_life_drain_pugna(&mut self, caster: Entity, recipient: Entity, amount: Fixed) -> Fixed {
        if amount <= Fixed::ZERO || !self.alive(recipient) {
            return Fixed::ZERO;
        }
        self.heal_from_ability(caster, recipient, AbilityId::LIFE_DRAIN, amount)
    }

    /// Heals Pugna for actual Life Drain damage dealt (`health_to_mana_rate = 0` in 7.42a).
    #[inline(never)]
    pub fn on_damage_pugna(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0
                || blow.source == Some(blow.target)
                || blow.inflictor != Some(Inflictor::Ability(AbilityId::LIFE_DRAIN))
            {
                continue;
            }
            let Some(caster) = blow.source.filter(|&c| self.alive(c)) else {
                continue;
            };
            self.heal_life_drain_pugna(caster, caster, blow.health_lost);
        }
    }

    /// Advances pending Nether Blasts, Nether Ward aura, and Scepter Oblivion Savant charges.
    #[inline(never)]
    pub fn tick_pugna(&mut self) {
        self.tick_nether_blasts();
        self.tick_nether_wards();
        self.tick_oblivion_savant();
        self.retain_drain_links(|world, link| link.channeled || world.tick_life_drain(link));
    }

    fn tick_nether_blasts(&mut self) {
        let mut ready_blasts = Vec::new();
        self.pugna.blasts.retain_mut(|b| {
            if b.ticks_left <= 1 {
                ready_blasts.push(*b);
                false
            } else {
                b.ticks_left -= 1;
                true
            }
        });
        for b in ready_blasts {
            self.detonate_nether_blast(b);
        }
    }

    fn prune_nether_wards(&mut self) {
        let entities = &self.entities;
        let health = &self.health;
        self.pugna.wards.retain(|w| {
            entities.contains(w.ward) && health.get(w.ward).is_some_and(|h| h.hp > Fixed::ZERO)
        });
    }

    fn tick_nether_wards(&mut self) {
        self.prune_nether_wards();
        let wards = self.pugna.wards.clone();
        let aura_linger = (rules::TICKS_PER_SECOND / 2).max(1);
        for ward in wards {
            let Some(spot) = self.pos(ward.ward) else {
                continue;
            };
            for enemy in self.enemy_area_targets(
                ward.owner,
                spot,
                dotaoss_sim::game::Radius::aoe(ward.radius),
                true,
            ) {
                if self.kind.get(enemy) != Some(&UnitKind::Hero) {
                    continue;
                }
                self.lay_mod(
                    enemy,
                    ModifierKind::state(EffectId::PUGNA_NETHER_WARD_AURA, ModFlags::NONE),
                    ward.owner,
                    AbilityId::NETHER_WARD,
                    aura_linger,
                );
            }
        }
    }

    fn tick_oblivion_savant(&mut self) {
        self.pugna
            .oblivion_recasts
            .retain(|cast| self.tick < cast.ready_at);
    }

    /// Cleans up Pugna runtime state on Death, Reincarnation, or ResetHero.
    #[inline(never)]
    pub fn teardown_pugna(&mut self, entity: Entity, full: bool) {
        self.retain_drain_links(|_, link| link.caster != entity && link.target != entity);
        self.pugna.wards.retain(|w| w.ward != entity);
        if full {
            self.pugna.blasts.retain(|b| b.caster != entity);
            let own_wards: Vec<Entity> = self
                .pugna
                .wards
                .iter()
                .filter(|w| w.owner == entity)
                .map(|w| w.ward)
                .collect();
            self.pugna.wards.retain(|w| w.owner != entity);
            for w in own_wards {
                if self.entities.contains(w) {
                    self.discard(w);
                }
            }
            self.pugna
                .oblivion_recasts
                .retain(|cast| cast.caster != entity);
        }
    }
}
