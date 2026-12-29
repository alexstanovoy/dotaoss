//! Hero Demo panel actions, distinct from console cheats with different semantics.

use crate::game::{Entity, Place, Rune, Transform, UnitOrder, Visibility, World};
use dotaoss_core::{NeutralKind, UnitDef};
use dotaoss_proto::{Angle, DemoUnit, HeroId, RuneKind, Team, UnitKind, Vec2};

pub fn demo_unit_def(unit: DemoUnit) -> Option<&'static UnitDef> {
    dotaoss_core::demo_unit_def(unit)
}

impl World {
    fn demo_hero_place(&self, seat: usize) -> Option<Transform> {
        let unit = self.seats[seat].unit?;
        self.transform
            .get(unit)
            .or_else(|| self.demo_last_transform.get(unit))
            .copied()
    }

    pub fn demo_dummy(&mut self, giver: usize) {
        let Some(at) = self.demo_hero_place(giver).map(|place| place.pos) else {
            return;
        };
        if self.entities.iter().count() >= dotaoss_proto::game_limits::MAX_VIEW_UNITS {
            return;
        }
        let def = &dotaoss_core::TARGET_DUMMY;
        let Some(at) =
            self.open_landing_among_bodies(crate::game::LandingBody::of_def(def, Team::Demo), at)
        else {
            return;
        };
        let unit = self.spawn_unit(def, Team::Demo, at);
        self.demo_shared.insert(unit, true);
        self.give_orders(unit);
        self.inventory.insert(
            unit,
            crate::game::Inventory::empty(dotaoss_proto::limits::HERO_ITEM_SLOTS),
        );
        self.set_order(unit, UnitOrder::Stand);
        self.settle();
    }

    /// Restores every Hero Demo target dummy to full health on the tick after taking damage.
    pub fn reset_target_dummies(&mut self) {
        for entity in self.entities.iter() {
            if self.kind.get(entity) != Some(&UnitKind::TargetDummy) {
                continue;
            }
            if let (Some(stat), Some(pool)) = (self.stats.get(entity), self.health.get_mut(entity))
                && pool.hp < stat.max_hp
            {
                pool.hp = stat.max_hp;
            }
        }
    }

    pub fn demo_change_hero(&mut self, giver: usize, hero: HeroId) {
        let old = self.seats[giver].clone();
        let (slot, team) = (old.slot, old.team);
        let Some(body) = old.unit else { return };
        let place = self.demo_hero_place(giver).unwrap_or(Transform {
            pos: dotaoss_core::fountain_landing_aim(self.map, team),
            facing: Angle::default(),
        });
        let at = place.pos;
        self.despawn(body);
        self.reset_seat_progress(giver, slot, team, hero);
        self.seats[giver].hero = hero;
        self.active_heroes.invalidate();
        self.seats[giver].keep_purse(&old);
        let unit = self.spawn_hero(team, at, slot, hero);
        self.transform.insert(unit, place);
        self.seats[giver].unit = Some(unit);
        self.settle();
    }

    pub fn demo_swap_team(&mut self, unit: Entity) {
        let Some(team) = self.team.get(unit).copied() else {
            return;
        };
        let next = if team == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        if let Some(index) = self.seats.iter().position(|seat| seat.unit == Some(unit)) {
            let slot = self.seats[index].slot;
            let hero = self.seats[index].hero;
            let place = self.demo_hero_place(index).unwrap_or(Transform {
                pos: dotaoss_core::fountain_landing_aim(self.map, next),
                facing: Angle::default(),
            });
            let at = place.pos;
            let book = self.abilities.get(unit).cloned();
            let bag = self.inventory.get(unit).cloned();
            let level = self.level.get(unit).copied();
            self.despawn(unit);
            self.seats[index].team = next;
            self.seats[index].earn_gold(99_999, crate::game::GoldPool::Reliable);
            let new = self.spawn_hero(next, at, slot, hero);
            self.transform.insert(new, place);
            if let Some(book) = book {
                self.abilities.insert(new, book);
            }
            if let Some(bag) = bag {
                self.inventory.insert(new, bag);
            }
            if let Some(level) = level {
                self.level.insert(new, level);
            }
            self.seats[index].unit = Some(new);
            self.seats[index].respawn_left = 0;
            self.seats[index].reincarnating_at = None;
            let learned: Vec<_> = self
                .abilities
                .get(new)
                .into_iter()
                .flat_map(|book| book.slots.iter())
                .filter(|ability| ability.level > 0)
                .map(|ability| ability.id)
                .collect();
            for ability in learned {
                self.after_learning(new, ability);
            }
            let owned: Vec<_> = self
                .owner
                .iter()
                .filter(|(_, owner)| **owner == slot)
                .map(|(entity, _)| entity)
                .collect();
            for entity in owned {
                self.team.insert(entity, next);
            }
            self.settle();
            self.refresh_hero(new, true, true);
            return;
        } else {
            self.team.insert(unit, next);
        }
        self.settle();
    }

