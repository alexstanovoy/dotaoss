//! Underlord (`npc_dota_hero_abyssal_underlord`):
//! - Q — Firestorm (`abyssal_underlord_firestorm`)
//! - W — Pit of Malice (`abyssal_underlord_pit_of_malice`)
//! - E — Atrophy Aura (`abyssal_underlord_atrophy_aura`)
//! - R — Fiend's Gate (`abyssal_underlord_dark_portal`)
//! - Innate — Invading Force / Raid Boss (`abyssal_underlord_raid_boss`)

use bota_core::heroes::abyssal_underlord::data::{
    ABYSSAL_UNDERLORD_ATROPHY_AURA, ABYSSAL_UNDERLORD_DARK_PORTAL, ABYSSAL_UNDERLORD_FIRESTORM,
    ABYSSAL_UNDERLORD_PIT_OF_MALICE, ABYSSAL_UNDERLORD_RAID_BOSS,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, isqrt64, kind_def, point_ahead, point_along, rules as r,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Entity, RemovalReason, World};

/// Bounded caps for Underlord runtime state.
pub const MAX_FIRESTORMS_PER_OWNER: usize = 4;
pub const MAX_FIRESTORMS: usize = 32;
pub const MAX_PITS_PER_OWNER: usize = 4;
pub const MAX_PITS: usize = 32;
pub const MAX_ATROPHY_STACKS_PER_OWNER: usize = 128;
pub const MAX_DARK_PORTALS: usize = 8;

/// Distance within which an allied hero starts channeling a Fiend's Gate portal.
pub(super) const PORTAL_USE_RADIUS: i32 = 300;

static FIENDS_GATE_ENDPOINT: bota_core::UnitDef = bota_core::UnitDef {
    day_vision: 0,
    night_vision: 0,
    collision: 0,
    bound: 8,
    ..bota_core::TWIN_GATE
};

/// Active Firestorm multi-wave cast (ground-anchored or Shard allied-hero-following).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveFirestorm {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub follow: Option<Entity>,
    pub waves_left: u8,
    pub interval_ticks: u16,
    pub next_wave_in: u16,
}

state_hash!(ActiveFirestorm {
    owner,
    team,
    level,
    center,
    follow,
    waves_left,
    interval_ticks,
    next_wave_in
});

/// Active Pit of Malice ground zone with per-target root cooldowns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivePit {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
    pub root_ready: Vec<(Entity, u32)>,
}

state_hash!(ActivePit {
    owner,
    team,
    level,
    center,
    radius,
    remaining_ticks,
    root_ready
});

/// One temporary Atrophy Aura bonus attack damage stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtrophyStack {
    pub owner: Entity,
    pub damage: i16,
    pub expires_tick: u32,
}

state_hash!(AtrophyStack {
    owner,
    damage,
    expires_tick
});

/// Active Fiend's Gate two-way portal pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(DarkPortalPair {
    owner,
    team,
    level,
    entry,
    exit,
    endpoints,
    remaining_ticks,
    dps_tick
});

/// Match-scoped Underlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnderlordState {
    pub firestorms: Vec<ActiveFirestorm>,
    pub pits: Vec<ActivePit>,
    pub atrophy_stacks: Vec<AtrophyStack>,
    pub portals: Vec<DarkPortalPair>,
}

impl UnderlordState {
    pub fn is_empty(&self) -> bool {
        self.firestorms.is_empty()
            && self.pits.is_empty()
            && self.atrophy_stacks.is_empty()
            && self.portals.is_empty()
    }
}

