//! What a neutral's spell does once it goes off: one mechanic to each kind
//! of [`Act`], read from the spell's data.
//!
//! An area is the foes whose centre lies within it. A disable is shortened by
//! the status resistance of what wears it. The mechanics that strike lie in
//! [`spell_strike`](super::spell_strike), those that call something in
//! [`spell_call`](super::spell_call).

use dotaoss_core::{
    Act, Eggs, ModifierKind, NeutralAbility, Shared, Spell, Then, at_level, rules, ticks_of_ms,
};
use dotaoss_proto::{Angle, DamageKind, EffectId, Inflictor, Target, Team};

use crate::game::{
    CastCx, CastResult, Entity, Level, Modifier, TrackingPayload, TrackingProjectile, WENT_OFF,
    World,
};

/// Who casts what, at which level.
#[derive(Clone, Copy)]
pub struct Cast {
    pub caster: Entity,
    pub ability: NeutralAbility,
    pub level: u8,
}

impl Cast {
    /// The spell, as what it does names it.
    pub fn inflictor(self) -> Option<Inflictor> {
        Some(Inflictor::Ability(self.ability.id()))
    }
}

impl World {
    pub fn start_native_channel(&mut self, caster: Entity, ability: NeutralAbility, duration: u32) {
        if matches!(
            ability.spell(),
            Spell::Cast {
                act: Act::Tornado { .. },
                ..
            }
        ) {
            self.set_tornado_lifetime(caster, ability, duration);
        }
    }

    pub fn native_channel_holds(
        &self,
        caster: Entity,
        ability: NeutralAbility,
        target: Target,
    ) -> bool {
        match ability.spell() {
            Spell::Cast {
                act: Act::Grab(_), ..
            } => self.grab_channel_holds(caster, ability, target),
            Spell::Cast {
                act: Act::Tornado { .. },
                ..
            } => self.tornado_of(caster, ability).is_some(),
            _ => true,
        }
    }

    pub fn finish_native_channel(
        &mut self,
        caster: Entity,
        ability: NeutralAbility,
        target: Target,
        end: super::actions::ChannelEnd,
        ended_at: u32,
    ) {
        use super::actions::ChannelEnd::{Completed, Interrupted};

        match (ability.spell(), end) {
            (
                Spell::Cast {
                    act: Act::Grab(_), ..
                },
                Completed | Interrupted,
            ) => {
                self.end_grab_channel(caster, ability, target);
            }
            (
                Spell::Cast {
                    act: Act::Tornado { .. },
                    ..
                },
                Completed | Interrupted,
            ) => {
                self.set_tornado_lifetime(caster, ability, ended_at.saturating_sub(self.tick));
            }
            _ => {}
        }
    }

