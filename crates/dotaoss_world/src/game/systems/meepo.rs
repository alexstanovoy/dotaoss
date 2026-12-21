//! Meepo (`npc_dota_hero_meepo`): Earthbind, Poof, Ransack, Divided We Stand and its linked
//! clones, the Scepter's Dig, and the Shard's Fling.

use dotaoss_core::heroes::meepo::data::{
    MEEPO_DIVIDED_WE_STAND_V, MEEPO_EARTHBIND_V, MEEPO_FLING_RELEASE_V, MEEPO_GEOMANCY_V,
    MEEPO_PETRIFY_V, MEEPO_POOF_V, MEEPO_RANSACK_V,
};
use dotaoss_core::{
    Buff, Control, ModFlags, ModifierKind, Stat, clamp_to_map, kind_def, point_along, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    DeathGroup, EarthbindNet, FlingHold, GeomancyStacks, HeroBodyRole, InventoryRole, Level,
    MAX_EARTHBIND_NETS, Modifier, RemovalReason, World, level_of,
};

/// Where Divided We Stand's clones step out, around the main Meepo (up to 4 clones at max level).
const CLONE_OFFSETS: [(i32, i32); 4] = [(150, 0), (-150, 0), (0, 150), (0, -150)];

/// The linked-death group a seat's Meepos share, keyed by its slot.
const MEEPO_GROUP: u32 = 0x4d45_0000;

