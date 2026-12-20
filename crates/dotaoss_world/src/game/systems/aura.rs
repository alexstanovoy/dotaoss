//! Auras: what a unit hands out to those standing near it, of its own (a
//! building's, a flagbearer's) or with an ability whose passive it is (the
//! presence, a neutral's aura or storm), all in one pass.

use dotaoss_core::{
    Aura, AuraModifier, ModifierKind, NeutralAbility, Reach, Spell, Whom, ability_def, isqrt64,
    kind_def, rules, ticks_of_ms,
};
use dotaoss_proto::{DamageKind, Inflictor, Team, UnitKind};

use crate::game::{Def, Entity, Modifier, Spots, Upgrades, World, disabled_in};

/// One aura a unit hands out this tick.
#[derive(Clone, Copy)]
struct Source {
    carrier: Entity,
    aura: Aura,
    /// The ability whose passive it is. Absent for the unit's own.
    inflictor: Option<Inflictor>,
    /// The level the carrier holds that ability at; one for its own.
    level: u8,
}

/// A storm's burn, from [`Spell::Storm`], and the spell it is.
#[derive(Clone, Copy)]
struct Storm {
    ability: NeutralAbility,
    radius: i32,
    near_radius: i32,
    near_dps: i32,
    far_dps: i32,
    period_ms: i32,
}

/// The room a pass of auras works in, kept between passes.
#[derive(Clone, Default)]
pub struct AuraScratch {
    /// Every entity that stands somewhere, by where.
    spots: Spots<Entity>,
    /// Every aura handed out this tick, in the order it goes out.
    sources: Vec<Source>,
    /// What stands within the square about one carrier.
    near: Vec<Entity>,
}