    /// Lets one neutral spell go off from `caster` at `target`, at `level`.
    /// False when it found nothing to do, and then nothing is spent.
    pub fn cast_spell(
        &mut self,
        caster: Entity,
        ability: NeutralAbility,
        level: u8,
        target: Target,
    ) -> bool {
        if let Spell::Strike(dotaoss_core::Strike::Petrify { below_pct, .. }) = *ability.spell() {
            return self.cast_petrify_orb(caster, level, target, below_pct);
        }
        let Spell::Cast { act, shared, .. } = *ability.spell() else {
            return false;
        };
        let cast = Cast {
            caster,
            ability,
            level,
        };
        let went = match act {
            Act::Grab(spec) => self.start_grab(cast, spec, target),
            Act::Roar(spec) => self.start_roar(cast, spec),
            Act::Eggs(eggs) => self.lay_radigull_eggs(cast, eggs, target),
            Act::Stomp { .. } => self.stomp(cast, act),
            Act::Bolt { speed, .. } | Act::Ricochet { speed, .. } | Act::Burn { speed, .. } => {
                self.launch_neutral_tracking(cast, target, speed)
            }
            Act::Chain { .. } => self.chain_lightning(cast, act, target),
            Act::Summon { .. } => self.summon(cast, act),
            Act::Enrage { ms, .. } => {
                let ally = self.unit_aimed_at(target).unwrap_or(caster);
                self.team.get(ally) == self.team.get(caster) && self.wear(cast, ally, ms, 0)
            }
            Act::Smash { .. } => self.smash(cast, act, target),
            Act::Spikes { .. } => self.spikes(cast, act, target),
            Act::Shockwave { .. } => self.start_shockwave(cast, act, target),
            Act::Boulder { .. } => self.boulder(cast, act, target),
            Act::Bubble { .. } => self.bubble(cast, act, target),
            Act::Push { .. } => self.push_away(cast, act, target),
            Act::Purge { .. } => self.purge(cast, act, target),
            Act::Tornado { .. } => self.tornado(cast, act, target),
            Act::Pulses { .. } => self.pulses(cast, act),
            Act::Leap { leaps, .. } => {
                assert!(leaps > 0, "a leaping spell leaps at least once");
                self.start_leap(cast.caster, cast.ability, cast.level, leaps - 1)
            }
            Act::Swoop { .. } => self.start_searing_swoop(cast, act, target),
            Act::Heal { health } => self.neutral_heal(cast, health, target),
            Act::ManaBurn { base, int_milli } => {
                self.neutral_mana_burn(cast, base, int_milli, target)
            }
            Act::IceArmor { armor, ms } => self.neutral_ice_armor(cast, armor, ms, target),
            Act::Vex { speed, .. } => {
                self.launch_neutral_tracking(cast, target, at_level(&speed, level))
            }
            Act::TakeOff { .. } => self.neutral_take_off(cast),
        };
        if went && let Some(shared) = shared {
            self.hold_others(caster, shared);
        }
        went
    }

    fn cast_petrify_orb(
        &mut self,
        caster: Entity,
        level: u8,
        target: Target,
        below_pct: i32,
    ) -> bool {
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        if !self.attack_ready(caster)
            || !self.alive(caster)
            || self.disarmed(caster)
            || !self.hostile_unseen(caster, on)
            || !self.can_see_of(caster, on)
            || !self
                .kind
                .get(on)
                .is_some_and(|&k| dotaoss_core::kind_def(k).struck_by_area_spells)
            || !self.below_petrify_threshold(caster, below_pct)
        {
            return false;
        }
        let cast_range =
            self.ability_cast_range(caster, NeutralAbility::Petrify.id(), level, false);
        let reach = rules::units(cast_range + rules::CAST_RANGE_MOTION_BUFFER);
        if !self.within_reach(caster, on, reach) {
            return false;
        }
        self.set_orb_attack_cooldown(caster);
        self.launch_orb_attack(caster, on, crate::game::HitEffect::Petrify { level });
        true
    }

    fn neutral_heal(
        &mut self,
        cast: Cast,
        health: dotaoss_core::FourLevels,
        target: Target,
    ) -> bool {
        let on = self.unit_aimed_at(target).unwrap_or(cast.caster);
        if self.team.get(on) != self.team.get(cast.caster) {
            return false;
        }
        let amount = at_level(&health, cast.level);
        if amount <= 0 {
            return false;
        }
        self.restore_pools(cast.caster, on, (amount, 0), cast.inflictor());
        true
    }

