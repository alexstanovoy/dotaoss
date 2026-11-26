//! Terrorblade (`npc_dota_hero_terrorblade`), Dota 7.42a:
//! - Q — Reflection (`terrorblade_reflection`)
//! - W — Conjure Image (`terrorblade_conjure_image`)
//! - E — Metamorphosis (`terrorblade_metamorphosis`)
//! - D (Shard) — Demon Zeal (`terrorblade_demon_zeal`)
//! - F (Scepter) — Terror Wave (`terrorblade_terror_wave`)
//! - R — Sunder (`terrorblade_sunder`)
//! - Innate — Dark Unity (`terrorblade_dark_unity`)

use bota_core::heroes::terrorblade::data::{
    TERRORBLADE_CONJURE_IMAGE, TERRORBLADE_DARK_UNITY, TERRORBLADE_DEMON_ZEAL,
    TERRORBLADE_METAMORPHOSIS, TERRORBLADE_REFLECTION, TERRORBLADE_SUNDER, TERRORBLADE_TERROR_WAVE,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, point_ahead,
    rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{Modifier, RemovalReason, UnitOrder, World};

/// Bounded caps for Terrorblade illusions and rings.
const MAX_REFLECTION_ILLUSIONS_PER_OWNER: usize = 10;
const MAX_CONJURE_ILLUSIONS_PER_OWNER: usize = 10;
const MAX_TERROR_WAVES_PER_OWNER: usize = 8;
/// Aura linger ticks (0.5s = 15 ticks) for Metamorphosis and Dark Unity illusion auras.
const TB_AURA_LINGER_TICKS: u32 = 15;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TerrorWaveRing {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub delay_ticks: u32,
    pub elapsed_ticks: u32,
    pub max_radius: i32,
    pub speed: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub fear_ticks: u32,
    pub hit: Vec<Entity>,
}

impl StateHash for TerrorWaveRing {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.owner.state_hash(fnv);
        self.team.state_hash(fnv);
        self.center.state_hash(fnv);
        self.delay_ticks.state_hash(fnv);
        self.elapsed_ticks.state_hash(fnv);
        self.max_radius.state_hash(fnv);
        self.speed.state_hash(fnv);
        self.damage.state_hash(fnv);
        self.damage_amp_bp.state_hash(fnv);
        self.fear_ticks.state_hash(fnv);
        self.hit.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReflectionLink {
    pub owner: Entity,
    pub illusion: Option<Entity>,
    pub victim: Entity,
    pub dealt_bp: i32,
    pub potency_pct: u8,
}

state_hash!(ReflectionLink {
    owner,
    illusion,
    victim,
    dealt_bp,
    potency_pct
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MetamorphosisTransition {
    pub owner: Entity,
    pub level: u8,
    pub ready_at: u32,
    pub duration: u32,
}

state_hash!(MetamorphosisTransition {
    owner,
    level,
    ready_at,
    duration
});

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerrorbladeState {
    pub(crate) terror_waves: Vec<TerrorWaveRing>,
    pub(crate) reflections: Vec<ReflectionLink>,
    pub(crate) transformations: Vec<MetamorphosisTransition>,
}

impl StateHash for TerrorbladeState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.terror_waves.is_empty()
            && self.reflections.is_empty()
            && self.transformations.is_empty()
        {
            return;
        }
        fnv.u8(0x44);
        self.terror_waves.state_hash(fnv);
        self.reflections.state_hash(fnv);
        self.transformations.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TerrorbladeState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            terror_waves: vec![TerrorWaveRing {
                owner: crate::engine::Specimen::low(),
                team: Team::Radiant,
                center: Vec2::from_ints(10, 20),
                delay_ticks: 6,
                elapsed_ticks: 3,
                max_radius: 1600,
                speed: 1000,
                damage: 250,
                damage_amp_bp: 10_000,
                fear_ticks: 60,
                hit: vec![crate::engine::Specimen::high()],
            }],
            reflections: vec![ReflectionLink {
                owner: crate::engine::Specimen::low(),
                illusion: Some(crate::engine::Specimen::high()),
                victim: crate::engine::Specimen::high(),
                dealt_bp: 7500,
                potency_pct: 25,
            }],
            transformations: vec![MetamorphosisTransition {
                owner: crate::engine::Specimen::high(),
                level: 3,
                ready_at: 10,
                duration: 1500,
            }],
        }
    }
}

impl World {
    fn apply_metamorphosis_buff(
        &mut self,
        target: Entity,
        source: Entity,
        lvl: usize,
        dur_ticks: u32,
    ) {
        if self.metamorphosis_on(target).is_some_and(|held| {
            held.source == Some(source) && held.ticks_left.is_some_and(|left| left > dur_ticks)
        }) {
            return;
        }
        self.remove_modifiers_where(target, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::DEMON_ZEAL
        });
        let bonus_range = self.ab_int(source, &TERRORBLADE_METAMORPHOSIS, "bonus_range", lvl);
        let meta = Mk::StatMod {
            effect: Ef::METAMORPHOSIS,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_range: bonus_range as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.put_modifier(
            target,
            Modifier {
                cached_radius: Some(lvl as i32),
                ..Modifier::new(
                    meta,
                    Some(source),
                    Some(Inflictor::Ability(Ab::METAMORPHOSIS)),
                    Some(dur_ticks),
                )
            },
        );
        self.refresh_stats_of(target);
    }

    /// Q — Reflection: spawns an invulnerable illusion for each enemy hero in AoE.
    pub(crate) fn cast_reflection(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, aim, _)) = self.validate_point_cast(caster, Ab::REFLECTION, target, None)
        else {
            return false;
        };
        let d = &TERRORBLADE_REFLECTION;
        let radius = self.ab_int(caster, d, "range", lvl);
        let dur = self.ab_ticks(caster, d, "illusion_duration", lvl).max(1);
        let dealt_bp = (100 + self.ab_int(caster, d, "illusion_outgoing_damage", lvl)).max(0) * 100;
        let potency_pct = self.ab_int(caster, d, "illusion_effectiveness", lvl) as u8;
        let slow_mod = Mk::StatMod {
            effect: Ef::REFLECTION_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(self.ab_int(caster, d, "move_slow", lvl) as i16),
                attack_speed: -(self.ab_int(caster, d, "attack_slow", lvl) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let enemies: Vec<Entity> = self
            .enemies_in_radius(caster, aim, radius, true)
            .into_iter()
            .filter(|&e| self.kind.get(e) == Some(&UnitKind::Hero) && !self.wears_illusion(e))
            .collect();
        for enemy in enemies {
            self.start_reflection(
                ReflectionLink {
                    owner: caster,
                    illusion: None,
                    victim: enemy,
                    dealt_bp,
                    potency_pct,
                },
                slow_mod,
                dur,
            );
        }
        true
    }

    fn start_reflection(&mut self, mut link: ReflectionLink, slow: Mk, duration: u32) {
        let matching = self
            .terrorblade
            .reflections
            .iter()
            .position(|old| old.owner == link.owner && old.victim == link.victim);
        let at_cap = self
            .terrorblade
            .reflections
            .iter()
            .filter(|old| old.owner == link.owner)
            .count()
            >= MAX_REFLECTION_ILLUSIONS_PER_OWNER;
        let evicted = matching.or_else(|| {
            at_cap
                .then(|| {
                    self.terrorblade
                        .reflections
                        .iter()
                        .position(|old| old.owner == link.owner)
                })
                .flatten()
        });
        if let Some(index) = evicted {
            let old = self.terrorblade.reflections.remove(index);
            self.release_reflection(old);
        }
        self.apply_ability_mod(
            link.victim,
            slow,
            Some(link.owner),
            Ab::REFLECTION,
            Some(duration),
        );
        self.refresh_stats_of(link.victim);
        if !self.reflection_suppressed(link.victim) {
            link.illusion = self
                .reflection_slow_ticks(link)
                .and_then(|ticks| self.spawn_reflection(link, ticks));
        }
        self.terrorblade.reflections.push(link);
    }

    fn spawn_reflection(&mut self, link: ReflectionLink, duration: u32) -> Option<Entity> {
        let ReflectionLink {
            owner: caster,
            victim: enemy,
            dealt_bp,
            potency_pct,
            ..
        } = link;
        let e_pos = self.pos(enemy)?;
        let team = *self.team.get(caster)?;
        let facing = self
            .transform
            .get(enemy)
            .map_or(Angle::default(), |t| t.facing);
        let pos = self
            .resolve_landing_for(enemy, point_ahead(e_pos, facing, r::units(96)))
            .at;
        let ill = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: enemy,
            pos,
            facing,
            dealt_bp,
            taken_bp: r::NOMINAL_BP,
            item_potency: ItemPotency::from_percent(potency_pct),
            inflictor: Some(Inflictor::Ability(Ab::REFLECTION)),
            lifetime: IllusionLifetime::OnIllusion(duration),
            bounty_override: Some((0, 0)),
            copy_hp_mana: false,
        })?;
        self.owner.remove(ill);
        self.visibility.remove(ill);
        self.set_team(ill, team);
        let invuln_mod = Mk::StatMod {
            effect: Ef::REFLECTION_ILLUSION,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
        };
        self.apply_ability_mod(ill, invuln_mod, Some(caster), Ab::REFLECTION, None);
        self.refresh_stats_of(ill);
        self.set_order(
            ill,
            UnitOrder::Attack {
                target: enemy,
                last_seen: e_pos,
            },
        );
        Some(ill)
    }

    pub(crate) fn is_reflection(&self, unit: Entity) -> bool {
        self.illusion.contains(unit) && self.has_effect(unit, Ef::REFLECTION_ILLUSION)
    }

    pub(super) fn reflection_target(&self, unit: Entity) -> Option<Entity> {
        if !self.is_reflection(unit) {
            return None;
        }
        self.terrorblade
            .reflections
            .iter()
            .find(|link| link.illusion == Some(unit))
            .map(|link| link.victim)
            .filter(|&victim| !self.reflection_suppressed(victim))
    }

    fn reflection_slow_ticks(&self, link: ReflectionLink) -> Option<u32> {
        self.modifiers
            .get(link.victim)?
            .active()
            .find(|held| {
                held.kind.effect_id() == Ef::REFLECTION_SLOW && held.source == Some(link.owner)
            })?
            .ticks_left
    }

    fn reflection_suppressed(&self, unit: Entity) -> bool {
        self.is_debuff_immune(unit) || self.stats.get(unit).is_some_and(|stats| stats.spell_immune)
    }

    fn release_reflection(&mut self, link: ReflectionLink) {
        if self.remove_modifiers_where(link.victim, RemovalReason::Expired, |held| {
            held.kind.effect_id() == Ef::REFLECTION_SLOW && held.source == Some(link.owner)
        }) > 0
        {
            self.refresh_stats_of(link.victim);
        }
        if let Some(illusion) = link.illusion {
            self.despawn(illusion);
        }
    }

    /// W — Conjure Image: spawns a high-damage illusion of the caster.
    pub(crate) fn cast_conjure_image(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(from) = self.transform.get(caster).copied() else {
            return false;
        };
        let d = &TERRORBLADE_CONJURE_IMAGE;
        let dur = self.ab_ticks(caster, d, "illusion_duration", lvl).max(1);
        let dealt_bp = (100 + self.ab_int(caster, d, "illusion_outgoing_damage", lvl)).max(0) * 100;
        let taken_bp = (100 + self.ab_int(caster, d, "illusion_incoming_damage", lvl)).max(0) * 100;
        self.cap_owned_illusions(caster, Ab::CONJURE_IMAGE, MAX_CONJURE_ILLUSIONS_PER_OWNER);
        let pos = self
            .resolve_landing_for(caster, point_ahead(from.pos, from.facing, r::units(108)))
            .at;
        let Some(ill) = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos,
            facing: from.facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::CONJURE_IMAGE)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: true,
        }) else {
            return false;
        };
        if let Some(meta_lvl) = self.active_metamorphosis_level(caster) {
            self.apply_metamorphosis_buff(ill, caster, meta_lvl, TB_AURA_LINGER_TICKS);
        }
        true
    }

    fn metamorphosis_on(&self, unit: Entity) -> Option<&Modifier> {
        self.modifiers
            .get(unit)?
            .active()
            .find(|held| held.kind.effect_id() == Ef::METAMORPHOSIS)
    }

    fn active_metamorphosis_level(&self, unit: Entity) -> Option<usize> {
        let held = self.metamorphosis_on(unit)?;
        (held.source == Some(unit)).then(|| held.cached_radius.unwrap_or(0).max(0) as usize)
    }

    pub(super) fn demon_zeal_locked(&self, unit: Entity) -> bool {
        self.metamorphosis_on(unit).is_some()
            || self
                .terrorblade
                .transformations
                .iter()
                .any(|entry| entry.owner == unit)
    }

    /// E — Metamorphosis: transforms caster (and nearby illusions) into a ranged demon.
    pub(crate) fn cast_metamorphosis(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &TERRORBLADE_METAMORPHOSIS;
        let delay = self.ab_ticks(caster, data, "transformation_time", lvl);
        let duration = self.ab_ticks(caster, data, "duration", lvl).max(1);
        self.terrorblade
            .transformations
            .retain(|entry| entry.owner != caster);
        self.terrorblade
            .transformations
            .push(MetamorphosisTransition {
                owner: caster,
                level: lvl as u8,
                ready_at: self.tick.saturating_add(delay),
                duration,
            });
        true
    }

    fn tick_metamorphosis_transitions(&mut self) {
        let mut active = Vec::new();
        self.terrorblade.transformations.retain(|entry| {
            if entry.ready_at > self.tick {
                return true;
            }
            active.push(*entry);
            false
        });
        for entry in active {
            if self.alive(entry.owner) {
                self.apply_metamorphosis_buff(
                    entry.owner,
                    entry.owner,
                    usize::from(entry.level),
                    entry.duration,
                );
            }
        }
    }

    fn pulse_metamorphosis_aura(&mut self, caster: Entity, lvl: usize) {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let radius = self.ab_int(
            caster,
            &TERRORBLADE_METAMORPHOSIS,
            "metamorph_aura_tooltip",
            lvl,
        );
        let reach = self.widened_of(caster, radius);
        let illusions: Vec<Entity> = self
            .owned_illusions(caster)
            .filter(|&e| {
                self.alive(e)
                    && !self.is_reflection(e)
                    && self.pos(e).is_some_and(|p| p.within(pos, reach))
            })
            .collect();
        for ill in illusions {
            self.apply_metamorphosis_buff(ill, caster, lvl, TB_AURA_LINGER_TICKS);
        }
    }

    /// D (Shard) — Demon Zeal: spends % current HP (non-lethal) to buff caster and illusions.
    pub(crate) fn cast_demon_zeal(&mut self, caster: Entity) -> bool {
        if !self.has_shard(caster) || !self.alive(caster) || self.demon_zeal_locked(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let d = &TERRORBLADE_DEMON_ZEAL;
        let hp_cost_pct = self.ab_int(caster, d, "health_cost_pct", 0).clamp(0, 99);
        if hp_cost_pct > 0
            && let Some(h) = self.health.get_mut(caster)
        {
            let cost_raw = (i64::from(h.hp.raw) * i64::from(hp_cost_pct) / 100) as i32;
            h.hp = Fixed {
                raw: (h.hp.raw - cost_raw).max(Fixed::ONE.raw),
            };
        }
        let dur = self.ab_ticks(caster, d, "duration", 0).max(1);
        let buff = Mk::StatMod {
            effect: Ef::DEMON_ZEAL,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: self.ab_int(caster, d, "berserk_bonus_attack_speed", 0) as i16,
                move_speed: self.ab_int(caster, d, "berserk_bonus_movement_speed", 0) as i16,
                hp_regen_tenths: (self.ab_int(caster, d, "hp_regen", 0) * 10) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(caster, buff, Some(caster), Ab::DEMON_ZEAL, Some(dur));
        self.refresh_stats_of(caster);
        let reach = self.widened_of(caster, self.ab_int(caster, d, "radius", 0));
        let illusions: Vec<Entity> = self
            .owned_illusions(caster)
            .filter(|&e| {
                self.alive(e)
                    && !self.is_reflection(e)
                    && self.pos(e).is_some_and(|p| p.within(pos, reach))
            })
            .collect();
        for ill in illusions {
            self.apply_ability_mod(ill, buff, Some(caster), Ab::DEMON_ZEAL, Some(dur));
            self.refresh_stats_of(ill);
        }
        true
    }

    /// F (Scepter) — Terror Wave: grants brief Metamorphosis and unleashes a fear ring.
    pub(crate) fn cast_terror_wave(&mut self, caster: Entity) -> bool {
        if !self.has_scepter(caster) || !self.alive(caster) {
            return false;
        }
        let (Some(center), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let d = &TERRORBLADE_TERROR_WAVE;
        let meta_dur = self.ab_ticks(caster, d, "scepter_meta_duration", 0).max(1);
        let meta_lvl = usize::from(self.carried_level(caster, Ab::METAMORPHOSIS).max(1) - 1);
        self.apply_metamorphosis_buff(caster, caster, meta_lvl, meta_dur);
        if let Some(level) = self.active_metamorphosis_level(caster) {
            self.pulse_metamorphosis_aura(caster, level);
        }

        if self
            .terrorblade
            .terror_waves
            .iter()
            .filter(|ring| ring.owner == caster)
            .count()
            >= MAX_TERROR_WAVES_PER_OWNER
            && let Some(index) = self
                .terrorblade
                .terror_waves
                .iter()
                .position(|ring| ring.owner == caster)
        {
            self.terrorblade.terror_waves.remove(index);
        }
        self.terrorblade.terror_waves.push(TerrorWaveRing {
            owner: caster,
            team: side,
            center,
            delay_ticks: self.ab_ticks(caster, d, "scepter_spawn_delay", 0),
            elapsed_ticks: 0,
            max_radius: self.ab_int(caster, d, "scepter_radius", 0),
            speed: self.ab_int(caster, d, "scepter_speed", 0).max(1),
            damage: self.ab_int(caster, d, "damage", 0),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            fear_ticks: self.ab_ticks(caster, d, "fear_duration", 0),
            hit: Vec::new(),
        });
        true
    }

    /// R — Sunder: swaps current HP percentages between caster and target hero.
    pub(crate) fn cast_sunder(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let minimum = self.sunder_minimum(caster, lvl);
        self.cast_sunder_with_minimum(caster, target, minimum)
    }

    pub(super) fn sunder_minimum(&self, caster: Entity, level: usize) -> i32 {
        self.ab_int(caster, &TERRORBLADE_SUNDER, "hit_point_minimum_pct", level)
            .clamp(0, 100)
    }

    pub(crate) fn sunder_target_immune(&self, unit: Entity) -> bool {
        self.is_debuff_immune(unit) || self.stats.get(unit).is_some_and(|s| s.spell_immune)
    }

    pub(super) fn cast_sunder_with_minimum(
        &mut self,
        caster: Entity,
        target: Target,
        minimum: i32,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SUNDER, target, None, false) else {
            return false;
        };
        if uc.target == caster
            || self.refuses_immune_target(&bota_core::heroes::terrorblade::SUNDER, target)
        {
            return false;
        }
        let own = self.team.get(uc.target) == Some(&uc.side);
        if !own
            && self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::SUNDER, true)
        {
            return true;
        }
        if self.sunder_target_immune(uc.target) {
            return false;
        }
        let (Some(c_hp), Some(c_st), Some(t_hp), Some(t_st)) = (
            self.health.get(caster).copied(),
            self.stats.get(caster).copied(),
            self.health.get(uc.target).copied(),
            self.stats.get(uc.target).copied(),
        ) else {
            return false;
        };
        if c_st.max_hp.raw <= 0 || t_st.max_hp.raw <= 0 {
            return false;
        }
        let min_bp = i64::from(minimum) * 100;
        let c_bp = (i64::from(c_hp.hp.raw) * 10_000 / i64::from(c_st.max_hp.raw)).clamp(0, 10_000);
        let t_bp = (i64::from(t_hp.hp.raw) * 10_000 / i64::from(t_st.max_hp.raw)).clamp(0, 10_000);
        let new_c = ((i64::from(c_st.max_hp.raw) * t_bp.max(min_bp)) / 10_000)
            .clamp(i64::from(Fixed::ONE.raw), i64::from(c_st.max_hp.raw))
            as i32;
        let new_t = ((i64::from(t_st.max_hp.raw) * c_bp.max(min_bp)) / 10_000)
            .clamp(i64::from(Fixed::ONE.raw), i64::from(t_st.max_hp.raw))
            as i32;
        if let Some(health) = self.health.get_mut(caster) {
            health.hp = Fixed { raw: new_c };
        }
        if let Some(health) = self.health.get_mut(uc.target) {
            health.hp = Fixed { raw: new_t };
        }
        true
    }

    /// Per-tick update for Terrorblade: auras, Reflection cleanup, and Terror Wave rings.
    pub(crate) fn tick_terrorblade(&mut self) {
        self.tick_metamorphosis_transitions();
        self.tick_tb_auras();
        self.tick_tb_reflections();
        self.tick_terror_waves();
    }

    fn tick_tb_auras(&mut self) {
        let holders: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&u| {
                self.alive(u)
                    && !self.wears_illusion(u)
                    && (self.active_metamorphosis_level(u).is_some()
                        || self.carried_level(u, Ab::DARK_UNITY) > 0)
            })
            .collect();
        for u in holders {
            if let Some(meta_lvl) = self.active_metamorphosis_level(u) {
                self.pulse_metamorphosis_aura(u, meta_lvl);
            }
            if self.carried_level(u, Ab::DARK_UNITY) > 0 {
                self.pulse_dark_unity_aura(u);
            }
        }
    }

    fn pulse_dark_unity_aura(&mut self, caster: Entity) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let d = &TERRORBLADE_DARK_UNITY;
        let reach = self.widened_of(caster, self.ab_int(caster, d, "radius", 0));
        let inside_pct = self.ab_int(caster, d, "inside_radius_bonus_damage_pct", 0);
        let outside_pct = self.ab_int(caster, d, "outside_radius_bonus_damage_pct", 0);
        let illusions: Vec<_> = self
            .owned_illusions(caster)
            .filter(|&unit| self.alive(unit))
            .map(|unit| (unit, self.pos(unit).is_some_and(|at| at.within(pos, reach))))
            .collect();
        for (ill, near) in illusions {
            let pct = if near { inside_pct } else { outside_pct };
            if pct != 0 {
                let aura = Mk::StatMod {
                    effect: Ef::DARK_UNITY,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        outgoing_damage_pct: pct as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.put_modifier(
                    ill,
                    Modifier {
                        breakable: true,
                        ..Modifier::new(
                            aura,
                            Some(caster),
                            Some(Inflictor::Ability(Ab::DARK_UNITY)),
                            Some(TB_AURA_LINGER_TICKS),
                        )
                    },
                );
                self.refresh_stats_of(ill);
            }
        }
    }

    fn tick_tb_reflections(&mut self) {
        let mut links = std::mem::take(&mut self.terrorblade.reflections);
        let mut ended = Vec::new();
        let mut suspended = Vec::new();
        links.retain_mut(|link| {
            let Some(ticks) = self.reflection_slow_ticks(*link).filter(|_| {
                self.alive(link.victim)
                    && self.entities.contains(link.owner)
                    && self.foes(link.owner, link.victim)
            }) else {
                ended.push(*link);
                return false;
            };
            if self.reflection_suppressed(link.victim) {
                suspended.extend(link.illusion.take());
            } else if let Some(illusion) = link.illusion {
                self.renew_reflection_order(illusion, link.victim);
            } else {
                link.illusion = self.spawn_reflection(*link, ticks);
            }
            true
        });
        self.terrorblade.reflections = links;
        for link in ended {
            self.release_reflection(link);
        }
        for illusion in suspended {
            self.despawn(illusion);
        }
    }

    fn renew_reflection_order(&mut self, illusion: Entity, victim: Entity) {
        let last_seen = self
            .team
            .get(illusion)
            .filter(|&&team| self.can_see(team, victim))
            .and_then(|_| self.pos(victim));
        if let Some(last_seen) = last_seen {
            self.set_order(
                illusion,
                UnitOrder::Attack {
                    target: victim,
                    last_seen,
                },
            );
        } else if !matches!(self.orders.get(illusion).map(|orders| orders.current),
            Some(UnitOrder::Attack { target, .. }) if target == victim)
        {
            self.set_order(illusion, UnitOrder::Stand);
        }
    }

    fn tick_terror_waves(&mut self) {
        if self.terrorblade.terror_waves.is_empty() {
            return;
        }
        let mut idx = 0;
        while idx < self.terrorblade.terror_waves.len() {
            if self.advance_terror_wave(idx) {
                self.terrorblade.terror_waves.remove(idx);
            } else {
                idx += 1;
            }
        }
    }

    fn advance_terror_wave(&mut self, idx: usize) -> bool {
        if self.terrorblade.terror_waves[idx].delay_ticks > 0 {
            self.terrorblade.terror_waves[idx].delay_ticks -= 1;
            return false;
        }
        self.terrorblade.terror_waves[idx].elapsed_ticks += 1;
        let (owner, team, center, elapsed, max_r, speed, dmg, amp, fear_ticks) = {
            let w = &self.terrorblade.terror_waves[idx];
            (
                w.owner,
                w.team,
                w.center,
                w.elapsed_ticks,
                w.max_radius,
                w.speed,
                w.damage,
                w.damage_amp_bp,
                w.fear_ticks,
            )
        };
        let widened_max = self.widened_of(owner, max_r);
        let cur_r = Fixed {
            raw: (i64::from(r::units(speed).raw) * i64::from(elapsed)
                / i64::from(r::TICKS_PER_SECOND))
            .min(i64::from(widened_max.raw)) as i32,
        };
        let mut victims = Vec::new();
        self.bodies.near(center, cur_r, |body| {
            let unit = body.entity;
            if self.valid_area_enemy(team, unit, true)
                && !self.terrorblade.terror_waves[idx].hit.contains(&unit)
                && self
                    .pos(unit)
                    .is_some_and(|at| at.within(center, cur_r + body.bound))
            {
                victims.push(unit);
            }
        });
        victims.sort_unstable();
        for victim in victims {
            self.terrorblade.terror_waves[idx].hit.push(victim);
            self.terror_wave_hit(owner, victim, dmg, amp, fear_ticks);
        }
        cur_r >= widened_max
    }

    fn terror_wave_hit(&mut self, owner: Entity, victim: Entity, damage: i32, amp: i32, fear: u32) {
        if damage > 0 {
            self.push_piercing_spell_hit(
                Some(owner),
                Ab::TERROR_WAVE,
                victim,
                damage,
                Dk::Magical,
                amp,
            );
        }
        if fear == 0 || self.kind.get(victim) != Some(&UnitKind::Hero) {
            return;
        }
        let fear_mod = Mk::StatMod {
            effect: Ef::TERROR_WAVE_FEAR,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::FEARED,
        };
        self.apply_ability_mod(victim, fear_mod, Some(owner), Ab::TERROR_WAVE, Some(fear));
        self.refresh_stats_of(victim);
    }

    /// Cleans up Terrorblade runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_terrorblade(&mut self, entity: Entity, full: bool) {
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::METAMORPHOSIS | Ef::DEMON_ZEAL | Ef::DARK_UNITY
            )
        });
        self.terrorblade
            .transformations
            .retain(|entry| entry.owner != entity);
        if !full {
            return;
        }
        self.terrorblade.terror_waves.retain(|w| w.owner != entity);
        let mut released = Vec::new();
        self.terrorblade.reflections.retain(|link| {
            let drop =
                link.owner == entity || link.illusion == Some(entity) || link.victim == entity;
            if drop {
                let mut old = *link;
                if old.illusion == Some(entity) {
                    old.illusion = None;
                }
                released.push(old);
            }
            !drop
        });
        for link in released {
            self.release_reflection(link);
        }
    }
}
