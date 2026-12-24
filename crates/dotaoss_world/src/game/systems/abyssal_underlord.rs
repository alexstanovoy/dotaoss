//! Underlord (`npc_dota_hero_abyssal_underlord`):
//! - Q — Firestorm (`abyssal_underlord_firestorm`)
//! - W — Pit of Malice (`abyssal_underlord_pit_of_malice`)
//! - E — Atrophy Aura (`abyssal_underlord_atrophy_aura`)
//! - R — Fiend's Gate (`abyssal_underlord_dark_portal`)
//! - Innate — Invading Force / Raid Boss (`abyssal_underlord_raid_boss`)

use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, clamp_to_map,
    facing_towards, isqrt64, kind_def, point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Period, Target, Team, UnitKind, Vec2,
};

use super::cadence::period_of;
use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, RemovalReason, World};
use dotaoss_core::heroes::abyssal_underlord::data::{
    ABYSSAL_UNDERLORD_ATROPHY_AURA_V, ABYSSAL_UNDERLORD_DARK_PORTAL_V,
    ABYSSAL_UNDERLORD_FIRESTORM_V, ABYSSAL_UNDERLORD_PIT_OF_MALICE_V,
    ABYSSAL_UNDERLORD_PORTAL_WARP, ABYSSAL_UNDERLORD_RAID_BOSS_V,
};
use dotaoss_core::heroes::abyssal_underlord::numbers::{FIENDS_GATE_ROOM, PIT_ROOTS_ROOM};

/// Bounded caps for Underlord runtime state.
pub const MAX_FIRESTORMS_PER_OWNER: usize = 4;
pub const MAX_FIRESTORMS: usize = 32;
pub const MAX_PITS_PER_OWNER: usize = 4;
pub const MAX_PITS: usize = 32;
pub const MAX_PIT_ROOTS: usize = PIT_ROOTS_ROOM;
pub const MAX_ATROPHY_STACKS_PER_OWNER: usize = 128;
pub const MAX_DARK_PORTALS: usize = FIENDS_GATE_ROOM;

/// Distance within which an allied hero starts channeling a Fiend's Gate portal
/// (`abyssal_underlord_portal_warp.AbilityCastRange`).
#[inline]
pub(super) const fn portal_use_radius() -> i32 {
    ABYSSAL_UNDERLORD_PORTAL_WARP.cast_range[0]
}

static FIENDS_GATE_ENDPOINT: dotaoss_core::UnitDef = dotaoss_core::unit_data::UNDERLORD_PORTAL_DEF
    .with_kind(UnitKind::TwinGate)
    .with_ancient(false)
    .with_vision(0, 0)
    .with_hull(0, ABYSSAL_UNDERLORD_DARK_PORTAL_V.hull_radius.first().int())
    .with_invulnerable(true);

/// Active Firestorm multi-wave cast (ground-anchored or Shard allied-hero-following).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveFirestorm {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub follow: Option<Entity>,
    pub waves_left: u8,
    pub period: Period,
    pub next_wave_in: u16,
}

/// Active Pit of Malice ground zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActivePit {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
}

/// A unit a Pit of Malice of `owner`'s rooted: none of them roots it again before `until`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PitRoot {
    pub owner: Entity,
    pub target: Entity,
    pub until: u32,
}

/// One temporary Atrophy Aura bonus attack damage stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AtrophyStack {
    pub owner: Entity,
    pub damage: i16,
    pub expires_tick: u32,
}

/// Active Fiend's Gate two-way portal pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DarkPortalPair {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub entry: Vec2,
    pub exit: Vec2,
    pub endpoints: [Entity; 2],
    pub remaining_ticks: u32,
    pub dps_tick: u16,
}

/// Match-scoped Underlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x2b)]
pub struct UnderlordState {
    pub firestorms: Vec<ActiveFirestorm>,
    pub pits: Vec<ActivePit>,
    pub atrophy_stacks: Vec<AtrophyStack>,
    pub portals: Vec<DarkPortalPair>,
    pub pit_roots: Vec<PitRoot>,
}

