//! How far a unit's effects reach: the radii its AoE bonuses widen, the moment each of them takes
//! the bonus ([`AoeRead`]), and the hull of whoever is reached.

use dotaoss_core::{AoeBonus, AoeRead, ItemDef, Strike, item_def, rules};
use dotaoss_proto::{AbilityId, Fixed, ItemId, SlotId, Vec2};

use crate::game::{Entity, Inventory, ItemStack, KeptAoe, World};

/// The stacks a holder's passives work from: the inventory proper and the neutral artifact, none
/// muted.
fn working_stacks(
    bag: &Inventory,
    holder: Option<SlotId>,
) -> impl Iterator<Item = &ItemStack> + Clone {
    bag.slots
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .flatten()
        .filter(move |stack| works(stack, holder))
        .chain(bag.neutral.iter().map(|slot| &slot.artifact))
}

fn works(stack: &ItemStack, holder: Option<SlotId>) -> bool {
    stack.mute == 0 && !super::gear::item_muted_for_foreign_owner(holder, stack)
}

/// Whether a stack keeps the bonus it came on with: one with a radius read then (an aura's, a
/// charge's, a cleave's), and one that widens the others', so that what comes on after it is told
/// from what was there before.
fn keeps_aoe(def: &ItemDef) -> bool {
    let cleaves = || {
        let mut strikes = def.carried.strikes.iter();
        strikes.any(|strike| matches!(strike, Strike::Cleave { .. }))
    };
    !def.auras.is_empty() || def.charge_radius().is_some() || def.carried.aoe_bonus > 0 || cleaves()
}

fn stack_keeps_aoe(stack: &ItemStack) -> bool {
    item_def(stack.id).is_some_and(keeps_aoe)
}

/// Whether an ability's kept bonus still stands at `level`.
fn kept_holds(kept: &KeptAoe, ability: AbilityId, level: u8) -> bool {
    kept.ability == ability
        && (kept.level == level || dotaoss_core::ability_read(ability) == AoeRead::OnAttach)
}

/// The bonus a value read this way goes by if its carrier `kept` one: none for one read as it is
/// used.
fn kept_for(read: AoeRead, kept: impl FnOnce() -> Option<AoeBonus>) -> Option<AoeBonus> {
    match read {
        AoeRead::AtCast | AoeRead::Live => None,
        AoeRead::OnAttach | AoeRead::OnUpgrade => kept(),
    }
}

fn ability_keeps_aoe(ability: AbilityId) -> bool {
    matches!(
        dotaoss_core::ability_read(ability),
        AoeRead::OnAttach | AoeRead::OnUpgrade
    )
}

impl World {
    /// What an entity's AoE bonuses add to its radii now.
    pub(crate) fn aoe_bonus(&self, entity: Entity) -> AoeBonus {
        self.stats
            .get(entity)
            .map_or(AoeBonus::default(), |stats| AoeBonus {
                units: stats.aoe_bonus,
                fraction: stats.aoe_bonus_fraction,
                pct: stats.aoe_pct,
            })
    }

    /// The world units an AoE bonus adds to an entity's radii that it widens: what it carries.
    pub(crate) fn aoe_bonus_of(&self, entity: Entity) -> i32 {
        self.aoe_bonus(entity).units
    }

    /// One of an item's radii its script marks `affected_by_aoe_increase`
    /// ([`ItemData::aoe`](dotaoss_core::ItemData::aoe)), `units` as the script has it, for what the
    /// item does as it is used: with the bonus `user` has now.
    pub(crate) fn item_reach(&self, user: Entity, units: i32) -> Fixed {
        self.aoe_bonus(user).widen(units)
    }

    /// [`World::item_reach`] in whole world units.
    pub(crate) fn item_reach_units(&self, user: Entity, units: i32) -> i32 {
        self.aoe_bonus(user).widen_units(units)
    }

    /// How far an item reaches by being carried, `units` as its script has them, with the bonus it
    /// came on to `holder` with or the one there is now, as the item reads it.
    pub(crate) fn item_passive_reach(
        &self,
        holder: Entity,
        stack: &ItemStack,
        units: i32,
    ) -> Fixed {
        kept_for(dotaoss_core::item_passive_read(stack.id), || {
            stack.attached_aoe
        })
        .unwrap_or_else(|| self.aoe_bonus(holder))
        .widen(units)
    }

    /// One of an ability's radii or widths its script marks `affected_by_aoe_increase`
    /// ([`dotaoss_core::is_aoe_value`]), `units` as the script has it, with the bonus the ability
    /// took ([`dotaoss_core::ability_read`]). A copy of a spell its caster does not hold takes the
    /// caster's bonus as it is.
    pub(crate) fn ability_reach(&self, caster: Entity, ability: AbilityId, units: i32) -> Fixed {
        self.ability_aoe(caster, ability).widen(units)
    }