impl World {
    /// A despawned source cannot resume its suppressed auras.
    pub(in crate::game) fn remove_broken_auras_from(&mut self, source: Entity) {
        let from_source = |held: &Modifier| held.is_breakable() && held.source == Some(source);
        let receivers: Vec<_> = self
            .entities
            .iter()
            .filter(|&unit| {
                unit != source
                    && self
                        .modifiers
                        .get(unit)
                        .is_some_and(|mods| mods.active().any(from_source))
            })
            .collect();
        for unit in receivers {
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, from_source);
        }
    }

    /// Hands out every aura for the tick, carrier by carrier in slot order,
    /// whatever the tick's coin: a unit's own first, then its abilities' in
    /// the order of its slots.
    ///
    /// Each puts its modifier afresh on every unit it reaches, which then
    /// lingers for the aura's [`Aura::linger`] once it stops reaching it. A
    /// broken carrier's auras that a Break silences go out as ever, and what
    /// they put on does nothing while the break holds ([`World::disabled`]).
    /// A storm also burns what it reaches, on its beat, unless a Break
    /// silences it.
    pub fn tick_auras(&mut self) {
        self.tick_summon_specs();
        let mut scratch = std::mem::take(&mut self.aura_scratch);
        scratch.spots.clear();
        for entity in self.entities.iter() {
            if let Some(at) = self.transform.get(entity) {
                scratch.spots.push(at.pos, entity);
            }
        }
        scratch.spots.sort();
        scratch.sources.clear();
        for carrier in self.entities.iter() {
            self.gather_auras(carrier, &mut scratch.sources);
        }
        self.gather_healing_wards(&mut scratch.sources);
        let inner = &mut *scratch;
        for source in inner.sources.iter().copied() {
            self.hand_aura_out(source, &inner.spots, &mut inner.near);
        }
        self.aura_scratch = scratch;
        self.assimilate_hivemind();
    }

    fn gather_healing_wards(&self, sources: &mut Vec<Source>) {
        use dotaoss_core::heroes::juggernaut::data::JUGGERNAUT_HEALING_WARD_V as data;
        use dotaoss_proto::{AbilityId, EffectId};
        for summon in self.timed_summons.iter().filter(|summon| {
            summon.ability == AbilityId::HEALING_WARD && self.can_emit_aura(summon.entity)
        }) {
            let level = self
                .carried_level(summon.owner, AbilityId::HEALING_WARD)
                .max(1);
            let rank = usize::from(level - 1);
            let regen = self
                .laid_stat(EffectId::HEALING_WARD_HEAL, summon.owner, rank)
                .delta;
            sources.push(Source {
                carrier: summon.entity,
                aura: Aura {
                    growth_clock: None,
                    whom: Whom::Allies,
                    reaches: Reach::Living,
                    radius: self.lv_aoe(summon.owner, &data.healing_ward_aura_radius, rank),
                    linger: 75,
                    breakable: false,
                    invulnerable: false,
                    water: false,
                    modifier: AuraModifier::StatMod {
                        effect: EffectId::HEALING_WARD_HEAL,
                        delta: regen,
                        flags: dotaoss_core::ModFlags::NONE,
                    },
                },
                inflictor: Some(Inflictor::Ability(AbilityId::HEALING_WARD)),
                level,
            });
        }
    }

    /// Whether a carrier wears a working Helm of the Hivemind (illusions and Tempest Double excluded).
    fn wears_hivemind(&self, hero: Entity) -> bool {
        self.alive(hero)
            && !self.wears_illusion(hero)
            && !self.is_tempest_double(hero)
            && !self.is_out_of_world(hero)
            && self
                .inventory
                .get(hero)
                .and_then(|bag| bag.neutral.as_ref())
                .is_some_and(|slot| {
                    slot.artifact.id == dotaoss_core::HELM_OF_THE_HIVEMIND
                        && slot.artifact.mute == 0
                })
    }

    /// Each Hivemind wearer contributes a stack of Assimilated to every wearer.
    fn assimilate_hivemind(&mut self) {
        let helm = dotaoss_core::HELM_OF_THE_HIVEMIND;
        let mut assimilated = 0i32;
        let mut has_buff = false;
        for (unit, _) in self.inventory.iter() {
            if self.wears_hivemind(unit) {
                assimilated += 1;
            } else if !has_buff
                && self.modifiers.get(unit).is_some_and(|mods| {
                    mods.active().any(|held| {
                        matches!(held.kind, ModifierKind::ItemBuff { item, .. } if item == helm)
                    })
                })
            {
                has_buff = true;
            }
        }
        if assimilated == 0 && !has_buff {
            return;
        }
        let mut updates: Vec<(Entity, Option<i32>)> = Vec::new();
        for (hero, _) in self.inventory.iter() {
            let wanted = self.wears_hivemind(hero).then_some(assimilated);
            let current = self.modifiers.get(hero).and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::ItemBuff { item, amount, .. } if item == helm => Some(amount),
                    _ => None,
                })
            });
            if current != wanted {
                updates.push((hero, wanted));
            }
        }
        let is_helm = |kind| matches!(kind, ModifierKind::ItemBuff { item, .. } if item == helm);
        for (hero, wanted) in updates {
            self.remove_modifiers_where(hero, crate::game::RemovalReason::Teardown, |held| {
                is_helm(held.kind)
            });
            if let Some(amount) = wanted {
                let kind = ModifierKind::ItemBuff {
                    item: helm,
                    index: 0,
                    amount,
                    since: self.tick,
                };
                self.put_modifier(
                    hero,
                    Modifier::new(kind, Some(hero), Some(Inflictor::Item(helm)), None),
                );
            }
            self.ensure_stats(hero);
        }
    }

    pub(crate) fn can_emit_aura(&self, carrier: Entity) -> bool {
        self.alive(carrier) && !self.is_swallowed(carrier)
    }

    /// The auras one unit hands out this tick, in application order.
    fn gather_auras(&self, carrier: Entity, into: &mut Vec<Source>) {
        if !self.can_emit_aura(carrier) {
            return;
        }
        let own: &'static [Aura] = self
            .def
            .get(carrier)
            .map_or(&[], |Def(def, _)| def.auras);
        for aura in own {
            into.push(Source {
                carrier,
                aura: *aura,
                inflictor: None,
                level: 1,
            });
        }
        self.gather_modifier_auras(carrier, into);
        self.gather_item_auras(carrier, carrier, into);
        if let Some(source) = self.substitution_aura_source(carrier) {
            self.gather_item_auras(carrier, source, into);
        }
        let Some(book) = self.abilities.get(carrier) else {
            return;
        };
        for (_, slot) in book.active_entries().filter(|(_, slot)| slot.level > 0) {
            let Some(aura) = ability_def(slot.id).and_then(|def| def.aura.as_ref()) else {
                continue;
            };
            into.push(Source {
                carrier,
                aura: *aura,
                inflictor: Some(Inflictor::Ability(slot.id)),
                level: slot.level,
            });
        }
    }

    fn gather_modifier_auras(&self, carrier: Entity, into: &mut Vec<Source>) {
        if let Some(mods) = self.modifiers.get(carrier) {
            for held in mods.effective(&self.modifiers) {
                if let dotaoss_core::ModifierKind::ItemBuff { item, .. } = held.kind
                    && let Some(template) = dotaoss_core::item_modifier(held.kind)
                {
                    let def =
                        dotaoss_core::item_def(item).expect("an emitter's item is registered");
                    for emitter in template.emitters {
                        let modifier = def.modifiers[usize::from(emitter.index)];
                        into.push(Source {
                            carrier,
                            aura: emitter.emitter(
                                modifier.kind(item, emitter.index, self.tick, false),
                                modifier.ticks,
                            ),
                            inflictor: Some(Inflictor::Item(item)),
                            level: 1,
                        });
                    }
                }
                if let dotaoss_core::ModifierKind::AuraEmitter { ability, level } = held.kind
                    && let Spell::Cast {
                        act: dotaoss_core::Act::Roar(spec),
                        ..
                    } = *ability.spell()
                {
                    into.push(Source {
                        carrier,
                        aura: spec.aura,
                        inflictor: Some(Inflictor::Ability(ability.id())),
                        level,
                    });
                }
            }
        }
    }

    fn gather_item_auras(&self, carrier: Entity, source: Entity, into: &mut Vec<Source>) {
        if self.def.get(carrier).is_some_and(|Def(def, _)| def.porter) {
            return;
        }
        let holder = self.owner.get(source).copied();
        let Some(bag) = self.inventory.get(source) else {
            return;
        };
        for stack in bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .chain(bag.neutral.iter().map(|slot| &slot.artifact))
            .filter(|stack| {
                stack.mute == 0 && !super::gear::item_muted_for_foreign_owner(holder, stack)
            })
        {
            let Some(def) = dotaoss_core::item_def(stack.id) else {
                continue;
            };
            if matches!(def.effect, dotaoss_core::UseSpec::Toggle) && !stack.active {
                continue;
            }
            for spec in def.auras {
                if let Some(threshold) = spec.health_below_pct {
                    let (Some(health), Some(stats)) =
                        (self.health.get(source), self.stats.get(source))
                    else {
                        continue;
                    };
                    if i64::from(health.hp.raw) * 100
                        >= i64::from(stats.max_hp.raw) * i64::from(threshold)
                    {
                        continue;
                    }
                }
                let mut kind = def.modifiers[usize::from(spec.index)].kind(
                    stack.id,
                    spec.index,
                    self.tick,
                    self.illusion.get(carrier).is_some(),
                );
                // An artifact aura marked for Artifact Potency (Ceremonial Robe) is worth the
                // carrier's potency.
                if let dotaoss_core::ModifierKind::ItemBuff { item, amount, .. } = &mut kind
                    && dotaoss_core::potency_scaled_buff(*item)
                {
                    *amount = self.neutral_potency_mult(source);
                }
                into.push(Source {
                    carrier,
                    aura: spec.emitter(kind, def.modifiers[usize::from(spec.index)].ticks),
                    inflictor: Some(Inflictor::Item(stack.id)),
                    level: 1,
                });
            }
        }
    }

    /// One aura of one carrier, on every unit it reaches. A neutral's reaches
    /// no further than [`rules::NEUTRAL_AURA_RADIUS`]; one that works only in
    /// the river does nothing while its carrier stands out of it.
    fn hand_aura_out(&mut self, source: Source, spots: &Spots<Entity>, near: &mut Vec<Entity>) {
        let Source {
            carrier,
            aura,
            inflictor,
            level,
        } = source;
        let (Some(from), Some(side)) = (self.pos(carrier), self.team.get(carrier).copied()) else {
            return;
        };
        if aura.water && !self.in_water(from) {
            return;
        }
        let radius = if side == Team::Neutral {
            aura.radius.min(rules::NEUTRAL_AURA_RADIUS)
        } else {
            aura.radius
        };
        // An AoE bonus widens every aura (Liquipedia, Area of Effect: "AoE Bonuses affect all
        // Auras"; Presence of the Dark Lord's `presence_radius` is marked).
        let radius = self.devour_ability_radius(carrier, inflictor, radius);
        let reach = self.widened_of(carrier, radius);
        let steps = self
            .upgrades
            .get(carrier)
            .map_or(0, |Upgrades(steps)| *steps);
        let steps = aura
            .growth_clock
            .map_or(steps, |clock| clock.count(self.clock(), self.schedule()));
        let kind = aura
            .modifier
            .modifier(level, |talent| self.has_talent(carrier, talent), steps);
        let storm = storm_of(&aura).filter(|_| !(aura.breakable && self.broken(carrier)));
        // Live Dota 7.42 (N=24,698): Tower Protection Aura adds target bound radius (900 + 24 = 924u).
        let edge_inclusive = matches!(
            aura.modifier,
            AuraModifier::Kind(dotaoss_core::ModifierKind::Guarded { .. })
        );
        let search_extra = if edge_inclusive {
            i64::from(rules::units(64).raw)
        } else {
            0
        };
        near.clear();
        near.extend(spots.around(from, i64::from(reach.raw).abs() + search_extra));
        for target in near.iter().copied() {
            let bound = if edge_inclusive {
                self.hull
                    .get(target)
                    .map_or(dotaoss_proto::Fixed::ZERO, |hull| hull.bound)
            } else {
                dotaoss_proto::Fixed::ZERO
            };
            let Some(there) = self.pos(target).filter(|at| at.within(from, reach + bound)) else {
                continue;
            };
            if !self.reaches(&aura, side, carrier, target) {
                continue;
            }
            self.apply_aura_modifier(source, target, kind);
            if let Some(storm) = storm {
                self.rain_on(
                    carrier,
                    target,
                    storm,
                    isqrt64(from.distance_squared(there)),
                );
            }
        }
    }

    fn apply_aura_modifier(
        &mut self,
        source: Source,
        target: Entity,
        kind: dotaoss_core::DeltaModifier,
    ) {
        let fresh = Modifier::from_delta(
            kind,
            Some(source.carrier),
            source.inflictor,
            Some(source.aura.linger),
        )
        .with_breakable(source.aura.breakable);
        let outranked = self.modifiers.get(target).is_some_and(|on_it| {
            on_it.outranks(&fresh.modifier, |held| disabled_in(&self.modifiers, held))
        });
        if !outranked {
            let ctx = super::modifiers::ApplyCtx::fixed(target);
            if !self.renew_modifier_input(ctx, &fresh) {
                self.apply_modifier(ctx, fresh);
            }
        }
    }

    /// Whether an aura of a carrier of a side reaches a unit standing within
    /// its radius: one of the side it is for, of the units it reaches, not
    /// invulnerable unless the aura reaches the invulnerable too.
    fn reaches(&self, aura: &Aura, side: Team, carrier: Entity, target: Entity) -> bool {
        let Some(theirs) = self.team.get(target).copied() else {
            return false;
        };
        let sided = match aura.whom {
            Whom::Allies => theirs == side,
            Whom::Enemies => theirs != side,
        };
        sided
            && (aura.reaches != Reach::Bearer || target == carrier)
            && self.reach_takes(aura.reaches, target)
            && self.stats.get(target).is_none_or(|stats| {
                !stats.out_of_world && (aura.invulnerable || !stats.invulnerable)
            })
    }

    /// Whether a unit is of those an aura's [`Reach`] takes.
    pub(crate) fn reach_takes(&self, reach: Reach, target: Entity) -> bool {
        let kind = self.kind.get(target).copied();
        match reach {
            Reach::All | Reach::Bearer => true,
            Reach::Combatants => {
                kind.is_some_and(|kind| kind == UnitKind::Hero || kind_def(kind).creep)
            }
            Reach::CombatantsAndBuildings => kind.is_some_and(|kind| {
                kind == UnitKind::Hero || kind_def(kind).creep || kind_def(kind).structure
            }),
            Reach::LaneCreeps => kind.is_some_and(|kind| kind_def(kind).lane_creep),
            Reach::Heroes => kind == Some(UnitKind::Hero),
            Reach::HeroesAndBuildings => {
                kind.is_some_and(|kind| kind == UnitKind::Hero || kind_def(kind).structure)
            }
            Reach::PlayerCombatants => {
                self.owner.get(target).is_some()
                    && kind.is_some_and(|kind| kind == UnitKind::Hero || kind_def(kind).creep)
            }
            Reach::Units => kind.is_some_and(|kind| {
                kind != UnitKind::Hero && kind != UnitKind::Courier && !kind_def(kind).fixed
            }),
            Reach::Living => self.living_unit(target),
        }
    }

    /// A storm's damage on a unit `distance` (in raw units) from its eye,
    /// on the beat: `far_dps` a second at the rim, rising evenly to
    /// `near_dps` within `near_radius`. The 0.25 s beat is eight ticks.
    fn rain_on(&mut self, source: Entity, target: Entity, storm: Storm, distance: i64) {
        let beat = ticks_of_ms(storm.period_ms);
        if !self.tick.is_multiple_of(beat) {
            return;
        }
        let near = i64::from(rules::units(storm.near_radius).raw);
        let rim = i64::from(rules::units(storm.radius).raw);
        let (low, high) = (i64::from(storm.far_dps), i64::from(storm.near_dps));
        let dps = if distance <= near {
            high
        } else {
            low + (high - low) * (rim - distance).max(0) / (rim - near)
        };
        let amount = dps * i64::from(beat) / i64::from(rules::TICKS_PER_SECOND);
        self.push_hit(
            Some(source),
            target,
            amount as i32,
            DamageKind::Magical,
            Some(Inflictor::Ability(storm.ability.id())),
        );
    }
}

/// The burn of a storm: what a neutral's [`Spell::Storm`] adds to its aura.
/// Absent for every other aura.
fn storm_of(aura: &Aura) -> Option<Storm> {
    let AuraModifier::Spell(ability) = aura.modifier else {
        return None;
    };
    match *ability.spell() {
        Spell::Storm {
            radius,
            near_radius,
            near_dps,
            far_dps,
            period_ms,
            ..
        } => Some(Storm {
            ability,
            radius,
            near_radius,
            near_dps,
            far_dps,
            period_ms,
        }),
        _ => None,
    }
}