impl UnderlordState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            firestorms,
            pits,
            atrophy_stacks,
            portals,
            pit_roots,
        } = self;
        firestorms.is_empty()
            && pits.is_empty()
            && atrophy_stacks.is_empty()
            && portals.is_empty()
            && pit_roots.is_empty()
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

impl World {
    /// Q — Firestorm: multi-wave Magical AoE + max-HP% Magical burn (Shard allows allied unit target).
    pub(crate) fn cast_firestorm(&mut self, ul: Entity, lvl: usize, target: Target) -> bool {
        let d = &ABYSSAL_UNDERLORD_FIRESTORM_V;
        let can_target_units = self.lv_int(ul, &d.can_target_units, lvl) > 0;
        let follow = match target {
            Target::Unit(id) => {
                if !can_target_units {
                    return false;
                }
                let Some(ally) = self.of_wire(id).filter(|&u| self.alive(u)) else {
                    return false;
                };
                let follows = self
                    .kind
                    .get(ally)
                    .is_some_and(|&kind| kind_def(kind).struck_by_area_spells);
                if self.team.get(ally) != self.team.get(ul) || !follows {
                    return false;
                }
                Some(ally)
            }
            Target::Pos(_) => None,
            _ => return false,
        };
        let Some((_from, to, side)) = self.validate_point_cast(ul, Ab::FIRESTORM, target, None)
        else {
            return false;
        };

        let total_waves = (self.lv_int(ul, &d.wave_count, lvl).max(1)
            + self.lv_int(ul, &d.shard_wave_count_bonus, lvl).max(0))
            as u8;
        let base_ms = self.lv(ul, &d.wave_interval, lvl).0;
        let red_pct = self
            .lv_int(ul, &d.shard_wave_interval_reduction, lvl)
            .clamp(0, 90) as u32;
        let interval =
            dotaoss_core::ticks_of_ms(base_ms * (100 - red_pct as i32) / 100).max(1) as u16;
        self.evict_excess_firestorms(ul);

        let center = follow.and_then(|u| self.pos(u)).unwrap_or(to);
        self.fire_firestorm_wave(ul, lvl, center);
        if total_waves > 1 {
            self.underlord.firestorms.push(ActiveFirestorm {
                owner: ul,
                team: side,
                level: lvl as u8,
                center,
                follow,
                waves_left: total_waves - 1,
                period: period_of(interval),
                next_wave_in: interval,
            });
        }
        true
    }

    fn evict_excess_firestorms(&mut self, owner: Entity) {
        for _ in 0..self.underlord.firestorms.len() {
            if self
                .underlord
                .firestorms
                .iter()
                .filter(|f| f.owner == owner)
                .count()
                < MAX_FIRESTORMS_PER_OWNER
            {
                break;
            }
            let Some(pos) = self
                .underlord
                .firestorms
                .iter()
                .position(|f| f.owner == owner)
            else {
                break;
            };
            self.underlord.firestorms.remove(pos);
        }
        if self.underlord.firestorms.len() >= MAX_FIRESTORMS {
            self.underlord.firestorms.remove(0);
        }
    }

