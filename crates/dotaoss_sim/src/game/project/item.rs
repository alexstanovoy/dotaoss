//! Item, equipment, backpack, shop stock, loot, and neutral projection.

use dotaoss_core::rules;
use dotaoss_proto::{
    Aim, CooldownView, Fixed, ItemId, ItemView, OwnNeutralView, Team, Ticks, UnitView,
    WorkshopCastability,
};

use super::ability::AbilityProjectionMode;
use super::wire_id;
use crate::game::{Entity, Inventory, ItemStack, Seat, World, item_view, refill_items};

impl World {
    /// History follows item instances; the wire names their current slots
    /// compactly instead of adding bytes to every public item record.
    pub fn backpack_view(&self, seat: &Seat) -> Option<dotaoss_proto::BackpackView> {
        let bag = self.inventory.get(seat.unit?)?;
        let mut view = dotaoss_proto::BackpackView::default();
        for (slot, stack) in bag
            .slots
            .iter()
            .chain(&seat.stash.slots)
            .take(rules::TOWN_PORTAL_SLOT)
            .enumerate()
        {
            let Some(stack) = stack else { continue };
            if stack.backpack.held_by(seat.slot) {
                view.used |= 1 << slot;
            }
            if crate::game::in_backpack(slot) {
                view.grace_left[slot - rules::INVENTORY_SLOTS] =
                    stack.backpack.left(self.tick) as u8;
            }
        }
        Some(view)
    }

    /// What the shops of the viewer's side, or of every side, have left.
    pub fn project_stock(
        &self,
        viewer: Option<Team>,
    ) -> impl Iterator<Item = dotaoss_proto::StockView> {
        self.shop_stock
            .iter()
            .filter(move |held| viewer.is_none_or(|team| team == held.team))
            .map(|held| dotaoss_proto::StockView {
                team: held.team,
                item: held.item,
                left: held.left,
                restock_left: Ticks::new(held.restock_left),
            })
    }

