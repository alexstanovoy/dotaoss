//! Shared homing spell projectile system (`TrackingProjectile`).

use bota_core::{facing_towards, move_towards, per_tick, rules};
use bota_proto::{EventKind, Inflictor, Team, Vec2};

use crate::engine::Entity;
use crate::game::{Event, EventVisibility, TrackingPayload, TrackingProjectile, World, wire_id};
use bota_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;

impl World {
    /// Spawns a homing [`TrackingProjectile`] at `from` belonging to `side`.
    pub(crate) fn spawn_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
    ) -> Entity {
        let missile = self.spawn_placed(from, facing_towards(from, proj.last_pos), side);
        if matches!(
            proj.payload,
            TrackingPayload::SpellHit {
                ability: bota_proto::AbilityId::ENSNARE,
                ..
            }
        ) {
            self.naga_siren.nets.push((proj.owner, missile));
        }
        self.tracking.insert(missile, proj);
        missile
    }

    /// Emits `EventKind::Landed` with fog/invis privacy: only teams that can see `target`
    /// receive the event, and `source_told_to` is gated by [`World::who_may_name`].
    pub(crate) fn emit_projectile_landed(
        &mut self,
        missile: Entity,
        inflictor: Inflictor,
        owner: Entity,
        target: Entity,
        at: Vec2,
    ) {
        let visible_to = self.who_may_know(target, None);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor,
                    caster: Some(wire_id(owner)),
                    at,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(owner)),
            });
        }
    }

    /// Returns `true` if `victim` is spell-immune or absorbs `missile` with a spell block.
    pub(crate) fn projectile_spell_blocked(&mut self, missile: Entity, victim: Entity) -> bool {
        if self.is_spell_blocked(victim, false) {
            return true;
        }
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        let hit = super::spell_block::absorb(
            victim,
            side,
            &mut self.abilities,
            &self.stats,
            &self.modifiers,
            &self.team,
            self.wtf,
        );
        if let Some(b) = hit {
            self.tell_ability_triggered(b.unit, b.ability);
        }
        hit.is_some()
    }

    /// Phase entry point for advancing in-flight tracking spell projectiles.
    pub fn step_tracking_phase(&mut self) {
        self.disjoint_newly_hidden();
        self.tick_tracking_projectiles();
    }

    /// Advances all in-flight [`TrackingProjectile`] entities by one tick.
    pub(crate) fn tick_tracking_projectiles(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut proj) = self.tracking.get(entity).copied() else {
                continue;
            };
            if !matches!(proj.payload, TrackingPayload::ConcussiveGrenade { .. })
                && self.alive(proj.target)
                && let Some(pos) = self.pos(proj.target)
            {
                proj.last_pos = pos;
            }
            let step = per_tick(rules::units(proj.speed));
            let Some((next, facing)) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, proj.last_pos, step);
                at.facing = facing_towards(at.pos, proj.last_pos);
                at.pos = next;
                (next, at.facing)
            }) else {
                if let TrackingPayload::StormBolt {
                    carrying_sven: true,
                    ..
                } = proj.payload
                {
                    self.release_stormbolt_sven(proj.owner, proj.last_pos, None);
                } else if matches!(proj.payload, TrackingPayload::DeathSeeker { .. }) {
                    self.release_death_seeker(proj.owner, proj.last_pos);
                }
                if let TrackingPayload::Assassinate { .. } = proj.payload {
                    self.clear_assassinate_mark(proj.owner, proj.target);
                }
                self.naga_siren
                    .nets
                    .retain(|&(_, missile)| missile != entity);
                self.tracking.remove(entity);
                self.discard(entity);
                continue;
            };

            if let TrackingPayload::StormBolt {
                ref mut carrying_sven,
                ..
            } = proj.payload
                && *carrying_sven
            {
                if self.alive(proj.owner)
                    && self.is_stormbolt_hidden(proj.owner)
                    && self.has_scepter(proj.owner)
                {
                    if let Some(sven_t) = self.transform.get_mut(proj.owner) {
                        sven_t.pos = next;
                        sven_t.facing = facing;
                    }
                } else {
                    if self.alive(proj.owner) && self.is_stormbolt_hidden(proj.owner) {
                        self.release_stormbolt_sven(proj.owner, next, None);
                    }
                    *carrying_sven = false;
                }
            } else if matches!(proj.payload, TrackingPayload::DeathSeeker { .. })
                && self.alive(proj.owner)
                && self.is_death_seeker_hidden(proj.owner)
                && let Some(necro_t) = self.transform.get_mut(proj.owner)
            {
                necro_t.pos = next;
                necro_t.facing = facing;
            }

            if matches!(proj.payload, TrackingPayload::ConcussiveGrenade { .. })
                && let Some(side) = self.team.get(entity).copied()
            {
                self.add_fow_viewer(side, next, rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 1);
            }

            if next == proj.last_pos {
                self.resolve_tracking_impact(entity, proj);
                if let TrackingPayload::Assassinate { .. } = proj.payload {
                    self.clear_assassinate_mark(proj.owner, proj.target);
                }
                self.naga_siren
                    .nets
                    .retain(|&(_, missile)| missile != entity);
                self.tracking.remove(entity);
                self.discard(entity);
            } else {
                self.tracking.insert(entity, proj);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Disjoints all in-flight disjointable [`TrackingProjectile`]s targeting `unit`.
    pub(crate) fn disjoint_tracking_projectiles(&mut self, unit: Entity) {
        let dodged_spells = self.disjoint_tracking_projectiles_for(unit, false);
        if dodged_spells > 0 {
            self.on_disjoint_puckish(unit, 0, dodged_spells);
        }
    }

    /// Disjoints in-flight disjointable [`TrackingProjectile`]s targeting `unit`, returning the
    /// number of enemy spell projectiles dodged without invoking Puckish callbacks directly.
    /// When `undetected_only` is `true`, only projectiles whose source side cannot see `unit`
    /// are disjointed, and undetectable exemptions (such as Assassinate) remain in flight.
    pub(crate) fn disjoint_tracking_projectiles_for(
        &mut self,
        unit: Entity,
        undetected_only: bool,
    ) -> u32 {
        let my_team = self.team.get(unit).copied();
        let mut dodged_spells = 0u32;
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(proj) = self.tracking.get(entity).copied() else {
                continue;
            };
            if !proj.disjointable || proj.target != unit {
                continue;
            }
            if undetected_only {
                if matches!(proj.payload, TrackingPayload::Assassinate { .. }) {
                    continue;
                }
                let source_side = self
                    .team
                    .get(entity)
                    .copied()
                    .or_else(|| self.team.get(proj.owner).copied());
                if source_side.is_some_and(|side| self.target_visible_to_side(unit, side)) {
                    continue;
                }
            }
            if self.team.get(proj.owner).copied() != my_team {
                dodged_spells = dodged_spells.saturating_add(1);
            }
            if let TrackingPayload::StormBolt {
                carrying_sven: true,
                ..
            } = proj.payload
                && let Some(at) = self.pos(entity)
            {
                self.release_stormbolt_sven(proj.owner, at, None);
            }
            if let TrackingPayload::Assassinate { .. } = proj.payload {
                self.clear_assassinate_mark(proj.owner, proj.target);
            }
            self.naga_siren
                .nets
                .retain(|&(_, missile)| missile != entity);
            self.tracking.remove(entity);
            self.discard(entity);
        }
        self.recycle_entity_snapshot(entities);
        dodged_spells
    }

    fn resolve_tracking_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        match proj.payload {
            TrackingPayload::StormBolt { .. } => self.storm_bolt_impact(missile, proj),
            TrackingPayload::QopDagger { .. } => self.qop_dagger_impact(missile, proj),
            TrackingPayload::ScreamBolt { .. } => self.scream_bolt_impact(missile, proj),
            TrackingPayload::ParalyzingCask { .. } => self.paralyzing_cask_impact(missile, proj),
            TrackingPayload::MaledictSpread { .. } => self.maledict_spread_impact(missile, proj),
            TrackingPayload::DeathWardShot { .. } => self.death_ward_shot_impact(missile, proj),
            TrackingPayload::ItemEffect { .. } => self.item_effect_impact(missile, proj),
            TrackingPayload::EchoSlam { .. } => self.echo_slam_impact(missile, proj),
            TrackingPayload::DeathPulse { .. } => self.death_pulse_impact(missile, proj),
            TrackingPayload::DeathSeeker { .. } => self.death_seeker_impact(missile, proj),
            TrackingPayload::Assassinate { .. } => self.assassinate_impact(missile, proj),
            TrackingPayload::ConcussiveGrenade { .. } => {
                self.concussive_grenade_impact(missile, proj)
            }
            TrackingPayload::Gush { .. } => self.gush_impact(missile, proj),
            TrackingPayload::DeadInTheWater { .. } => self.dead_in_the_water_impact(missile, proj),
            TrackingPayload::ViperStrike { .. } => self.viper_strike_impact(missile, proj),
            TrackingPayload::RocketBarrage { .. } => self.rocket_barrage_impact(missile, proj),
            TrackingPayload::SplinterBlast { .. } => {
                self.splinter_blast_primary_impact(missile, proj)
            }
            TrackingPayload::Spiderlings(payload) => {
                self.on_spawn_spiderlings_impact(proj.owner, proj.target, payload);
            }
            TrackingPayload::WarpFlare(warp) => self.warp_flare_impact(missile, proj, warp),
            TrackingPayload::FortunesEnd(impact) => {
                self.impact_fortunes_end_projectile(missile, proj, impact)
            }
            TrackingPayload::SpellHit {
                ability: bota_proto::AbilityId::STRONGMAN_TONIC,
                modifier: Some(buff),
                modifier_ticks,
                source_team,
                ..
            } => self.strongman_tonic_lands(proj, buff, modifier_ticks, source_team),
            TrackingPayload::SpellHit { .. } => self.spell_hit_impact(missile, proj),
        }
    }

    fn strongman_tonic_lands(
        &mut self,
        projectile: TrackingProjectile,
        buff: bota_core::ModifierKind,
        duration: u32,
        side: bota_proto::Team,
    ) {
        let on = projectile.target;
        if self.team.get(on) == Some(&side) && !self.is_spell_blocked(on, true) {
            self.apply_ability_mod(
                on,
                buff,
                Some(projectile.owner),
                bota_proto::AbilityId::STRONGMAN_TONIC,
                Some(duration),
            );
            self.track_strongman_tonic(projectile.owner, on, buff);
            self.ensure_stats(on);
        }
    }

    /// Spawns a generic [`TrackingPayload::SpellHit`] homing projectile from `caster` towards
    /// `target`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_spell_projectile(
        &mut self,
        caster: Entity,
        target: Entity,
        ability: bota_proto::AbilityId,
        speed: i32,
        disjointable: bool,
        damage: i32,
        damage_kind: bota_proto::DamageKind,
        stun_ticks: u16,
        modifier: Option<bota_core::ModifierKind>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
    ) -> Entity {
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);
        let last_pos = self.pos(target).unwrap_or(from);
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), damage_kind);
        let reflected = self.item_wave_c.reflecting;
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target,
                last_pos,
                speed: speed.max(1),
                disjointable,
                payload: TrackingPayload::SpellHit {
                    ability,
                    damage,
                    damage_kind,
                    damage_amp_bp,
                    stun_ticks,
                    modifier,
                    modifier_ticks,
                    aoe_radius,
                    pierces_bkb,
                    blockable,
                    reflected,
                    source_team,
                    lance_summon: None,
                },
            },
        )
    }

    pub(crate) fn clear_ensnare_projectiles(&mut self, entity: Entity) {
        let mut nets = Vec::new();
        self.naga_siren.nets.retain(|&(owner, net)| {
            if owner == entity {
                nets.push(net);
            }
            owner != entity && net != entity
        });
        for net in nets {
            self.tracking.remove(net);
            self.discard(net);
        }
    }

    /// Resolves a generic [`TrackingPayload::SpellHit`] projectile arriving at `proj.target`.
    pub(crate) fn spell_hit_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            ability,
            damage,
            damage_kind,
            damage_amp_bp,
            stun_ticks,
            modifier,
            modifier_ticks,
            aoe_radius,
            pierces_bkb,
            blockable,
            reflected,
            source_team,
            lance_summon,
        } = proj.payload
        else {
            return;
        };
        if ability == bota_proto::AbilityId::CHAIN_FROST {
            self.chain_frost_impact(missile, proj);
            return;
        }
        if ability == bota_proto::AbilityId::SHACKLESHOT {
            self.shackleshot_impact(missile, proj);
            return;
        }
        let with = Inflictor::Ability(ability);
        self.emit_projectile_landed(missile, with, proj.owner, proj.target, proj.last_pos);
        self.on_skywrath_projectile_impact(proj.owner, ability, proj.last_pos);

        let excluded = if ability == bota_proto::AbilityId::ENSNARE {
            self.ensnare_excludes_target(proj.target)
        } else {
            self.stats
                .get(proj.target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        };
        if blockable && self.alive(proj.target) && !excluded {
            if !reflected
                && !self.item_wave_c.reflecting
                && self.alive(proj.owner)
                && self
                    .team
                    .get(proj.target)
                    .is_some_and(|&t| t != source_team)
                && self.has_echo_shell(proj.target)
            {
                let target_side = self.team.get(proj.target).copied().unwrap_or(Team::Neutral);
                let from = self.pos(proj.target).unwrap_or(proj.last_pos);
                let to = self.pos(proj.owner).unwrap_or(from);
                let reflect_amp = self.outgoing_spell_amp_bp(Some(proj.target), damage_kind);
                let reflected_missile = self.spawn_tracking_projectile(
                    from,
                    target_side,
                    TrackingProjectile {
                        owner: proj.target,
                        target: proj.owner,
                        last_pos: to,
                        speed: proj.speed,
                        disjointable: proj.disjointable,
                        payload: TrackingPayload::SpellHit {
                            ability,
                            damage,
                            damage_kind,
                            damage_amp_bp: reflect_amp,
                            stun_ticks,
                            modifier,
                            modifier_ticks,
                            aoe_radius,
                            pierces_bkb,
                            blockable,
                            reflected: true,
                            source_team: target_side,
                            lance_summon,
                        },
                    },
                );
                if ability == bota_proto::AbilityId::DEAD_SHOT {
                    self.copy_dead_shot_level(missile, reflected_missile);
                }
                if self.has_effect(proj.target, bota_proto::EffectId::COUNTERSPELL) {
                    self.on_counterspell_reflect(proj.target, proj.owner);
                }
            }
            if self.try_spell_block(proj.target, source_team) {
                if ability == bota_proto::AbilityId::DEAD_SHOT {
                    let _ = self.take_dead_shot_level(missile, proj.owner);
                }
                return;
            }
        }

        let cs_lvl = if reflected {
            self.carried_level(proj.owner, bota_proto::AbilityId::COUNTERSPELL)
        } else {
            0
        };
        let reflect_amp_pct = if cs_lvl > 0 {
            self.lv_int(
                proj.owner,
                &CS_V.reflected_debuff_duration_pct,
                usize::from(cs_lvl - 1),
            ) as i16
        } else {
            0
        };
        if reflect_amp_pct != 0 {
            self.item_wave_c.reflecting = true;
            self.item_wave_c.reflect_debuff_amp_pct = reflect_amp_pct;
        }

        if matches!(
            ability,
            bota_proto::AbilityId::STIFLING_DAGGER
                | bota_proto::AbilityId::DEAD_SHOT
                | bota_proto::AbilityId::SPECTRAL_SLUG
                | bota_proto::AbilityId::BERSERK_POTION
        ) {
            match ability {
                bota_proto::AbilityId::STIFLING_DAGGER => self.stifling_dagger_impact(proj),
                bota_proto::AbilityId::DEAD_SHOT => self.dead_shot_impact(missile, proj),
                bota_proto::AbilityId::SPECTRAL_SLUG => self.spectral_slug_impact(proj),
                bota_proto::AbilityId::BERSERK_POTION => self.berserk_potion_impact(proj),
                _ => {}
            }
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::CHAOS_BOLT {
            self.chaos_bolt_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::IGNITE {
            self.ignite_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::NOXIOUS_PLAGUE {
            self.noxious_plague_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::MIST_COIL {
            self.mist_coil_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::MAGIC_MISSILE {
            self.magic_missile_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        if ability == bota_proto::AbilityId::VISCOUS_NASAL_GOO {
            self.viscous_nasal_goo_impact(proj);
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }

        if ability == bota_proto::AbilityId::ENSNARE {
            if let Some(modifier) = modifier {
                self.on_ensnare_impact(proj.owner, proj.target, modifier, modifier_ticks);
            }
            if reflect_amp_pct != 0 {
                self.item_wave_c.reflecting = false;
                self.item_wave_c.reflect_debuff_amp_pct = 0;
            }
            return;
        }
        let victims = self.spell_hit_victims(
            proj,
            source_team,
            aoe_radius,
            pierces_bkb || damage_kind == bota_proto::DamageKind::Magical,
        );

        for victim in victims {
            if damage > 0 {
                let mut hit = crate::game::Hit::spell(
                    Some(proj.owner),
                    Some(with),
                    victim,
                    damage,
                    damage_kind,
                    damage_amp_bp,
                );
                if pierces_bkb {
                    hit = hit.with_pierces_immunity(true);
                }
                self.hits.push_back(hit);
            }
            if stun_ticks > 0 {
                self.apply_ability_mod(
                    victim,
                    bota_core::ModifierKind::Stunned,
                    Some(proj.owner),
                    ability,
                    Some(u32::from(stun_ticks)),
                );
            }
            if let Some(mut mod_kind) = modifier {
                if let bota_core::ModifierKind::Periodic { ref mut since, .. } = mod_kind {
                    *since = self.tick;
                }
                let dur = (modifier_ticks > 0).then_some(modifier_ticks);
                self.apply_ability_mod(victim, mod_kind, Some(proj.owner), ability, dur);
            }
            if stun_ticks > 0 || modifier.is_some() {
                self.ensure_stats(victim);
            }
            if ability == bota_proto::AbilityId::POISON_TOUCH {
                self.on_dazzle_poison_touch_impact(proj.owner, victim);
            }
            if let Some(summon) = lance_summon {
                self.on_spirit_lance_impact(proj.owner, victim, proj.last_pos, summon);
            }
        }
        if reflect_amp_pct != 0 {
            self.item_wave_c.reflecting = false;
            self.item_wave_c.reflect_debuff_amp_pct = 0;
        }
    }

    fn spell_hit_victims(
        &self,
        proj: TrackingProjectile,
        source_team: Team,
        aoe_radius: i32,
        eligible_through_immunity: bool,
    ) -> Vec<Entity> {
        if aoe_radius > 0 {
            let reach = self.widened_of(proj.owner, aoe_radius);
            self.entities
                .iter()
                .filter(|&other| {
                    let hull = self
                        .hull
                        .get(other)
                        .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
                    self.valid_area_enemy(source_team, other, eligible_through_immunity)
                        && self
                            .pos(other)
                            .is_some_and(|pos| pos.within(proj.last_pos, reach + hull))
                })
                .collect()
        } else if self.valid_area_enemy(source_team, proj.target, eligible_through_immunity) {
            vec![proj.target]
        } else {
            Vec::new()
        }
    }
}