    fn fire_firestorm_wave(&mut self, owner: Entity, lvl: usize, center: Vec2) {
        let d = &ABYSSAL_UNDERLORD_FIRESTORM_V;
        let radius = self.lv_int(owner, &d.radius, lvl);
        let wave_dmg = self.lv_int(owner, &d.wave_damage, lvl);
        let burn_milli = self.lv(owner, &d.burn_damage, lvl).0;
        let red_pct = self
            .lv_int(owner, &d.shard_wave_interval_reduction, lvl)
            .clamp(0, 90);
        let burn_interval_ms = self.lv(owner, &d.burn_interval, lvl).0;
        let burn_dur_ms = self.lv(owner, &d.burn_duration, lvl).0;
        let burn_interval =
            dotaoss_core::ticks_of_ms(burn_interval_ms * (100 - red_pct) / 100).max(1) as u16;
        let burn_dur = dotaoss_core::ticks_of_ms(burn_dur_ms * (100 - red_pct) / 100);

        for enemy in self.enemy_area_targets(owner, center, crate::game::Radius::aoe(radius), true)
        {
            if wave_dmg > 0 {
                self.push_spell_hit(Some(owner), Ab::FIRESTORM, enemy, wave_dmg, Dk::Magical);
            }
            if burn_milli > 0 && burn_dur > 0 && self.kind.get(enemy) != Some(&UnitKind::Roshan) {
                let max_hp = self.stats.get(enemy).map_or(0, |s| s.max_hp.to_int());
                let tick_dmg = ((i64::from(max_hp) * i64::from(burn_milli)) / 100_000) as i32;
                if tick_dmg > 0 {
                    let since = self.firestorm_burn_since(owner, enemy);
                    let burn = Mk::periodic(
                        Ef::FIRESTORM_BURN,
                        period_of(burn_interval),
                        tick_dmg,
                        Dk::Magical,
                        false,
                        true,
                        since,
                        dotaoss_core::PeriodicStats::ZERO,
                        ModFlags::NONE,
                    );
                    self.apply_ability_mod(enemy, burn, Some(owner), Ab::FIRESTORM, Some(burn_dur));
                }
            }
        }
    }

