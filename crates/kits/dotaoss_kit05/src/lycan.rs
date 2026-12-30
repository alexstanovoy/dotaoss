use dotaoss_core::heroes::lycan::LYCAN_WOLF_UNITS;
use dotaoss_core::heroes::lycan::data::{
    LYCAN_HOWL_V, LYCAN_PACK_HUNTER_V, LYCAN_SHAPESHIFT_V, LYCAN_SUMMON_WOLVES_V,
};
use dotaoss_core::heroes::lycan::data::{
    LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE_V as LYCAN_WOLF_CRIPPLE_V,
    LYCAN_SUMMON_WOLVES_HIGHTAIL_V as LYCAN_WOLF_HIGHTAIL_V,
};
use dotaoss_core::{ModFlags, ModifierKind, Odds, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Period, UnitKind, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::lycan::{MAX_LYCAN_WOLVES_PER_OWNER, wolf_ability};
use dotaoss_sim::game::{
    AbilityBook, AbilityState, CastCx, CastResult, CooldownAdjust, Hit, Modifier, Purpose,
    RemovalReason, StatBonus, WENT_OFF, World, wire_id,
};

#[dotaoss_derive::kit(LycanKit)]
impl World {
    /// The Lycan whose Wolf Bite holds `unit` in Shapeshift: one of his own is no bite.
    fn wolf_bite_owner(&self, unit: Entity) -> Option<Entity> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            (held.kind.effect_id() == EffectId::SHAPESHIFT)
                .then_some(held.source)
                .flatten()
                .filter(|&lycan| lycan != unit)
        })
    }

    fn dominated_owner(&self, unit: Entity) -> Option<Entity> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            matches!(held.kind, ModifierKind::Dominated { .. })
                .then_some(held.source)
                .flatten()
        })
    }

    fn lycan_controlled_owner(&self, unit: Entity) -> Entity {
        let controller = self
            .illusion
            .get(unit)
            .map(|illusion| illusion.owner())
            .or_else(|| {
                self.timed_summons
                    .0
                    .iter()
                    .find(|s| s.entity == unit)
                    .map(|s| s.owner)
            })
            .or_else(|| self.dominated_owner(unit))
            .unwrap_or(unit);
        self.wolf_bite_owner(controller).unwrap_or(controller)
    }

    fn lycan_owned_units(&self, owner: Entity) -> Vec<Entity> {
        let mut units = self.illusion_family(owner);
        let summons = self
            .timed_summons
            .0
            .iter()
            .filter(|summon| summon.owner == owner && self.alive(summon.entity));
        units.extend(summons.map(|summon| summon.entity));
        units.extend(
            self.entities
                .iter()
                .filter(|&unit| self.alive(unit) && self.dominated_owner(unit) == Some(owner)),
        );
        units
    }

    #[inline(never)]
    pub fn clear_lycan_state(&mut self, caster: Entity, full: bool) {
        // His wolves outlive a death of his.
        if !full {
            return;
        }
        self.despawn_lycan_wolves(caster);
        if !(self.has_ability_slot(caster, AbilityId::SHAPESHIFT)
            || self.has_ability_slot(caster, AbilityId::FERAL_IMPULSE))
        {
            return;
        }
        let units: Vec<_> = self.entities.iter().collect();
        for unit in units {
            if self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(caster)
                    && matches!(
                        held.kind.effect_id(),
                        EffectId::SHAPESHIFT
                            | EffectId::SHAPESHIFT_TRANSFORM
                            | EffectId::SHAPESHIFT_SPEED
                            | EffectId::FERAL_IMPULSE
                    )
            }) > 0
            {
                self.ensure_stats(unit);
            }
        }
    }

    fn despawn_lycan_wolves(&mut self, owner: Entity) {
        let mut wolves = Vec::new();
        self.timed_summons.0.retain(|summon| {
            if summon.owner == owner && summon.ability == AbilityId::SUMMON_WOLVES {
                wolves.push(summon.entity);
                false
            } else {
                true
            }
        });
        for wolf in wolves {
            self.despawn(wolf);
        }
    }

    /// Q — Summon Wolves: replaces previous wolves and spawns bounded controllable Wolf summons
    /// (scaling HP, damage and BAT by rank; Shard grants an extra wolf and Hightail).
    pub fn cast_summon_wolves(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let from = self.pos(caster).filter(|_| self.alive(caster))?;
        let lvl = level.min(3);
        self.despawn_lycan_wolves(caster);
        let count = self
            .lv_int(caster, &LYCAN_SUMMON_WOLVES_V.wolf_count, lvl)
            .clamp(1, MAX_LYCAN_WOLVES_PER_OWNER as i32) as usize;
        for i in 0..count {
            let offset_x = (i as i32 - (count as i32 - 1) / 2) * 80;
            let raw = Vec2 {
                x: from.x + rules::units(offset_x),
                y: from.y + rules::units(80),
            };
            let pos = self.resolve_landing_for(caster, raw).at;
            self.spawn_single_wolf(caster, lvl, pos);
        }
        WENT_OFF
    }

    fn spawn_single_wolf(&mut self, caster: Entity, lvl: usize, pos: Vec2) {
        let dur = self
            .lv_ticks(caster, &LYCAN_SUMMON_WOLVES_V.wolf_duration, lvl)
            .max(1);
        let target_hp = self.lv_int(caster, &LYCAN_SUMMON_WOLVES_V.wolf_hp, lvl);
        // A wolf hits as its unit does: of `wolf_damage` only what a talent adds to it counts.
        let wolf_damage = &LYCAN_SUMMON_WOLVES_V.wolf_damage;
        let extra_dmg = self.lv_int(caster, wolf_damage, lvl) - wolf_damage.at(lvl).int();
        let def = &LYCAN_WOLF_UNITS[lvl];
        let wolf = self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_WOLVES,
            def,
            pos,
            dur,
            None,
            MAX_LYCAN_WOLVES_PER_OWNER,
        );
        let extra_hp = (target_hp - def.max_hp).max(0);

        if extra_hp > 0 || extra_dmg > 0 {
            self.stat_bonus.insert(
                wolf,
                StatBonus {
                    max_hp: extra_hp,
                    damage: extra_dmg,
                    ..Default::default()
                },
            );
        }
        self.configure_lycan_wolf(caster, wolf, lvl, dur);
        self.ensure_stats(wolf);
        self.fill_pools(wolf);
    }

    fn configure_lycan_wolf(&mut self, caster: Entity, wolf: Entity, level: usize, duration: u32) {
        self.lay_mod(
            wolf,
            ModifierKind::state(EffectId::LYCAN_WOLF, ModFlags::NONE),
            caster,
            AbilityId::SUMMON_WOLVES,
            duration,
        );
        let mut book = AbilityBook::default();
        // A wolf knows Hightail, or not, for good: a Shard bought later teaches only the next.
        let taught = self.has_bonus_key(caster, "special_bonus_shard");
        book.slots.push(AbilityState {
            level: u8::from(taught),
            ..wolf_ability(AbilityId::LYCAN_WOLF_HIGHTAIL)
        });
        if level >= 2 {
            book.slots
                .push(wolf_ability(AbilityId::LYCAN_WOLF_INVISIBILITY));
        }
        if level >= 3 {
            book.slots.push(wolf_ability(AbilityId::LYCAN_WOLF_CRIPPLE));
        }
        book.slots.push(wolf_ability(AbilityId::TWIN_GATE_WARP));
        self.abilities.insert(wolf, book);
        // It comes in sight, and fades as after an attack.
        self.break_lycan_wolf_invisibility(wolf);
    }

    pub fn cast_wolf_hightail(&mut self, cast: CastCx) -> CastResult {
        let wolf = cast.caster;
        let data = &LYCAN_WOLF_HIGHTAIL_V;
        self.lay_mod(
            wolf,
            ModifierKind::stat_mod(
                EffectId::LYCAN_WOLF_HIGHTAIL,
                self.laid_stat(EffectId::LYCAN_WOLF_HIGHTAIL, wolf, 0).delta,
                ModFlags::UNBOUNDED_SPEED,
            ),
            wolf,
            AbilityId::LYCAN_WOLF_HIGHTAIL,
            data.duration.first().secs().ticks(),
        );
        self.break_lycan_wolf_invisibility(wolf);
        self.ensure_stats(wolf);
        WENT_OFF
    }

    fn restore_lycan_wolf_invisibility(&mut self, wolf: Entity) {
        if self.alive(wolf) && self.has_ability_slot(wolf, AbilityId::LYCAN_WOLF_INVISIBILITY) {
            self.apply_ability_stat_mod(
                wolf,
                ModifierKind::state(EffectId::LYCAN_WOLF_INVIS, ModFlags::NONE),
                Some(wolf),
                AbilityId::LYCAN_WOLF_INVISIBILITY,
                None,
            );
        }
    }

    /// Wolves whose fade has run out go invisible again.
    fn restore_faded_lycan_wolves(&mut self) {
        let now = self.tick;
        let mut faded = Vec::new();
        for summon in self.timed_summons.0.iter_mut() {
            if summon.invisible_again_at.is_some_and(|at| at <= now) {
                summon.invisible_again_at = None;
                faded.push(summon.entity);
            }
        }
        for wolf in faded {
            self.restore_lycan_wolf_invisibility(wolf);
        }
    }

    pub fn lycan_modifier_expired(&mut self, unit: Entity, held: &Modifier) {
        match held.kind.effect_id() {
            EffectId::SHAPESHIFT_TRANSFORM if self.alive(unit) => self.finish_shapeshift(
                unit,
                held.source.unwrap_or(unit),
                held.inflictor,
                self.modifiers.cached_radius(held).unwrap_or(0) as usize,
            ),
            _ => {}
        }
    }

    /// W — Howl: reduces enemy armor and attack damage (global at Night; within 2000u of Lycan
    /// and his wolves during Day). Debuff attaches unconditionally (dormant under BKB in 7.42).
    pub fn cast_howl(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let pos = self.pos(caster).filter(|_| self.alive(caster))?;
        let dur = self.lv_ticks(caster, &LYCAN_HOWL_V.howl_duration, level);
        let radius = self.lv_int(caster, &LYCAN_HOWL_V.radius, level);
        let howl_mod = self.laid_mod(EffectId::HOWL, caster, level);
        let victims = self.howl_victims(caster, pos, radius, self.time_of_day().night);
        for victim in victims {
            self.lay_stat_mod(victim, howl_mod, caster, AbilityId::HOWL, dur);
        }
        WENT_OFF
    }

    fn howl_victims(&self, caster: Entity, pos: Vec2, radius: i32, night: bool) -> Vec<Entity> {
        let mut victims = Vec::new();
        if night {
            for e in self.entities.iter() {
                if self.alive(e)
                    && self.foes(caster, e)
                    && !self.structure(e)
                    && self.kind.get(e) != Some(&UnitKind::Ward)
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.invulnerable || s.out_of_world)
                {
                    victims.push(e);
                }
            }
            return victims;
        }
        let mut origins = vec![pos];
        for s in &self.timed_summons.0 {
            if s.owner == caster
                && s.ability == AbilityId::SUMMON_WOLVES
                && self.alive(s.entity)
                && let Some(wpos) = self.pos(s.entity)
            {
                origins.push(wpos);
            }
        }
        for origin in origins {
            for enemy in self.enemy_area_targets(
                caster,
                origin,
                dotaoss_sim::game::Radius::aoe(radius),
                true,
            ) {
                if !victims.contains(&enemy) {
                    victims.push(enemy);
                }
            }
        }
        victims
    }

    /// D (Scepter) — Wolf Bite: puts a friendly hero (not self) through Shapeshift, transformation
    /// and all, and has it hunt with Lycan's pack while it lasts.
    pub fn cast_wolf_bite(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let uc = self.unit_aimed(cast)?;
        if uc.target == caster {
            return None;
        }
        let rank = self.carried_level(caster, AbilityId::SHAPESHIFT);
        let Some(level) = rank.checked_sub(1) else {
            // The cast still costs mana and starts Wolf Bite's own cooldown.
            return WENT_OFF;
        };
        self.begin_shapeshift(uc.target, caster, AbilityId::WOLF_BITE, usize::from(level));
        Some(CooldownAdjust::Set(self.ability_cooldown(
            caster,
            AbilityId::SHAPESHIFT,
            rank,
        )))
    }

    /// R — Shapeshift: transforms Lycan and grants all Lycan-controlled units unslowable 550 MS
    /// and 40% Critical Strike (160/200/240%), plus bonus HP and +1000 night vision on Lycan.
    pub fn cast_shapeshift(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        self.begin_shapeshift(caster, caster, AbilityId::SHAPESHIFT, level.min(2));
        WENT_OFF
    }

    /// Starts the transformation of `unit` by `lycan`, himself or one he bit.
    fn begin_shapeshift(&mut self, unit: Entity, lycan: Entity, ability: AbilityId, lvl: usize) {
        let delay = self.lv_ticks(lycan, &LYCAN_SHAPESHIFT_V.transformation_time, lvl);
        self.put_modifier(
            unit,
            Modifier::from_delta(
                ModifierKind::state(EffectId::SHAPESHIFT_TRANSFORM, ModFlags::NONE),
                Some(lycan),
                Some(Inflictor::Ability(ability)),
                Some(delay),
            )
            .with_cached_radius(Some(lvl as i32)),
        );
    }

    fn finish_shapeshift(
        &mut self,
        unit: Entity,
        lycan: Entity,
        inflictor: Option<Inflictor>,
        lvl: usize,
    ) {
        let dur = self.lv_ticks(lycan, &LYCAN_SHAPESHIFT_V.duration, lvl);
        self.put_stat_modifier(
            unit,
            Modifier::from_delta(
                ModifierKind::state(
                    EffectId::SHAPESHIFT,
                    ModFlags::UNSLOWABLE.and(ModFlags::UNBOUNDED_SPEED),
                ),
                Some(lycan),
                inflictor,
                Some(dur),
            )
            .with_cached_radius(Some(lvl as i32)),
        );
        if unit == lycan {
            self.pulse_shapeshift_speed(lycan, lvl);
        }
    }

    fn pulse_shapeshift_speed(&mut self, caster: Entity, lvl: usize) {
        for unit in self.lycan_owned_units(caster) {
            if unit == caster {
                continue;
            }
            self.put_stat_modifier(
                unit,
                Modifier::from_delta(
                    ModifierKind::state(
                        EffectId::SHAPESHIFT_SPEED,
                        ModFlags::UNSLOWABLE.and(ModFlags::UNBOUNDED_SPEED),
                    ),
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SHAPESHIFT)),
                    Some(rules::AURA_LINGER_TICKS),
                )
                .with_cached_radius(Some(lvl as i32)),
            );
        }
    }

    pub fn on_attack_landed_lycan(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &dotaoss_sim::game::Landed,
    ) {
        if self.structure(on) || self.kind.get(on) == Some(&UnitKind::Ward) {
            return;
        }
        self.try_lycan_wolf_cripple(by, on);
        self.apply_pack_hunter_on_hit(by, on, blow);
    }

    fn try_lycan_wolf_cripple(&mut self, by: Entity, on: Entity) {
        if self.carried_level(by, AbilityId::LYCAN_WOLF_CRIPPLE) == 0
            || !self.passive_active(by, AbilityId::LYCAN_WOLF_CRIPPLE)
        {
            return;
        }
        let owner = self.lycan_controlled_owner(by);
        let data = &LYCAN_WOLF_CRIPPLE_V;
        let chance = data.maim_chance.first().int() as u8;
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(by, Default::default);
        let prd = bank.get_or_insert_prd(dotaoss_sim::game::PrdBankKey::Crit(8), || {
            dotaoss_sim::game::PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(by), 8))
        });
        if !prd.roll(Odds::percent(chance)) {
            return;
        }
        let kind = ModifierKind::periodic(
            EffectId::LYCAN_WOLF_CRIPPLE,
            Period::SECOND,
            data.maim_damage.first().int(),
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::of(
                self.laid_stat(EffectId::LYCAN_WOLF_CRIPPLE, owner, 0).delta,
            ),
            ModFlags::NONE,
        );
        self.lay_stat_mod(
            on,
            kind,
            by,
            AbilityId::LYCAN_WOLF_CRIPPLE,
            data.maim_duration.first().secs().ticks(),
        );
    }

    fn apply_pack_hunter_on_hit(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &dotaoss_sim::game::Landed,
    ) {
        let owner = self.lycan_controlled_owner(by);
        if self.carried_level(owner, AbilityId::PACK_HUNTER) == 0
            || !self.alive(owner)
            || !self.alive(by)
            || !self.alive(on)
            || !self.passive_active(owner, AbilityId::PACK_HUNTER)
            || !self.passive_active(by, AbilityId::PACK_HUNTER)
            || !self.foes(owner, on)
        {
            return;
        }
        let data = &LYCAN_PACK_HUNTER_V;
        let range = rules::units(self.lv_int(owner, &data.mark_range, 0));
        if self
            .pos(by)
            .zip(self.pos(owner))
            .is_some_and(|(attacker, lycan)| attacker.within(lycan, range))
            && let Some(&side) = self.team.get(owner)
        {
            self.lay_stat_mod(
                on,
                ModifierKind::PackHunterMark {
                    owner: wire_id(owner),
                    side,
                },
                by,
                AbilityId::PACK_HUNTER,
                self.lv_ticks(owner, &data.mark_duration, 0),
            );
        }
        let stacks = self.pack_hunter_stacks(owner, on);
        if stacks == 0 {
            return;
        }
        let damage = blow
            .dealt_damage
            .percent(self.lv_int(owner, &data.bonus_damage, 0) * stacks)
            .health();
        if damage > Fixed::ZERO {
            self.hits.push_back(Hit {
                spell: false,
                ..Hit::spell_damage(
                    Some(by),
                    dotaoss_core::Credit::Ability(AbilityId::PACK_HUNTER),
                    on,
                    damage,
                    DamageKind::Physical,
                )
                .unamplified()
            });
        }
        let heal_pct = self.lv_int(owner, &data.lifesteal, 0);
        let heal = blow
            .stolen_damage
            .ratio(i64::from(heal_pct) * i64::from(stacks), 100)
            .health();
        self.heal_from_ability(owner, by, AbilityId::PACK_HUNTER, heal);
    }

    fn pack_hunter_stacks(&self, owner: Entity, on: Entity) -> i32 {
        self.working_modifiers(on)
            .filter(|held| {
                matches!(held.kind, ModifierKind::PackHunterMark { owner: marked_by, .. }
                    if marked_by == wire_id(owner))
            })
            .count() as i32
    }

    /// Pack Hunter also heals off its own bonus physical damage packet once armor and barriers settle.
    pub fn on_damage_lycan(&mut self, felt: &[dotaoss_sim::game::Landed]) {
        for blow in felt {
            if blow.inflictor != Some(Inflictor::Ability(AbilityId::PACK_HUNTER))
                || blow.stolen_damage == dotaoss_core::Damage::ZERO
            {
                continue;
            }
            let Some(by) = blow.source.filter(|&e| self.alive(e)) else {
                continue;
            };
            let owner = self.lycan_controlled_owner(by);
            if self.carried_level(owner, AbilityId::PACK_HUNTER) == 0
                || !self.alive(owner)
                || !self.passive_active(owner, AbilityId::PACK_HUNTER)
                || !self.passive_active(by, AbilityId::PACK_HUNTER)
                || !self.foes(owner, blow.target)
            {
                continue;
            }
            let stacks = self.pack_hunter_stacks(owner, blow.target);
            if stacks == 0 {
                continue;
            }
            let heal_pct = self.lv_int(owner, &LYCAN_PACK_HUNTER_V.lifesteal, 0);
            let heal = blow
                .stolen_damage
                .ratio(i64::from(heal_pct) * i64::from(stacks), 100)
                .health();
            self.heal_from_ability(owner, by, AbilityId::PACK_HUNTER, heal);
        }
    }

    /// Per-tick pass for Lycan: pulses Feral Impulse aura (owner + all owned units, respects Break)
    /// and Shapeshift speed/crit aura to owned units (zero full-entity scans when inactive).
    #[inline(never)]
    pub fn tick_lycan(&mut self) {
        self.restore_faded_lycan_wolves();
        let mut feral_carriers: Vec<(Entity, usize)> = Vec::new();
        let mut shapeshifted: Vec<(Entity, usize)> = Vec::new();
        for e in self.kit_carrying_heroes() {
            if !self.alive(e) || self.is_swallowed(e) {
                continue;
            }
            if !self.wears_illusion(e) && self.passive_active(e, AbilityId::FERAL_IMPULSE) {
                let fi = self.carried_level(e, AbilityId::FERAL_IMPULSE);
                if fi > 0 {
                    feral_carriers.push((e, usize::from(fi - 1)));
                }
            }
            if let Some(lvl) = self.modifiers.get(e).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == EffectId::SHAPESHIFT && h.source == Some(e))
                        .then_some(self.modifiers.cached_radius(h).unwrap_or(0).max(0) as usize)
                })
            }) {
                shapeshifted.push((e, lvl));
            }
        }
        for (owner, lvl) in feral_carriers {
            self.pulse_feral_impulse(owner, lvl);
        }
        for (caster, lvl) in shapeshifted {
            self.pulse_shapeshift_speed(caster, lvl);
        }
    }

    fn pulse_feral_impulse(&mut self, caster: Entity, level: usize) {
        let modifier = self.laid_mod(EffectId::FERAL_IMPULSE, caster, level);
        for unit in self.lycan_owned_units(caster) {
            self.lay_stat_mod(
                unit,
                modifier,
                caster,
                AbilityId::FERAL_IMPULSE,
                rules::AURA_LINGER_TICKS,
            );
        }
    }
}