    fn neutral_mana_burn(
        &mut self,
        cast: Cast,
        base: dotaoss_core::FourLevels,
        int_milli: dotaoss_core::FourLevels,
        target: Target,
    ) -> bool {
        let Some(on) = self.foe_aimed_at(cast, target) else {
            return false;
        };
        if !self.spell_reaches(cast.ability.id(), on) || self.is_debuff_immune(on) {
            return true;
        }
        let intel = self
            .stats
            .get(on)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let want = at_level(&base, cast.level)
            + (i64::from(intel) * i64::from(at_level(&int_milli, cast.level)) / 1000) as i32;
        let burned = if let Some(mana) = self.mana.get_mut(on) {
            let have = mana.mana.to_int().max(0);
            let take = want.max(0).min(have);
            mana.mana =
                (mana.mana - dotaoss_proto::Fixed::from_int(take)).max(dotaoss_proto::Fixed::ZERO);
            take
        } else {
            0
        };
        if burned > 0 {
            self.push_hit(
                Some(cast.caster),
                on,
                burned,
                DamageKind::Magical,
                cast.inflictor(),
            );
        }
        true
    }

    fn neutral_ice_armor(
        &mut self,
        cast: Cast,
        armor: dotaoss_core::FourLevels,
        ms: i32,
        target: Target,
    ) -> bool {
        let on = self.unit_aimed_at(target).unwrap_or(cast.caster);
        if self.team.get(on) != self.team.get(cast.caster) {
            return false;
        }
        let bonus = dotaoss_proto::Fixed::from_int(at_level(&armor, cast.level));
        let kind = ModifierKind::BonusArmor {
            armor: bonus,
            effect: EffectId::OGRE_MAGI_FROST_ARMOR,
        };
        self.put_modifier(
            on,
            Modifier::new(
                kind,
                Some(cast.caster),
                cast.inflictor(),
                Some(ticks_of_ms(ms)),
            ),
        );
        true
    }

    pub fn launch_neutral_tracking(&mut self, cast: Cast, target: Target, speed: i32) -> bool {
        let Some(on) = self.foe_aimed_at(cast, target) else {
            return false;
        };
        self.spawn_unit_tracking(
            cast.caster,
            on,
            speed,
            TrackingPayload::Neutral {
                ability: cast.ability.id(),
                level: cast.level,
                reflected: self.is_reflecting_cast(),
            },
        )
    }

