//! Thrown item projectiles and limited shop stock.

use dotaoss_core::{
    Catalogue, ITEMS, ItemDef, ModifierKind, UseSpec, clamp_to_map, facing_towards, item_def,
    kind_def, move_towards, per_tick, rules,
};
use dotaoss_proto::{DamageKind, Inflictor, ItemId, Target, Team, UnitKind};

use crate::game::{Drift, Entity, Grenade, ShopStock, World};

/// Every side's shop as a match on `catalogue` starts: each item sold from
/// a limited stock at its starting count, by side, then in catalog order. A
/// shelf that opens later gains its first one on its opening tick.
pub fn fresh_stock(catalogue: Catalogue) -> Vec<ShopStock> {
    let mut stock = Vec::new();
    for team in [Team::Radiant, Team::Dire] {
        for (index, def) in ITEMS.iter().enumerate() {
            let Some(rule) = def.stock.filter(|_| catalogue.holds(ItemId(index as u16))) else {
                continue;
            };
            stock.push(ShopStock {
                team,
                item: ItemId(index as u16),
                left: rule.initial,
                restock_left: if rule.opens_ticks > 0 {
                    rule.opens_ticks
                } else if rule.initial < rule.max {
                    rule.restock_ticks
                } else {
                    0
                },
            });
        }
    }
    stock
}

impl World {
    /// Whether one side's shop has an item to sell right now. One sold
    /// without limit always has.
    pub fn in_stock(&self, team: Team, item: ItemId) -> bool {
        dotaoss_core::can_take_from_stock(self.stock_left(team, item), 1)
    }

    fn stock_left(&self, team: Team, item: ItemId) -> Option<u8> {
        self.shop_stock
            .iter()
            .find(|held| held.team == team && held.item == item)
            .map(|held| held.left)
    }

    pub(crate) fn purchase_in_stock(&self, team: Team, parts: &[ItemId]) -> bool {
        dotaoss_core::purchase_stock_available(parts, |item| self.stock_left(team, item))
    }

    /// Takes one of an item off a side's shelf. One sold without limit, which
    /// [`World::in_stock`] finds no shelf of, is left alone. A shelf that was
    /// full starts refilling. An empty one drifted: nothing is taken.
    pub fn take_from_stock(&mut self, team: Team, item: ItemId) -> Result<(), Drift> {
        self.mark_changed();
        let shelf = self
            .shop_stock
            .iter_mut()
            .find(|held| held.team == team && held.item == item);
        let Some((rule, held)) = item_def(item).and_then(|def| def.stock).zip(shelf) else {
            return Ok(());
        };
        let left = held
            .left
            .checked_sub(1)
            .ok_or(Drift::new("a purchase takes from an empty shelf"))?;
        if held.left == rule.max {
            held.restock_left = rule.restock_ticks;
        }
        held.left = left;
        Ok(())
    }

    /// Returns `count` units of a limited-stock item to a side's shop shelf (up to `rule.max`).
    pub fn return_to_stock(&mut self, team: Team, item: ItemId, count: u8) {
        self.mark_changed();
        let Some(rule) = (count > 0).then(|| item_def(item)?.stock).flatten() else {
            return;
        };
        if let Some(held) = self
            .shop_stock
            .iter_mut()
            .find(|h| h.team == team && h.item == item)
        {
            held.left = held.left.saturating_add(count).min(rule.max);
            if held.left >= rule.max {
                held.restock_left = 0;
            }
        }
    }

    /// Returns any paid limited-stock charges of `stack` back to `team`'s shop (splitting
    /// `item_ward_dispenser` into Observer + Sentry stock).
    pub(crate) fn return_stack_to_stock(&mut self, team: Team, stack: &crate::game::ItemStack) {
        if let Some((obs, sent)) = stack.ward_counts() {
            self.return_to_stock(team, ItemId::OBSERVER_WARD, obs);
            self.return_to_stock(team, ItemId::SENTRY_WARD, sent);
        } else if let Some(def) = item_def(stack.id).filter(|d| d.stock.is_some()) {
            let count = if def.stack_limit > 0 {
                stack.charges.saturating_sub(stack.free_charges) / def.charges.max(1)
            } else {
                1
            };
            self.return_to_stock(team, stack.id, count);
        }
    }

    /// Advances every non-full shelf by `delta` game-clock ticks.
    pub(crate) fn advance_shop_stock(&mut self, delta: u32) {
        for held in self.shop_stock.iter_mut() {
            let Some(rule) = item_def(held.item).and_then(|def| def.stock) else {
                continue;
            };
            let mut rem = delta;
            while rem > 0 && held.left < rule.max {
                if rem >= held.restock_left {
                    rem -= held.restock_left;
                    held.left += 1;
                    held.restock_left = if held.left < rule.max {
                        rule.restock_ticks
                    } else {
                        0
                    };
                } else {
                    held.restock_left -= rem;
                    rem = 0;
                }
            }
        }
    }

    /// Runs every shelf that is not full one tick closer to gaining one more.
    pub fn restock_shops(&mut self) {
        self.advance_shop_stock(1);
    }