impl World {
    /// Q: a net that roots where it lands and breaks the teleports it catches.
    pub(crate) fn cast_earthbind(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, aim, _)) =
            self.validate_point_cast(caster, AbilityId::EARTHBIND, target, None)
        else {
            return false;
        };
        if self.meepo.nets.len() >= MAX_EARTHBIND_NETS {
            return false;
        }
        let speed = self.lv_int(caster, &MEEPO_EARTHBIND_V.speed, level).max(1);
        let distance =
            dotaoss_core::isqrt64(from.distance_squared(aim)) / i64::from(Fixed::ONE.raw);
        let flight = distance * i64::from(rules::TICKS_PER_SECOND) / i64::from(speed);
        self.meepo.nets.push(EarthbindNet {
            caster,
            at: aim,
            lands_at: self
                .tick
                .saturating_add(u32::try_from(flight.max(1)).unwrap_or(u32::MAX)),
            level: u8::try_from(level).unwrap_or(0),
        });
        true
    }

    fn land_earthbind_nets(&mut self) {
        let tick = self.tick;
        let (landed, flying): (Vec<EarthbindNet>, _) = std::mem::take(&mut self.meepo.nets)
            .into_iter()
            .partition(|net| net.lands_at <= tick);
        self.meepo.nets = flying;
        for net in landed {
            let level = usize::from(net.level);
            let radius = self.lv_int(net.caster, &MEEPO_EARTHBIND_V.radius, level);
            let duration = self.lv_ticks(net.caster, &MEEPO_EARTHBIND_V.duration, level);
            let root = ModifierKind::Control {
                control: Control::Root,
                effect: EffectId::EARTHBIND,
            };
            let victims = self.enemy_area_targets(
                net.caster,
                net.at,
                crate::game::Radius::aoe(radius),
                false,
            );
            for victim in victims {
                if self.kind.get(victim) == Some(&UnitKind::Roshan) {
                    continue;
                }
                let ability = AbilityId::EARTHBIND;
                self.apply_ability_mod(victim, root, Some(net.caster), ability, Some(duration));
                self.earthbind_true_strike(net.caster, victim, level, duration);
                if !self.blocks_instant_effect(victim, false) {
                    self.break_teleport(victim);
                }
                self.ensure_stats(victim);
            }
        }
    }

    /// The true strike talent: attacks on a netted unit cannot miss while it is held.
    fn earthbind_true_strike(&mut self, caster: Entity, on: Entity, level: usize, ticks: u32) {
        if self.lv_int(caster, &MEEPO_EARTHBIND_V.true_strike, level) <= 0 {
            return;
        }
        let kind = crate::game::StatBuff {
            effect: EffectId::EARTHBIND,
            buff: Buff::flat(&[(Stat::TrueStrikeTaken, 1)]),
            undispellable: false,
        };
        self.apply_ability_mod(on, kind, Some(caster), AbilityId::EARTHBIND, Some(ticks));
    }

    /// Every living Meepo body of `unit`'s seat: the main hero first, then its clones.
    pub(crate) fn meepo_bodies(&self, unit: Entity) -> Vec<Entity> {
        let main = self.meepo_main(unit);
        std::iter::once(main)
            .chain(self.linked_members(main))
            .filter(|&body| self.alive(body))
            .collect()
    }

    fn meepo_main(&self, unit: Entity) -> Entity {
        match self.hero_body_role.get(unit) {
            Some(HeroBodyRole::MeepoClone { main, .. }) => *main,
            _ => unit,
        }
    }

    /// Where Poof may land: any living Meepo of the caster's seat, its illusions too (6997
    /// tooltip: "Can teleport to Meepo illusions"), and the caster itself. A thief of Poof
    /// (Spell Steal, Morph) is no Meepo, so it may Poof only onto itself; a drafted Poof
    /// takes any ally in reach instead.
    fn poof_destinations(&self, caster: Entity) -> Vec<Entity> {
        let Some(seat) = self.owner_seat_of(caster) else {
            return self.meepo_bodies(caster);
        };
        let filter = crate::game::BodyFilter {
            main: true,
            clones: true,
            illusions: true,
            ..crate::game::BodyFilter::default()
        };
        let mut bodies = self.seat_bodies(seat, filter);
        let drafted = self.drafted_kits.enabled;
        bodies.retain(|&body| {
            self.alive(body)
                && (drafted
                    || body == caster
                    || self.has_ability_slot(body, AbilityId::DIVIDED_WE_STAND))
                && self
                    .illusion
                    .get(body)
                    .is_none_or(|illusion| self.owner_seat_of(illusion.of) == Some(seat))
        });
        bodies
    }

    pub(crate) fn ad_poof_target(&self, caster: Entity, unit: Entity) -> bool {
        self.alive(unit)
            && !self.is_out_of_world(unit)
            && self.team.get(caster) == self.team.get(unit)
            && self
                .pos(caster)
                .zip(self.pos(unit))
                .is_some_and(|(from, to)| {
                    from.within(to, rules::units(dotaoss_core::AD_POOF_RANGE))
                })
    }

    pub(super) fn poof_destination(&self, caster: Entity, target: Target) -> Option<Entity> {
        let drafted = self.drafted_kits.enabled;
        match target {
            Target::Unit(id) => self.of_wire(id).filter(|&unit| {
                if drafted {
                    self.ad_poof_target(caster, unit)
                } else {
                    self.poof_destinations(caster).contains(&unit)
                }
            }),
            Target::Pos(at) => {
                if drafted
                    && !self.pos(caster).is_some_and(|from| {
                        from.within(at, rules::units(dotaoss_core::AD_POOF_RANGE))
                    })
                {
                    return None;
                }
                self.poof_destinations(caster)
                    .into_iter()
                    .filter(|&body| !drafted || self.ad_poof_target(caster, body))
                    .filter_map(|body| Some((self.pos(body)?.distance_squared(at), body)))
                    .min()
                    .map(|(_, body)| body)
            }
            _ => None,
        }
    }

    /// Poof burns enemies at its departure and arrival.
    pub(crate) fn cast_poof(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let (Some(destination), Some(from)) =
            (self.poof_destination(caster, target), self.pos(caster))
        else {
            return false;
        };
        let Some(aim) = self.pos(destination) else {
            return false;
        };
        self.poof_burst(caster, from, level);
        let landing = self
            .open_landing_for(caster, aim)
            .unwrap_or_else(|| self.resolve_landing_for(caster, aim).at);
        self.land_teleport(caster, landing, super::teleport::TeleportKind::Spell);
        self.poof_burst(caster, landing, level);
        true
    }

    fn poof_burst(&mut self, caster: Entity, at: Vec2, level: usize) {
        let radius = self.lv_int(caster, &MEEPO_POOF_V.radius, level);
        let damage = self.lv_int(caster, &MEEPO_POOF_V.poof_damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let victims = self.enemy_area_targets(caster, at, crate::game::Radius::aoe(radius), false);
        for &victim in victims.iter() {
            let ability = AbilityId::POOF;
            self.push_spell_hit(
                Some(caster),
                ability,
                victim,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    /// E: each attack steals health from what it hits, healing every living Meepo.
    pub(crate) fn on_attack_landed_meepo(&mut self, by: Entity, on: Entity) {
        if !self.struck_by_area_spells(on)
            || self.broken(by)
            || !self.foes(by, on)
            || !self.alive(on)
        {
            return;
        }
        if self.learned_rank(by, AbilityId::GEOMANCY).is_some() {
            let water_stacks = self.geomancy_water_stacks(by);
            if water_stacks > 0 {
                let delta = self
                    .laid_stat(EffectId::GEOSTRIKE_DEBUFF, by, 0)
                    .delta
                    .scaled(water_stacks);
                let slow =
                    ModifierKind::stat_mod(EffectId::GEOSTRIKE_DEBUFF, delta, ModFlags::NONE);
                self.apply_ability_stat_mod(
                    on,
                    slow,
                    Some(by),
                    AbilityId::GEOMANCY,
                    Some(MEEPO_GEOMANCY_V.water_slow_duration.at(0).secs().ticks()),
                );
            }
        }
        let Some(rank) = self.learned_rank(by, AbilityId::RANSACK) else {
            return;
        };
        let mut steal = self.lv_int(by, &MEEPO_RANSACK_V.health_steal_heroes, rank);
        if !self.is_hero_or_creep_hero(on) {
            steal = steal * 60 / 100;
        }
        if steal <= 0 {
            return;
        }
        let inflictor = Some(Inflictor::Ability(AbilityId::RANSACK));
        self.push_hit(Some(by), on, steal, DamageKind::Pure, inflictor);
        for body in self.meepo_bodies(by) {
            self.heal_from_ability(by, body, AbilityId::RANSACK, Fixed::from_int(steal));
        }
    }

    /// Scepter: Dig, an invulnerable stone that continuously regenerates health over its duration.
    pub(crate) fn cast_meepo_petrify(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let kind = ModifierKind::stat_mod(
            EffectId::MEEPO_PETRIFY,
            self.laid_stat(EffectId::MEEPO_PETRIFY, caster, 0).delta,
            ModFlags::NONE,
        );
        let ticks = self.lv_ticks(caster, &MEEPO_PETRIFY_V.duration, 0);
        let ability = AbilityId::MEEPO_PETRIFY;
        self.cancel_action(caster);
        self.dispel(
            caster,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.apply_ability_mod(caster, kind, Some(caster), ability, Some(ticks));
        self.ensure_stats(caster);
        true
    }

    /// Shard: Divided We Stand picks up a Meepo or an allied creep beside the caster.
    pub(crate) fn cast_divided_we_stand(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let reach = self.lv_int(caster, &MEEPO_DIVIDED_WE_STAND_V.ability_cast_range, level);
        let Some(cast) = self.validate_unit_cast(
            caster,
            AbilityId::DIVIDED_WE_STAND,
            target,
            Some(reach),
            false,
        ) else {
            return false;
        };
        let carried = cast.target;
        let liftable = self.meepo_bodies(caster).contains(&carried)
            || self
                .kind
                .get(carried)
                .is_some_and(|&kind| kind_def(kind).creep);
        let busy = |hold: &FlingHold| {
            [hold.carrier, hold.carried]
                .iter()
                .any(|&unit| unit == caster || unit == carried)
        };
        if !self.has_shard(caster)
            || carried == caster
            || self.team.get(carried) != Some(&cast.side)
            || !liftable
            || self.meepo.holds.len() >= MAX_EARTHBIND_NETS
            || self.meepo.holds.iter().any(busy)
        {
            return false;
        }
        let hold = self.lv_ticks(caster, &MEEPO_FLING_RELEASE_V.hold_duration, level);
        let until = self.tick.saturating_add(hold.max(1));
        self.meepo.holds.push(FlingHold {
            carrier: caster,
            carried,
            until,
        });
        self.mark_fling_hold(caster, carried, hold.max(1));
        true
    }

    /// The carrier cannot attack while it carries; the carried unit can do nothing at all.
    fn mark_fling_hold(&mut self, carrier: Entity, carried: Entity, ticks: u32) {
        let marks = [
            (carrier, EffectId::FLING_CARRIER),
            (carried, EffectId::FLING_CARRIED),
        ];
        for (unit, effect) in marks {
            let kind = ModifierKind::Marker { effect };
            let inflictor = Some(Inflictor::Ability(AbilityId::DIVIDED_WE_STAND));
            let held = Modifier::new(kind, Some(carrier), inflictor, Some(ticks));
            self.apply_modifier(super::modifiers::ApplyCtx::fixed(unit), held);
            self.cancel_action(unit);
            self.ensure_stats(unit);
        }
    }

    /// What `carrier` holds, if it holds anything.
    pub(crate) fn fling_hold_of(&self, carrier: Entity) -> Option<FlingHold> {
        self.meepo
            .holds
            .iter()
            .find(|hold| hold.carrier == carrier)
            .copied()
    }

    /// Ends a carry, setting the carried unit down at `at`.
    fn end_fling_hold(&mut self, hold: FlingHold, at: Vec2) {
        self.meepo.holds.retain(|held| *held != hold);
        for (unit, effect) in [
            (hold.carrier, EffectId::FLING_CARRIER),
            (hold.carried, EffectId::FLING_CARRIED),
        ] {
            self.remove_modifiers_where(unit, RemovalReason::Consumed, |held| {
                held.kind.effect_id() == effect
            });
            self.ensure_stats(unit);
        }
        if self.alive(hold.carried) {
            let landing = self
                .open_landing_for(hold.carried, at)
                .unwrap_or_else(|| self.resolve_landing_for(hold.carried, at).at);
            self.land_teleport(hold.carried, landing, super::teleport::TeleportKind::Spell);
        }
    }

    /// Shard: throws the carried unit toward a point at `fling_movespeed`, no farther than the
    /// rank's range, damaging and slowing enemies where it lands.
    pub(crate) fn cast_fling_release(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let Some(hold) = self.fling_hold_of(caster) else {
            return false;
        };
        let Some((from, aim, _)) =
            self.validate_point_cast(caster, AbilityId::FLING_RELEASE, target, None)
        else {
            return false;
        };
        let level = level_of(self, caster, AbilityId::DIVIDED_WE_STAND);
        let range = Fixed::from_int(self.lv_int(caster, &MEEPO_FLING_RELEASE_V.range, level));
        let gap = Fixed {
            raw: i32::try_from(dotaoss_core::isqrt64(from.distance_squared(aim)))
                .unwrap_or(i32::MAX),
        };
        let clamped_gap = gap.min(range);
        let aim = point_along(from, aim, clamped_gap);
        let speed = self
            .talented(
                caster,
                dotaoss_core::heroes::meepo::data::MEEPO_FLING_RELEASE.value("fling_movespeed"),
                level,
            )
            .int()
            .max(1);
        let flight_ticks = u32::try_from(
            (i64::from(clamped_gap.raw) * i64::from(rules::TICKS_PER_SECOND))
                / (i64::from(speed) * i64::from(Fixed::ONE.raw)),
        )
        .unwrap_or(1)
        .max(1);

        // End the hold without teleporting so damage sharing stops immediately while the flung
        // unit travels through the air.
        self.meepo.holds.retain(|held| *held != hold);
        self.remove_modifiers_where(hold.carrier, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == EffectId::FLING_CARRIER
        });
        self.ensure_stats(hold.carrier);
        self.remove_modifiers_where(hold.carried, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == EffectId::FLING_CARRIED
        });
        if !self.alive(hold.carried) {
            return true;
        }
        if let Some(transform) = self.transform.get_mut(hold.carried) {
            transform.step_to(from);
        }
        let push = self.push_from(
            caster,
            Inflictor::Ability(AbilityId::FLING_RELEASE),
            [from, aim],
            Fixed::from_int(speed),
        );
        let landed_immediately = !self.start_forced_motion(hold.carried, push);
        if landed_immediately {
            let landing = self
                .open_landing_for(hold.carried, aim)
                .unwrap_or_else(|| self.resolve_landing_for(hold.carried, aim).at);
            self.land_teleport(hold.carried, landing, super::teleport::TeleportKind::Spell);
            self.ensure_stats(hold.carried);
            self.fling_impact(caster, landing, level);
        } else {
            let inflight = Modifier::new(
                ModifierKind::Marker {
                    effect: EffectId::FLING_CARRIED,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::FLING_RELEASE)),
                Some(flight_ticks.saturating_add(4)),
            );
            self.apply_modifier(super::modifiers::ApplyCtx::fixed(hold.carried), inflight);
            self.ensure_stats(hold.carried);
        }
        true
    }

    fn tick_fling_flights(&mut self) {
        let mut landed: Vec<(Entity, Entity)> = Vec::new();
        for unit in self.entities.iter() {
            let Some(caster) = self.modifiers.get(unit).and_then(|mods| {
                mods.active().find_map(|held| {
                    (held.kind.effect_id() == EffectId::FLING_CARRIED
                        && held.inflictor == Some(Inflictor::Ability(AbilityId::FLING_RELEASE)))
                    .then_some(held.source)
                    .flatten()
                })
            }) else {
                continue;
            };
            let flying = self
                .push
                .get(unit)
                .is_some_and(|push| push.inflictor == Inflictor::Ability(AbilityId::FLING_RELEASE));
            if !flying {
                landed.push((unit, caster));
            }
        }
        for (unit, caster) in landed {
            self.remove_modifiers_where(unit, RemovalReason::Consumed, |held| {
                held.kind.effect_id() == EffectId::FLING_CARRIED
                    && held.inflictor == Some(Inflictor::Ability(AbilityId::FLING_RELEASE))
            });
            self.ensure_stats(unit);
            if self.alive(unit)
                && let Some(at) = self.pos(unit)
            {
                let level = level_of(self, caster, AbilityId::DIVIDED_WE_STAND);
                self.fling_impact(caster, at, level);
            }
        }
    }

    /// Keeps each carried unit with its carrier, and sets it down when the hold runs out.
    fn tick_fling_holds(&mut self) {
        let tick = self.tick;
        for hold in self.meepo.holds.clone() {
            let carrier = self.pos(hold.carrier).filter(|_| self.alive(hold.carrier));
            match carrier {
                Some(at) if self.alive(hold.carried) && tick < hold.until => {
                    if let Some(transform) = self.transform.get_mut(hold.carried) {
                        transform.step_to(at);
                    }
                }
                Some(at) => self.end_fling_hold(hold, at),
                None => {
                    let at = self.pos(hold.carried).unwrap_or_default();
                    self.end_fling_hold(hold, at);
                }
            }
        }
    }

    /// Poof's cast point is its `cast_duration`, which the cast point talent shortens.
    pub(crate) fn poof_cast_point(&self, caster: Entity) -> u32 {
        let level = level_of(self, caster, AbilityId::POOF);
        let ms = self.lv(caster, &MEEPO_POOF_V.cast_duration, level).0;
        u32::try_from(ms).unwrap_or(0)
    }

    fn fling_impact(&mut self, caster: Entity, at: Vec2, level: usize) {
        let radius = self.lv_int(caster, &MEEPO_FLING_RELEASE_V.impact_radius, level);
        let damage = self.lv_int(caster, &MEEPO_FLING_RELEASE_V.fling_damage, level);
        let slow = ModifierKind::stat_mod(
            EffectId::FLING_SLOW,
            self.laid_stat(EffectId::FLING_SLOW, caster, level).delta,
            ModFlags::NONE,
        );
        let duration = self.lv_ticks(caster, &MEEPO_FLING_RELEASE_V.fling_slow_duration, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let victims = self.enemy_area_targets(caster, at, crate::game::Radius::aoe(radius), false);
        for &victim in victims.iter() {
            let ability = AbilityId::FLING_RELEASE;
            self.push_spell_hit(
                Some(caster),
                ability,
                victim,
                damage,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(victim, slow, Some(caster), ability, Some(duration));
            self.ensure_stats(victim);
        }
    }

    /// R: each seat hero holding Divided We Stand keeps one clone a level while it lives.
    fn tick_divided_we_stand(&mut self) {
        let mains: Vec<(Entity, usize)> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter_map(|main| {
                let level = self.carried_level(main, AbilityId::DIVIDED_WE_STAND);
                let present = self.alive(main) && !self.is_out_of_world(main);
                (level > 0 && present && !self.wears_illusion(main))
                    .then_some((main, usize::from(level)))
            })
            .collect();
        for (main, wanted) in mains {
            let clones = self.linked_members(main).count();
            for index in clones..wanted.min(CLONE_OFFSETS.len()) {
                if !self.spawn_meepo_clone(main, index) {
                    break;
                }
            }
            for clone in self.linked_members(main).collect::<Vec<_>>() {
                self.follow_main_meepo(main, clone);
            }
        }
    }

    fn spawn_meepo_clone(&mut self, main: Entity, index: usize) -> bool {
        let (Some(at), Some(&side), Some(slot)) = (
            self.pos(main),
            self.team.get(main),
            self.owner_seat_of(main),
        ) else {
            return false;
        };
        let Some(hero) = self.seat(slot).map(|seat| seat.hero) else {
            return false;
        };
        let (x, y) = CLONE_OFFSETS[index];
        let clone = self.spawn_hero(side, clamp_to_map(at + Vec2::from_ints(x, y)), slot, hero);
        // A clone's bag is the main's, mirrored: its own starting scroll would be a second one.
        self.inventory.remove(clone);
        let role = HeroBodyRole::MeepoClone {
            main,
            clone_index: u8::try_from(index).unwrap_or(0),
        };
        if let Some(book) = self.abilities.get(main).cloned() {
            let mut book = book;
            book.slots.iter_mut().for_each(|held| held.cooldown = 0);
            self.abilities.insert(clone, book);
        }
        self.level
            .insert(clone, self.level.get(main).copied().unwrap_or(Level(1)));
        self.ensure_stats(clone);
        self.fill_pools(clone);
        let linked = self.set_hero_body_role(clone, role)
            && self.set_inventory_role(clone, InventoryRole::CloneMirroredCDs)
            && self.link_meepo_clone(main, clone, slot.index());
        if !linked {
            self.despawn(clone);
            return false;
        }
        self.follow_main_meepo(main, clone);
        self.tell_unit_spawned(
            clone,
            Some(main),
            Some(Inflictor::Ability(AbilityId::DIVIDED_WE_STAND)),
        );
        true
    }

    fn link_meepo_clone(&mut self, main: Entity, clone: Entity, slot: u8) -> bool {
        if self.linked_members(main).next().is_some() {
            return self.add_linked_member(main, clone);
        }
        let group = DeathGroup {
            main,
            members: vec![clone],
        };
        self.register_linked_death(MEEPO_GROUP | u32::from(slot), group)
    }

    /// A clone stands at its main's hero level, with its ranks and talents.
    fn follow_main_meepo(&mut self, main: Entity, clone: Entity) {
        let level = self.level.get(main).copied().unwrap_or(Level(1));
        if self.level.get(clone) != Some(&level) {
            self.level.insert(clone, level);
        }
        let Some(source) = self.abilities.get(main) else {
            return;
        };
        let ranks: Vec<(AbilityId, u8)> = source
            .slots
            .iter()
            .map(|held| (held.id, held.level))
            .collect();
        let talents = source.talents;
        let attribute_bonus = source.attribute_bonus;
        let Some(book) = self.abilities.get(clone) else {
            return;
        };
        let stale = book.talents != talents
            || book.attribute_bonus != attribute_bonus
            || ranks
                .iter()
                .zip(&book.slots)
                .any(|(&(id, rank), held)| held.id == id && held.level != rank);
        if !stale {
            return;
        }
        if let Some(book) = self.abilities.get_mut(clone) {
            book.talents = talents;
            book.attribute_bonus = attribute_bonus;
            for (held, &(id, rank)) in book.slots.iter_mut().zip(&ranks) {
                if held.id == id {
                    held.level = rank;
                }
            }
        }
        self.ensure_stats(clone);
    }

    /// Counts living, unbroken Meepo bodies in `unit`'s group currently standing in water.
    fn geomancy_water_stacks(&self, unit: Entity) -> u16 {
        let count = self
            .meepo_bodies(unit)
            .into_iter()
            .filter(|&body| {
                !self.broken(body)
                    && !self.wears_illusion(body)
                    && self.carried_level(body, AbilityId::GEOMANCY) > 0
                    && self.pos(body).is_some_and(|at| self.in_water(at))
            })
            .count();
        u16::try_from(count).unwrap_or(u16::MAX)
    }

    /// Innate (Geomancy): each living, unbroken Meepo body shares its terrain bonuses
    /// (dirt move speed, tree HP regen) with every sibling Meepo body of the same seat.
    fn tick_meepo_geomancy(&mut self) {
        let radius = rules::units(MEEPO_GEOMANCY_V.tree_radius.at(0).int());
        let mut mains: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&unit| {
                self.alive(unit)
                    && !self.wears_illusion(unit)
                    && self.carried_level(unit, AbilityId::GEOMANCY) > 0
            })
            .map(|unit| self.meepo_main(unit))
            .collect();
        mains.sort_unstable();
        mains.dedup();
        let mut next: Vec<GeomancyStacks> = Vec::new();
        for main in mains {
            let bodies: Vec<Entity> = self
                .meepo_bodies(main)
                .into_iter()
                .filter(|&body| {
                    !self.wears_illusion(body) && self.carried_level(body, AbilityId::GEOMANCY) > 0
                })
                .collect();
            let mut dirt = 0u8;
            let mut trees = 0u8;
            for &body in &bodies {
                if self.broken(body) {
                    continue;
                }
                let Some(at) = self.pos(body) else {
                    continue;
                };
                if !self.in_water(at) {
                    dirt = dirt.saturating_add(1);
                }
                if self.has_standing_tree_within(at, radius) {
                    trees = trees.saturating_add(1);
                }
            }
            for body in bodies {
                next.push(GeomancyStacks {
                    unit: body,
                    dirt,
                    trees,
                });
            }
        }
        next.sort_unstable_by_key(|entry| entry.unit);
        if next == self.meepo.geomancy {
            return;
        }
        let prev = std::mem::replace(&mut self.meepo.geomancy, next);
        for entry in &prev {
            if self.meepo.geomancy_of(entry.unit) != Some(*entry)
                && self.entities.contains(entry.unit)
            {
                self.ensure_stats(entry.unit);
            }
        }
        let current = self.meepo.geomancy.clone();
        for entry in current {
            if prev.iter().find(|old| old.unit == entry.unit) != Some(&entry) {
                self.ensure_stats(entry.unit);
            }
        }
    }

    #[inline(never)]
    pub(crate) fn tick_meepo(&mut self) {
        self.prune_meepo_earners(None);
        self.land_earthbind_nets();
        self.tick_fling_holds();
        self.tick_fling_flights();
        self.tick_divided_we_stand();
        self.tick_meepo_geomancy();
    }

    /// Drops what Meepo's state holds for a unit leaving the world.
    pub(crate) fn teardown_meepo(&mut self, entity: Entity) {
        self.prune_meepo_earners(Some(entity));
        self.meepo.nets.retain(|net| net.caster != entity);
        self.meepo
            .holds
            .retain(|hold| hold.carrier != entity && hold.carried != entity);
        self.meepo.geomancy.retain(|entry| entry.unit != entity);
    }
}

/// Scales flat carried combat bonuses on Meepo bodies by Divided We Stand's `dps_penalty_pct`
/// so shared item stats are apportioned across Meepo and his clones rather than multiplied.
pub(crate) fn apportion_carried_items(
    carried: &mut dotaoss_core::Carried,
    book: Option<&crate::game::AbilityBook>,
) {
    let Some(level) = book.and_then(|b| {
        b.slots
            .iter()
            .find(|s| s.id == AbilityId::DIVIDED_WE_STAND && s.level > 0)
            .map(|s| usize::from(s.level - 1))
    }) else {
        return;
    };
    let penalty_pct = dotaoss_core::heroes::meepo::data::MEEPO_DIVIDED_WE_STAND
        .values
        .iter()
        .find(|v| v.name == "dps_penalty_pct")
        .map_or(0, |v| {
            let at = level.min(v.levels.len().saturating_sub(1));
            v.levels[at].int()
        });
    let share_pct = (100 - penalty_pct).clamp(0, 100);
    carried.damage = carried.damage * share_pct / 100;
    carried.attack_speed = carried.attack_speed * share_pct / 100;
    carried.hp = carried.hp * share_pct / 100;
    carried.mana = carried.mana * share_pct / 100;
    carried.hp_regen = Fixed {
        raw: (i64::from(carried.hp_regen.raw) * i64::from(share_pct) / 100) as i32,
    };
    carried.mana_regen = Fixed {
        raw: (i64::from(carried.mana_regen.raw) * i64::from(share_pct) / 100) as i32,
    };
    carried.bonus_potency_pct = (100 + carried.bonus_potency_pct) * share_pct / 100 - 100;
}
