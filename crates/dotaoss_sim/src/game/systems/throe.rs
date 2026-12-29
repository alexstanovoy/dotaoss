//! What goes off as a neutral dies: the rage it leaves its camp, the shards
//! it falls apart into.

use dotaoss_core::{
    ModifierKind, NeutralAbility, NeutralKind, Spell, Throe, at_level, rules, ticks_of_ms,
};
use dotaoss_proto::{Inflictor, Vec2};

use crate::game::{Entity, LandingBody, Modifier, StatBonus, World};

impl World {
    /// Lets every death throe of a dying unit (wild neutral or a hero carrying a devoured neutral
    /// throe) go off from where it stands. A broken one has none, and a timed summon that merely
    /// expires never gets here.
    pub fn death_throes(&mut self, dead: Entity, was_broken: bool) {
        if was_broken
            || !self
                .knows_neutral_matching(dead, |ability| matches!(ability.spell(), Spell::Throe(_)))
        {
            return;
        }
        let held = self.abilities.get(dead).map_or(0, |book| book.slots.len());
        for at in 0..held {
            let Some(state) = self.abilities.get(dead).and_then(|book| book.slots.get(at)) else {
                continue;
            };
            let level = state.level;
            if level == 0 {
                continue;
            }
            let Some(ability) = NeutralAbility::of(state.id) else {
                continue;
            };
            match *ability.spell() {
                Spell::Throe(Throe::Rouse { radius, ms, .. }) => {
                    self.rouse_allies(dead, (ability, level), radius, ms);
                }
                Spell::Throe(Throe::Split { .. }) => self.fall_apart(dead, (ability, level)),
                _ => {}
            }
        }
    }

    /// Every ally within `radius` of a dying unit wears the throe's
    /// modifier for `ms`.
    fn rouse_allies(
        &mut self,
        dead: Entity,
        (ability, level): (NeutralAbility, u8),
        radius: i32,
        ms: i32,
    ) {
        let (Some(side), Some(at)) = (self.team.get(dead).copied(), self.pos(dead)) else {
            return;
        };
        let reach = rules::units(radius);
        let kind = ModifierKind::Spell {
            ability,
            level,
            amount: 0,
        };
        for ally in self.entities.iter().collect::<Vec<_>>() {
            if ally != dead
                && self.team.get(ally).copied() == Some(side)
                && self.living_unit(ally)
                && self.pos(ally).is_some_and(|pos| pos.within(at, reach))
            {
                let held = Modifier::new(
                    kind,
                    Some(dead),
                    Some(Inflictor::Ability(ability.id())),
                    Some(ticks_of_ms(ms)),
                );
                self.put_modifier(ally, held);
            }
        }
    }

    /// A golem dying falls apart: its shards stand at the corpse and belong to
    /// its camp (or its dying hero owner).
    fn fall_apart(&mut self, dead: Entity, (ability, level): (NeutralAbility, u8)) {
        let Spell::Throe(Throe::Split {
            kind,
            count,
            hp,
            damage,
            life_ms,
            ..
        }) = *ability.spell()
        else {
            return;
        };
        let (Some(side), Some(at)) = (self.team.get(dead).copied(), self.pos(dead)) else {
            return;
        };
        let home = self.camp_home.get(dead).copied();
        let owner = self.owner.get(dead).copied();
        let steps = self
            .modifiers
            .get(dead)
            .map_or(0, |on_it| on_it.count_of(ModifierKind::neutral_upgrade));
        let body = LandingBody::of_def(kind.def(), side);
        // A shard has no health until the tick settles, so the body search does not see the ones
        // already placed.
        let mut placed: Vec<Vec2> = Vec::new();
        for _ in 0..at_level(&count, level) {
            let Some(at) = self
                .open_landing_clear_of_bodies_where(
                    &[dead],
                    Some(kind.def().kind),
                    body,
                    at,
                    |spot| {
                        placed
                            .iter()
                            .all(|&other| !spot.within(other, body.radius + body.radius))
                    },
                )
                .or_else(|| self.place_body(body, at))
            else {
                continue;
            };
            placed.push(at);
            let shard = self.spawn_neutral_home(kind, at, home.and_then(|h| h.camp), steps);
            self.shape_shard(
                shard,
                kind,
                home.map(|h| h.home),
                (side, owner),
                level,
                (at_level(&hp, level), at_level(&damage, level)),
            );
            self.give_timed_life(
                shard,
                ticks_of_ms(life_ms),
                (Some(dead), Some(Inflictor::Ability(ability.id()))),
            );
        }
    }

    /// Makes a shard what its parent's spell level calls for: that level's
    /// health and damage over its kind's own, its parent's camp as its home
    /// (when wild) or its parent's side and owner (when player-controlled).
    fn shape_shard(
        &mut self,
        shard: Entity,
        kind: NeutralKind,
        home: Option<Vec2>,
        (side, owner): (dotaoss_proto::Team, Option<dotaoss_proto::SlotId>),
        level: u8,
        (hp, damage): (i32, i32),
    ) {
        let base = kind.def();
        self.stat_bonus.insert(
            shard,
            StatBonus {
                max_hp: hp - base.max_hp,
                damage: damage - (base.damage + base.damage_spread / 2),
                ..Default::default()
            },
        );
        if let Some(book) = self.abilities.get_mut(shard) {
            for state in book.slots.iter_mut() {
                state.level = level;
            }
        }
        if side == dotaoss_proto::Team::Neutral {
            if let (Some(home), Some(camp)) = (home, self.camp_home.get_mut(shard)) {
                camp.home = home;
            }
            if let Some(ai) = self.neutral_ai.get_mut(shard) {
                ai.going_home = true;
            }
        } else {
            self.set_team(shard, side);
            if let Some(slot) = owner {
                self.owner.insert(shard, slot);
            }
            self.camp_home.remove(shard);
            self.neutral_ai.remove(shard);
        }
    }
}