    pub fn neutral_tracking_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::Neutral {
            ability,
            level,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let Some(neutral) = NeutralAbility::of(ability) else {
            return;
        };
        let Spell::Cast { act, .. } = *neutral.spell() else {
            return;
        };
        let on = proj.target;
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ability),
            proj.owner,
            on,
            proj.last_pos,
        );
        if self.team.get(on) == Some(&side)
            || !self.spell_can_hit(ability, on)
            || (neutral.entry().def.block == dotaoss_core::BlockTiming::Impact
                && self.check_ability_spell_shield(proj.owner, on, ability, level, side, reflected))
        {
            return;
        }
        let cast = Cast {
            caster: proj.owner,
            ability: neutral,
            level,
        };
        match act {
            Act::Bolt { .. } => self.apply_neutral_bolt(cast, ability, on, act),
            Act::Ricochet {
                bounces, delay_ms, ..
            } => self.start_ricochet(
                cast,
                on,
                proj.last_pos,
                side,
                at_level(&bounces, level),
                delay_ms,
            ),
            Act::Burn { .. } => self.apply_neutral_burn(cast, on, act),
            Act::Vex { ms, .. } if ms > 0 => self.put_modifier(
                on,
                Modifier::new(
                    ModifierKind::Control {
                        control: dotaoss_core::Control::Silence,
                        effect: EffectId::FEL_BEAST_HAUNT,
                    },
                    Some(proj.owner),
                    cast.inflictor(),
                    Some(ticks_of_ms(ms)),
                ),
            ),
            _ => {}
        }
    }

    fn apply_neutral_bolt(
        &mut self,
        cast: Cast,
        ability: dotaoss_proto::AbilityId,
        on: Entity,
        act: Act,
    ) {
        let Act::Bolt {
            hero_damage,
            other_damage,
            root,
            ms,
            ..
        } = act
        else {
            return;
        };
        let damage = if self.is_hero(on) {
            hero_damage
        } else {
            other_damage
        };
        self.magic_hit(cast.caster, ability, on, damage);
        if ms <= 0 {
            return;
        }
        if root {
            self.put_stat_modifier(
                on,
                Modifier::from_delta(
                    ModifierKind::stat_mod(
                        EffectId::ROOTED,
                        dotaoss_core::StatDelta::ZERO,
                        dotaoss_core::ModFlags::ROOTED.and(dotaoss_core::ModFlags::REVEALED),
                    ),
                    Some(cast.caster),
                    cast.inflictor(),
                    Some(ticks_of_ms(ms)),
                ),
            );
        } else {
            self.put_modifier(
                on,
                Modifier::new(
                    ModifierKind::Stunned,
                    Some(cast.caster),
                    cast.inflictor(),
                    Some(ticks_of_ms(ms)),
                ),
            );
        }
    }

    fn apply_neutral_burn(&mut self, cast: Cast, on: Entity, act: Act) {
        let Act::Burn {
            dps,
            ms,
            building_pct,
            ..
        } = act
        else {
            return;
        };
        let dps = at_level(&dps, cast.level);
        if dps <= 0 || ms <= 0 {
            return;
        }
        let is_structure = self
            .kind
            .get(on)
            .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
        let beat_damage = if is_structure {
            if building_pct <= 0 {
                return;
            }
            dotaoss_core::Damage::whole(dps).ratio(i64::from(building_pct), 200)
        } else {
            dotaoss_core::Damage::whole(dps).ratio(1, 2)
        };
        let (whole, fraction) = Modifier::split_damage_amount(beat_damage);
        let period = super::cadence::period_of(rules::TICKS_PER_SECOND / 2);
        self.put_stat_modifier(
            on,
            Modifier::from_delta(
                ModifierKind::periodic(
                    EffectId::ICE_SHAMAN_INCENDIARY_BOMB,
                    period,
                    whole,
                    DamageKind::Magical,
                    false,
                    true,
                    self.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(cast.caster),
                cast.inflictor(),
                Some(ticks_of_ms(ms)),
            )
            .with_damage_fraction(fraction),
        );
    }

    pub fn cast_neutral_take_off(&mut self, caster: Entity, level: u8) -> CastResult {
        let cast = Cast {
            caster,
            ability: NeutralAbility::TakeOff,
            level,
        };
        let active = |held: &Modifier| held.inflictor == cast.inflictor();
        if self.remove_modifiers_where(cast.caster, crate::game::RemovalReason::Removed, active)
            == 0
        {
            self.put_stat_modifier(
                cast.caster,
                Modifier::from_delta(
                    ModifierKind::stat_mod(
                        EffectId::HARPY_TAKE_OFF,
                        Self::neutral_stat(
                            EffectId::HARPY_TAKE_OFF,
                            NeutralAbility::TakeOff,
                            cast.level,
                        )
                        .delta,
                        dotaoss_core::ModFlags::FLIES
                            .and(dotaoss_core::ModFlags::FLYING_VISION)
                            .and(dotaoss_core::ModFlags::FREE_PATHING)
                            .and(dotaoss_core::ModFlags::DISARMED)
                            .and(dotaoss_core::ModFlags::UNDISPELLABLE),
                    ),
                    Some(cast.caster),
                    cast.inflictor(),
                    None,
                )
                .with_allegiance(crate::game::ModifierAllegiance::Friendly),
            );
            Some(crate::game::CooldownAdjust::Skip)
        } else {
            WENT_OFF
        }
    }

    fn neutral_take_off(&mut self, cast: Cast) -> bool {
        self.cast_neutral_take_off(cast.caster, cast.level)
            .is_some()
    }

    fn lay_radigull_eggs(&mut self, cast: Cast, eggs: Eggs, target: Target) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(cast.caster, cast.ability.id(), target, None)
        else {
            return false;
        };
        let facing = dotaoss_core::facing_towards(from, to);
        let count = eggs.count.clamp(1, 2);
        let radius = self.ability_reach(
            cast.caster,
            cast.ability.id(),
            at_level(&eggs.radius, cast.level),
        );
        for index in 0..count {
            let offset = (2 * index + 1 - count) * eggs.spread_degrees * 65_536 / 720;
            let direction = Angle {
                brads: facing.brads.wrapping_add(offset as u16),
            };
            let pos = dotaoss_core::clamp_to_map(dotaoss_core::point_ahead(
                from,
                direction,
                rules::units(eggs.distance),
            ));
            let egg = self.spawn_timed_summon_with_radius(
                cast.caster,
                cast.ability.id(),
                &dotaoss_core::RADIGULL_EGG,
                pos,
                ticks_of_ms(eggs.fuse_ms),
                None,
                4,
                Some(radius),
            );
            self.level.insert(egg, Level(cast.level));
            self.reveal_at_tick
                .insert(egg, self.tick + ticks_of_ms(300));
        }
        true
    }

    pub fn on_radigull_egg_lapsed(&mut self, egg: Entity) {
        let ability = NeutralAbility::Eggstremism;
        let Some((owner, reach)) = self
            .timed_summons
            .iter()
            .find(|s| s.entity == egg && s.ability == ability.id())
            .and_then(|s| Some((s.owner, s.explosion_radius?)))
        else {
            return;
        };
        let (Some(at), Some(&Level(level))) = (self.pos(egg), self.level.get(egg)) else {
            return;
        };
        let Spell::Cast {
            act: Act::Eggs(eggs),
            ..
        } = *ability.spell()
        else {
            return;
        };
        let source = self.entities.contains(owner).then_some(owner);
        let inflictor = Some(Inflictor::Ability(ability.id()));
        for foe in self.foes_within(egg, at, reach) {
            if !self.spell_reaches(ability.id(), foe) {
                continue;
            }
            self.push_hit(
                source,
                foe,
                at_level(&eggs.damage, level),
                DamageKind::Magical,
                inflictor,
            );
            self.put_modifier(
                foe,
                Modifier::new(
                    ModifierKind::Control {
                        control: dotaoss_core::Control::Silence,
                        effect: EffectId::RADIGULL_EGGSTREMISM_SLOW,
                    },
                    source,
                    inflictor,
                    Some(ticks_of_ms(eggs.silence_ms)),
                ),
            );
        }
    }

    /// Puts the spell's own modifier on an entity for `ms`, with `amount`
    /// the spell's own count.
    pub fn wear(&mut self, cast: Cast, on: Entity, ms: i32, amount: u16) -> bool {
        let kind = ModifierKind::Spell {
            ability: cast.ability,
            level: cast.level,
            amount,
        };
        let ticks = Some(ticks_of_ms(ms));
        let held = Modifier::new(kind, Some(cast.caster), cast.inflictor(), ticks);
        self.put_modifier(on, held);
        true
    }

    /// Stuns an entity for `ms`.
    pub fn stun_for(&mut self, cast: Cast, on: Entity, ms: i32) {
        let ticks = Some(ticks_of_ms(ms));
        let kind = ModifierKind::Stunned;
        let held = Modifier::new(kind, Some(cast.caster), cast.inflictor(), ticks);
        self.put_modifier(on, held);
    }

    /// The unit a cast is aimed at, when it is a foe (including enemy buildings when the spell's
    /// target types include `BUILDING`).
    pub fn foe_aimed_at(&self, cast: Cast, target: Target) -> Option<Entity> {
        let on = self.unit_aimed_at(target)?;
        let allowed_building = cast
            .ability
            .entry()
            .def
            .target_types
            .has(dotaoss_core::UnitTargets::BUILDING)
            && self.hostile_unseen(cast.caster, on)
            && self
                .kind
                .get(on)
                .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
        (self.is_foe(cast.caster, on) || allowed_building).then_some(on)
    }

    /// The living unit a cast is aimed at.
    pub fn unit_aimed_at(&self, target: Target) -> Option<Entity> {
        let (Target::Unit(id) | Target::VectorUnit { unit: id, .. }) = target else {
            return None;
        };
        self.of_wire(id).filter(|on| self.alive(*on))
    }

    /// Every foe within the radius stomps take: damage, then a stun or the
    /// spell's own modifier, for as long as the spell holds a hero and a
    /// creep.
    fn stomp(&mut self, cast: Cast, act: Act) -> bool {
        let Act::Stomp {
            growth,
            other_pct,
            radius,
            damage,
            kind,
            hero_ms,
            other_ms,
            then,
        } = act
        else {
            return false;
        };
        let Some(at) = self.pos(cast.caster) else {
            return false;
        };
        let base_radius = self.devour_ability_radius(
            cast.caster,
            cast.inflictor(),
            at_level(&radius, cast.level),
        );
        let reach = self.ability_reach(cast.caster, cast.ability.id(), base_radius);
        for foe in self.foes_reaching(cast.caster, at, reach) {
            if !self.spell_reaches(cast.ability.id(), foe) {
                continue;
            }
            let ms = if self.is_hero(foe) { hero_ms } else { other_ms };
            let ms = at_level(&ms, cast.level);
            match then {
                Then::Stun => self.stun_for(cast, foe, ms),
                Then::Wear { .. } => {
                    self.wear(cast, foe, ms, 0);
                    self.ensure_stats(foe);
                }
            }
            let damage = at_level(&damage, cast.level);
            let damage = growth.map_or(damage, |g| {
                g.amount(damage, cast.level, self.clock(), self.schedule())
            });
            let damage = if self.is_hero(foe) {
                damage
            } else {
                (i64::from(damage) * i64::from(other_pct) / 100).clamp(0, i32::MAX.into()) as i32
            };
            if damage > 0 {
                self.push_hit(Some(cast.caster), foe, damage, kind, cast.inflictor());
            }
        }
        true
    }

    /// A barrier on an ally. One bubble replaces another, whichever of the
    /// Water Bubbles raised it.
    fn bubble(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Bubble { absorb, ms, .. } = act else {
            return false;
        };
        let Some(ally) =
            self.validate_unit_cast(cast.caster, cast.ability.id(), target, None, false)
        else {
            return false;
        };
        let soak = u16::try_from(at_level(&absorb, cast.level)).unwrap_or(u16::MAX);
        self.wear(cast, ally.target, ms, soak)
    }

    /// Takes the buffs a basic dispel takes off the target, and slows it,
    /// the slow wearing off in [`World::tick_purges`].
    fn purge(&mut self, cast: Cast, act: Act, target: Target) -> bool {
        let Act::Purge { start_pct, ms, .. } = act else {
            return false;
        };
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        if self.team.get(cast.caster) == self.team.get(on) {
            self.dispel(
                on,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
            return true;
        }
        self.dispel_enemy(on);
        self.wear(cast, on, ms, u16::try_from(start_pct).unwrap_or(0))
    }

    /// Book of the Dead Demonic Archer Purge: basic enemy dispel + 100% decaying slow over 4s
    /// (5 equal decay steps); does not pierce debuff immunity.
    pub fn cast_necronomicon_archer_purge(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let aimed = self.validate_unit_cast(
            caster,
            dotaoss_core::NECRONOMICON_ARCHER_PURGE,
            target,
            None,
            false,
        )?;
        if !self.spell_reaches(dotaoss_core::NECRONOMICON_ARCHER_PURGE, aimed.target) {
            return WENT_OFF;
        }
        let duration_ms = dotaoss_core::NECRONOMICON_ARCHER_PURGE_MS;
        self.dispel_enemy(aimed.target);
        let purge_delta = self
            .laid_stat(EffectId::NECRONOMICON_ARCHER_PURGE, caster, 0)
            .delta;
        self.put_stat_modifier(
            aimed.target,
            Modifier::from_delta(
                ModifierKind::stat_mod(
                    EffectId::NECRONOMICON_ARCHER_PURGE,
                    purge_delta,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(caster),
                Some(Inflictor::Ability(dotaoss_core::NECRONOMICON_ARCHER_PURGE)),
                Some(ticks_of_ms(duration_ms)),
            ),
        );
        WENT_OFF
    }

    /// Whether `body` currently holds `ability` learned (`level > 0`) in an active ability-book slot.
    ///
    /// Replaces ad-hoc "is this a neutral creep?" checks so any body carrying the ability in its
    /// book (neutral creeps, dominated creeps, Doom via Devour, Rubick via Spell Steal, summons)
    /// answers uniformly.
    #[must_use]
    pub fn knows(&self, body: Entity, ability: dotaoss_proto::AbilityId) -> bool {
        self.abilities
            .get(body)
            .is_some_and(|book| book.knows(ability))
    }

    /// Whether `body` currently holds `ability` learned (`level > 0`) in an active ability-book slot.
    #[must_use]
    pub fn knows_neutral(&self, body: Entity, ability: NeutralAbility) -> bool {
        self.knows(body, ability.id())
    }

    /// Whether `body` currently holds any learned neutral ability satisfying `predicate`.
    #[must_use]
    pub fn knows_neutral_matching(
        &self,
        body: Entity,
        predicate: impl Fn(NeutralAbility) -> bool,
    ) -> bool {
        self.abilities
            .get(body)
            .is_some_and(|book| book.knows_neutral_matching(predicate))
    }

    /// Puts every other wild neutral within a hold's radius
    /// that carries a spell of its family on the hold's cooldown, unless it
    /// waits longer already.
    fn hold_others(&mut self, caster: Entity, hold: Shared) {
        let (Some(at), Some(Team::Neutral)) = (self.pos(caster), self.team.get(caster)) else {
            return;
        };
        let reach = rules::units(hold.radius);
        let ticks = ticks_of_ms(hold.ms);
        let others: Vec<Entity> = self
            .entities
            .iter()
            .filter(|other| {
                *other != caster
                    && self.team.get(*other) == Some(&Team::Neutral)
                    && self.knows_neutral_matching(*other, |ability| {
                        matches!(
                            ability.spell(),
                            Spell::Cast {
                                shared: Some(shared),
                                ..
                            } if shared.family == hold.family
                        )
                    })
                    && self.pos(*other).is_some_and(|pos| pos.within(at, reach))
            })
            .collect();
        for other in others {
            let Some(book) = self.abilities.get_mut(other) else {
                continue;
            };
            for state in book.slots.iter_mut() {
                let family =
                    NeutralAbility::of(state.id).and_then(|ability| match ability.spell() {
                        Spell::Cast { shared, .. } => shared.map(|shared| shared.family),
                        _ => None,
                    });
                if family == Some(hold.family) {
                    state.cooldown = state.cooldown.max(ticks);
                }
            }
        }
    }
}

impl World {
    fn start_roar(&mut self, cast: Cast, spec: &dotaoss_core::Roar) -> bool {
        if !self.alive(cast.caster) {
            return false;
        }
        if let Some(index) = self.lairs.iter().position(|l| l.unit == Some(cast.caster))
            && let Some(team) = self.lairs[index].last_killer
        {
            self.lairs[index].known_alive = [true, true];
            let objective = self
                .map
                .lairs
                .iter()
                .filter(|def| self.objectives.has(def.objective))
                .nth(index)
                .expect("lair definition")
                .objective;
            self.events.push(crate::game::Event::Fact {
                kind: dotaoss_proto::EventKind::BossRoared { objective, team },
                visible_to: crate::game::EventVisibility::Everyone,
                gold_hidden_from: None,
                source_told_to: crate::game::EventVisibility::Everyone,
            });
        }
        self.dispel(
            cast.caster,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Strong,
        );
        self.put_modifier(
            cast.caster,
            Modifier::new(
                ModifierKind::DelayedSpell {
                    ability: cast.ability,
                    level: cast.level,
                },
                Some(cast.caster),
                cast.inflictor(),
                Some(spec.windup),
            ),
        );
        true
    }

    pub fn finish_delayed_spell(&mut self, caster: Entity, ability: NeutralAbility, level: u8) {
        if !self.alive(caster) {
            return;
        }
        let Spell::Cast {
            act: Act::Roar(spec),
            ..
        } = *ability.spell()
        else {
            return;
        };
        let cast = Cast {
            caster,
            ability,
            level,
        };
        let Some(at) = self.pos(caster) else {
            return;
        };
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::AuraEmitter { ability, level },
                Some(caster),
                cast.inflictor(),
                Some(spec.aura_duration),
            ),
        );
        let damage = spec
            .growth
            .amount(spec.damage, level, self.clock(), self.schedule());
        let radius = self.devour_ability_radius(caster, cast.inflictor(), spec.radius);
        for foe in self.foes_within(caster, at, rules::units(radius)) {
            if !self.spell_reaches(ability.id(), foe) {
                continue;
            }
            let kind = ModifierKind::Control {
                control: dotaoss_core::Control::Disarm,
                effect: spec.disarm_effect,
            };
            self.put_modifier(
                foe,
                Modifier::new(kind, Some(caster), cast.inflictor(), Some(spec.disarm)),
            );
            self.push_hit(
                Some(caster),
                foe,
                damage,
                dotaoss_proto::DamageKind::Magical,
                cast.inflictor(),
            );
        }
    }
}