    /// [`World::ability_reach`] in whole world units.
    pub(crate) fn ability_reach_units(
        &self,
        caster: Entity,
        ability: AbilityId,
        units: i32,
    ) -> i32 {
        self.ability_aoe(caster, ability).widen_units(units)
    }

    fn ability_aoe(&self, caster: Entity, ability: AbilityId) -> AoeBonus {
        kept_for(dotaoss_core::ability_read(ability), || {
            let book = self.abilities.get(caster)?;
            let kept = book.aoe_kept.iter().find(|kept| kept.ability == ability)?;
            Some(kept.bonus)
        })
        .unwrap_or_else(|| self.aoe_bonus(caster))
    }

    /// Whether `target` stands within `reach` of `from`: any part of its hull does.
    pub(crate) fn reaches_hull(&self, from: Vec2, target: Entity, reach: Fixed) -> bool {
        self.pos(target)
            .is_some_and(|at| at.within(from, reach + self.area_bound(target)))
    }

    /// Has every passive that came on since the last tick take the AoE bonus of its carrier, and
    /// every one that went off forget it. Abilities come first and items in the order of their
    /// slots, each with what was there before it.
    pub(super) fn tick_aoe_reads(&mut self) {
        for seat in &mut self.seats {
            for stack in seat.stash.slots.iter_mut().flatten() {
                stack.attached_aoe = None;
            }
        }
        let entities = self.take_entity_snapshot();
        for carrier in entities.iter().copied() {
            if self.aoe_reads_due(carrier) {
                self.read_aoe(carrier);
            } else if self
                .loot
                .get(carrier)
                .is_some_and(|loot| loot.0.attached_aoe.is_some())
                && let Some(loot) = self.loot.get_mut(carrier)
            {
                loot.0.attached_aoe = None;
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn aoe_reads_due(&self, carrier: Entity) -> bool {
        let Some(bag) = self.inventory.get(carrier) else {
            return false;
        };
        let holder = self.owner.get(carrier).copied();
        let due = |stack: &ItemStack, works: bool| {
            stack.attached_aoe.is_some() != (works && stack_keeps_aoe(stack))
        };
        let slots = bag.slots.iter().enumerate();
        slots
            .filter_map(|(slot, held)| Some((slot, held.as_ref()?)))
            .any(|(slot, stack)| due(stack, slot < rules::INVENTORY_SLOTS && works(stack, holder)))
            || bag.neutral.iter().any(|slot| due(&slot.artifact, true))
            || self.abilities.get(carrier).is_some_and(|book| {
                book.slots.iter().any(|slot| {
                    slot.level > 0
                        && ability_keeps_aoe(slot.id)
                        && !book
                            .aoe_kept
                            .iter()
                            .any(|kept| kept_holds(kept, slot.id, slot.level))
                })
            })
    }

    #[cold]
    fn read_aoe(&mut self, carrier: Entity) {
        self.ensure_stats(carrier);
        let holder = self.owner.get(carrier).copied();
        let now = self.aoe_bonus(carrier);
        let Some(bag) = self.inventory.get_mut_untracked(carrier) else {
            return;
        };
        let carried = dotaoss_core::item_aoe_units(working_stacks(bag, holder).map(|it| it.id));
        // The bonus there would be with only these of the items carried.
        let with = |items: &[ItemId]| AoeBonus {
            units: now.units - carried + dotaoss_core::item_aoe_units(items.iter().copied()),
            ..now
        };
        let mut there: Vec<ItemId> = working_stacks(bag, holder)
            .filter(|stack| stack.attached_aoe.is_some())
            .map(|stack| stack.id)
            .collect();
        let for_abilities = with(&there);
        let mut attach = |stack: &mut ItemStack, works: bool| {
            if !works || !stack_keeps_aoe(stack) {
                stack.attached_aoe = None;
            } else if stack.attached_aoe.is_none() {
                there.push(stack.id);
                stack.attached_aoe = Some(with(&there));
            }
        };
        for (slot, held) in bag.slots.iter_mut().enumerate() {
            if let Some(stack) = held {
                attach(stack, slot < rules::INVENTORY_SLOTS && works(stack, holder));
            }
        }
        if let Some(slot) = &mut bag.neutral {
            attach(&mut slot.artifact, true);
        }
        if let Some(book) = self.abilities.get_mut_untracked(carrier) {
            book.keep_aoe(for_abilities, ability_keeps_aoe, kept_holds);
        }
    }
}
