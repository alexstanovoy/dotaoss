use dotaoss_core::heroes::abyssal_underlord::data::{
    ABYSSAL_UNDERLORD_ATROPHY_AURA_V, ABYSSAL_UNDERLORD_DARK_PORTAL_V,
    ABYSSAL_UNDERLORD_FIRESTORM_V, ABYSSAL_UNDERLORD_PIT_OF_MALICE_V,
    ABYSSAL_UNDERLORD_RAID_BOSS_V,
};
use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, clamp_to_map,
    facing_towards, kind_def, point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::abyssal_underlord::{
    ActiveFirestorm, ActivePit, AtrophyStack, DarkPortalPair, FIENDS_GATE_ENDPOINT,
    MAX_ATROPHY_STACKS_PER_OWNER, MAX_DARK_PORTALS, MAX_FIRESTORMS, MAX_FIRESTORMS_PER_OWNER,
    MAX_PIT_ROOTS, MAX_PITS, MAX_PITS_PER_OWNER, PitRoot,
};
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::cast_helpers::dist_units;
use dotaoss_sim::game::{
    BarrierStore, CastCx, CastResult, Entity, Modifier, Radius, RemovalReason, WENT_OFF, World,
    retain_state,
};

#[dotaoss_derive::kit(AbyssalUnderlordKit)]
impl World {
    /// Q — Firestorm: multi-wave Magical AoE + max-HP% Magical burn (Shard allows allied unit target).
    pub fn cast_firestorm(&mut self, cast: CastCx) -> CastResult {
        let (ul, lvl, target) = (cast.caster, cast.level, cast.target);
        let d = &ABYSSAL_UNDERLORD_FIRESTORM_V;
        let can_target_units = self.lv_int(ul, &d.can_target_units, lvl) > 0;
        let follow = match target {
            Target::Unit(id) => {
                if !can_target_units {
                    return None;
                }
                let ally = self.of_wire(id).filter(|&u| self.alive(u))?;
                let follows = self
                    .kind
                    .get(ally)
                    .is_some_and(|&kind| kind_def(kind).struck_by_area_spells);
                if self.team.get(ally) != self.team.get(ul) || !follows {
                    return None;
                }
                Some(ally)
            }
            Target::Pos(_) => None,
            _ => return None,
        };
        let (_from, to, side) = self.point_aimed(cast)?;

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
            let base_radius = self.lv_int(ul, &d.radius, lvl);
            let radius = self.resolve_radius(ul, Radius::aoe(base_radius)).to_int();
            let zone_id = self.alloc_zone_id();
            self.underlord.firestorms.push(ActiveFirestorm {
                owner: ul,
                team: side,
                level: lvl as u8,
                center,
                radius,
                follow,
                waves_left: total_waves - 1,
                period: period_of(interval),
                next_wave_in: interval,
                zone_id,
            });
        }
        WENT_OFF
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