#[cfg(test)]
mod map_seam_tests {
    use dotaoss_core::{NeutralAbility, NeutralKind, Spell};
    use dotaoss_proto::{AbilityId, HeroId, SlotId, Team, Vec2};

    use crate::game::{AbilityState, World};

    #[test]
    fn knows_answers_by_learned_ability_book_for_neutrals_and_heroes_alike() {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let golem =
            world.spawn_neutral_home(NeutralKind::MudGolem, Vec2::from_ints(1000, 1000), None, 0);
        assert!(world.knows(golem, NeutralAbility::HurlBigBoulder.id()));
        assert!(world.knows_neutral(golem, NeutralAbility::ShardSplit));
        assert!(world.knows_neutral_matching(golem, |a| matches!(a.spell(), Spell::Throe(_))));
        assert!(!world.knows(golem, AbilityId::STORM_BOLT));

        let doom = world.spawn_hero(
            Team::Radiant,
            Vec2::from_ints(1200, 1000),
            SlotId::of::<0>(),
            HeroId::DOOM_BRINGER,
        );
        // Unlearned hero ability slot is not known until leveled.
        assert!(!world.knows(doom, AbilityId::DEVOUR));
        assert!(!world.knows_neutral(doom, NeutralAbility::ShardSplit));

        // Granting a neutral ability to a hero (e.g. via Devour / Spell Steal) makes `knows` true
        // without requiring a `self.neutral` tag on the body.
        if let Some(book) = world.abilities.get_mut(doom) {
            book.slots.push(AbilityState {
                id: NeutralAbility::ShardSplit.id(),
                level: 0,
                cooldown: 0,
                auto_cast: false,
            });
        }
        assert!(
            !world.knows_neutral(doom, NeutralAbility::ShardSplit),
            "level 0 slot must not report known"
        );
        if let Some(book) = world.abilities.get_mut(doom)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|s| s.id == NeutralAbility::ShardSplit.id())
        {
            slot.level = 1;
        }
        assert!(world.knows_neutral(doom, NeutralAbility::ShardSplit));
        assert!(world.knows_neutral_matching(doom, |a| matches!(a.spell(), Spell::Throe(_))));
        assert!(world.neutral.get(doom).is_none());
    }
}