impl StateHash for UnderlordState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0x2b);
        self.firestorms.state_hash(fnv);
        self.pits.state_hash(fnv);
        self.atrophy_stacks.state_hash(fnv);
        self.portals.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for UnderlordState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            firestorms: vec![ActiveFirestorm {
                owner: crate::engine::Specimen::high(),
                team: Team::Dire,
                level: 3,
                center: Vec2::from_ints(200, 100),
                follow: Some(crate::engine::Specimen::low()),
                waves_left: 7,
                interval_ticks: 22,
                next_wave_in: 20,
            }],
            pits: vec![ActivePit {
                owner: crate::engine::Specimen::high(),
                team: Team::Dire,
                level: 3,
                center: Vec2::from_ints(300, 100),
                radius: 400,
                remaining_ticks: 340,
                root_ready: vec![(crate::engine::Specimen::low(), 108)],
            }],
            atrophy_stacks: vec![AtrophyStack {
                owner: crate::engine::Specimen::low(),
                damage: 30,
                expires_tick: 1800,
            }],
            portals: vec![DarkPortalPair {
                owner: crate::engine::Specimen::high(),
                team: Team::Dire,
                level: 2,
                entry: Vec2::from_ints(500, 100),
                exit: Vec2::from_ints(2500, 100),
                endpoints: [
                    crate::engine::Specimen::low(),
                    crate::engine::Specimen::high(),
                ],
                remaining_ticks: 460,
                dps_tick: 12,
            }],
        }
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