    /// Throws a Blood Grenade, `item`, from its user at a spot within its
    /// reach.
    pub fn throw_grenade(&mut self, user: Entity, target: Target, item: ItemId) -> bool {
        let Target::Pos(aim) = target else {
            return false;
        };
        let (Some(from), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let aim = clamp_to_map(aim);
        let reach = self.item_cast_reach(user, item);
        if !self.alive(user) || !from.within(aim, rules::units(reach)) {
            return false;
        }
        let cap = match item_def(item).map(|def| def.effect) {
            Some(UseSpec::Grenade(_)) => 128,
            Some(UseSpec::Bloodslinger(_)) => 32,
            _ => return false,
        };
        let mut flights = self.grenade.iter().filter(|(_, shot)| shot.item == item);
        let first = flights.next().map(|(entity, _)| entity);
        if flights.count() + 1 >= cap
            && let Some(entity) = first
        {
            self.discard(entity);
        }
        let grenade = self.spawn_placed(from, facing_towards(from, aim), side);
        self.grenade.insert(
            grenade,
            Grenade {
                owner: user,
                item,
                aim,
            },
        );
        true
    }

    /// Flies every Blood Grenade one tick on, bursting the ones that land.
    pub fn tick_grenades(&mut self) {
        let entities = self.snapshot_component(|world| &world.grenade);
        for entity in entities.iter().copied() {
            let Some(shot) = self.grenade.get(entity).copied() else {
                continue;
            };
            let speed = match item_def(shot.item).map(|def| def.effect) {
                Some(UseSpec::Grenade(spec)) => spec.speed,
                Some(UseSpec::Bloodslinger(spec)) => spec.speed,
                _ => 0,
            };
            let Some(at) = self.transform.get_mut(entity) else {
                self.grenade.remove(entity);
                self.discard(entity);
                continue;
            };
            let next = move_towards(at.pos, shot.aim, per_tick(rules::units(speed)));
            at.step_to(next);
            if next == shot.aim {
                self.burst(entity, &shot);
                self.grenade.remove(entity);
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    #[inline(never)]
    pub(in crate::game) fn teardown_grenades(&mut self, owner: Entity) {
        let flights = self.snapshot_component(|world| &world.grenade);
        for &entity in &flights {
            if self
                .grenade
                .get(entity)
                .is_some_and(|shot| shot.owner == owner && shot.item == ItemId::BLOODSLINGER)
            {
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(flights);
    }

    fn burst(&mut self, grenade: Entity, shot: &Grenade) {
        let with = Inflictor::Item(shot.item);
        let side = self.team.get(grenade).copied().unwrap_or(Team::Neutral);
        self.emit_point_projectile_landed(grenade, with, shot.owner, shot.aim, side);
        let Some(effect) = item_def(shot.item).map(|def| def.effect) else {
            return;
        };
        let (radius, damage, ticks) = match effect {
            UseSpec::Grenade(spec) => (spec.radius, spec.impact_damage, spec.debuff_ticks),
            UseSpec::Bloodslinger(spec) => (spec.radius, spec.impact_damage, spec.debuff_ticks),
            _ => return,
        };
        let reach = self.item_reach(shot.owner, radius);
        let struck: Vec<Entity> = self
            .item_foes_at(side, shot.aim, reach)
            .filter(|&unit| {
                self.kind
                    .get(unit)
                    .is_some_and(|&kind| kind == UnitKind::Hero || kind_def(kind).creep)
                    && if matches!(effect, UseSpec::Bloodslinger(_)) {
                        !self.stats.get(unit).is_some_and(|stats| stats.invulnerable)
                    } else {
                        self.hostile_unseen(grenade, unit)
                    }
            })
            .collect();
        for victim in struck {
            let since = self
                .modifiers
                .get(victim)
                .and_then(|modifiers| {
                    modifiers
                        .active()
                        .find_map(|held| match (effect, held.kind) {
                            (UseSpec::Grenade(_), ModifierKind::BloodGrenade { since })
                            | (
                                UseSpec::Bloodslinger(_),
                                ModifierKind::BloodslingerDebuff { since, .. },
                            ) => Some(since),
                            _ => None,
                        })
                })
                .unwrap_or(self.tick);
            let modifier = if let UseSpec::Bloodslinger(spec) = effect {
                ModifierKind::BloodslingerDebuff {
                    slow_min_pct: spec.slow_min_pct.clamp(0, 100) as u8,
                    slow_max_pct: spec.slow_max_pct.clamp(0, 100) as u8,
                    total_ticks: ticks.min(u32::from(u16::MAX)) as u16,
                    dps: spec.damage_per_second,
                    since,
                }
            } else {
                ModifierKind::BloodGrenade { since }
            };
            self.put_item_modifier(shot.owner, shot.item, victim, modifier, ticks);
            self.push_hit(
                Some(shot.owner),
                victim,
                damage,
                DamageKind::Magical,
                Some(with),
            );
        }
    }
}

/// What a grenade's debuff does, by the item that put it on.
pub(crate) fn grenade_of(inflictor: Option<Inflictor>) -> Option<dotaoss_core::Grenade> {
    match inflictor {
        Some(Inflictor::Item(item)) => item_def(item).and_then(ItemDef::grenade),
        _ => None,
    }
}