    pub fn demo_towers(&mut self, on: bool) {
        self.demo_settings.towers_disabled = !on;
        let towers: Vec<_> = [
            (Team::Radiant, self.map.radiant_towers),
            (Team::Dire, self.map.dire_towers),
        ]
        .into_iter()
        .flat_map(|(team, rows)| {
            rows.iter()
                .filter(|(lane, tier, _)| {
                    *lane == dotaoss_proto::LaneKind::Mid.index() && *tier == 1
                })
                .map(move |&(_, _, pos)| (team, pos))
        })
        .collect();
        for (team, pos) in towers {
            let tower = self.entities.iter().find(|&unit| {
                self.kind.get(unit) == Some(&UnitKind::Tower)
                    && self.team.get(unit) == Some(&team)
                    && self.pos(unit) == Some(pos)
            });
            let tower = tower.unwrap_or_else(|| {
                self.spawn_building(
                    dotaoss_core::tower_def(1),
                    team,
                    pos,
                    Place::Tower {
                        lane: dotaoss_proto::LaneKind::Mid.index(),
                        tier: 1,
                    },
                )
            });
            if !on {
                self.cancel_action(tower);
            }
            if on {
                self.demo_hidden.remove(tower);
                self.give_hull(tower, dotaoss_core::tower_def(1));
            } else {
                self.demo_hidden.insert(tower, true);
                self.hull.remove(tower);
            }
            self.settle_entity_stats(tower);
        }
        self.settle();
        self.lay_passability();
    }

    pub fn demo_spawn_unit(&mut self, giver: usize, unit: DemoUnit) {
        let Some(at) = self.demo_hero_place(giver).map(|place| place.pos) else {
            return;
        };
        self.spawn_unit_at(unit, Team::Demo, at, true);
    }

    pub fn spawn_unit_at(&mut self, unit: DemoUnit, team: Team, at: Vec2, avoid_bodies: bool) {
        if self.entities.iter().count() >= dotaoss_proto::game_limits::MAX_VIEW_UNITS {
            return;
        }
        let Some(def) = demo_unit_def(unit) else {
            return;
        };
        let body = crate::game::LandingBody::of_def(def, team);
        let landing = if avoid_bodies {
            self.open_landing_among_bodies(body, at)
        } else {
            self.open_landing_as(body, at)
        };
        let Some(at) = landing else {
            return;
        };
        let entity = match unit {
            DemoUnit::Neutral { id } => {
                let Some(kind) = NeutralKind::of(id) else {
                    return;
                };
                self.spawn_neutral_home(kind, at, None, 0)
            }
            DemoUnit::LaneCreep { .. } => self.spawn_unit(def, team, at),
        };
        self.team.insert(entity, team);
        if matches!(unit, DemoUnit::LaneCreep { .. }) && team == Team::Demo {
            self.model_team.insert(entity, Team::Radiant);
        }
        self.neutral_ai.remove(entity);
        self.camp_home.remove(entity);
        self.march.remove(entity);
        self.demo_shared.insert(entity, true);
        self.set_order(entity, UnitOrder::Stand);
        self.settle();
    }

    pub fn demo_creeps(&mut self, on: bool) {
        let was_on = !self.creeps_halted;
        self.creeps_halted = !on;
        if on && !was_on {
            let wave = dotaoss_core::latest_wave(self.clock(), self.schedule()).unwrap_or(1);
            self.spawn_wave(wave);
        } else if !on {
            let gone: Vec<_> = self
                .entities
                .iter()
                .filter(|&unit| {
                    self.kind
                        .get(unit)
                        .is_some_and(|&kind| dotaoss_core::kind_def(kind).creep)
                        && self.owner_seat_of(unit).is_none()
                        && !self.demo_shared.contains(unit)
                })
                .collect();
            for unit in gone {
                self.despawn(unit);
            }
            self.settle();
        }
    }

    fn demo_rune_reachable(&self, from: dotaoss_proto::Vec2, at: dotaoss_proto::Vec2) -> bool {
        if self.open_landing(at) != Some(at) {
            return false;
        }
        if from == at {
            return true;
        }
        super::super::path::find_path(&self.clearance, from, at, dotaoss_proto::Fixed::ZERO)
            .last()
            .is_some_and(|last| {
                last.distance_squared(at) <= dotaoss_proto::Fixed::from_int(32).squared_raw()
            })
    }

    pub fn demo_rune(&mut self, giver: usize, kind: RuneKind) {
        if self.rune.iter().count() >= dotaoss_proto::limits::MAX_SNAPSHOT_RUNES {
            return;
        }
        let Some(place) = self.demo_hero_place(giver) else {
            return;
        };
        let origin =
            dotaoss_core::point_ahead(place.pos, place.facing, dotaoss_proto::Fixed::from_int(200));
        let occupied: Vec<_> = self
            .rune
            .iter()
            .filter_map(|(unit, _)| self.pos(unit))
            .collect();
        let mut at = origin;
        let mut ring = 0;
        let mut spoke = 8;
        for _ in 0..100 {
            if occupied
                .iter()
                .all(|p| p.distance_squared(at) >= dotaoss_proto::Fixed::from_int(50).squared_raw())
                && self.demo_rune_reachable(place.pos, at)
            {
                break;
            }
            spoke += 1;
            if spoke >= 8 {
                spoke = 0;
                ring += 1;
            }
            at = dotaoss_core::point_ahead(
                origin,
                Angle {
                    brads: spoke * 8192,
                },
                dotaoss_proto::Fixed::from_int(ring * 70),
            );
        }
        let entity = self.spawn();
        self.transform.insert(
            entity,
            Transform {
                pos: at,
                facing: Angle::default(),
            },
        );
        self.visibility.insert(entity, Visibility::NONE);
        self.rune.insert(
            entity,
            Rune {
                kind,
                spot: u8::MAX,
                gold: 0,
                away: true,
            },
        );
        self.settle();
    }
}