    /// One item on the ground, or nothing when the entity is not one.
    pub fn project_loot(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<dotaoss_proto::LootView> {
        let crate::game::Loot(stack, _) = self.loot.get(entity)?;
        let at = self.transform.get(entity)?;
        let def = dotaoss_core::item_def(stack.id);
        Some(dotaoss_proto::LootView {
            level: stack.level,
            id: wire_id(entity),
            pos: at.pos,
            item: stack.id,
            charges: def
                .filter(|def| def.tracks_charges())
                .map(|_| stack.active_charges()),
            seen_by: self.seen_by_sides(viewer, entity, false),
        })
    }

    pub fn unholy_strength_drain(&self, entity: Entity) -> Fixed {
        self.modifiers
            .get(entity)
            .into_iter()
            .flat_map(|modifiers| modifiers.active())
            .find_map(|held| match held.kind {
                dotaoss_core::ModifierKind::UnholyStrength { item, .. } => {
                    dotaoss_core::item_def(item).map(|def| {
                        Fixed::from_int(def.value_int("unholy_health_drain_per_second").max(0))
                    })
                }
                _ => None,
            })
            .unwrap_or(Fixed::ZERO)
    }

    pub fn project_neutral(
        &self,
        entity: Entity,
        own_side: bool,
    ) -> Option<dotaoss_proto::NeutralEquipmentView> {
        let slot = self.inventory.get(entity)?.neutral?;
        let artifact = slot.artifact_id();
        let def = artifact.and_then(dotaoss_core::item_def);
        let cd_left = if artifact.is_none() || self.foraged_item_ready(entity) {
            0
        } else {
            slot.artifact.cooldown
        };
        let cooldown = (cd_left > 0).then(|| CooldownView {
            left: Ticks::new(cd_left),
            total: Ticks::new(def.map_or(cd_left, |d| d.cooldown.max(cd_left))),
        });
        let enchantment = slot.enchantment_view();
        let on = artifact.map(|_| slot.artifact.active);
        Some(dotaoss_proto::NeutralEquipmentView {
            artifact,
            enchantment,
            own: Some(OwnNeutralView {
                cooldown,
                mana_cost: artifact.map_or(0, |id| self.item_mana_cost(entity, id)),
                range: artifact.map(|id| {
                    if own_side {
                        self.told_item_reach(entity, id)
                    } else {
                        def.map_or(0, |d| d.cast_range)
                    }
                }),
                on,
                crafted_tier: (slot.tier > 0).then_some(slot.tier),
            }),
        })
    }

    /// Effective targeting aim of `item` when held by `holder`.
    ///
    /// Shared by item projection ([`World::project_equipment`]), order admission, and execution
    /// ([`World::usable`]) so projected `ItemView::aim` and simulation targeting rules stay
    /// identical.
    #[must_use]
    pub fn item_aim(&self, holder: Entity, item: ItemId) -> Option<Aim> {
        if item == ItemId::CHAINMAIL && self.can_consume_chainmail(holder) {
            return Some(Aim::Unit);
        }
        if item == dotaoss_core::SCEPTER_ITEM && self.can_synth_scepter(holder) {
            return Some(Aim::Unit);
        }
        dotaoss_core::item_def(item).and_then(|def| def.aim)
    }

    pub fn project_equipment(
        &self,
        entity: Entity,
        own_side: bool,
        view: &mut UnitView,
        slots: &mut Vec<usize>,
        observe_castability: bool,
    ) -> WorkshopCastability {
        view.level = self.level.get(entity).map_or(0, |held| held.0);
        let clocks = self.item_clocks_of(entity);
        let mana_rate = if own_side {
            self.mana_cost_rate_of(Some(entity))
        } else {
            rules::NOMINAL_BP
        };
        let upgrades = if own_side && self.upgrade_holder(entity).is_some() {
            self.effective_upgrades_of(entity)
        } else {
            dotaoss_proto::HeroUpgrades::default()
        };
        let observe_castability = observe_castability && view.hp > 0;
        // Most units hold no ability, and nothing is to be worked out for them.
        let mode = if own_side && self.abilities.get(entity).is_some() {
            AbilityProjectionMode::Own(self.ability_holder(entity, view.level, upgrades))
        } else {
            AbilityProjectionMode::Enemy
        };
        let abilities = self.ability_views(
            entity,
            mode,
            &mut view.abilities,
            slots,
            observe_castability,
        );
        let (visible, hidden) = view.split_abilities_mut();
        self.hidden_ability_views(entity, mode, visible, hidden);
        view.set_ability_layout_epoch(
            self.abilities
                .get(entity)
                .map_or(0, crate::game::AbilityBook::layout_epoch),
        );
        view.neutral = self.project_neutral(entity, own_side);
        view.items.clear();
        if let Some(bag) = self.inventory.get(entity) {
            refill_items(&mut view.items, bag, mana_rate, clocks, self.tick);
            for (slot_idx, item) in view.items.iter_mut().enumerate() {
                if let Some(item) = item
                    && item.on.is_some()
                {
                    item.on = Some(self.item_slot_active(entity, slot_idx));
                }
            }
            if own_side {
                self.price_sales(bag, &mut view.items);
                for item in view.items.iter_mut().flatten() {
                    item.aim = self.item_aim(entity, item.id);
                    item.set_range(Some(self.told_item_reach(entity, item.id)));
                }
            }
            view.town_portal = bag.town_portal.flatten().map(|stack| {
                if own_side {
                    let mut view = self.priced_item_view(&stack, mana_rate, clocks);
                    view.set_range(Some(self.told_item_reach(entity, view.id)));
                    view
                } else {
                    item_view(&stack, mana_rate, clocks, self.tick)
                }
            });
        }
        WorkshopCastability {
            abilities,
            items: if observe_castability {
                self.workshop_castable_items(entity, view)
            } else {
                0
            },
        }
    }

    fn workshop_castable_items(&self, entity: Entity, view: &UnitView) -> u32 {
        if !self.inventory.contains(entity) {
            return 0;
        }
        let mana = self.mana.get(entity).map_or(0, |mana| mana.mana.to_int());
        let castable = |item: &ItemView| {
            item.cooldown_left() == Ticks::ZERO && mana >= self.item_mana_cost(entity, item.id)
        };
        let mut ready = 0;
        for (at, item) in view.items.iter().enumerate() {
            if item.as_ref().is_some_and(castable) {
                ready |= 1u32 << at;
            }
        }
        if view.town_portal.as_ref().is_some_and(castable) {
            ready |= 1 << dotaoss_proto::ItemSlot::TOWN_PORTAL.index();
        }
        if view.neutral.is_some_and(|neutral| {
            neutral.cooldown_left() == Ticks::ZERO && mana >= neutral.mana_cost().unwrap_or(0)
        }) {
            ready |= 1 << dotaoss_proto::ItemSlot::NEUTRAL.index();
        }
        ready
    }

    /// Tells each view `refill_items` made of `bag` what a sale of its stack would pay.
    pub fn price_sales(&self, bag: &Inventory, views: &mut [Option<dotaoss_proto::ItemView>]) {
        for (view, stack) in views.iter_mut().zip(&bag.slots) {
            if let (Some(view), Some(stack)) = (view, stack) {
                view.set_sell_price(self.sell_price(stack));
            }
        }
    }

    pub fn priced_item_view(
        &self,
        stack: &ItemStack,
        mana_rate: i32,
        clocks: &[(dotaoss_proto::ItemId, u32)],
    ) -> dotaoss_proto::ItemView {
        let mut view = item_view(stack, mana_rate, clocks, self.tick);
        view.set_sell_price(self.sell_price(stack));
        view
    }
}
