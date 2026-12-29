//! Casting abilities: the checks, the cost, and the charges a cast hands
//! enemy items.

use dotaoss_core::{NeutralAbility, ability_def, at_base_shop};
use dotaoss_proto::{AbilityId, Inflictor, Target, UnitKind, Vec2};

use crate::game::{CastCx, CastOrigin, Entity, World, ability_hooks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastOutcome {
    Refused,
    Applied,
    Blocked,
}

/// A cast's resolved geometry before payment or an effect moves either body.
#[derive(Clone, Copy)]
pub struct CastCommit {
    pub caster: Entity,
    pub ability: AbilityId,
    pub unit: Option<Entity>,
    pub point: Option<Vec2>,
    pub vector_end: Option<Vec2>,
    pub distance_squared: Option<i64>,
    pub target: Target,
    /// Where the caster stood and how far its body reached, for a cast that leaves none behind
    /// (Martyrdom).
    pub from: Option<Vec2>,
    pub bound: dotaoss_proto::Fixed,
    /// Whether the caster is a hero or a player's unit, and nothing the map runs by itself.
    pub by_a_player: bool,
    facing: Option<dotaoss_proto::Angle>,
    facing_told_to: crate::game::EventVisibility,
    pub side: Option<dotaoss_proto::Team>,
}
impl CastCommit {
    /// Whether a side saw the caster as the cast went off.
    pub fn was_seen_by(&self, team: dotaoss_proto::Team) -> bool {
        self.facing_told_to.tells(team)
    }
}

impl CastOutcome {
    pub fn went(self) -> bool {
        self != Self::Refused
    }
}

impl World {
    pub fn with_cast_origin<T>(
        &mut self,
        source: Entity,
        ability: AbilityId,
        origin: CastOrigin,
        dispatch: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.cast_origin.take();
        if origin != CastOrigin::Primary {
            self.cast_origin = Some((source, ability, origin));
        }
        let result = dispatch(self);
        self.cast_origin = previous;
        result
    }

    pub fn cast_origin_for(
        &self,
        source: Option<Entity>,
        ability: Option<AbilityId>,
    ) -> CastOrigin {
        self.cast_origin
            .filter(|&(caster, id, _)| {
                source == Some(caster) && ability.is_none_or(|ability| ability == id)
            })
            .map_or(CastOrigin::Primary, |(_, _, origin)| origin)
    }

    pub fn cast_commit(&self, caster: Entity, ability: AbilityId, target: Target) -> CastCommit {
        let unit = self.unit_aimed_at(target);
        let (point, vector_end) = match target {
            Target::None => (None, None),
            Target::Unit(_) => (unit.and_then(|unit| self.pos(unit)), None),
            Target::Pos(point) => (Some(dotaoss_core::clamp_to_map(point)), None),
            Target::Vector { start, end } => (
                Some(dotaoss_core::clamp_to_map(start)),
                Some(dotaoss_core::clamp_to_map(end)),
            ),
            Target::VectorUnit { end, .. } => (
                unit.and_then(|unit| self.pos(unit)),
                Some(dotaoss_core::clamp_to_map(end)),
            ),
        };
        let distance_squared = self
            .pos(caster)
            .zip(point)
            .map(|(from, to)| from.distance_squared(to));
        CastCommit {
            caster,
            ability,
            unit,
            point,
            vector_end,
            distance_squared,
            target,
            from: self.pos(caster),
            bound: self.area_bound(caster),
            by_a_player: self.is_hero(caster) || self.is_player_owned_unit(caster),
            facing: self.transform.get(caster).map(|body| body.facing),
            facing_told_to: self.scene_actor_audience(caster),
            side: self.team.get(caster).copied(),
        }
    }

    pub fn tell_cast(&mut self, commit: CastCommit, rank: Option<u8>) {
        use crate::game::{Event, EventVisibility, wire_id};
        use dotaoss_proto::{EventKind, SceneAudience};
        let visible = self.scene_actor_audience(commit.caster);
        let own = commit
            .side
            .map_or(EventVisibility::Nobody, EventVisibility::OneTeam);
        let point = match commit.target {
            Target::Pos(_) | Target::Vector { .. } => commit.point,
            Target::VectorUnit { .. } => commit.vector_end,
            Target::None | Target::Unit(_) => None,
        };
        let aim_end = match commit.target {
            Target::Vector { .. } => commit.vector_end.map(Box::new),
            _ => None,
        };
        self.events.push(Event::Fact {
            kind: EventKind::AbilityCast {
                caster: wire_id(commit.caster),
                ability: commit.ability,
                point,
                aim_end,
                target: commit.unit.map(|unit| Box::new(wire_id(unit))),
                facing: commit.facing,
                level: rank.filter(|&level| level > 0),
                audience: Some(Box::new(SceneAudience {
                    event: visible.seen_by(),
                    source: commit.facing_told_to.seen_by(),
                    target: own.seen_by(),
                    point: own.seen_by(),
                    level: own.seen_by(),
                })),
            },
            visible_to: visible,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    pub fn ability_is_toggle(&self, entity: Entity, id: AbilityId) -> bool {
        ability_def(id).is_some_and(|def| def.toggle())
            || (id == AbilityId::ARCTIC_BURN && self.has_scepter(entity))
    }

    /// Whether an entity stands at either base shop.
    pub fn at_shop(&self, entity: Entity) -> bool {
        let shop = self.shop_geometry();
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self
                .pos(entity)
                .zip(self.hull.get(entity))
                .is_some_and(|(at, hull)| dotaoss_core::reaches_stash(&shop, at, hull.bound));
        }
        self.pos(entity).is_some_and(|at| at_base_shop(&shop, at))
    }

    /// Any shop location, for selling and backpack inactivity.
    pub fn at_any_shop(&self, entity: Entity) -> bool {
        let shop = self.shop_geometry();
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self.at_shop(entity)
                || self
                    .pos(entity)
                    .zip(self.hull.get(entity))
                    .is_some_and(|(pos, hull)| {
                        dotaoss_core::at_secret_shop(&shop, pos, hull.bound)
                    });
        }
        self.pos(entity)
            .zip(self.hull.get(entity))
            .is_some_and(|(pos, hull)| dotaoss_core::at_any_shop(&shop, pos, hull.bound))
    }

    /// Casts one of an entity's abilities to the moment it has gone off:
    /// the checks, the ability's own work, and the cost.
    ///
    /// False when it did not go off, and then nothing was spent: the ability
    /// must be active and learned, the cooldown run out, the mana be there,
    /// and the ability itself must have found something to do.
    pub fn begin_ability(
        &mut self,
        entity: Entity,
        slot: crate::game::BookSlot,
        target: Target,
    ) -> bool {
        self.begin_ability_outcome(entity, slot, target).went()
    }

    pub fn targeting(
        &self,
        caster: Entity,
        def: &dotaoss_core::AbilityDef,
        alt_cast: bool,
    ) -> dotaoss_core::AbilityDef {
        let upgrades = self.effective_upgrades_of(caster);
        let book = self.abilities.get(caster);
        let resolved = dotaoss_core::effective_targeting(def, upgrades, alt_cast, |key| {
            book.is_some_and(|book| book.has_talent_key(key))
        });
        self.bex_effective_targeting(caster, resolved)
    }

    pub fn ability_cast_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Target {
        dotaoss_core::ability_cast_target(
            ability,
            self.has_scepter(caster),
            crate::game::wire_id(caster),
            target,
        )
    }

    pub fn begin_ability_outcome(
        &mut self,
        entity: Entity,
        slot: crate::game::BookSlot,
        target: Target,
    ) -> CastOutcome {
        self.mark_changed();
        let Some(ability) = self.ability_state(entity, slot) else {
            return CastOutcome::Refused;
        };
        self.acting_as(Inflictor::Ability(ability.id), |world| {
            world.begin_ability_outcome_as_acting(entity, slot, target)
        })
    }

    fn begin_ability_outcome_as_acting(
        &mut self,
        entity: Entity,
        slot: crate::game::BookSlot,
        target: Target,
    ) -> CastOutcome {
        let at = usize::from(slot.index());
        let Some(ability) = self.ability_state(entity, slot) else {
            return CastOutcome::Refused;
        };
        let Some(def) = ability_def(ability.id) else {
            return CastOutcome::Refused;
        };
        if slot == super::objective::FIENDS_GATE_SLOT {
            let commit = self.cast_commit(entity, ability.id, target);
            return if self.cast_blocked(entity, ability, def).is_none()
                && self
                    .warp_begins(CastCx::of(self, entity, ability.id, target))
                    .is_some()
            {
                self.tell_cast(commit, Some(ability.level));
                CastOutcome::Applied
            } else {
                CastOutcome::Refused
            };
        }
        if self.cast_blocked(entity, ability, def).is_some()
            || self.short_of_mana_for_cast(entity, ability)
            || self.selects_escape_box(target)
        {
            return CastOutcome::Refused;
        }
        if !self.cast_control_allows(entity, ability.id, def) {
            return CastOutcome::Refused;
        }
        if ability.id == AbilityId::IMPETUS {
            return if self.start_impetus_attack(entity, slot, target) {
                CastOutcome::Applied
            } else {
                CastOutcome::Refused
            };
        }
        if !self.cast_target_allowed(entity, ability, target) {
            return CastOutcome::Refused;
        }
        let target = self.ability_cast_target(entity, ability.id, target);
        let redirected = self.redirect_planar_pocket(entity, ability.id, target);
        let target = redirected.unwrap_or(target);
        let Some(shield) = self.block_aimed_ability(entity, def, target, redirected.is_some())
        else {
            return CastOutcome::Refused;
        };
        self.finish_ability_cast(
            entity,
            (at, ability, def),
            target,
            redirected.is_some(),
            shield,
        )
    }

    pub fn release_impetus_attack(
        &mut self,
        caster: Entity,
        slot: crate::game::BookSlot,
        victim: Entity,
    ) -> Option<crate::game::HitEffect> {
        let at = usize::from(slot.index());
        let held = *self.abilities.get(caster)?.slot(at)?;
        if held.id != AbilityId::IMPETUS
            || held.level == 0
            || held.cooldown > 0
            || self.silenced(caster)
            || self.short_of_mana_for_cast(caster, held)
        {
            return None;
        }
        let cost = self.ability_mana_cost(caster, held.id, held.level);
        let cooldown = self.ability_cooldown(caster, held.id, held.level);
        let committed =
            self.cast_commit(caster, held.id, Target::Unit(crate::game::wire_id(victim)));
        let bill = super::cast_settle::CastBill {
            at,
            held,
            cost,
            cooldown,
            adjust: crate::game::CooldownAdjust::None,
            pre_paid_mana: None,
        };
        _ = self.settle_cast(committed, bill);
        Some(crate::game::HitEffect::Impetus {
            level: held.level - 1,
            from: self.pos(caster)?,
        })
    }

    pub fn apply_ability_cast(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        self.apply_ability_cast_from(entity, ability, level, target, CastOrigin::Primary)
    }

    pub fn apply_ability_cast_from(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
        origin: CastOrigin,
    ) -> Option<crate::game::CooldownAdjust> {
        self.with_cast_origin(entity, ability, origin, |world| {
            world.dispatch_ability_cast(entity, ability, level, target)
        })
    }

    fn dispatch_ability_cast(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        if let Some(spell) = NeutralAbility::of(ability) {
            if spell == NeutralAbility::TakeOff {
                return self.cast_neutral_take_off(entity, level);
            }
            let cast = if spell == NeutralAbility::Slam {
                self.cast_thunderhide_slam(entity, target)
                    .unwrap_or_else(|| self.cast_spell(entity, spell, level, target))
            } else {
                self.cast_spell(entity, spell, level, target)
            };
            return cast.then_some(crate::game::CooldownAdjust::None);
        }
        let result = ability_hooks(ability).and_then(|hooks| {
            let cast = CastCx::of(self, entity, ability, target);
            (hooks.on_cast)(self, cast)
        });
        if result.is_some() && ability == AbilityId::SOLAR_BIND {
            return self.consume_ability_charge(entity, ability);
        }
        result
    }

    /// Which ability sits in one of an entity's slots; `AbilityId(u16::MAX)`
    /// when there is none.
    pub fn ability_in(&self, entity: Entity, slot: crate::game::BookSlot) -> AbilityId {
        self.ability_state(entity, slot)
            .map_or(AbilityId(u16::MAX), |held| held.id)
    }

    pub fn ability_state(
        &self,
        entity: Entity,
        slot: crate::game::BookSlot,
    ) -> Option<crate::game::AbilityState> {
        if slot == super::objective::FIENDS_GATE_SLOT
            && self.kind.get(entity) == Some(&UnitKind::Hero)
        {
            return Some(crate::game::AbilityState {
                id: AbilityId::TWIN_GATE_WARP,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
        let book = self.abilities.get(entity)?;
        let index = usize::from(slot.index());
        if index == book.slots.len()
            && let Some(id) = self.native_bar_innate(entity, book)
        {
            return Some(crate::game::AbilityState {
                id,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
        book.slot(index)
            .filter(|_| book.is_entry_active(index))
            .copied()
            .map(|mut held| {
                held.level += self.scepter_ability_levels(entity, held.id);
                held
            })
    }
}