    fn firestorm_burn_since(&self, owner: Entity, target: Entity) -> u32 {
        self.modifiers
            .get(target)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    Mk::Periodic {
                        effect: Ef::FIRESTORM_BURN,
                        since,
                        ..
                    } if held.source == Some(owner) => Some(since),
                    _ => None,
                })
            })
            .unwrap_or(self.tick)
    }

    /// W — Pit of Malice: conjures a ground zone repeatedly rooting and damaging enemies.
    pub(crate) fn cast_pit_of_malice(&mut self, ul: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, side)) = self.validate_point_cast(ul, Ab::PIT_OF_MALICE, target, None)
        else {
            return false;
        };
        self.spawn_pit_of_malice(ul, side, lvl, to);
        true
    }

    fn spawn_pit_of_malice(&mut self, owner: Entity, team: Team, lvl: usize, center: Vec2) {
        let d = &ABYSSAL_UNDERLORD_PIT_OF_MALICE_V;
        let radius = self.lv_int(owner, &d.radius, lvl);
        let duration = self.lv_ticks(owner, &d.pit_duration, lvl);
        for _ in 0..self.underlord.pits.len() {
            if self
                .underlord
                .pits
                .iter()
                .filter(|p| p.owner == owner)
                .count()
                < MAX_PITS_PER_OWNER
            {
                break;
            }
            if let Some(pos) = self.underlord.pits.iter().position(|p| p.owner == owner) {
                self.underlord.pits.remove(pos);
            } else {
                break;
            }
        }
        if self.underlord.pits.len() >= MAX_PITS {
            self.underlord.pits.remove(0);
        }
        let pit = ActivePit {
            owner,
            team,
            level: lvl as u8,
            center,
            radius,
            remaining_ticks: duration,
        };
        self.pulse_pit_of_malice(&pit);
        self.underlord.pits.push(pit);
    }

    fn pulse_pit_of_malice(&mut self, pit: &ActivePit) {
        let d = &ABYSSAL_UNDERLORD_PIT_OF_MALICE_V;
        let idx = usize::from(pit.level).min(3);
        let interval = self.lv_ticks(pit.owner, &d.pit_interval, idx).max(1);
        let dmg = self.lv_int(pit.owner, &d.pit_damage, idx);
        let root_dur = self.lv_ticks(pit.owner, &d.ensnare_duration, idx);
        let slow = self.laid_stat(Ef::PIT_OF_MALICE_SLOW, pit.owner, idx);

        for enemy in self.enemy_area_targets(
            pit.owner,
            pit.center,
            crate::game::Radius::aoe(pit.radius),
            true,
        ) {
            if slow.delta.move_speed_bp < 0 {
                self.apply_ability_stat_mod(
                    enemy,
                    Mk::stat_mod(Ef::PIT_OF_MALICE_SLOW, slow.delta, ModFlags::NONE),
                    Some(pit.owner),
                    Ab::PIT_OF_MALICE,
                    Some(15),
                );
            }
            // Dota 7.42a (build 7029): a unit one pit rooted waits for the others as well.
            let waits = self.underlord.pit_roots.iter().any(|root| {
                root.owner == pit.owner && root.target == enemy && root.until > self.tick
            });
            if waits || self.underlord.pit_roots.len() >= MAX_PIT_ROOTS {
                continue;
            }
            self.underlord.pit_roots.push(PitRoot {
                owner: pit.owner,
                target: enemy,
                until: self.tick + interval,
            });
            let root = Mk::state(Ef::PIT_OF_MALICE_ROOT, ModFlags::ROOTED);
            self.apply_ability_mod(
                enemy,
                root,
                Some(pit.owner),
                Ab::PIT_OF_MALICE,
                Some(root_dur),
            );
            if dmg > 0 {
                self.push_spell_hit(Some(pit.owner), Ab::PIT_OF_MALICE, enemy, dmg, Dk::Magical);
            }
            self.ensure_stats(enemy);
        }
    }

    /// R — Fiend's Gate: opens a two-way global portal pair for allied heroes.
    pub(crate) fn cast_dark_portal(&mut self, ul: Entity, lvl: usize, target: Target) -> bool {
        let (Some(from), Some(side)) = (self.pos(ul), self.team.get(ul).copied()) else {
            return false;
        };
        if !self.alive(ul) {
            return false;
        }
        let d = &ABYSSAL_UNDERLORD_DARK_PORTAL_V;
        let min_dist = self.lv_int(ul, &d.minimum_distance, lvl);
        let raw_to = match target {
            Target::Pos(at) => at,
            Target::None => self.fiends_gate_fountain(ul, side, lvl),
            Target::Unit(id) if self.of_wire(id) == Some(ul) => {
                self.fiends_gate_fountain(ul, side, lvl)
            }
            _ => return false,
        };
        let dest = clamp_to_map(raw_to);
        let entry = clamp_to_map(point_ahead(from, facing_towards(from, dest), r::units(120)));
        let (Some(entry), Some(exit)) = (
            self.open_landing_for(ul, entry),
            self.open_landing_for(ul, dest),
        ) else {
            return false;
        };
        if dist_units(entry, exit) < min_dist {
            return false;
        }
        self.open_fiends_gate(ul, side, lvl, entry, exit);
        if self.lv_int(ul, &d.spawn_pit_on_cast, lvl) > 0
            && let Some(pit_rank) = self.carried_level(ul, Ab::PIT_OF_MALICE).checked_sub(1)
        {
            self.spawn_pit_of_malice(ul, side, usize::from(pit_rank), exit);
        }
        true
    }

    fn fiends_gate_fountain(&self, caster: Entity, side: Team, level: usize) -> Vec2 {
        let fountain = dotaoss_core::fountain_pos(self.map, side);
        let distance = self.lv_int(
            caster,
            &ABYSSAL_UNDERLORD_DARK_PORTAL_V.distance_from_fountain,
            level,
        );
        point_along(
            fountain,
            dotaoss_core::fountain_landing_aim(self.map, side),
            r::units(distance),
        )
    }

    fn open_fiends_gate(
        &mut self,
        owner: Entity,
        team: Team,
        level: usize,
        entry: Vec2,
        exit: Vec2,
    ) {
        if self.underlord.portals.len() == MAX_DARK_PORTALS {
            let oldest = self.underlord.portals.remove(0);
            self.close_fiends_gate(oldest);
        }
        let endpoints = [entry, exit].map(|at| {
            let gate = self.spawn_objective(&FIENDS_GATE_ENDPOINT, team, at);
            self.ensure_stats(gate);
            gate
        });
        let remaining_ticks =
            self.lv_ticks(owner, &ABYSSAL_UNDERLORD_DARK_PORTAL_V.duration, level);
        self.underlord.portals.push(DarkPortalPair {
            owner,
            team,
            level: level as u8,
            entry,
            exit,
            endpoints,
            remaining_ticks,
            // It burns from the moment it opens.
            dps_tick: 1,
        });
    }

    pub(crate) fn fiends_gate_at(&self, endpoint: Entity) -> Option<DarkPortalPair> {
        self.underlord
            .portals
            .iter()
            .find(|pair| pair.endpoints.contains(&endpoint))
            .copied()
    }

    pub(super) fn fiends_gate_channel_ticks(
        &self,
        caster: Entity,
        ability: Ab,
        target: Target,
    ) -> Option<u32> {
        if ability != Ab::TWIN_GATE_WARP {
            return None;
        }
        let gate = self.unit_aimed_at(target)?;
        let pair = self.fiends_gate_at(gate)?;
        self.can_use_fiends_gate(caster, pair).then(|| {
            self.lv_ticks(
                pair.owner,
                &ABYSSAL_UNDERLORD_DARK_PORTAL_V.warp_channel_duration,
                usize::from(pair.level),
            )
        })
    }

    pub(crate) fn can_use_fiends_gate(&self, caster: Entity, pair: DarkPortalPair) -> bool {
        self.kind.get(caster) == Some(&UnitKind::Hero)
            && self.team.get(caster) == Some(&pair.team)
            && pair.endpoints.iter().all(|&end| self.alive(end))
    }

    pub(super) fn fiends_gate_in_reach(&self, caster: Entity, gate: Entity) -> bool {
        self.fiends_gate_at(gate)
            .is_some_and(|pair| self.can_use_fiends_gate(caster, pair))
            && self.within_reach(caster, gate, r::units(portal_use_radius()))
            && !self.rooted(caster)
            && !self.leashed(caster)
            && !self.is_out_of_world(caster)
    }

    fn close_owned_fiends_gates(&mut self, owner: Entity) {
        let mut portals = std::mem::take(&mut self.underlord.portals);
        portals.retain(|&pair| {
            if pair.owner == owner {
                self.close_fiends_gate(pair);
            }
            pair.owner != owner
        });
        self.underlord.portals = portals;
    }

    fn close_fiends_gate(&mut self, pair: DarkPortalPair) {
        for hero in self.kit_carrying_heroes() {
            if self
                .warp
                .get(hero)
                .is_some_and(|w| pair.endpoints.contains(&w.gate))
            {
                self.cancel_action(hero);
            }
        }
        for endpoint in pair.endpoints {
            self.discard(endpoint);
        }
    }

    /// Innate — Invading Force (Raid Boss): grants Physical Damage Barrier + MS buff to an allied
    /// hero upon completing a teleport (2x when warping through Fiend's Gate). Underlord need not
    /// be alive.
    pub(crate) fn on_ally_teleport_raid_boss(&mut self, hero: Entity, from_dark_portal: bool) {
        if !self.alive(hero) || self.kind.get(hero) != Some(&UnitKind::Hero) {
            return;
        }
        let Some(hero_team) = self.team.get(hero).copied() else {
            return;
        };
        let owner = self.kit_carrying_heroes().into_iter().find(|&unit| {
            self.team.get(unit) == Some(&hero_team)
                && self.passive_active(unit, Ab::RAID_BOSS)
                && self.has_ability_or_innate(unit, Ab::RAID_BOSS)
        });
        let Some(owner) = owner else {
            return;
        };
        let d = &ABYSSAL_UNDERLORD_RAID_BOSS_V;
        let barrier_pct_milli = self.lv(owner, &d.barrier_max_health_pct, 0).0;
        let mult = if from_dark_portal {
            self.lv_int(owner, &d.dark_portal_multiplier, 0).max(1)
        } else {
            1
        };
        let dur = self.lv_ticks(owner, &d.buff_duration, 0);
        let max_hp = self.stats.get(hero).map_or(0, |s| s.max_hp.to_int());
        let barrier_hp =
            ((i64::from(max_hp) * i64::from(barrier_pct_milli) * i64::from(mult)) / 100_000) as i32;
        let haste = {
            let values = self.caster_values(owner);
            let laying =
                Laying::new(0, &values).with_stacks(mult.clamp(1, i32::from(u16::MAX)) as u16);
            Self::effect_stat(Ef::RAID_BOSS_BUFF, &laying)
        };
        let ms_buff = Mk::stat_mod(Ef::RAID_BOSS_BUFF, haste.delta, ModFlags::NONE);
        self.apply_ability_mod(hero, ms_buff, Some(owner), Ab::RAID_BOSS, Some(dur));
        if barrier_hp > 0 {
            let barrier = Mk::Barrier {
                effect: Ef::RAID_BOSS_BARRIER,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::Physical,
                remaining: barrier_hp,
            };
            self.apply_ability_mod(hero, barrier, Some(owner), Ab::RAID_BOSS, Some(dur));
        }
        self.ensure_stats(hero);
    }

    /// E — Atrophy Aura death trigger: grants temporary bonus attack damage when an affected
    /// enemy unit dies inside the aura.
    #[inline(never)]
    pub(crate) fn on_death_underlord(&mut self, fallen: Entity) {
        let Some(fallen_kind) = self.kind.get(fallen).copied() else {
            return;
        };
        let is_hero = self.is_real_hero(fallen);
        let is_creep = kind_def(fallen_kind).creep;
        if !is_hero && !is_creep {
            return;
        }
        let immune = self.is_debuff_immune(fallen);
        let holders: Vec<_> = self
            .modifiers
            .get(fallen)
            .into_iter()
            .flat_map(|m| m.active())
            .filter_map(|held| {
                if held.kind.effect_id() != Ef::ATROPHY_AURA_DEBUFF
                    || crate::game::modifier_suppressed_by_immunity(held, immune)
                    || self.disabled(held)
                {
                    return None;
                }
                let owner = held.source?;
                let lvl = self.carried_level(owner, Ab::ATROPHY_AURA);
                (lvl > 0
                    && owner != fallen
                    && self.alive(owner)
                    && self.passive_active(owner, Ab::ATROPHY_AURA)
                    && self.team.get(owner) != self.team.get(fallen))
                .then_some((owner, lvl))
            })
            .collect();
        for (owner, lvl) in holders {
            self.grant_atrophy_stack(owner, lvl, is_hero);
        }
    }

    fn grant_atrophy_stack(&mut self, owner: Entity, lvl: u8, is_hero: bool) {
        let idx = usize::from(lvl - 1).min(3);
        let bonus_damage = if is_hero {
            &ABYSSAL_UNDERLORD_ATROPHY_AURA_V.bonus_damage_from_hero
        } else {
            &ABYSSAL_UNDERLORD_ATROPHY_AURA_V.bonus_damage_from_creep
        };
        let bonus = self.lv_int(owner, bonus_damage, idx);
        let dur = self.lv_ticks(
            owner,
            &ABYSSAL_UNDERLORD_ATROPHY_AURA_V.bonus_damage_duration,
            idx,
        );
        if bonus <= 0 || dur == 0 {
            return;
        }
        for _ in 0..self.underlord.atrophy_stacks.len() {
            if self
                .underlord
                .atrophy_stacks
                .iter()
                .filter(|s| s.owner == owner)
                .count()
                < MAX_ATROPHY_STACKS_PER_OWNER
            {
                break;
            }
            let Some(pos) = self
                .underlord
                .atrophy_stacks
                .iter()
                .position(|s| s.owner == owner)
            else {
                break;
            };
            self.underlord.atrophy_stacks.remove(pos);
        }
        self.underlord.atrophy_stacks.push(AtrophyStack {
            owner,
            damage: bonus.clamp(0, i16::MAX as i32) as i16,
            expires_tick: self.tick + dur,
        });
        self.sync_atrophy_damage_buff(owner);
    }

    fn sync_atrophy_damage_buff(&mut self, owner: Entity) {
        let mut total = 0i32;
        let mut max_exp = 0u32;
        for s in &self.underlord.atrophy_stacks {
            if s.owner == owner && s.expires_tick > self.tick {
                total = total.saturating_add(i32::from(s.damage));
                max_exp = max_exp.max(s.expires_tick);
            }
        }
        if total > 0 {
            let damage = {
                let values = self.caster_values(owner);
                let laying =
                    Laying::new(0, &values).with_stacks(total.min(i32::from(i16::MAX)) as u16);
                Self::effect_stat(Ef::ATROPHY_AURA_DAMAGE, &laying)
            };
            let buff = Mk::stat_mod(Ef::ATROPHY_AURA_DAMAGE, damage.delta, ModFlags::NONE);
            self.apply_ability_mod(
                owner,
                buff,
                Some(owner),
                Ab::ATROPHY_AURA,
                Some(max_exp.saturating_sub(self.tick).max(1)),
            );
        } else {
            self.remove_modifiers_where(owner, RemovalReason::Expired, |m| {
                m.kind.effect_id() == Ef::ATROPHY_AURA_DAMAGE
            });
        }
        self.ensure_stats(owner);
    }

    /// Advances Underlord's active Firestorms, Pits of Malice, Atrophy Aura, and Fiend's Gate portals.
    #[inline(never)]
    pub(crate) fn tick_underlord(&mut self) {
        self.tick_atrophy_aura_emission();
        if self.underlord.is_idle() {
            return;
        }
        self.tick_atrophy_stacks();
        self.tick_firestorms();
        self.tick_pits_of_malice();
        self.tick_dark_portals();
    }

    fn tick_atrophy_aura_emission(&mut self) {
        let aura_holders: Vec<(Entity, u8, Vec2)> = self
            .seats
            .iter()
            .filter_map(|s| {
                let u = s.unit?;
                if !self.can_emit_aura(u)
                    || self.wears_illusion(u)
                    || !self.passive_active(u, Ab::ATROPHY_AURA)
                {
                    return None;
                }
                let lvl = self.carried_level(u, Ab::ATROPHY_AURA);
                (lvl > 0).then(|| Some((u, lvl, self.pos(u)?))).flatten()
            })
            .collect();
        if aura_holders.is_empty() {
            return;
        }
        let aura_data = &ABYSSAL_UNDERLORD_ATROPHY_AURA_V;
        for (owner, lvl, pos) in aura_holders {
            let idx = usize::from(lvl - 1).min(3);
            let radius = self.lv_int(owner, &aura_data.radius, idx);
            let debuff = Mk::stat_mod(
                Ef::ATROPHY_AURA_DEBUFF,
                self.laid_stat(Ef::ATROPHY_AURA_DEBUFF, owner, idx).delta,
                ModFlags::NONE,
            );
            for enemy in
                self.enemy_area_targets(owner, pos, crate::game::Radius::aoe(radius), false)
            {
                self.apply_ability_stat_mod(enemy, debuff, Some(owner), Ab::ATROPHY_AURA, Some(15));
            }
        }
    }

    fn tick_atrophy_stacks(&mut self) {
        let mut expired_owners = Vec::new();
        let mut stacks = std::mem::take(&mut self.underlord.atrophy_stacks);
        stacks.retain(|s| {
            let keep = s.expires_tick > self.tick;
            if !keep && !expired_owners.contains(&s.owner) {
                expired_owners.push(s.owner);
            }
            keep
        });
        self.underlord.atrophy_stacks = stacks;
        for owner in expired_owners {
            self.sync_atrophy_damage_buff(owner);
        }
    }

    fn tick_firestorms(&mut self) {
        let mut storms = std::mem::take(&mut self.underlord.firestorms);
        let mut kept_storms = Vec::with_capacity(storms.len());
        for mut storm in storms.drain(..) {
            if storm.waves_left == 0 {
                continue;
            }
            if let Some(target) = storm.follow {
                // It goes on where the unit it followed fell.
                match self.pos(target).filter(|_| self.alive(target)) {
                    Some(at) => storm.center = at,
                    None => storm.follow = None,
                }
            }
            if storm.next_wave_in <= 1 {
                self.fire_firestorm_wave(storm.owner, usize::from(storm.level), storm.center);
                storm.waves_left = storm.waves_left.saturating_sub(1);
                storm.next_wave_in = storm.period.nearest_ticks();
            } else {
                storm.next_wave_in -= 1;
            }
            if storm.waves_left > 0 {
                kept_storms.push(storm);
            }
        }
        self.underlord.firestorms = kept_storms;
    }

    fn tick_pits_of_malice(&mut self) {
        let mut roots = std::mem::take(&mut self.underlord.pit_roots);
        roots.retain(|root| root.until > self.tick && self.alive(root.target));
        self.underlord.pit_roots = roots;
        let mut pits = std::mem::take(&mut self.underlord.pits);
        let mut kept_pits = Vec::with_capacity(pits.len());
        for mut pit in pits.drain(..) {
            if pit.remaining_ticks == 0 {
                continue;
            }
            self.pulse_pit_of_malice(&pit);
            pit.remaining_ticks = pit.remaining_ticks.saturating_sub(1);
            if pit.remaining_ticks > 0 {
                kept_pits.push(pit);
            }
        }
        self.underlord.pits = kept_pits;
    }

    fn tick_dark_portals(&mut self) {
        let mut portals = std::mem::take(&mut self.underlord.portals);
        portals.retain_mut(|portal| {
            if portal.remaining_ticks == 0 || !portal.endpoints.iter().all(|&end| self.alive(end)) {
                self.close_fiends_gate(*portal);
                return false;
            }
            self.pulse_dark_portal_dps(portal);
            portal.remaining_ticks -= 1;
            true
        });
        self.underlord.portals = portals;
    }

    fn pulse_dark_portal_dps(&mut self, portal: &mut DarkPortalPair) {
        let dp_data = &ABYSSAL_UNDERLORD_DARK_PORTAL_V;
        let idx = usize::from(portal.level).min(2);
        let dps = self.lv_int(portal.owner, &dp_data.dps, idx);
        let dps_radius = self.lv_int(portal.owner, &dp_data.radius, idx);
        if dps <= 0 || dps_radius <= 0 {
            return;
        }
        if portal.dps_tick > 1 {
            portal.dps_tick -= 1;
            return;
        }
        let mut hit_units = Vec::new();
        for spot in [portal.entry, portal.exit] {
            for enemy in self.enemy_area_targets(
                portal.owner,
                spot,
                crate::game::Radius::aoe(dps_radius),
                true,
            ) {
                if !hit_units.contains(&enemy) {
                    hit_units.push(enemy);
                    self.push_spell_hit(
                        Some(portal.owner),
                        Ab::DARK_PORTAL,
                        enemy,
                        dps,
                        Dk::Magical,
                    );
                }
            }
        }
        portal.dps_tick = r::TICKS_PER_SECOND as u16;
    }

    #[inline(never)]
    pub(crate) fn teardown_underlord(&mut self, entity: Entity, full: bool) {
        if !full {
            return;
        }
        self.close_owned_fiends_gates(entity);
        let state = &mut self.underlord;
        state.atrophy_stacks.retain(|s| s.owner != entity);
        state.firestorms.retain(|f| f.owner != entity);
        state.pits.retain(|p| p.owner != entity);
        state
            .pit_roots
            .retain(|r| r.owner != entity && r.target != entity);
    }

    #[inline(never)]
    pub(crate) fn clear_wave_hero_modifiers(&mut self, entity: Entity, full: bool) {
        if self.kind.get(entity) != Some(&UnitKind::Hero) {
            return;
        }
        let live = self.take_entity_snapshot();
        for unit in live.iter().copied() {
            self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(entity)
                    && (matches!(
                        held.kind.effect_id(),
                        Ef::ENCHANT_SLOW
                            | Ef::NATURES_ATTENDANTS
                            | Ef::LITTLE_FRIENDS
                            | Ef::LITTLE_FRIENDS_ROOT
                            | Ef::UNTOUCHABLE_SLOW
                            | Ef::ATROPHY_AURA_DEBUFF
                    ) || (full
                        && matches!(
                            held.kind.effect_id(),
                            Ef::ATROPHY_AURA_DAMAGE
                                | Ef::FIRESTORM_BURN
                                | Ef::PIT_OF_MALICE_ROOT
                                | Ef::PIT_OF_MALICE_SLOW
                                | Ef::RAID_BOSS_BUFF
                                | Ef::RAID_BOSS_BARRIER
                        )))
            });
        }
        self.recycle_entity_snapshot(live);
    }
}