impl World {
    /// Q — Firestorm: multi-wave Magical AoE + max-HP% Magical burn (Shard allows allied unit target).
    pub(crate) fn cast_firestorm(&mut self, ul: Entity, lvl: usize, target: Target) -> bool {
        let d = &ABYSSAL_UNDERLORD_FIRESTORM;
        let can_target_units = self.ab_int(ul, d, "can_target_units", lvl) > 0;
        let follow = match target {
            Target::Unit(id) => {
                if !can_target_units {
                    return false;
                }
                let Some(ally) = self.of_wire(id).filter(|&u| self.alive(u)) else {
                    return false;
                };
                if self.team.get(ally) != self.team.get(ul)
                    || self.kind.get(ally) != Some(&UnitKind::Hero)
                {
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

        let total_waves = (self.ab_int(ul, d, "wave_count", lvl).max(1)
            + self.ab_int(ul, d, "shard_wave_count_bonus", lvl).max(0))
            as u8;
        let base_ms = self.ab_val(ul, d, "wave_interval", lvl).0;
        let red_pct = self
            .ab_int(ul, d, "shard_wave_interval_reduction", lvl)
            .clamp(0, 90) as u32;
        let interval_ticks =
            bota_core::ticks_of_ms(base_ms * (100 - red_pct as i32) / 100).max(1) as u16;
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
                interval_ticks,
                next_wave_in: interval_ticks,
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
        let d = &ABYSSAL_UNDERLORD_FIRESTORM;
        let radius = self.ab_int(owner, d, "radius", lvl);
        let wave_dmg = self.ab_int(owner, d, "wave_damage", lvl);
        let burn_milli = self.ab_val(owner, d, "burn_damage", lvl).0;
        let burn_interval = self.ab_ticks(owner, d, "burn_interval", lvl).max(1) as u16;
        let burn_dur = self.ab_ticks(owner, d, "burn_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(owner), Dk::Magical);

        for enemy in self.enemies_in_radius(owner, center, radius, true) {
            if wave_dmg > 0 {
                self.push_piercing_spell_hit(
                    Some(owner),
                    Ab::FIRESTORM,
                    enemy,
                    wave_dmg,
                    Dk::Magical,
                    amp,
                );
            }
            if burn_milli > 0 && burn_dur > 0 {
                let max_hp = self.stats.get(enemy).map_or(0, |s| s.max_hp.to_int());
                let tick_dmg = ((i64::from(max_hp) * i64::from(burn_milli)) / 100_000) as i32;
                if tick_dmg > 0 {
                    let since = self.firestorm_burn_since(owner, enemy);
                    let burn = Mk::Periodic {
                        effect: Ef::FIRESTORM_BURN,
                        dispel: CoreDispel::Basic,
                        interval_ticks: burn_interval,
                        amount: tick_dmg,
                        kind: Dk::Magical,
                        is_heal: false,
                        lethal: true,
                        since,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    };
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
        let d = &ABYSSAL_UNDERLORD_PIT_OF_MALICE;
        let radius = self.ab_int(owner, d, "radius", lvl);
        let duration = self.ab_ticks(owner, d, "pit_duration", lvl);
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
        let mut pit = ActivePit {
            owner,
            team,
            level: lvl as u8,
            center,
            radius,
            remaining_ticks: duration,
            root_ready: Vec::new(),
        };
        self.pulse_pit_of_malice(&mut pit);
        self.underlord.pits.push(pit);
    }

    fn pulse_pit_of_malice(&mut self, pit: &mut ActivePit) {
        let d = &ABYSSAL_UNDERLORD_PIT_OF_MALICE;
        let idx = usize::from(pit.level).min(3);
        let interval = self.ab_ticks(pit.owner, d, "pit_interval", idx).max(1);
        let dmg = self.ab_int(pit.owner, d, "pit_damage", idx);
        let root_dur = self.ab_ticks(pit.owner, d, "ensnare_duration", idx);
        let slow_pct = self.ab_int(pit.owner, d, "speed_bonus", idx).abs();
        let amp = self.outgoing_spell_amp_bp(Some(pit.owner), Dk::Magical);

        pit.root_ready
            .retain(|&(e, until)| self.alive(e) && until > self.tick);

        for enemy in self.enemies_in_radius(pit.owner, pit.center, pit.radius, true) {
            if slow_pct > 0 {
                let slow = Mk::StatMod {
                    effect: Ef::PIT_OF_MALICE_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -(slow_pct as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(enemy, slow, Some(pit.owner), Ab::PIT_OF_MALICE, Some(15));
                self.refresh_stats_of(enemy);
            }
            let on_cd = pit
                .root_ready
                .iter()
                .any(|&(e, until)| e == enemy && until > self.tick);
            if on_cd {
                continue;
            }
            pit.root_ready.push((enemy, self.tick + interval));
            let root = Mk::StatMod {
                effect: Ef::PIT_OF_MALICE_ROOT,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::ROOTED,
            };
            self.apply_ability_mod(
                enemy,
                root,
                Some(pit.owner),
                Ab::PIT_OF_MALICE,
                Some(root_dur),
            );
            if dmg > 0 {
                self.push_piercing_spell_hit(
                    Some(pit.owner),
                    Ab::PIT_OF_MALICE,
                    enemy,
                    dmg,
                    Dk::Magical,
                    amp,
                );
            }
            self.refresh_stats_of(enemy);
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
        let d = &ABYSSAL_UNDERLORD_DARK_PORTAL;
        let min_dist = self.ab_int(ul, d, "minimum_distance", lvl);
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
        if self.ab_int(ul, d, "spawn_pit_on_cast", lvl) > 0 {
            let pit_lvl = usize::from(self.carried_level(ul, Ab::PIT_OF_MALICE).saturating_sub(1));
            self.spawn_pit_of_malice(ul, side, pit_lvl, exit);
        }
        true
    }

    fn fiends_gate_fountain(&self, caster: Entity, side: Team, level: usize) -> Vec2 {
        let fountain = bota_core::fountain_pos(self.map, side);
        let distance = self.ab_int(
            caster,
            &ABYSSAL_UNDERLORD_DARK_PORTAL,
            "distance_from_fountain",
            level,
        );
        point_along(
            fountain,
            bota_core::fountain_landing_aim(self.map, side),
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
        self.close_owned_fiends_gates(owner);
        if self.underlord.portals.len() == MAX_DARK_PORTALS {
            let oldest = self.underlord.portals.remove(0);
            self.close_fiends_gate(oldest);
        }
        let endpoints = [entry, exit].map(|at| {
            let gate = self.spawn_objective(&FIENDS_GATE_ENDPOINT, team, at);
            self.refresh_stats_of(gate);
            gate
        });
        self.underlord.portals.push(DarkPortalPair {
            owner,
            team,
            level: level as u8,
            entry,
            exit,
            endpoints,
            remaining_ticks: self.ab_ticks(
                owner,
                &ABYSSAL_UNDERLORD_DARK_PORTAL,
                "duration",
                level,
            ),
            dps_tick: r::TICKS_PER_SECOND as u16,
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
            self.ab_ticks(
                pair.owner,
                &ABYSSAL_UNDERLORD_DARK_PORTAL,
                "warp_channel_duration",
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
            && self.within_reach(caster, gate, r::units(PORTAL_USE_RADIUS))
            && !self.rooted(caster)
            && !self.leashed(caster)
            && !self.is_out_of_world(caster)
    }

    fn close_owned_fiends_gates(&mut self, owner: Entity) {
        if let Some(at) = self.underlord.portals.iter().position(|p| p.owner == owner) {
            let pair = self.underlord.portals.remove(at);
            self.close_fiends_gate(pair);
        }
    }

    fn close_fiends_gate(&mut self, pair: DarkPortalPair) {
        for seat in 0..self.seats.len() {
            if let Some(hero) = self.seats[seat].unit
                && self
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
    /// hero upon completing a teleport (2x when warping through Fiend's Gate).
    pub(crate) fn on_ally_teleport_raid_boss(&mut self, hero: Entity, from_dark_portal: bool) {
        if !self.alive(hero) || self.kind.get(hero) != Some(&UnitKind::Hero) {
            return;
        }
        let Some(hero_team) = self.team.get(hero).copied() else {
            return;
        };
        let owner = self.seats.iter().find_map(|s| {
            let u = s.unit?;
            (s.team == hero_team
                && self.alive(u)
                && !self.broken(u)
                && self.has_ability_or_innate(u, Ab::RAID_BOSS))
            .then_some(u)
        });
        let Some(owner) = owner else {
            return;
        };
        let d = &ABYSSAL_UNDERLORD_RAID_BOSS;
        let barrier_pct_milli = self.ab_val(owner, d, "barrier_max_health_pct", 0).0;
        let ms_milli = self.ab_val(owner, d, "bonus_ms", 0).0;
        let mult = if from_dark_portal {
            self.ab_int(owner, d, "dark_portal_multiplier", 0).max(1)
        } else {
            1
        };
        let dur = self.ab_ticks(owner, d, "buff_duration", 0);
        let max_hp = self.stats.get(hero).map_or(0, |s| s.max_hp.to_int());
        let barrier_hp =
            ((i64::from(max_hp) * i64::from(barrier_pct_milli) * i64::from(mult)) / 100_000) as i32;
        let ms_pct = ((i64::from(ms_milli) * i64::from(mult)) / 1000) as i16;

        let ms_buff = Mk::StatMod {
            effect: Ef::RAID_BOSS_BUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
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
        self.refresh_stats_of(hero);
    }

    /// E — Atrophy Aura death trigger: grants temporary bonus attack damage when an affected
    /// enemy unit dies inside the aura.
    pub(crate) fn on_death_underlord(&mut self, fallen: Entity) {
        let Some(fallen_kind) = self.kind.get(fallen).copied() else {
            return;
        };
        let is_hero = fallen_kind == UnitKind::Hero && !self.wears_illusion(fallen);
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
                    && !self.broken(owner)
                    && self.team.get(owner) != self.team.get(fallen))
                .then_some((owner, lvl))
            })
            .collect();
        for (owner, lvl) in holders {
            self.grant_atrophy_stack(owner, lvl, is_hero);
        }
    }

    fn grant_atrophy_stack(&mut self, owner: Entity, lvl: u8, is_hero: bool) {
        let d = &ABYSSAL_UNDERLORD_ATROPHY_AURA;
        let idx = usize::from(lvl - 1).min(3);
        let key = if is_hero {
            "bonus_damage_from_hero"
        } else {
            "bonus_damage_from_creep"
        };
        let bonus = self.ab_int(owner, d, key, idx);
        let dur = self.ab_ticks(owner, d, "bonus_damage_duration", idx);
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
        if total > 0 && self.alive(owner) {
            let buff = Mk::StatMod {
                effect: Ef::ATROPHY_AURA_DAMAGE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    damage: total.min(i32::from(i16::MAX)) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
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
        self.refresh_stats_of(owner);
    }

    /// Advances Underlord's active Firestorms, Pits of Malice, Atrophy Aura, and Fiend's Gate portals.
    pub(crate) fn tick_underlord(&mut self) {
        self.tick_atrophy_aura_emission();
        if self.underlord.is_empty() {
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
                if !self.can_emit_aura(u) || self.wears_illusion(u) || self.broken(u) {
                    return None;
                }
                let lvl = self.carried_level(u, Ab::ATROPHY_AURA);
                (lvl > 0).then(|| Some((u, lvl, self.pos(u)?))).flatten()
            })
            .collect();
        if aura_holders.is_empty() {
            return;
        }
        let aura_data = &ABYSSAL_UNDERLORD_ATROPHY_AURA;
        for (owner, lvl, pos) in aura_holders {
            let idx = usize::from(lvl - 1).min(3);
            let radius = self.ab_int(owner, aura_data, "radius", idx);
            let red = self
                .ab_int(owner, aura_data, "damage_reduction_pct", idx)
                .abs();
            let debuff = Mk::StatMod {
                effect: Ef::ATROPHY_AURA_DEBUFF,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    damage_pct: -(red as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            for enemy in self.enemies_in_radius(owner, pos, radius, false) {
                self.apply_ability_mod(enemy, debuff, Some(owner), Ab::ATROPHY_AURA, Some(15));
                self.refresh_stats_of(enemy);
            }
        }
    }

    fn tick_atrophy_stacks(&mut self) {
        let mut expired_owners = Vec::new();
        let mut stacks = std::mem::take(&mut self.underlord.atrophy_stacks);
        stacks.retain(|s| {
            let keep = s.expires_tick > self.tick && self.alive(s.owner);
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
                if let Some(p) = self.pos(target) {
                    storm.center = p;
                } else {
                    continue;
                }
            }
            if storm.next_wave_in <= 1 {
                self.fire_firestorm_wave(storm.owner, usize::from(storm.level), storm.center);
                storm.waves_left = storm.waves_left.saturating_sub(1);
                storm.next_wave_in = storm.interval_ticks;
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
        let mut pits = std::mem::take(&mut self.underlord.pits);
        let mut kept_pits = Vec::with_capacity(pits.len());
        for mut pit in pits.drain(..) {
            if pit.remaining_ticks == 0 {
                continue;
            }
            self.pulse_pit_of_malice(&mut pit);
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
        let dp_data = &ABYSSAL_UNDERLORD_DARK_PORTAL;
        let idx = usize::from(portal.level).min(2);
        let dps = self.ab_int(portal.owner, dp_data, "dps", idx);
        let dps_radius = self.ab_int(portal.owner, dp_data, "radius", idx);
        if dps <= 0 || dps_radius <= 0 {
            return;
        }
        if portal.dps_tick > 1 {
            portal.dps_tick -= 1;
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(portal.owner), Dk::Magical);
        let mut hit_units = Vec::new();
        for spot in [portal.entry, portal.exit] {
            for enemy in self.enemies_in_radius(portal.owner, spot, dps_radius, true) {
                if !hit_units.contains(&enemy) {
                    hit_units.push(enemy);
                    self.push_piercing_spell_hit(
                        Some(portal.owner),
                        Ab::DARK_PORTAL,
                        enemy,
                        dps,
                        Dk::Magical,
                        amp,
                    );
                }
            }
        }
        portal.dps_tick = r::TICKS_PER_SECOND as u16;
    }

    pub(crate) fn teardown_underlord(&mut self, entity: Entity) {
        self.underlord
            .firestorms
            .retain(|f| f.owner != entity && f.follow != Some(entity));
        self.underlord.atrophy_stacks.retain(|s| s.owner != entity);
        self.underlord.pits.retain(|p| p.owner != entity);
        self.close_owned_fiends_gates(entity);
    }

    pub(crate) fn clear_wave_hero_modifiers(&mut self, entity: Entity) {
        if self.kind.get(entity) != Some(&UnitKind::Hero) {
            return;
        }
        let live = self.take_entity_snapshot();
        for unit in live.iter().copied() {
            self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(entity)
                    && matches!(
                        held.kind.effect_id(),
                        Ef::ENCHANT_SLOW
                            | Ef::NATURES_ATTENDANTS
                            | Ef::LITTLE_FRIENDS
                            | Ef::LITTLE_FRIENDS_ROOT
                            | Ef::UNTOUCHABLE_SLOW
                            | Ef::FIRESTORM_BURN
                            | Ef::PIT_OF_MALICE_ROOT
                            | Ef::PIT_OF_MALICE_SLOW
                            | Ef::ATROPHY_AURA_DEBUFF
                            | Ef::ATROPHY_AURA_DAMAGE
                            | Ef::RAID_BOSS_BUFF
                            | Ef::RAID_BOSS_BARRIER
                    )
            });
        }
        self.recycle_entity_snapshot(live);
    }
}