        for enemy in
            self.enemy_area_targets(owner, center, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            if wave_dmg > 0 {
                self.magic_hit(owner, Ab::FIRESTORM, enemy, wave_dmg);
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
                    self.lay_mod(enemy, burn, owner, Ab::FIRESTORM, burn_dur);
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
    pub fn cast_pit_of_malice(&mut self, cast: CastCx) -> CastResult {
        let (ul, lvl) = (cast.caster, cast.level);
        let (_from, to, side) = self.point_aimed(cast)?;
        self.spawn_pit_of_malice(ul, side, lvl, to);
        WENT_OFF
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
            dotaoss_sim::game::Radius::aoe(pit.radius),
            true,
        ) {
            if slow.delta.move_speed_bp < 0 {
                self.lay_stat_mod(
                    enemy,
                    Mk::stat_mod(Ef::PIT_OF_MALICE_SLOW, slow.delta, ModFlags::NONE),
                    pit.owner,
                    Ab::PIT_OF_MALICE,
                    15,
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
            self.lay_mod(enemy, root, pit.owner, Ab::PIT_OF_MALICE, root_dur);
            if dmg > 0 {
                self.magic_hit(pit.owner, Ab::PIT_OF_MALICE, enemy, dmg);
            }
            self.ensure_stats(enemy);
        }
    }

    /// R — Fiend's Gate: opens a two-way global portal pair for allied heroes.
    pub fn cast_dark_portal(&mut self, cast: CastCx) -> CastResult {
        let (ul, lvl, target) = (cast.caster, cast.level, cast.target);
        let (Some(from), Some(side)) = (self.pos(ul), self.team.get(ul).copied()) else {
            return None;
        };
        if !self.alive(ul) {
            return None;
        }
        let d = &ABYSSAL_UNDERLORD_DARK_PORTAL_V;
        let min_dist = self.lv_int(ul, &d.minimum_distance, lvl);
        let raw_to = match target {
            Target::Pos(at) => at,
            Target::None => self.fiends_gate_fountain(ul, side, lvl),
            Target::Unit(id) if self.of_wire(id) == Some(ul) => {
                self.fiends_gate_fountain(ul, side, lvl)
            }
            _ => return None,
        };
        let dest = clamp_to_map(raw_to);
        let entry = clamp_to_map(point_ahead(from, facing_towards(from, dest), r::units(120)));
        let (Some(entry), Some(exit)) = (
            self.open_landing_for(ul, entry),
            self.open_landing_for(ul, dest),
        ) else {
            return None;
        };
        if dist_units(from, exit) < min_dist {
            return None;
        }
        self.open_fiends_gate(ul, side, lvl, entry, exit);
        if self.lv_int(ul, &d.spawn_pit_on_cast, lvl) > 0
            && let Some(pit_rank) = self.carried_level(ul, Ab::PIT_OF_MALICE).checked_sub(1)
        {
            self.spawn_pit_of_malice(ul, side, usize::from(pit_rank), exit);
        }
        WENT_OFF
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
    pub fn on_ally_teleport_raid_boss(&mut self, hero: Entity, from_dark_portal: bool) {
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
        self.remove_effect(hero, RemovalReason::Replaced, Ef::RAID_BOSS_BUFF);
        let barrier_pool = (barrier_hp > 0)
            .then(|| {
                self.modifiers.create_barrier_pool(
                    [Some(hero), None],
                    Fixed::from_int(barrier_hp),
                    BarrierKind::Physical,
                )
            })
            .flatten();
        let mut ms_mod = Modifier::from_delta(
            Mk::stat_mod(Ef::RAID_BOSS_BUFF, haste.delta, ModFlags::NONE),
            Some(owner),
            Some(Inflictor::Ability(Ab::RAID_BOSS)),
            Some(dur),
        );
        if let Some(pool_id) = barrier_pool {
            ms_mod = ms_mod.with_barrier_store(BarrierStore::Pool(pool_id));
        }
        self.put_modifier(hero, ms_mod);
        if let Some(pool_id) = barrier_pool {
            self.modifiers.cleanup_unattached_pool(pool_id);
        }
        self.ensure_stats(hero);
    }

    /// E — Atrophy Aura death trigger: grants temporary bonus attack damage when an affected
    /// enemy unit dies inside the aura.
    #[inline(never)]
    pub fn on_death_underlord(&mut self, fallen: Entity) {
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
                    || dotaoss_sim::game::modifier_suppressed_by_immunity(held, immune)
                    || self.disabled(held)
                {
                    return None;
                }
                let owner = held.source?;
                let lvl = self.carried_level(owner, Ab::ATROPHY_AURA);
                (lvl > 0
                    && owner != fallen
                    && !self.wears_illusion(owner)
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
        let bonus_milli = self.lv(owner, bonus_damage, idx).0;
        let dur = self.lv_ticks(
            owner,
            &ABYSSAL_UNDERLORD_ATROPHY_AURA_V.bonus_damage_duration,
            idx,
        );
        if bonus_milli <= 0 || dur == 0 {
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
            damage_milli: bonus_milli,
            expires_tick: self.tick + dur,
        });
        self.sync_atrophy_damage_buff(owner);
    }

    fn sync_atrophy_damage_buff(&mut self, owner: Entity) {
        let mut total_milli = 0i64;
        let mut max_exp = 0u32;
        for s in &self.underlord.atrophy_stacks {
            if s.owner == owner && s.expires_tick > self.tick {
                total_milli = total_milli.saturating_add(i64::from(s.damage_milli));
                max_exp = max_exp.max(s.expires_tick);
            }
        }
        let total = (total_milli / 1000).clamp(0, i64::from(i16::MAX)) as i32;
        if total > 0 {
            let per_stack = {
                let values = self.caster_values(owner);
                let laying = Laying::new(0, &values).with_stacks(1);
                Self::effect_stat(Ef::ATROPHY_AURA_DAMAGE, &laying)
            };
            let buff = Mk::stacks_mod(
                Ef::ATROPHY_AURA_DAMAGE,
                CoreDispel::No,
                total as u16,
                u16::MAX,
                per_stack.delta,
            );
            self.lay_mod(
                owner,
                buff,
                owner,
                Ab::ATROPHY_AURA,
                max_exp.saturating_sub(self.tick).max(1),
            );
        } else {
            self.remove_effect(owner, RemovalReason::Expired, Ef::ATROPHY_AURA_DAMAGE);
        }
        self.ensure_stats(owner);
    }

    /// Advances Underlord's active Firestorms, Pits of Malice, Atrophy Aura, and Fiend's Gate portals.
    #[inline(never)]
    pub fn tick_underlord(&mut self) {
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
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::ATROPHY_AURA), false);
        let mut illusions = Vec::new();
        let mut reals = Vec::new();
        for u in carriers.iter().copied() {
            if !self.can_emit_aura(u) || !self.passive_active(u, Ab::ATROPHY_AURA) {
                continue;
            }
            let lvl = self.carried_level(u, Ab::ATROPHY_AURA);
            let Some(pos) = (lvl > 0).then(|| self.pos(u)).flatten() else {
                continue;
            };
            if self.wears_illusion(u) {
                illusions.push((u, lvl, pos));
            } else {
                reals.push((u, lvl, pos));
            }
        }
        self.recycle_entity_snapshot(carriers);
        if illusions.is_empty() && reals.is_empty() {
            return;
        }
        let aura_data = &ABYSSAL_UNDERLORD_ATROPHY_AURA_V;
        // Emit illusions before real heroes so the real hero owns the debuff source when both reach.
        for (owner, lvl, pos) in illusions.into_iter().chain(reals) {
            let idx = usize::from(lvl - 1).min(3);
            let radius = self.lv_int(owner, &aura_data.radius, idx);
            let debuff = self.laid_mod(Ef::ATROPHY_AURA_DEBUFF, owner, idx);
            for enemy in self.enemy_area_targets(owner, pos, Radius::aoe(radius), false) {
                self.lay_stat_mod(enemy, debuff, owner, Ab::ATROPHY_AURA, 15);
            }
        }
    }

    fn tick_atrophy_stacks(&mut self) {
        let mut expired_owners = Vec::new();
        retain_state!(self.underlord.atrophy_stacks, |s| {
            let keep = s.expires_tick > self.tick;
            if !keep && !expired_owners.contains(&s.owner) {
                expired_owners.push(s.owner);
            }
            keep
        });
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
        retain_state!(self.underlord.pit_roots, |root| root.until > self.tick
            && self.alive(root.target));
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
        retain_state!(self.underlord.portals, |portal| {
            if portal.remaining_ticks == 0 || !portal.endpoints.iter().all(|&end| self.alive(end)) {
                self.close_fiends_gate(*portal);
                return false;
            }
            self.pulse_dark_portal_dps(portal);
            portal.remaining_ticks -= 1;
            true
        });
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
                dotaoss_sim::game::Radius::aoe(dps_radius),
                true,
            ) {
                if !hit_units.contains(&enemy) {
                    hit_units.push(enemy);
                    self.magic_hit(portal.owner, Ab::DARK_PORTAL, enemy, dps);
                }
            }
        }
        portal.dps_tick = r::TICKS_PER_SECOND as u16;
    }

    #[inline(never)]
    pub fn teardown_underlord(&mut self, entity: Entity, full: bool) {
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
    pub fn clear_wave_hero_modifiers(&mut self, entity: Entity, full: bool) {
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
                        )))
            });
        }
        self.recycle_entity_snapshot(live);
    }
}
