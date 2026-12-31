//! Items carried and abilities held: what they add, and what they cost.

use dotaoss_core::item_stats::PhaseBootsForm;
use dotaoss_core::{
    AllyUse, Berth, Carried, CarriedItem, Catalogue, DisassembleRule, ITEMS, ItemDef, Laying,
    MAX_COMPONENTS, Mend, ModFlags, ModifierKind, Pool, PurchaseCarrier, PurchaseContext, Spends,
    clamp_to_map, hero_def, item_def, move_towards, place_shop_purchase, purchase_pool, rules,
    shop_access,
};
use dotaoss_proto::{
    AbilityId, Aim, Attribute, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, RejectReason,
    SlotId, Target, Vec2,
};

use crate::game::admission::{ItemRef, Purchase, Sale};
use crate::game::{
    AbilityBook, AbilityState, BAG_SLOTS, Drift, Entity, Event, EventVisibility, Inventory,
    ItemStack, Modifier, Tree, World, in_backpack, in_stash, in_town_portal, wire_id,
};

/// Missing parts, their total price and an atomic placement or refusal.
#[derive(Debug)]
pub struct PurchasePlan {
    pub parts: Vec<ItemId>,
    pub cost: i32,
    pub berths: Result<Vec<Berth>, RejectReason>,
}

/// All that handing a purchase over may change, as it stood before.
struct PurchaseStorage {
    upgrades: dotaoss_proto::HeroUpgrades,
    stash: Inventory,
    carried: [Option<(Entity, Inventory)>; 2],
}

#[derive(Clone, Copy)]
enum SaleShelf {
    Stash(usize),
    Bag(Entity),
}

/// Slot and quantity for each stack a recipe will consume.
struct RecipeParts {
    slots: [(usize, u8); MAX_COMPONENTS],
    len: usize,
}

impl RecipeParts {
    fn iter(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        self.slots[..self.len].iter().copied()
    }

    fn count(&self, slot: usize) -> u8 {
        self.iter()
            .find(|&(at, _)| at == slot)
            .map_or(0, |(_, count)| count)
    }

    fn lowest(&self) -> Option<usize> {
        self.iter().map(|(at, _)| at).min()
    }
}

fn parts_in(
    held: &[(usize, ItemStack)],
    parts: &[ItemId],
    by_charges: bool,
) -> Option<RecipeParts> {
    if parts.len() > MAX_COMPONENTS {
        return None;
    }
    let mut taken = RecipeParts {
        slots: [(0, 0); MAX_COMPONENTS],
        len: 0,
    };
    for &part in parts {
        let (at, _) = held.iter().find(|(at, stack)| {
            let available = if by_charges { stack.charges } else { 1 };
            stack.id == part && available > taken.count(*at)
        })?;
        if let Some((_, count)) = taken.slots[..taken.len]
            .iter_mut()
            .find(|(slot, _)| slot == at)
        {
            *count += 1;
        } else {
            taken.slots[taken.len] = (*at, 1);
            taken.len += 1;
        }
    }
    Some(taken)
}

fn pool_slot<'a>(pool: &'a mut [&mut Inventory], at: usize) -> Option<&'a mut Option<ItemStack>> {
    pool.get_mut(at / POOL_STRIDE)?
        .slots
        .get_mut(at % POOL_STRIDE)
}

/// The first empty slot of `bag` that a pool reaches.
fn first_empty(bag: &Inventory) -> Option<usize> {
    bag.slots.iter().take(POOL_STRIDE).position(Option::is_none)
}

/// Charge recipes join a compatible stack, then prefer a freed slot, then
/// use an empty slot in the first ingredient's bag.
fn build_by_charges(
    owner: SlotId,
    pool: &mut [&mut Inventory],
    held: &[(usize, ItemStack)],
    def: &ItemDef,
) -> bool {
    for &parts in def.charge_recipes {
        let Some(taken) = parts_in(held, parts, true) else {
            continue;
        };
        let Some(lowest) = taken.lowest() else {
            continue;
        };
        let joins = held.iter().find(|(at, stack)| {
            stack.id == def.id && stack.charges < def.stack_limit && taken.count(*at) == 0
        });
        let freed = held.iter().find(|(at, stack)| {
            let count = taken.count(*at);
            count != 0 && stack.charges == count
        });
        let bag = lowest / POOL_STRIDE;
        let landing = joins
            .or(freed)
            .map(|(at, _)| *at)
            .or_else(|| Some(bag * POOL_STRIDE + first_empty(pool.get(bag)?)?));
        let Some(landing) = landing else { continue };
        let parts = || {
            held.iter()
                .filter(|(at, _)| taken.count(*at) != 0)
                .map(|(_, stack)| stack)
        };
        let built = ItemStack {
            charges: 1,
            ..recipe_stack(def, owner, 0, None, parts)
        };
        for (at, count) in taken.iter() {
            if let Some(cell) = pool_slot(pool, at)
                && let Some(stack) = cell
            {
                stack.charges = stack.charges.saturating_sub(count);
                if stack.charges == 0 {
                    *cell = None;
                }
            }
        }
        match pool_slot(pool, landing) {
            Some(Some(stack)) => {
                stack.charges = stack.charges.saturating_add(1);
                stack.settle(&built);
            }
            Some(cell) => *cell = Some(built),
            None => {}
        }
        return true;
    }
    false
}

/// The slots of one container that an assembly pool reaches: more than any holds.
const POOL_STRIDE: usize = 16;
/// Sentinel slot index for an overflow newly-bought item assembling directly into a full pool: the first past the two
/// containers of one, a carrier's bag and a stash.
const INCOMING_SLOT: usize = 2 * POOL_STRIDE;
/// The containers of an assembly pool.
const POOL_BAGS: usize = INCOMING_SLOT / POOL_STRIDE;
const _: () = assert!(BAG_SLOTS <= POOL_STRIDE && rules::STASH_SLOTS <= POOL_STRIDE);

/// Builds whatever a pool of containers holds the parts of, again for as long
/// as a build hands the next its last part: the first item of the match's
/// catalogue whose parts they all hold, of the first of its recipes they
/// cover, set to that recipe's attribute. An item past the catalogue is never
/// built: the match neither sells, holds nor tells of it.
///
/// A part somebody else bought, a part marked for sale and a part locked against
/// combining take no part. The
/// build lands in the lowest slot of the first container any of its parts
/// came out of, so it stays in the inventory when a part was there.
fn assemble_pool(
    catalogue: Catalogue,
    owner: SlotId,
    tick: u32,
    fell: Option<u32>,
    pool: &mut [&mut Inventory],
    mut receiver: Option<&mut dotaoss_proto::HeroUpgrades>,
    held: &mut Vec<(usize, ItemStack)>,
) -> bool {
    // Each build leaves fewer stacks than it took, so the run ends.
    let mut changed = false;
    for _ in 0..pool.iter().map(|bag| bag.slots.len()).sum::<usize>() {
        if !assemble_once(
            catalogue,
            owner,
            tick,
            fell,
            pool,
            receiver.as_deref_mut(),
            held,
            None,
        ) {
            break;
        }
        changed = true;
    }
    changed
}

/// One build of [`assemble_pool`]. When `extra` is `Some`, it must participate in the recipe
/// (full-container purchase auto-combine `SHOP-03`).
#[allow(clippy::too_many_arguments)]
fn assemble_once(
    catalogue: Catalogue,
    owner: SlotId,
    tick: u32,
    fell: Option<u32>,
    pool: &mut [&mut Inventory],
    mut receiver: Option<&mut dotaoss_proto::HeroUpgrades>,
    held: &mut Vec<(usize, ItemStack)>,
    extra: Option<ItemStack>,
) -> bool {
    held.clear();
    if let Some(incoming) = extra {
        held.push((INCOMING_SLOT, incoming));
    }
    held.extend(
        pool.iter()
            .take(POOL_BAGS)
            .enumerate()
            .flat_map(|(at, bag)| {
                bag.slots
                    .iter()
                    .take(POOL_STRIDE)
                    .enumerate()
                    .filter_map(move |(slot, held)| {
                        held.map(|stack| (at * POOL_STRIDE + slot, stack))
                    })
            })
            .filter(|(_, stack)| stack.owner == owner && !stack.for_sale && !stack.locked),
    );
    if !held
        .iter()
        .any(|(_, stack)| dotaoss_core::is_part_of_a_recipe(stack.id))
    {
        return false;
    }
    for def in &ITEMS[..usize::from(catalogue.items()).min(ITEMS.len())] {
        let Some((spent, mode)) =
            def.recipes()
                .filter(|recipe| !recipe.by_charges)
                .find_map(|recipe| {
                    if extra.is_some_and(|inc| !recipe.parts.contains(&inc.id)) {
                        return None;
                    }
                    parts_in(held, recipe.parts, false)
                        .filter(|spent| extra.is_none() || spent.count(INCOMING_SLOT) > 0)
                        .map(|spent| (spent, recipe.mode))
                })
        else {
            if extra.is_none() && build_by_charges(owner, pool, held, def) {
                return true;
            }
            continue;
        };
        if let Some(grant) = def
            .permanent
            .filter(|grant| grant.on == dotaoss_core::UpgradeOn::Assemble)
        {
            if !receiver
                .as_deref_mut()
                .is_some_and(|receiver| grant.upgrade.grant(receiver))
            {
                continue;
            }
            for (at, _) in spent.iter() {
                if at != INCOMING_SLOT
                    && let Some(cell) = pool_slot(pool, at)
                {
                    *cell = None;
                }
            }
            return true;
        }
        if let Some(landing) = resolve_recipe_landing(pool, &spent, def) {
            let parts = || {
                held.iter()
                    .filter(|(at, _)| spent.count(*at) != 0)
                    .map(|(_, stack)| stack)
            };
            let mut built = recipe_stack(def, owner, tick, fell, parts);
            built.mode = mode;
            land_recipe(pool, &spent, landing, built);
            return true;
        }
    }
    false
}

fn slot_vacated_by_recipe(pool: &[&mut Inventory], at: usize) -> bool {
    let slot = pool
        .get(at / POOL_STRIDE)
        .and_then(|bag| bag.slots.get(at % POOL_STRIDE));
    slot.is_some_and(|held| {
        !held.is_some_and(|stack| {
            item_def(stack.id).is_some_and(|part| part.stack_limit > 0) && stack.charges > 1
        })
    })
}

fn is_hero_backpack_slot(pool: &[&mut Inventory], at: usize) -> bool {
    pool.first()
        .is_some_and(|bag| bag.slots.len() > rules::INVENTORY_SLOTS)
        && (rules::INVENTORY_SLOTS..POOL_STRIDE).contains(&at)
}

fn resolve_recipe_landing(
    pool: &[&mut Inventory],
    spent: &RecipeParts,
    def: &ItemDef,
) -> Option<usize> {
    let vacated = spent
        .iter()
        .map(|(at, _)| at)
        .filter(|&at| slot_vacated_by_recipe(pool, at))
        .filter(|&at| def.limits.backpack || !is_hero_backpack_slot(pool, at))
        .min();
    if let Some(slot) = vacated {
        return Some(slot);
    }
    if !def.limits.backpack {
        // Non-backpackable items (e.g. Divine Rapier) need a main-inventory slot to assemble.
        return pool
            .first()?
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .position(Option::is_none);
    }
    pool.iter()
        .take(POOL_BAGS)
        .enumerate()
        .find_map(|(at, bag)| first_empty(bag).map(|slot| at * POOL_STRIDE + slot))
}

fn recipe_stack<'a, Parts: Iterator<Item = &'a ItemStack>>(
    def: &ItemDef,
    owner: SlotId,
    tick: u32,
    fell: Option<u32>,
    parts: impl Fn() -> Parts,
) -> ItemStack {
    let mut backpack = crate::game::BackpackHistory::default();
    parts().for_each(|part| backpack.inherit(part.backpack));
    let bought_tick = parts().map(|part| part.bought_tick).min().unwrap_or(tick);
    let passive_wait = parts().map(|part| part.passive_wait).max().unwrap_or(0);
    // A build waits out the cooldown of a part it shares one with (Blink Dagger and its upgrades)
    // and starts ready whatever wait any other part had (Shadow Amulet). An item that starts on a
    // cooldown of its own when first assembled (Aeon Disk) waits that one; a later move or
    // transfer starts none.
    let waits_as = dotaoss_core::item_wait_key(def.id);
    let cooldown = parts()
        .filter(|part| dotaoss_core::item_wait_key(part.id) == waits_as)
        .map(|part| part.cooldown)
        .max()
        .unwrap_or(0)
        .max(def.value_ticks("initial_cooldown"));
    let cast_charges = parts()
        .filter(|stack| item_def(stack.id).is_some_and(|part| part.cast_charges > 0))
        .map(|stack| stack.charges)
        .fold(0u8, u8::saturating_add)
        .max(def.charges)
        .min(def.cast_charges);
    let death_charges = parts()
        .filter(|stack| item_def(stack.id).is_some_and(|part| part.death_charge.is_some()))
        .map(|stack| stack.charges)
        .fold(0u8, u8::saturating_add);
    let charges = if def.cast_charges > 0 {
        cast_charges
    } else if def.death_charge.is_some() {
        death_charges
    } else {
        def.charges
    };
    ItemStack {
        passive_wait,
        cooldown: if def.attack_break.is_some() {
            cooldown.max(passive_wait)
        } else {
            cooldown
        },
        mute: parts().map(|part| part.mute).max().unwrap_or(0),
        touched: parts().any(|part| part.touched),
        disassemble_until: match def.disassemble {
            DisassembleRule::Window if fell.is_none_or(|fell| bought_tick >= fell) => {
                tick + rules::DISASSEMBLY_WINDOW_TICKS
            }
            DisassembleRule::Window | DisassembleRule::Always | DisassembleRule::Never => 0,
        },
        life: 0,
        backpack,
        ..ItemStack::granted(def.id, owner, bought_tick, charges)
    }
}

fn land_recipe(pool: &mut [&mut Inventory], spent: &RecipeParts, landing: usize, built: ItemStack) {
    for (at, _) in spent.iter() {
        if at == INCOMING_SLOT {
            continue;
        }
        let Some(slot) = pool_slot(pool, at) else {
            continue;
        };
        if let Some(stack) = slot
            && item_def(stack.id).is_some_and(|part| part.stack_limit > 0)
            && stack.charges > 1
        {
            stack.charges -= 1;
            stack.free_charges = stack.free_charges.min(stack.charges);
        } else {
            *slot = None;
        }
    }
    if let Some(slot) = pool_slot(pool, landing) {
        *slot = Some(built);
    }
}

/// The slots a hero of this kind carries, all unlearned.
pub fn hero_kit(hero: HeroId) -> AbilityBook {
    let carried = hero_def(hero).map_or(&[] as &[AbilityId], |def| def.abilities);
    let tree = hero_def(hero).and_then(|def| def.talents);
    let talent_keys = if tree.is_none() {
        dotaoss_core::hero_talent_keys(hero)
    } else {
        None
    };
    let mut book = AbilityBook {
        tree,
        talent_keys,
        talents: dotaoss_proto::Talents::default(),
        attribute_bonus: 0,
        free_levels: 0,
        edda_skill: None,
        layout: Default::default(),
        aoe_kept: Vec::new(),
        slots: carried
            .iter()
            .chain(carried.iter().flat_map(|&parent| {
                dotaoss_core::draft_bundle(parent).iter().filter(|&&child| {
                    child == AbilityId::TRANSFIGURATION && !carried.contains(&child)
                })
            }))
            .map(|id| AbilityState {
                id: *id,
                level: 0,
                cooldown: 0,
                auto_cast: false,
            })
            .collect(),
    };
    book.grant(1);
    book
}

/// What a whole inventory adds.
#[allow(clippy::too_many_arguments)]
pub fn carried_bonus_with_inventory_potency(
    inventory: &Inventory,
    melee: bool,
    ranged: bool,
    illusion: bool,
    holder: Option<SlotId>,
    regalia_broken: bool,
    curio_bonus_pct: i32,
    mut observe_stack: impl FnMut(&ItemStack),
) -> Carried {
    use super::item_runtime::neutral::{DIVINE_REGALIA, ENCHANTERS_BAUBLE, STONEFEATHER_SATCHEL};
    let regalia_broken_slot = regalia_broken
        && inventory
            .neutral
            .is_some_and(|slot| slot.artifact.id == DIVINE_REGALIA);
    let equipped_artifact = inventory.neutral.filter(|_| !regalia_broken_slot);
    let equipped_enchantment = inventory.neutral.filter(|slot| slot.enchantment.active);
    let potency = equipped_artifact.filter(|_| !illusion).map_or(100, |_| {
        super::item_runtime::neutral::artifact_potency(curio_bonus_pct, 0)
    });
    let bauble = equipped_artifact
        .as_ref()
        .filter(|n| n.artifact.id == ENCHANTERS_BAUBLE)
        .map(|n| n.artifact.level);
    let stonefeather = equipped_artifact
        .as_ref()
        .filter(|n| n.artifact.id == STONEFEATHER_SATCHEL)
        .map(|n| n.artifact.active);
    let neutral = equipped_artifact
        .iter()
        .map(|slot| &slot.artifact)
        .chain(equipped_enchantment.iter().map(|slot| &slot.enchantment));
    let mut soul_stealer_damage = 0i32;
    let mut total = dotaoss_core::carried_bonus_with_forms(
        inventory
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|stack| stack.mute == 0)
            .filter(|stack| !item_muted_for_foreign_owner(holder, stack))
            .inspect(|stack| {
                observe_stack(stack);
                if let Some(def) = item_def(stack.id)
                    && def.carried.kill_stack_cap > 0
                {
                    soul_stealer_damage += i32::from(stack.charges).min(def.carried.kill_stack_cap);
                }
            })
            .chain(neutral)
            .map(|stack| CarriedItem {
                id: stack.id,
                level: stack.level,
                charges: stack.charges,
                passive: stack.passive_wait == 0 && !illusion,
                mode: stack.mode,
            }),
        melee,
        ranged,
        |def, carried| {
            if equipped_artifact.is_some_and(|slot| slot.artifact.id == def.id) {
                curio_carried(def, carried, potency)
            } else if let Some(art_lvl) = bauble
                && equipped_enchantment.is_some_and(|slot| slot.enchantment.id == def.id)
            {
                super::item_runtime::neutral::scale_enchantment_carried(carried, art_lvl, potency)
            } else {
                carried
            }
        },
    );
    total.damage += soul_stealer_damage;
    if let Some(active) = stonefeather {
        let sf = dotaoss_core::stonefeather_bonus(active, potency);
        total.flat_move_speed += sf.flat_move_speed;
        total.armor += sf.armor;
        total.all_knockback_resist_bp =
            dotaoss_core::resist_both(total.all_knockback_resist_bp, sf.all_knockback_resist_bp);
    }
    total
}

/// Places an innate item (Edda / Gris-Gris) into the dedicated neutral slot (`tier: 0`) if
/// vacant, otherwise into the first free main inventory slot.
pub fn place_innate_neutral(bag: &mut Inventory, stack: ItemStack) -> bool {
    if bag.neutral.is_none() {
        bag.neutral = Some(crate::game::NeutralSlot {
            artifact: stack,
            enchantment: stack,
            tier: 0,
        });
        true
    } else if let Some(slot) = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|s| s.is_none())
    {
        *slot = Some(stack);
        true
    } else {
        false
    }
}

pub fn stack_muted_for(
    holder: Option<SlotId>,
    holder_team: Option<dotaoss_proto::Team>,
    seats: &[crate::game::Seat],
    stack: &ItemStack,
) -> bool {
    dotaoss_core::item_muted_by_owner(stack.id, stack.owner, holder, holder_team, |owner| {
        seats
            .iter()
            .find(|seat| seat.slot == owner)
            .map(|seat| seat.team)
    })
}

pub fn item_muted_for_foreign_owner(holder: Option<SlotId>, stack: &ItemStack) -> bool {
    stack_muted_for(holder, None, &[], stack)
}

/// The waits `entity` owes on kinds of items, as [`World::item_clocks_of`] has them.
pub fn item_clocks<'a>(
    seats: &'a [crate::game::Seat],
    bodies: &'a crate::engine::SparseTable<crate::game::ItemClocks>,
    entity: Entity,
) -> &'a [(ItemId, u32)] {
    match seats.iter().find(|seat| seat.unit == Some(entity)) {
        Some(seat) => &seat.item_clocks,
        None => bodies.get(entity).map_or(&[], |clocks| &clocks.0),
    }
}

fn curio_carried(def: &ItemDef, mut carried: Carried, potency: i32) -> Carried {
    let scale = |key, value| def.curio_value(key, value, potency);
    carried.outgoing_damage_pct = scale("outgoing_damage", carried.outgoing_damage_pct);
    carried.outgoing_damage_pct = scale("bonus_damage_pct", carried.outgoing_damage_pct);
    carried.aoe_pct = scale("aoe_pct", carried.aoe_pct);
    let cast_range_key = if def.value("bonus_cast_range").is_some() {
        "bonus_cast_range"
    } else {
        "cast_range"
    };
    carried.cast_range_bonus = scale(cast_range_key, carried.cast_range_bonus);
    carried.mana_cost_cut_bp = scale("manacost_reduction", carried.mana_cost_cut_bp);
    carried.spell_lifesteal_pct = scale("spell_lifesteal", carried.spell_lifesteal_pct);
    carried
}

impl World {
    /// Has every stack of a hero's bag remember that the hero holds it and where, however it
    /// arrived. A later order in the same tick already sees it.
    pub fn track_backpack(&mut self, unit: Entity) {
        let hero = self
            .seats
            .iter()
            .find(|seat| seat.unit == Some(unit))
            .map(|seat| seat.slot);
        // Backpack grace is recorded on the stack for swaps and projection.
        let Some(bag) = self.inventory.get_mut_untracked(unit) else {
            return;
        };
        for (slot, stack) in bag.slots.iter_mut().enumerate() {
            let Some(stack) = stack else { continue };
            match hero {
                Some(hero) if in_backpack(slot) => stack.backpack.enter(hero, self.tick),
                Some(hero) => stack.backpack.carry(hero),
                None => stack.backpack.leave(),
            }
        }
    }

    /// Builds whatever each seat now holds the parts of, where the parts can
    /// reach one another.
    ///
    /// Run every tick, so a build follows however the last part arrived: a
    /// purchase, a slot moved, or a courier setting one down. As in Dota, the
    /// parts in the stash build with each other there, and with the hero's
    /// own while it stands in its shop (or lies dead, its bag kept); those on
    /// the courier build with each other on it, and join the hero's when the
    /// courier hands them over. The wards of a hero and of its courier come
    /// together into a Ward Dispenser here.
    pub fn assemble_bags(&mut self) {
        self.mark_changed();
        let mut held = std::mem::take(&mut self.recipe_scratch);
        for seat in 0..self.seats.len() {
            self.assemble_seat_bags(seat, &mut held);
        }
        self.assemble_specialist_bags(&mut held);
        held.clear();
        self.recipe_scratch = held;
        self.sync_mirrored_inventories();
    }

    fn assemble_seat_bags(&mut self, seat: usize, held: &mut Vec<(usize, ItemStack)>) {
        let (unit, courier) = (self.seats[seat].unit, self.seats[seat].courier);
        for carrier in [unit, courier].into_iter().flatten() {
            self.track_backpack(carrier);
            if self
                .inventory
                .get_mut_untracked(carrier)
                .is_some_and(Inventory::combine_wards)
            {
                self.inventory.mark_changed(carrier);
            }
        }
        let (cat, owner, tick, dead) = (
            self.catalogue,
            self.seats[seat].slot,
            self.tick,
            self.seats[seat].dead(),
        );
        let fell = dead.then_some(self.seats[seat].fell);
        if let Some(courier) = courier
            && let Some(bag) = self.inventory.get_mut_untracked(courier)
            && assemble_pool(cat, owner, tick, fell, &mut [bag], None, held)
        {
            self.inventory.mark_changed(courier);
        }
        let stash_in_reach = unit.is_some_and(|u| self.at_shop(u));
        let s = &mut self.seats[seat];
        if let Some(unit) = unit
            && let Some(hero) = self.inventory.get_mut_untracked(unit)
        {
            let changed = if stash_in_reach || dead {
                assemble_pool(
                    cat,
                    owner,
                    tick,
                    fell,
                    &mut [hero, &mut s.stash],
                    Some(&mut s.upgrades),
                    held,
                )
            } else {
                let c = assemble_pool(
                    cat,
                    owner,
                    tick,
                    fell,
                    &mut [hero],
                    Some(&mut s.upgrades),
                    held,
                );
                assemble_pool(cat, owner, tick, fell, &mut [&mut s.stash], None, held);
                c
            };
            if changed {
                self.inventory.mark_changed(unit);
            }
        } else {
            assemble_pool(cat, owner, tick, fell, &mut [&mut s.stash], None, held);
        }
    }

    fn assemble_specialist_bags(&mut self, held: &mut Vec<(usize, ItemStack)>) {
        if self.inventory_role.is_empty() {
            return;
        }
        let bears: Vec<_> = self
            .inventory_role
            .iter()
            .filter_map(|(unit, &role)| {
                (role == crate::game::InventoryRole::BearWealth).then_some(unit)
            })
            .collect();
        for unit in bears {
            let Some(seat) = self.owner_seat_of(unit) else {
                continue;
            };
            self.track_backpack(unit);
            if let Some(bag) = self.inventory.get_mut(unit) {
                bag.combine_wards();
                assemble_pool(
                    self.catalogue,
                    seat,
                    self.tick,
                    None,
                    &mut [bag],
                    None,
                    held,
                );
            }
        }
    }

    /// Whether the seat already holds the upgrade the item grants, so that buying it again is refused.
    pub fn upgrade_purchase_restricted(&self, seat: &crate::game::Seat, item: ItemId) -> bool {
        let waiting_shard = seat
            .unit
            .is_some_and(|hero| self.carries_item_in_active_slot(hero, dotaoss_core::SHARD_ITEM));
        let held = dotaoss_proto::HeroUpgrades {
            shard: seat.upgrades.shard || waiting_shard,
            ..seat.upgrades
        };
        item_def(item)
            .and_then(|def| def.permanent)
            .is_some_and(|grant| grant.upgrade.refuses_another(held))
    }

    /// The consumed upgrades of the seat [`World::upgrade_holder`] names for this body; none for
    /// any other unit.
    pub fn upgrades_of(&self, hero: Entity) -> dotaoss_proto::HeroUpgrades {
        self.upgrade_holder(hero)
            .and_then(|slot| self.seat(slot))
            .map_or_else(dotaoss_proto::HeroUpgrades::default, |seat| seat.upgrades)
    }

    /// Whether the hero has a Scepter effect: the consumed blessing, or the item in an active slot,
    /// once the hero has chosen the numbered option its Scepter offers, if any.
    pub fn has_scepter(&self, hero: Entity) -> bool {
        if let Some(borrowed) = self.borrowed_scepter(hero) {
            return borrowed;
        }
        self.holds_scepter(hero)
            && !self.awaits_upgrade_choice(hero, dotaoss_proto::UpgradeKind::Scepter)
    }

    /// Whether the hero holds a Scepter, the consumed blessing or the item in an active slot,
    /// whether or not it has chosen the option it offers yet.
    pub fn holds_scepter(&self, hero: Entity) -> bool {
        self.upgrades_of(hero).scepter_blessing
            || self.carries_item_in_active_slot(hero, dotaoss_core::SCEPTER_ITEM)
    }

    /// Whether `hero` carries `item` in an active slot, not muted.
    fn carries_item_in_active_slot(&self, hero: Entity, item: ItemId) -> bool {
        let holder = self.owner.get(hero).copied();
        self.inventory.get(hero).is_some_and(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .any(|stack| {
                    stack.id == item
                        && stack.mute == 0
                        && !item_muted_for_foreign_owner(holder, stack)
                })
        })
    }

    /// Effective upgrades of `hero`, including an active Aghanim's Scepter in inventory.
    pub fn effective_upgrades_of(&self, hero: Entity) -> dotaoss_proto::HeroUpgrades {
        let (scepter, shard) = self.upgrade_options(hero);
        dotaoss_proto::HeroUpgrades {
            shard: self.has_shard(hero),
            scepter_blessing: self.has_scepter(hero),
            moon_shard: self.upgrades_of(hero).moon_shard,
            scepter_option: scepter.map_or(0, core::num::NonZeroU8::get),
            shard_option: shard.map_or(0, core::num::NonZeroU8::get),
        }
    }

    /// Whether the hero has consumed an Aghanim's Shard, and chosen the numbered option it
    /// offers, if any.
    pub fn has_shard(&self, hero: Entity) -> bool {
        if let Some(borrowed) = self.borrowed_shard(hero) {
            return borrowed;
        }
        self.holds_shard(hero)
            && !self.awaits_upgrade_choice(hero, dotaoss_proto::UpgradeKind::Shard)
    }

    /// Whether the hero has consumed an Aghanim's Shard, or holds one that waits in an active slot
    /// for the option it offers (a hero whose Shard offers none consumes it at purchase), whether
    /// or not it has chosen that option yet.
    pub fn holds_shard(&self, hero: Entity) -> bool {
        self.upgrades_of(hero).shard
            || self.carries_item_in_active_slot(hero, dotaoss_core::SHARD_ITEM)
    }

    /// Consumes the Shard `hero` holds in an active slot, if one waits there, for the upgrade it
    /// grants: the choice of its option ends the wait.
    pub fn consume_waiting_shard(&mut self, hero: Entity) {
        let Some(bag) = self.inventory.get_mut(hero) else {
            return;
        };
        let Some(held) = bag
            .slots
            .iter_mut()
            .take(rules::INVENTORY_SLOTS)
            .find(|held| {
                held.as_ref()
                    .is_some_and(|stack| stack.id == dotaoss_core::SHARD_ITEM)
            })
        else {
            return;
        };
        *held = None;
        // A hero that already consumed another Shard takes this one in without a second grant.
        let _already_consumed = !self.grant_upgrade_on(hero, dotaoss_core::HeroUpgrade::Shard);
        self.sync_mirrored_inventories();
        self.ensure_stats(hero);
    }

    /// Learned grant ranks survive removal of Scepter; their effects still require the upgrade.
    pub fn ability_upgrade_enabled(&self, hero: Entity, ability: dotaoss_proto::AbilityId) -> bool {
        let Some(def) = dotaoss_core::ability_def(ability) else {
            return true;
        };
        let hero = if ability == dotaoss_proto::AbilityId::PRIMAL_SPLIT_CANCEL {
            self.main_hero_of(hero).unwrap_or(hero)
        } else {
            hero
        };
        let (scepter, shard) = (def.granted_by_scepter, def.granted_by_shard);
        (!scepter && !shard)
            || (scepter && self.has_scepter(hero))
            || (shard && self.has_shard(hero))
    }

    pub fn scepter_ability_levels(&self, hero: Entity, ability: dotaoss_proto::AbilityId) -> u8 {
        let bonus = match ability {
            dotaoss_proto::AbilityId::ELDER_DRAGON_FORM => {
                &dotaoss_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V
                    .scepter_bonus_levels
            }
            dotaoss_proto::AbilityId::PRIMAL_SPLIT => {
                &dotaoss_core::heroes::brewmaster::data::BREWMASTER_PRIMAL_SPLIT_V
                    .scepter_bonus_levels
            }
            _ => return self.orb_scepter_levels(hero, ability),
        };
        if !self.has_scepter(hero) {
            return 0;
        }
        u8::try_from(self.lv_int(hero, bonus, 0).max(0)).unwrap_or(0)
    }

    /// Grants the upgrade to the hero's seat; false when the hero has no seat or the seat already holds it.
    pub fn grant_upgrade_on(&mut self, hero: Entity, upgrade: dotaoss_core::HeroUpgrade) -> bool {
        self.seats
            .iter_mut()
            .find(|seat| seat.unit == Some(hero))
            .is_some_and(|seat| upgrade.grant(&mut seat.upgrades))
    }

    /// Buys an item for a seat that can afford it.
    ///
    /// Mergeable charges fill a compatible stack before taking an empty slot.
    /// A base-shop purchase goes to the hero's bag at either base shop, and
    /// to the stash when that bag is full. A normally respawning hero also
    /// receives base purchases in its inventory; a living hero elsewhere buys
    /// into the stash. Secret-shop parts
    /// instead need a living hero or courier in that shop's trigger zone.
    /// [`dotaoss_core::place_shop_purchase`] is the same rule a client asks.
    pub fn buy(&mut self, slot: SlotId, item: ItemId, events: &mut Vec<Event>) -> bool {
        self.mark_changed();
        let purchase = self.seat(slot).map(|seat| self.check_buy(seat, item));
        let Some(Ok(purchase)) = purchase else {
            return false;
        };
        let bought = self.make_purchase(purchase, events);
        self.heed(bought).unwrap_or(false)
    }

    /// Makes a purchase as it was planned, or none of it. One without a part to buy is nothing, and is not told of.
    pub fn make_purchase(
        &mut self,
        purchase: Purchase,
        events: &mut Vec<Event>,
    ) -> Result<bool, Drift> {
        if purchase.plan().parts.is_empty() {
            return Ok(false);
        }
        self.carry_out_purchase(purchase.seat(), purchase.plan())?;
        let seat = &self.seats[purchase.seat()];
        events.push(Event::Fact {
            kind: EventKind::ItemBought {
                slot: seat.slot,
                item: purchase.item(),
            },
            visible_to: EventVisibility::OneTeam(seat.team),
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
        Ok(true)
    }

    /// Hands over the parts of a planned purchase and takes the pay for them. When any of it
    /// drifts, none of it is done: what was handed over by then is taken back.
    pub fn carry_out_purchase(&mut self, index: usize, plan: &PurchasePlan) -> Result<(), Drift> {
        let before = self
            .purchase_storage(index)
            .ok_or(Drift::new("a purchase is for no seat of the match"))?;
        let bought = self
            .hand_over_purchase(index, plan)
            .and_then(|()| self.pay_for_purchase(index, plan.cost, &plan.parts));
        if bought.is_err() {
            self.restore_purchase_storage(index, before);
        }
        bought
    }

    fn hand_over_purchase(&mut self, index: usize, plan: &PurchasePlan) -> Result<(), Drift> {
        let (Some(owner), Ok(berths)) = (self.seats.get(index).map(|seat| seat.slot), &plan.berths)
        else {
            return Err(Drift::new("a purchase no shop takes is carried out"));
        };
        if berths.len() != plan.parts.len() {
            return Err(Drift::new("a part of a purchase has no berth"));
        }
        for (part, berth) in plan.parts.iter().zip(berths) {
            let bought = ItemStack::bought(*part, owner, self.tick)
                .ok_or(Drift::new("a part of a purchase is no item"))?;
            self.place_purchase(index, *berth, bought)?;
        }
        Ok(())
    }

    fn purchase_storage(&self, index: usize) -> Option<PurchaseStorage> {
        let seat = self.seats.get(index)?;
        let carried = |unit: Option<Entity>| Some((unit?, self.inventory.get(unit?)?.clone()));
        Some(PurchaseStorage {
            upgrades: seat.upgrades,
            stash: seat.stash.clone(),
            carried: [carried(seat.unit), carried(seat.courier)],
        })
    }

    fn restore_purchase_storage(&mut self, index: usize, before: PurchaseStorage) {
        if let Some(seat) = self.seats.get_mut(index) {
            seat.upgrades = before.upgrades;
            seat.stash = before.stash;
        }
        for (unit, bag) in before.carried.into_iter().flatten() {
            self.inventory.insert(unit, bag);
        }
    }

    /// Puts a part of a purchase where its plan has it.
    pub fn place_purchase(
        &mut self,
        index: usize,
        berth: Berth,
        bought: ItemStack,
    ) -> Result<(), Drift> {
        let can_put = |held: Option<ItemStack>, combine: bool| {
            held.is_none_or(|h| {
                bought.charges > 0 && h.merge_room(&bought, combine) >= bought.charges
            })
        };
        let Some(seat) = self.seats.get_mut(index) else {
            return Err(Drift::new("a purchase is for no seat of the match"));
        };
        let carrier = match berth {
            Berth::Consumed => {
                let granted = item_def(bought.id)
                    .and_then(|def| def.permanent)
                    .is_some_and(|grant| grant.upgrade.grant(&mut seat.upgrades));
                return granted
                    .then_some(())
                    .ok_or(Drift::new("a purchase consumed at once granted nothing"));
            }
            Berth::Stash(at) => {
                if seat
                    .stash
                    .slot(at)
                    .is_some_and(|&held| can_put(held, false))
                {
                    return Self::berthed(seat.stash.put_in(at, bought));
                }
                None
            }
            Berth::Bag(at) => seat.unit.zip(Some(at)),
            Berth::Courier(at) => seat.courier.zip(Some(at)),
        };
        if let Some((unit, at)) = carrier
            && self
                .inventory
                .get(unit)
                .and_then(|bag| bag.slot(at))
                .is_some_and(|&held| can_put(held, true))
        {
            let put = self
                .inventory
                .get_mut(unit)
                .is_some_and(|bag| bag.put_in(at, bought));
            return Self::berthed(put);
        }
        self.combine_purchased_overflow(index, berth, bought)
    }

    fn berthed(put: bool) -> Result<(), Drift> {
        put.then_some(())
            .ok_or(Drift::new("a purchase found its planned berth taken"))
    }

    /// Auto-combines an incoming stack from courier delivery into a full hero bag (`COUR-04`).
    pub fn try_combine_into_hero(
        &mut self,
        seat: usize,
        hero: Entity,
        incoming: ItemStack,
    ) -> bool {
        self.combine_incoming(seat, Some(hero), false, incoming)
    }

    fn combine_purchased_overflow(
        &mut self,
        seat: usize,
        berth: Berth,
        bought: ItemStack,
    ) -> Result<(), Drift> {
        let dead = self.seats[seat].dead();
        let (unit, courier) = (self.seats[seat].unit, self.seats[seat].courier);
        let at_base = unit.is_some_and(|u| self.at_shop(u)) || dead;
        let combined = if matches!(berth, Berth::Courier(_)) {
            self.combine_incoming(seat, courier, false, bought)
        } else {
            let hero = unit.filter(|_| at_base || matches!(berth, Berth::Bag(_)));
            self.combine_incoming(seat, hero, at_base || hero.is_none(), bought)
        };
        combined.then_some(()).ok_or(Drift::new(
            "a purchase planned into a full bag built nothing there",
        ))
    }

    fn combine_incoming(
        &mut self,
        seat: usize,
        carrier: Option<Entity>,
        with_stash: bool,
        incoming: ItemStack,
    ) -> bool {
        let (cat, owner, tick, dead) = (
            self.catalogue,
            self.seats[seat].slot,
            self.tick,
            self.seats[seat].dead(),
        );
        let fell = dead.then_some(self.seats[seat].fell);
        let is_hero = carrier.is_some() && carrier == self.seats[seat].unit;
        let mut held = std::mem::take(&mut self.recipe_scratch);
        let s = &mut self.seats[seat];
        let upgrades = is_hero.then_some(&mut s.upgrades);
        let bag = carrier.and_then(|u| self.inventory.get_mut(u));
        let combined = match (bag, with_stash) {
            (Some(b), true) => assemble_once(
                cat,
                owner,
                tick,
                fell,
                &mut [b, &mut s.stash],
                upgrades,
                &mut held,
                Some(incoming),
            ),
            (Some(b), false) => assemble_once(
                cat,
                owner,
                tick,
                fell,
                &mut [b],
                upgrades,
                &mut held,
                Some(incoming),
            ),
            (None, true) => assemble_once(
                cat,
                owner,
                tick,
                fell,
                &mut [&mut s.stash],
                None,
                &mut held,
                Some(incoming),
            ),
            (None, false) => false,
        };
        held.clear();
        self.recipe_scratch = held;
        combined
    }

    /// Resolves each part's shop access and storage before changing the world.
    pub fn plan_purchase(&self, index: usize, item: ItemId) -> Option<PurchasePlan> {
        let seat = &self.seats[index];
        item_def(item)?;
        let parts = self.missing_parts(seat, item);
        let cost = parts
            .iter()
            .map(|part| item_def(*part).map(|def| def.cost))
            .sum::<Option<i32>>()?;
        let cost = if self.rules.free_purchases { 0 } else { cost };
        let context = PurchaseContext {
            hero: self.purchase_carrier(seat.unit),
            courier: self.purchase_carrier(seat.courier),
            stash: seat.stash.shelf(),
            universal_shop: self.rules.universal_shop,
            respawning: seat.dead() && seat.reincarnating_at.is_none(),
            shard_waits_for_choice: seat
                .unit
                .is_some_and(|hero| self.numbered_upgrade_options_of(hero) > 0),
        };
        let berths = if self.catalogue.sells_every(&parts) {
            place_shop_purchase(seat.slot, &parts, &context)
        } else {
            Err(RejectReason::UnknownItem)
        };
        Some(PurchasePlan {
            parts,
            cost,
            berths,
        })
    }

    fn purchase_carrier(&self, unit: Option<Entity>) -> Option<PurchaseCarrier<'_, ItemStack>> {
        let unit = unit?;
        let shops = self
            .pos(unit)
            .zip(self.hull.get(unit))
            .filter(|_| self.alive(unit))
            .map(|(pos, hull)| {
                let shop = self.shop_geometry();
                if self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Courier) {
                    dotaoss_core::courier_shop_access(&shop, pos, hull.bound)
                } else {
                    shop_access(&shop, pos, hull.bound)
                }
            })
            .unwrap_or_default();
        Some(PurchaseCarrier {
            bag: self.inventory.get(unit)?.shelf(),
            shops,
        })
    }

    /// Pays for `parts` and takes them off the shelf, or does neither: the shelves are asked before the purse is opened.
    pub fn pay_for_purchase(
        &mut self,
        index: usize,
        price: i32,
        parts: &[ItemId],
    ) -> Result<(), Drift> {
        let Some(team) = self.seats.get(index).map(|seat| seat.team) else {
            return Err(Drift::new("a purchase is for no seat of the match"));
        };
        if !self.purchase_in_stock(team, parts) {
            return Err(Drift::new("a purchase takes from an empty shelf"));
        }
        self.seats[index].spend_gold(price)?;
        // The shelves hold every part, so none of these is refused.
        parts
            .iter()
            .try_for_each(|part| self.take_from_stock(team, *part))
    }

    /// What a seat still has to buy for one item to be had.
    ///
    /// An item bought whole is the whole of the answer, held already or not:
    /// asking for a second one buys a second one. One that is built answers
    /// with the parts it lacks, each of those asked the same question in turn,
    /// so a part that is itself built is bought as its own parts. A part
    /// already waiting in the bag, the stash or on the courier is spent on the build and so is
    /// bought no second time. Of several recipes the cheapest is bought, and parts waiting
    /// apart that already make a copy are that copy, see [`dotaoss_core::purchase_parts`].
    /// While the hero lies dead, what it carries counts as held, as in Dota.
    fn missing_parts(&self, seat: &crate::game::Seat, item: ItemId) -> Vec<ItemId> {
        let bag = |unit: Option<Entity>| unit.and_then(|unit| self.inventory.get(unit));
        let held = purchase_pool(
            seat.slot,
            bag(seat.unit)
                .into_iter()
                .flat_map(|bag| bag.slots.iter().take(BAG_SLOTS).flatten())
                .chain(seat.stash.held())
                .chain(bag(seat.courier).into_iter().flat_map(Inventory::held)),
        );
        let primary = match seat.unit {
            Some(unit) => self.def.get(unit).and_then(|kind| kind.0.primary),
            None => hero_def(seat.hero).and_then(|hero| hero.unit.primary),
        };
        dotaoss_core::purchase_parts(item, &held, primary)
    }

    pub fn item_def_in(&self, entity: Entity, slot: usize) -> Option<&'static ItemDef> {
        let stack = self.inventory.get(entity)?.usable_stack(slot)?;
        item_def(stack.id)
    }

    pub fn charges_in(&self, entity: Entity, slot: usize) -> u8 {
        self.held_in_bag(entity, slot)
            .map_or(0, |stack| stack.charges)
    }

    /// Runs one use of an item to the moment it has gone off: the checks,
    /// the item's own work, and the cost.
    ///
    /// A use that does nothing spends nothing: the charge, the cooldown and
    /// the slot are only touched once whatever the item does has been done.
    pub fn begin_item(&mut self, entity: Entity, slot: usize, target: Target) -> bool {
        self.mark_changed();
        self.sync_mirrored_inventory(entity);
        let Some(bag) = self.inventory.get(entity) else {
            return false;
        };
        let Some(stack) = bag.usable_stack(slot).copied() else {
            return false;
        };
        let Some(def) = item_def(stack.id) else {
            return false;
        };
        let control = self.action_control(entity);
        if !dotaoss_core::can_use_item_slot(slot, def)
            || !control.allows(dotaoss_core::control::Act::Item)
            || (def.behavior.has(dotaoss_core::Behavior::ROOT_DISABLES)
                && !control.allows_teleport())
        {
            return false;
        }
        if self.usable(entity, &stack, def).is_err() {
            return false;
        }
        if stack.id == dotaoss_core::SCEPTER_ITEM {
            return self.try_gift_scepter(entity, slot, target);
        }
        // One charge given to an ally waits for no cooldown and costs nothing.
        if let Some(AllyUse::Give { item }) = self.ally_use_on(entity, def, &target)
            && let Target::Unit(to) = target
        {
            let given = self.give_one(entity, slot, to, (def.cast_range, item));
            if given {
                self.end_mischief(entity);
            }
            return given;
        }
        if self.ready(entity, &stack, def, false).is_err()
            || self.short_of_mana_for(entity, stack.id)
            || self.selects_escape_box(target)
            || !self.item_reaches_target(entity, def, target)
        {
            return false;
        }
        let cost = self.item_mana_cost(entity, stack.id);
        let redirected = self.redirect_planar_pocket_item(entity, def, target);
        let target = redirected.unwrap_or(target);
        let prev_redirect = self.planar_item_redirect;
        self.planar_item_redirect = redirected.is_some();
        let used = self.use_effect(entity, slot, (stack.id, def), target);
        self.planar_item_redirect = prev_redirect;
        if !used {
            return false;
        }
        self.end_mischief(entity);
        self.expose_caster(entity, target);
        self.pay_for_use(entity, slot, &stack, def, cost, target);
        self.on_item_cast_ogre_magi(entity, stack.id, target);
        if stack.rune.is_none() && !def.behavior.has(dotaoss_core::Behavior::IGNORE_INVISIBLE) {
            self.break_vendetta(entity);
        }
        if def.behavior.has(dotaoss_core::Behavior::UNIT_TARGET) {
            let commit = self.cast_commit(entity, dotaoss_proto::AbilityId::EMPTY, target);
            self.on_targeted_by_spell_cold_blooded(commit);
            self.with_soulbind_copy(entity, target, |world, partner| {
                world.use_effect(entity, slot, (stack.id, def), partner);
            });
        }
        self.encore_repeat_item(entity, (stack.id, def), target);
        true
    }

    /// Starts cooldown for `item` on `entity`, always recording the shared wait by `wait_key`
    /// (preserving `body_item_clocks` isolation for Tempest Double / Spirit Bear) and synchronizing
    /// all carried stacks sharing that `wait_key`.
    pub fn start_item_cooldown(&mut self, entity: Entity, item: ItemId, cooldown: u32) {
        if cooldown == 0 {
            return;
        }
        let def = item_def(item);
        let waits_as = def.and_then(|d| d.wait_key).unwrap_or(item);
        let holder = self.item_cooldown_holder(entity, waits_as);
        self.owe_wait(holder, waits_as, cooldown);
        let seat_only = def.is_some_and(ItemDef::seat_cooldown_only);
        let shared = self.shared_cooldown(holder, item, cooldown);
        if !seat_only && let Some(bag) = self.inventory.get_mut(holder) {
            for stack in bag.every_stack_mut() {
                if stack.id == item {
                    stack.cooldown = stack.cooldown.max(cooldown);
                } else if dotaoss_core::item_wait_key(stack.id) == waits_as {
                    stack.cooldown = stack.cooldown.max(shared);
                }
            }
        }
        self.sync_item_cooldown_copies(holder, waits_as);
    }

    /// Has what `unit` carries in `slot` wait for `wait` ticks, for what it did by itself. The bodies
    /// of a Meepo share that wait as they share the one of a use, whichever of them it befell (Dota
    /// 7.42a, build 7029: Skull Basher, Orb of Venom, Witch Blade, Parasma, Aeon Disk).
    pub fn hold_back_stack(&mut self, unit: Entity, slot: usize, wait: u32) {
        let Some(item) = self
            .inventory
            .get(unit)
            .and_then(|bag| bag.carried_stack(slot))
            .map(|stack| stack.id)
        else {
            return;
        };
        let waits_as = dotaoss_core::item_wait_key(item);
        let holder = self.item_cooldown_holder(unit, waits_as);
        if let Some(stack) = self
            .inventory
            .get_mut(holder)
            .and_then(|bag| bag.carried_stack_mut(slot))
        {
            stack.cooldown = stack.cooldown.max(wait);
        }
        self.sync_item_cooldown_copies(holder, waits_as);
    }

    /// The cooldown the other items of `used`'s group take from its use. They take over what is left
    /// of it a step after the use, at the pace `used` runs it, and run it on at their own (Dota
    /// 7.42a, build 7029: an enemy beside Skypiercer's bearer leaves Heaven's Halberd at 14.68 s of
    /// 15 where it would have 14.9).
    fn shared_cooldown(&self, holder: Entity, used: ItemId, cooldown: u32) -> u32 {
        let step = dotaoss_core::rules::SHARED_COOLDOWN_STEP_TICKS;
        cooldown.saturating_sub(step + self.hastened_by_enemies(holder, used, step))
    }

    /// Team-aware shareability check: foreign enemies cannot use ally-only shareable items.
    pub fn item_muted_for(&self, unit: Entity, stack: &ItemStack) -> bool {
        stack_muted_for(
            self.owner.get(unit).copied(),
            self.team.get(unit).copied(),
            &self.seats,
            stack,
        )
    }

    /// Pays for a use that went off: its mana and health, its cooldown or
    /// shared wait, and its charges. `used` is the stack as it was before.
    fn pay_for_use(
        &mut self,
        entity: Entity,
        slot: usize,
        used: &ItemStack,
        def: &ItemDef,
        cost: i32,
        target: Target,
    ) {
        self.pay_item_pools(entity, cost, def, target);
        let cooldown = if matches!(
            def.effect,
            dotaoss_core::UseSpec::NeutralActive(dotaoss_core::NeutralActive::Forage)
        ) {
            // The Kit starts its wait when the tree awards a consumable.
            0
        } else {
            self.item_cooldown(entity, used.id)
        };
        let holder = self.item_cooldown_holder(entity, dotaoss_core::item_wait_key(used.id));
        if let Some(bag) = self.inventory.get_mut(holder)
            && let Some(stack) = bag.usable_stack_mut(slot)
        {
            // Using the last ward of one kind replaces the stack with its other kind.
            // The resulting stack also waits before its next use.
            if !def.seat_cooldown_only() {
                stack.cooldown = stack.cooldown.max(cooldown);
            }
            stack.touched = true;
            stack.disassemble_until = 0;
        }
        self.start_item_cooldown(entity, used.id, cooldown);
        // A scroll is spent when its channel ends, see `spend_read_scroll`.
        if !matches!(def.effect, dotaoss_core::UseSpec::Teleport(_))
            && used.rune.is_none()
            && def.spends != Spends::Nothing
        {
            self.spend_item_use(entity, slot, used.id, def);
        }
    }

    /// Spends the scroll a finished channel read, whether it landed or was broken off. While it is read the
    /// scroll stays in its slot with its charge and its cooldown running, as in Dota. Boots of Travel are never
    /// spent.
    pub fn spend_read_scroll(&mut self, entity: Entity, slot: usize) {
        let reads_a_scroll = self
            .item_def_in(entity, slot)
            .is_some_and(|def| matches!(def.effect, dotaoss_core::UseSpec::Teleport(_)));
        if reads_a_scroll && self.travel_boots_tier(entity) == 0 {
            self.spend_charge(entity, slot);
        }
    }

    fn spend_item_use(&mut self, entity: Entity, slot: usize, used: ItemId, def: &ItemDef) {
        let holder = self.item_charge_holder(entity, slot);
        let Some(bag) = self.inventory.get_mut(holder) else {
            return;
        };
        let Some(stack) = bag.usable_stack_mut(slot).filter(|stack| stack.id == used) else {
            return;
        };
        stack.touched = true;
        stack.disassemble_until = 0;
        let spent = match def.spends {
            Spends::Nothing => 0,
            Spends::One => stack.charges.min(1),
            Spends::All => stack.charges,
        };
        stack.charges -= spent;
        // Rechargeable items retain empty stacks; spent consumables leave their slot (including
        // innate items in the dedicated neutral slot such as Gris-Gris).
        if stack.charges == 0 && def.leaves_once_spent() {
            if let Some(held) = bag.slot_mut(slot) {
                *held = None;
                if def.permanent.is_some() {
                    self.ensure_stats(holder);
                }
            } else if slot == dotaoss_proto::NEUTRAL_SLOT && def.spends == Spends::One {
                bag.neutral = None;
            }
        }
        self.note_nothl_charges(holder, used, -i16::from(spent));
        self.sync_mirrored_inventories();
    }

    fn pay_item_pools(&mut self, entity: Entity, cost: i32, def: &ItemDef, target: Target) {
        let paid_in_blood = cost > 0 && self.pay_blood_magic_cost(entity, cost);
        if cost > 0 && !paid_in_blood {
            self.spend_mana(entity, Fixed::from_int(cost));
            self.on_mana_spent_largo(entity, cost);
        }
        self.on_item_mana_paid_neutral(entity, cost, target);
        self.pay_hp_cost(
            entity,
            Inflictor::Item(def.id),
            Fixed::from_int(def.health_cost),
            true,
        );
    }

    /// Whether a unit may use a stack at all: one just out of the backpack
    /// does nothing until it has woken up, a passive has no use, and an
    /// illusion uses nothing. The aim of its use when it may. The order's
    /// check and the use itself both read this, and [`World::ready`].
    pub fn usable(
        &self,
        unit: Entity,
        stack: &ItemStack,
        def: &ItemDef,
    ) -> Result<Aim, RejectReason> {
        if self.item_muted_for(unit, stack) {
            return Err(RejectReason::ItemRestricted);
        }
        if def.permanent.is_some_and(|grant| {
            grant.on == dotaoss_core::UpgradeOn::Use
                && grant.upgrade != dotaoss_core::HeroUpgrade::MoonShard
                && self
                    .seats
                    .iter()
                    .find(|seat| seat.unit == Some(unit))
                    .is_none_or(|seat| grant.upgrade.held(seat.upgrades))
        }) {
            return Err(RejectReason::ItemRestricted);
        }
        let aim = self.item_aim(unit, stack.id);
        dotaoss_core::item_usability(aim, stack.mute, self.wears_illusion(unit))
    }

    /// Whether a usable stack is ready: its cooldown and any wait it shares
    /// are over, unless it is given away, which waits for nothing, and it
    /// holds a charge, unless it holds a rune, which it lets out for none.
    pub fn ready(
        &self,
        unit: Entity,
        stack: &ItemStack,
        def: &ItemDef,
        gives: bool,
    ) -> Result<(), RejectReason> {
        if matches!(
            def.effect,
            dotaoss_core::UseSpec::NeutralActive(dotaoss_core::NeutralActive::Forage)
        ) {
            return self
                .foraged_item_ready(unit)
                .then_some(())
                .ok_or(RejectReason::NotReady);
        }
        dotaoss_core::item_readiness(
            stack.cooldown > 0 || self.owes_wait(unit, def.wait_key.unwrap_or(stack.id)),
            gives,
            def.tracks_charges(),
            stack.charges,
            stack.rune.is_some(),
        )
    }

    /// Whether a unit holds less mana than a use of the item costs it.
    pub fn short_of_mana_for(&self, unit: Entity, id: ItemId) -> bool {
        if self.has_blood_magic(unit) {
            return false;
        }
        let cost = self.item_mana_cost(unit, id);
        cost > 0
            && self
                .mana
                .get(unit)
                .is_none_or(|pool| pool.mana < Fixed::from_int(cost))
    }

    /// Who an instant mana restoration aimed at `target` restores: its user for nothing or
    /// itself, otherwise the allied unit it names.
    fn mana_receiver(&self, user: Entity, target: Target) -> Option<Entity> {
        match target {
            Target::None => Some(user),
            Target::Unit(id) if id == wire_id(user) => Some(user),
            Target::Unit(id) => self
                .of_wire(id)
                .filter(|to| self.team.get(*to) == self.team.get(user)),
            Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    /// Whether an instant mana restoration has a live user and a live receiver with a positive
    /// deficit.
    pub fn can_replenish_mana(&self, user: Entity, target: Target) -> bool {
        self.replenished_by(user, target).is_some()
    }

    fn replenished_by(&self, user: Entity, target: Target) -> Option<Entity> {
        let on = self
            .mana_receiver(user, target)
            .filter(|&on| self.alive(user) && self.alive(on))?;
        let (stats, pool) = self.stats.get(on).zip(self.mana.get(on))?;
        (stats.max_mana > Fixed::ZERO && pool.mana >= Fixed::ZERO).then_some(on)
    }

    /// Restores up to `amount` mana immediately, to the user or, `reach` away at most, the
    /// ally it names; an ineffective use changes nothing.
    pub fn replenish_mana(
        &mut self,
        user: Entity,
        target: Target,
        amount: i32,
        (with, reach): (Inflictor, i32),
    ) -> bool {
        if amount <= 0 {
            return false;
        }
        let Some(on) = self.replenished_by(user, target) else {
            return false;
        };
        if on != user && !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        self.restore_mana(on, Fixed::from_int(amount), Some((user, with)));
        true
    }

    /// Gives one charge of the stack in a slot to an allied unit within `range`: one ward of a
    /// stack or of the kind a dispenser is switched to, or the `item` the stack makes (a Tango
    /// leaves a Tango (Shared)). What the ally's bag cannot take lies at its feet, as in Dota.
    pub fn give_one(
        &mut self,
        user: Entity,
        slot: usize,
        to: dotaoss_proto::EntityId,
        (range, item): (i32, Option<ItemId>),
    ) -> bool {
        let Some(to) = self.of_wire(to) else {
            return false;
        };
        if to == user
            || !self.alive(to)
            || self.team.get(to) != self.team.get(user)
            || self.blocks_ally_targeting(to)
            || self.inventory.get(to).is_none()
            || !self.within_reach(user, to, rules::units(range))
        {
            return false;
        }
        let Some(mut rest) = self.held_in_bag(user, slot) else {
            return false;
        };
        let Some(one) = rest.part_one(item) else {
            return false;
        };
        if !self.physical_inventory(user) || !self.may_receive_item(to, one.id) {
            return false;
        }
        let kept = (rest.charges > 0 || item_def(rest.id).is_some_and(|def| def.cast_charges > 0))
            .then_some(rest);
        if let Some(place) = self
            .inventory
            .get_mut(user)
            .and_then(|bag| bag.slot_mut(slot))
        {
            *place = kept;
        }
        let taken = self
            .inventory
            .get_mut(to)
            .is_some_and(|bag| bag.receive(one));
        if !taken && let Some(spot) = self.pos(to) {
            self.lay_loot(one, spot);
        }
        true
    }

    /// Mends whoever used an item, at once.
    pub fn restore_with(&mut self, on: Entity, (hp, mana): (i32, i32), with: Inflictor) -> bool {
        if hp <= 0 && mana <= 0 {
            return false;
        }
        self.restore_pools(on, on, (hp, mana), Some(with));
        true
    }

    pub fn restore_pools(
        &mut self,
        source: Entity,
        on: Entity,
        (hp, mana): (i32, i32),
        with: Option<Inflictor>,
    ) {
        let (hp, mana) = self.refill_pools(source, on, hp, mana);
        self.tell_refilled(on, hp, mana, with.map(|with| (source, with)));
    }

    pub fn restore_pools_fixed(
        &mut self,
        source: Entity,
        on: Entity,
        (hp, mana): (Fixed, Fixed),
        with: Inflictor,
    ) {
        let (hp, mana) = self.refill_pools_fixed(source, on, hp, mana);
        self.tell_refilled(on, hp, mana, Some((source, with)));
    }

    /// Adds up to `hp` health and `mana` mana to a unit's pools, never past
    /// their maxima. Answers what each pool took.
    pub fn refill_pools(&mut self, source: Entity, on: Entity, hp: i32, mana: i32) -> (i32, i32) {
        self.refill_pools_fixed(source, on, Fixed::from_int(hp), Fixed::from_int(mana))
    }

    fn refill_pools_fixed(
        &mut self,
        source: Entity,
        on: Entity,
        hp: Fixed,
        mana: Fixed,
    ) -> (i32, i32) {
        let restored = super::restoration::heal_from(
            Some(source),
            on,
            hp,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        )
        .to_int();
        let refilled = self.restore_mana(on, mana, None).to_int();
        (restored, refilled)
    }

    /// Walks whoever used Phase Boots faster, and through whatever is in the way: one modifier,
    /// as Dota lays it, whose speed depends on whether the user attacks from afar.
    pub fn walk_through(
        &mut self,
        user: Entity,
        ranged: bool,
        ticks: u32,
        with: Inflictor,
    ) -> bool {
        let form = if ranged {
            PhaseBootsForm::Ranged
        } else {
            PhaseBootsForm::Melee
        };
        let laying = Laying::unbonused(0)
            .with_item(ItemId::PHASE_BOOTS, 1, 0)
            .with_form(form);
        let kind = ModifierKind::stat_mod(
            EffectId::PHASE_BOOTS_ACTIVE,
            Self::effect_stat(EffectId::PHASE_BOOTS_ACTIVE, &laying).delta,
            ModFlags::PHASED,
        );
        self.put_modifier(
            user,
            Modifier::from_delta(kind, Some(user), Some(with), Some(ticks)),
        );
        true
    }

    /// Sets what sits in a slot to the attribute after the one it is on.
    pub fn switch_mode(&mut self, user: Entity, slot: usize) -> bool {
        let Some(bag) = self.inventory.get_mut(user) else {
            return false;
        };
        let Some(Some(stack)) = bag.slots.get_mut(slot) else {
            return false;
        };
        let Some(mode) = stack.mode else {
            return false;
        };
        let item = stack.id;
        // A toggle is a use of the item: it ends the window to take it apart.
        stack.disassemble_until = 0;
        // Dota's wheel: strength, intelligence, agility.
        let next = match mode {
            Attribute::Strength => Attribute::Intelligence,
            Attribute::Intelligence => Attribute::Agility,
            Attribute::Agility => Attribute::Strength,
        };
        stack.mode = Some(next);
        // As a toggle does, so a reader later in this pass sees the attribute moved.
        self.ensure_stats(user);
        self.sync_mirrored_mode(user, item, next);
        true
    }

    /// Whether whoever holds this entity still owes a wait on a kind of item.
    pub fn owes_wait(&self, entity: Entity, item: ItemId) -> bool {
        self.item_clocks_of(entity)
            .iter()
            .any(|(held, _)| *held == item)
    }

    /// The waits `entity` owes on kinds of items: its seat's for a seat's hero, its own for a
    /// specialist body without a seat, none for anything else.
    pub fn item_clocks_of(&self, entity: Entity) -> &[(ItemId, u32)] {
        item_clocks(&self.seats, &self.body_item_clocks, entity)
    }

    /// Starts the wait a kind of item owes its user.
    pub fn owe_wait(&mut self, entity: Entity, item: ItemId, ticks: u32) {
        let clocks = if let Some(seat) = self.seat_of(entity) {
            &mut self.seats[seat].item_clocks
        } else if self.is_seatless_body(entity) {
            &mut self
                .body_item_clocks
                .get_or_insert_with(entity, crate::game::ItemClocks::default)
                .0
        } else {
            return;
        };
        clocks.retain(|(held, _)| *held != item);
        if ticks > 0 {
            clocks.push((item, ticks));
        }
        if self
            .body_item_clocks
            .get(entity)
            .is_some_and(|clocks| clocks.0.is_empty())
        {
            self.body_item_clocks.remove(entity);
        }
    }

    /// Whether the other unit a use names is of a kind its [`dotaoss_core::ItemTarget`] reaches, as
    /// admission checked it: a queued or walked-in use goes off on nothing else.
    fn item_reaches_target(&self, user: Entity, def: &ItemDef, target: Target) -> bool {
        let Some(on) = (match target {
            Target::Unit(id) => self.of_wire(id).filter(|&on| on != user),
            _ => None,
        }) else {
            return true;
        };
        if self.team.get(on) == self.team.get(user) && self.blocks_ally_targeting(on) {
            return false;
        }
        let Some(&raw_kind) = self.kind.get(on) else {
            return true;
        };
        let kind = self.project_unit_kind(on, raw_kind);
        match dotaoss_core::item_target(def, self.ally_use_on(user, def, &target)) {
            dotaoss_core::ItemTarget::Ally(ally) => {
                dotaoss_core::takes_ally_use(ally, kind, self.inventory.get(on).is_some())
            }
            dotaoss_core::ItemTarget::Shape => dotaoss_core::item_reaches_kind(def.id, kind),
            dotaoss_core::ItemTarget::AlliedCombatant | dotaoss_core::ItemTarget::OwnPools => true,
        }
    }

    fn mend_target(
        &self,
        user: Entity,
        target: Target,
        range: i32,
        combatants_only: bool,
    ) -> Option<Entity> {
        let on = match target {
            Target::Unit(target) => self.of_wire(target)?,
            Target::None | Target::Pos(..) => user,
            Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        if !self.alive(on)
            || self.team.get(on) != self.team.get(user)
            || (on != user && self.blocks_ally_targeting(on))
            || (combatants_only
                && !self.kind.get(on).is_some_and(|&kind| {
                    dotaoss_core::is_mendable_unit(self.project_unit_kind(on, kind))
                }))
            || !self.within_reach(
                user,
                on,
                rules::units(range + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        Some(on)
    }

    fn resolve_salve_mend(&self, on: Entity, per_tick: Fixed, ticks: u32) -> (Fixed, u32) {
        self.modifiers
            .get(on)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::Mending {
                        effect: dotaoss_proto::EffectId::MENDING,
                        per_tick: existing,
                        ..
                    } => Some((existing, held.ticks_left.get().unwrap_or(0))),
                    _ => None,
                })
            })
            .map_or((per_tick, ticks), |(existing, left)| {
                if existing > per_tick {
                    (existing, ticks.max(left))
                } else {
                    (per_tick, ticks)
                }
            })
    }

    /// Puts a mending effect on whoever an item was used on.
    ///
    /// It reaches one of its user's own side, standing within `range`. Aimed
    /// at nothing at all, it lands on the one who used it.
    pub fn mend_with(
        &mut self,
        user: Entity,
        target: Target,
        (drink, range): (Mend, i32),
        with: Inflictor,
        combatants_only: bool,
    ) -> bool {
        let Mend {
            pool,
            mut total,
            mut ticks,
            eats_a_tree,
            breaks,
        } = drink;
        let Some(on) = self.mend_target(user, target, range, combatants_only) else {
            return false;
        };
        // What eats a tree is paid for by one: with none in reach nothing is
        // eaten and nothing is spent. A planted Ironwood Branch doubles the heal.
        if eats_a_tree {
            let Some(tree) = self.reach_a_tree(user, target, range) else {
                return false;
            };
            if self.trees.is_ironwood(tree) {
                ticks *= 2;
                total *= 2;
            }
            self.fell_tree(tree, user);
        }
        let per_tick = dotaoss_core::mend_per_tick(total, ticks);
        let is_polliwog = with == Inflictor::Item(ItemId::POLLIWOG_CHARM);
        let (per_tick, ticks) = if pool == Pool::Health && !eats_a_tree && !is_polliwog {
            self.resolve_salve_mend(on, per_tick, ticks)
        } else {
            (per_tick, ticks)
        };
        let kind = match pool {
            Pool::Health => ModifierKind::Mending {
                effect: if eats_a_tree {
                    dotaoss_proto::EffectId::TANGO_HEAL
                } else if is_polliwog {
                    dotaoss_proto::EffectId::POLLIWOG_CHARM_BUFF
                } else {
                    dotaoss_proto::EffectId::MENDING
                },
                per_tick,
                breaks,
            },
            Pool::Mana => ModifierKind::Clarity {
                effect: dotaoss_proto::EffectId::CLARITY,
                per_tick,
                breaks,
            },
        };
        self.put_modifier(on, Modifier::new(kind, Some(user), Some(with), Some(ticks)));
        self.tell_mend((user, with), on, pool, total);
        true
    }

    /// Tells of a mend as it begins, worth what `on` is missing of `pool` and
    /// no more than `total`. A mend broken early has still been told in full.
    fn tell_mend(&mut self, by: (Entity, Inflictor), on: Entity, pool: Pool, total: i32) {
        let stats = self.stats.get(on);
        let missing = match pool {
            Pool::Health => stats
                .zip(self.health.get(on))
                .map_or(0, |(stats, health)| (stats.max_hp - health.hp).to_int()),
            Pool::Mana => stats
                .zip(self.mana.get(on))
                .map_or(0, |(stats, pool)| (stats.max_mana - pool.mana).to_int()),
        };
        let mended = total.min(missing.max(0));
        let (amount, mana) = match pool {
            Pool::Health => (mended, 0),
            Pool::Mana => (0, mended),
        };
        if amount > 0 || mana > 0 {
            self.tell_healed(by, on, amount, mana);
        }
    }

    /// Tells who may know that `source` mended `on` with `inflictor` by
    /// `amount` health and `mana` mana.
    pub fn tell_healed(
        &mut self,
        (source, inflictor): (Entity, Inflictor),
        on: Entity,
        amount: i32,
        mana: i32,
    ) {
        self.tell_refilled(on, amount, mana, Some((source, inflictor)));
    }

    /// Burns one charge of what sits in a slot, clearing the slot when the
    /// last one goes.
    pub fn spend_charge(&mut self, entity: Entity, slot: usize) {
        self.mark_changed();
        let holder = self.item_charge_holder(entity, slot);
        if let Some(bag) = self.inventory.get_mut(holder)
            && let Some(held) = bag.slot_mut(slot)
            && let Some(stack) = held
        {
            let item = stack.id;
            stack.touched = true;
            stack.disassemble_until = 0;
            stack.spend_one();
            if stack.charges == 0 {
                *held = None;
            }
            self.note_nothl_charges(holder, item, -1);
        }
        self.sync_mirrored_inventories();
    }

    /// Moves a stack to another slot, merging compatible charges up to the cap
    /// or swapping whatever is in the way. A partial merge leaves its remainder in place.
    ///
    /// Slots run the unit's own bag first, then the seat's stash. The stash
    /// takes part only while that unit stands in its own shop, a courier as
    /// much as a hero. A stack coming out of the backpack into the inventory
    /// is muted for [`rules::BACKPACK_MUTE_TICKS`] unless the carrier is at
    /// any shop. A shop landing
    /// clears any residual inactivity too (Dota's shop exemption).
    /// Source: https://www.dota2.com/700/gameplay/
    pub fn move_item(&mut self, slot: SlotId, unit: Entity, from: usize, to: usize) -> bool {
        self.mark_changed();
        let item = self
            .seat(slot)
            .filter(|seat| self.swap_refusal(unit, seat, from, to).is_none())
            .and_then(|seat| self.item_ref(unit, seat, from).ok());
        item.is_some_and(|item| self.swap_item(&item, to))
    }

    /// Whether swapping `item` to `to` stows a Town Portal Scroll directly into the unit's
    /// dedicated town portal slot without displacing `to`.
    pub fn swap_stows_scroll(&self, item: &ItemRef, to: usize) -> bool {
        let (seat, unit, from) = (item.seat(), item.holder(), item.at());
        if in_town_portal(to) {
            return true;
        }
        if in_town_portal(from) || in_stash(to) {
            return false;
        }
        self.inventory
            .get(unit)
            .is_some_and(|bag| bag.town_portal.is_some())
            && self
                .seats
                .get(seat)
                .and_then(|s| self.stack_at(unit, s, from))
                .is_some_and(|stack| stack.is_scroll())
    }

    fn is_stale_inactive_item_modifier(
        held: &Modifier,
        bag: Option<&Inventory>,
        holder: Option<SlotId>,
    ) -> bool {
        match held.kind.effect_id() {
            EffectId::PHASE_BOOTS_ACTIVE => {
                let phase_inflictor = Some(Inflictor::Item(ItemId::PHASE_BOOTS));
                held.inflictor == phase_inflictor
                    && !super::stats::active_item_present(bag, holder, phase_inflictor)
            }
            EffectId::ECHO_SABRE_HASTE => {
                !super::stats::active_item_present(
                    bag,
                    holder,
                    Some(Inflictor::Item(ItemId::ECHO_SABRE)),
                ) && !super::stats::active_item_present(
                    bag,
                    holder,
                    Some(Inflictor::Item(ItemId::HARPOON)),
                )
            }
            _ => false,
        }
    }

    /// Whether `unit` holds an active self-buff whose source item is no longer in its 6 active
    /// inventory slots.
    pub fn has_stale_inactive_item_modifier(&self, unit: Entity) -> bool {
        let holder = self.owner.get(unit).copied();
        let bag = self.inventory.get(unit);
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| Self::is_stale_inactive_item_modifier(held, bag, holder))
        })
    }

    /// Strips active self-buffs that end immediately once their source item leaves the 6 active
    /// inventory slots (e.g. Phase Boots active and Echo Sabre / Harpoon haste when backpacked,
    /// dropped, sold, disassembled, handed off, or mirrored off a Meepo clone).
    pub fn strip_inactive_item_modifiers(&mut self, unit: Entity) {
        if !self.has_stale_inactive_item_modifier(unit) {
            return;
        }
        let holder = self.owner.get(unit).copied();
        let bag = self.inventory.get(unit).cloned();
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, |held| {
            Self::is_stale_inactive_item_modifier(held, bag.as_ref(), holder)
        });
        self.ensure_stats(unit);
    }

    /// [`World::move_item`] of a stack that may go there. `false` when nothing changed: a scroll slot that is full takes no
    /// more.
    pub fn swap_item(&mut self, item: &ItemRef, to: usize) -> bool {
        let (seat, unit, from) = (item.seat(), item.holder(), item.at());
        self.track_backpack(unit);
        if self.swap_stows_scroll(item, to) {
            let changed = self.stow_scroll(unit, seat, from);
            self.track_backpack(unit);
            self.strip_inactive_item_modifiers(unit);
            return changed;
        }
        if !in_stash(from) && !in_stash(to) {
            let backpack_mute = if self.at_any_shop(unit)
                || self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Courier)
            {
                0
            } else {
                rules::BACKPACK_MUTE_TICKS
            };
            let changed = self.inventory.get_mut(unit).is_some_and(|bag| {
                bag.swap_slots_with_backpack_mute(from, to, backpack_mute, self.tick)
            });
            self.track_backpack(unit);
            self.strip_inactive_item_modifiers(unit);
            return changed;
        }
        if self.slot_of(unit, seat, from).is_none() || self.slot_of(unit, seat, to).is_none() {
            return false;
        }
        let Some(mut moved) = self.take_slot(unit, seat, from) else {
            return false;
        };
        let mut displaced = self.take_slot(unit, seat, to);
        let has_portal = self
            .inventory
            .get(unit)
            .is_some_and(|bag| bag.town_portal.is_some());
        if has_portal && !in_stash(from) && displaced.is_some_and(|stack| stack.is_scroll()) {
            if let Some(mut scroll) = displaced {
                scroll.backpack.leave();
                let taken = self
                    .inventory
                    .get_mut(unit)
                    .is_some_and(|bag| bag.receive(scroll));
                if !taken {
                    self.put_slot(unit, seat, to, Some(scroll));
                    self.put_slot(unit, seat, from, Some(moved));
                    return false;
                }
            }
            self.put_slot(unit, seat, to, Some(moved));
            self.track_backpack(unit);
            self.strip_inactive_item_modifiers(unit);
            return true;
        }
        let merged = displaced
            .as_mut()
            .is_some_and(|target| target.merge_from(&mut moved, !in_stash(to)));
        let (source, target) = if merged {
            ((moved.charges > 0).then_some(moved), displaced)
        } else {
            (displaced, Some(moved))
        };
        self.put_slot(unit, seat, to, target);
        self.put_slot(unit, seat, from, source);
        self.track_backpack(unit);
        self.strip_inactive_item_modifiers(unit);
        true
    }

    /// Why two of a unit's slots may not swap what they hold, or nothing when
    /// they may: its bag's, a standing hero's or a dead one's, and the seat's
    /// stash, which is reachable at a base shop or during the hero's normal
    /// respawn. The town portal slot takes a scroll stack
    /// from another slot, merging it, and gives nothing up: Dota's scrolls
    /// never leave it but to be read.
    pub fn swap_refusal(
        &self,
        unit: Entity,
        seat: &crate::game::Seat,
        from: usize,
        to: usize,
    ) -> Option<dotaoss_proto::RejectReason> {
        if from == dotaoss_proto::NEUTRAL_SLOT || to == dotaoss_proto::NEUTRAL_SLOT {
            return Some(dotaoss_proto::RejectReason::ItemRestricted);
        }
        let courier_stash = self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Courier);
        let at_stash =
            self.at_shop(unit) && (!courier_stash || self.in_own_fountain(unit, seat.team));
        dotaoss_core::swap_refusal(
            from,
            to,
            self.stack_at(unit, seat, from).map(Into::into),
            self.stack_at(unit, seat, to).map(Into::into),
            dotaoss_core::SwapConditions {
                copied: self.copied_inventory(unit),
                stash_slots: seat.stash.slots.len(),
                stash_access: at_stash
                    || (seat.dead() && seat.reincarnating_at.is_none() && seat.unit == Some(unit)),
                has_portal: self
                    .inventory
                    .get(unit)
                    .is_some_and(|bag| bag.town_portal.is_some()),
            },
        )
        .err()
    }

    /// The stack in one of a seat's slots: the stash's, else the unit's bag
    /// (a hero that lies dead carries its own still).
    pub fn stack_at(&self, unit: Entity, seat: &crate::game::Seat, at: usize) -> Option<ItemStack> {
        if in_stash(at) {
            seat.stash.slots.get(at - BAG_SLOTS).copied().flatten()
        } else {
            self.held_in_bag(unit, at)
        }
    }

    /// Merges a scroll stack from one of a seat's slots into its hero's town
    /// portal slot, whole or not at all.
    pub fn stow_scroll(&mut self, unit: Entity, seat: usize, from: usize) -> bool {
        let held = self
            .seats
            .get(seat)
            .and_then(|seat| self.stack_at(unit, seat, from));
        if held.is_some_and(|held| !held.is_scroll()) {
            self.note_drift(Drift::new("a stack for the town portal slot is no scroll"));
            return false;
        }
        let Some(mut moved) = held.and_then(|_| self.take_slot(unit, seat, from)) else {
            return false;
        };
        let residence = moved.backpack;
        moved.backpack.leave();
        let taken = self
            .inventory
            .get_mut(unit)
            .is_some_and(|bag| bag.receive(moved));
        if !taken {
            moved.backpack = residence;
            self.put_slot(unit, seat, from, Some(moved));
        }
        taken
    }

    /// Sells what sits in one slot, or marks it to be sold.
    ///
    /// The stash sells from wherever its owner is: it is already at the shop.
    /// A unit's own bag sells only while that unit stands there; anywhere
    /// else the order marks the stack for sale, and a second order on the
    /// slot unmarks it. Only the seat that bought a stack may sell or mark
    /// it.
    ///
    /// An untouched stack sold within [`rules::SELL_REFUND_TICKS`] of its
    /// purchase pays back what it cost; anything else pays back
    /// [`rules::SELL_PCT`] of it.
    pub fn sell_item(&mut self, slot: SlotId, unit: Entity, at: usize) -> bool {
        self.mark_changed();
        let sale = self.seat(slot).map(|seat| self.check_sale(unit, seat, at));
        let Some(Ok(sale)) = sale else {
            return false;
        };
        let sold = self.carry_out_sale(&sale);
        self.heed(sold).is_some()
    }

    /// Sells or marks an item its seat may sell.
    pub fn carry_out_sale(&mut self, sale: &Sale) -> Result<(), Drift> {
        let item = sale.item();
        let (seat, unit, at) = (item.seat(), item.holder(), item.at());
        let gone = Drift::new("the stack to sell left its slot");
        if !sale.at_shop() {
            let stack = self.slot_mut(unit, seat, at).ok_or(gone)?;
            stack.for_sale = !stack.for_sale;
            return Ok(());
        }
        let stack = self.take_slot(unit, seat, at).ok_or(gone)?;
        if item_def(stack.id).is_none() {
            self.put_slot(unit, seat, at, Some(stack));
            return Err(Drift::new("a stack to sell is no item"));
        }
        self.finish_sale_slot(unit, seat, at, stack);
        self.strip_inactive_item_modifiers(unit);
        Ok(())
    }

    fn finish_sale_slot(&mut self, unit: Entity, seat: usize, at: usize, stack: ItemStack) {
        self.credit_sale(seat, &stack);
        if stack.free_charges > 0 {
            let mut kept = stack;
            kept.charges = kept.free_charges;
            kept.for_sale = false;
            self.put_slot(unit, seat, at, Some(kept));
        }
    }

    fn credit_sale(&mut self, owner: usize, stack: &ItemStack) {
        let back = self.sale_price(stack);
        self.seats[owner].adjust_gold(back);
        self.return_stack_to_stock(self.seats[owner].team, stack);
        self.on_item_gone(self.seats[owner].slot, stack.id);
    }

    /// Whether a stack is untouched and within [`rules::SELL_REFUND_TICKS`] of its purchase
    /// (or within the 30s pregame full-refund grace window `SHOP-11`).
    pub fn sells_fresh(&self, stack: &ItemStack) -> bool {
        if stack.touched {
            return false;
        }
        if self.tick.saturating_sub(stack.bought_tick) <= rules::SELL_REFUND_TICKS {
            return true;
        }
        let grace = rules::PREGAME_SELL_REFUND_TICKS.min(self.rules.pregame_ticks.count());
        let bought_clock = stack
            .bought_tick
            .saturating_add(self.clock_shift.game.count());
        bought_clock < grace && self.clock() <= grace.saturating_add(rules::SELL_REFUND_TICKS)
    }

    /// Whether a marked stack may still be sold on reaching the shop: an initially sellable
    /// item that went stale on the way keeps its place and loses its mark.
    fn sale_still_allowed(&self, stack: &ItemStack) -> bool {
        stack.rune.is_none()
            && item_def(stack.id)
                .is_none_or(|def| dotaoss_core::sellable_now(def.limits, self.sells_fresh(stack)))
    }

    /// What the owner's sale of `stack` would pay now, as the views tell it: absent for a stack
    /// no shop buys, wherever it lies and whether or not its hero stands.
    pub fn sell_price(&self, stack: &ItemStack) -> Option<i32> {
        (item_def(stack.id).is_some() && stack.free_charges == 0 && self.sale_still_allowed(stack))
            .then(|| self.sale_price(stack))
    }

    fn sale_price(&self, stack: &ItemStack) -> i32 {
        let cost = stack.purchase_value();
        if self.sells_fresh(stack) {
            cost
        } else {
            cost * rules::SELL_PCT / 100
        }
    }

    /// Sells every stack marked for sale that has reached the shop.
    ///
    /// A marked stack sells in a stash, or in any bag standing within
    /// the match's shop range ([`dotaoss_proto::MatchRules::shop_range`]) of either fountain, however it got there;
    /// the gold goes to its owner.
    pub fn settle_sales(&mut self) {
        self.mark_changed();
        for seat in 0..self.seats.len() {
            self.settle_marked_sales(SaleShelf::Stash(seat));
        }
        let entities = self.take_entity_snapshot();
        for holder in entities.iter().copied() {
            if self.physical_inventory(holder) && self.at_any_shop(holder) {
                self.settle_marked_sales(SaleShelf::Bag(holder));
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn settle_marked_sales(&mut self, shelf: SaleShelf) {
        let len = match shelf {
            SaleShelf::Stash(seat) => self.seats[seat].stash.slots.len(),
            SaleShelf::Bag(holder) => self.inventory.get(holder).map_or(0, |bag| bag.slots.len()),
        };
        for at in 0..len {
            let held = match shelf {
                SaleShelf::Stash(seat) => self.seats[seat].stash.slots[at],
                SaleShelf::Bag(holder) => self.inventory.get(holder).and_then(|bag| bag.slots[at]),
            };
            let Some(stack) = held.filter(|s| s.for_sale) else {
                continue;
            };
            let owner = self.seats.iter().position(|s| s.slot == stack.owner);
            let blocked = owner.is_some_and(|o| self.seats[o].unsellable_while_down(&stack))
                || !self.sale_still_allowed(&stack);
            if blocked {
                let slot = match shelf {
                    SaleShelf::Stash(s) => &mut self.seats[s].stash.slots[at],
                    SaleShelf::Bag(h) => match self.inventory.get_mut(h) {
                        Some(bag) => &mut bag.slots[at],
                        None => continue,
                    },
                };
                if let Some(s) = slot {
                    s.for_sale = false;
                }
                continue;
            }
            match shelf {
                SaleShelf::Stash(s) => self.seats[s].stash.slots[at] = None,
                SaleShelf::Bag(h) if owner.is_some() => {
                    self.take_from_bag(h, at);
                }
                SaleShelf::Bag(_) => continue,
            }
            if let Some(owner) = owner {
                self.credit_sale(owner, &stack);
            }
        }
    }

    fn take_slot(&mut self, unit: Entity, seat: usize, slot: usize) -> Option<ItemStack> {
        self.slot_of(unit, seat, slot)?.take()
    }

    /// Lays a stack in one slot, over whatever was there.
    fn put_slot(&mut self, unit: Entity, seat: usize, slot: usize, mut stack: Option<ItemStack>) {
        if !in_backpack(slot)
            && let Some(stack) = &mut stack
        {
            stack.backpack.leave();
        }
        if let Some(held) = self.slot_of(unit, seat, slot) {
            *held = stack;
        }
    }

    pub fn slot_mut(&mut self, unit: Entity, seat: usize, slot: usize) -> Option<&mut ItemStack> {
        self.slot_of(unit, seat, slot)?.as_mut()
    }

    /// One slot of a seat's slots, wherever it lives.
    fn slot_of(
        &mut self,
        unit: Entity,
        seat: usize,
        slot: usize,
    ) -> Option<&mut Option<ItemStack>> {
        let (bag, local) = self.container_for_slot(unit, seat, slot)?;
        if in_stash(slot) {
            bag.slots.get_mut(local)
        } else {
            bag.slot_mut(local)
        }
    }

    pub fn container_for_slot(
        &mut self,
        unit: Entity,
        seat: usize,
        at: usize,
    ) -> Option<(&mut Inventory, usize)> {
        if in_stash(at) {
            Some((&mut self.seats[seat].stash, at - BAG_SLOTS))
        } else {
            Some((self.inventory.get_mut(unit)?, at))
        }
    }

    /// Carries whoever used an item to a point.
    ///
    /// Aimed further off than `range`, it clamps to `range` along the same line
    /// (Dota 7.42 removed the 4/5 overshoot penalty). A landing spot on closed
    /// ground steps back along that line until it finds open ground, and the
    /// blink fails when it finds none.
    pub fn blink_to(&mut self, user: Entity, target: Target, range: i32) -> bool {
        self.mark_changed();
        let Target::Pos(pos) = target else {
            return false;
        };
        let Some(from) = self.pos(user) else {
            return false;
        };
        let max_range = rules::units(range);
        let aim = clamp_to_map(if from.within(pos, max_range) {
            pos
        } else {
            move_towards(from, pos, max_range)
        });
        self.blink_on_line(user, from, aim).is_some()
    }

    pub fn blink_on_line(&mut self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        let desired = self.clear_landing(user, from, aim)?;
        let landed = self
            .relocate_unit(user, desired, crate::game::RelocateSpec::TELEPORT)
            .landing()?;
        if landed != from {
            self.face_after_leap(user, dotaoss_core::facing_towards(from, landed));
        }
        Some(landed)
    }

    /// Where a jump from `from` aimed at `aim` sets `user` down: the clear space nearest the aim
    /// off every other body, else among them, else the open ground back along the line.
    pub fn clear_landing(&self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        self.find_clear_space_for(user, aim, true)
            .or_else(|| self.find_clear_space_for(user, aim, false))
            .or_else(|| self.open_ground_back(user, from, aim))
    }

    /// [`World::find_clear_space`] for `unit`, kept off the other bodies standing when
    /// `avoid_bodies`.
    pub fn find_clear_space_for(
        &self,
        unit: Entity,
        aim: Vec2,
        avoid_bodies: bool,
    ) -> Option<Vec2> {
        let body = self.landing_body(unit);
        self.find_clear_space(body, aim, |spot| {
            let mut blocked = false;
            if avoid_bodies && body.radius > Fixed::ZERO {
                self.bodies.near(spot, body.radius, |other| {
                    blocked |= other.entity != unit
                        && other.radius > Fixed::ZERO
                        && !self.phased(other.entity)
                        && spot.within(other.at, body.radius + other.radius);
                });
            }
            !blocked
        })
    }

    /// Valve `ResolveNPCOverlaps`: pushes units within `radius` of any point in `centers` whose
    /// hull now overlaps a newly created obstacle (e.g. planted Iron Branch or Sprout trees) to
    /// clear space.
    pub fn resolve_npc_overlaps(&mut self, centers: &[Vec2], radius: i32) {
        if centers.is_empty() {
            return;
        }
        let reach = rules::units(radius);
        let candidates: Vec<(Entity, Vec2)> = self
            .entities
            .iter()
            .filter_map(|u| {
                if !self.alive(u)
                    || self.structure(u)
                    || self.kind.get(u) == Some(&dotaoss_proto::UnitKind::Ward)
                    || self.is_out_of_world(u)
                    || self.pathing_flight(u)
                    || self.stats.get(u).is_some_and(|s| s.tree_walking)
                {
                    return None;
                }
                let col = self.hull.get(u).map_or(Fixed::ZERO, |h| h.collision);
                if col <= Fixed::ZERO {
                    return None;
                }
                let at = self.pos(u)?;
                (centers.iter().any(|&c| at.within(c, reach))
                    && (!self.hull_clear(u, at) || !self.clearance.point_clear(at, col)))
                .then_some((u, at))
            })
            .collect();
        let mut moved = false;
        for (u, at) in candidates {
            let body = self.landing_body(u);
            let kind = self.kind.get(u).copied();
            if let Some(spot) = self
                .open_landing_clear_of_bodies(&[u], kind, body, at)
                .or_else(|| self.find_clear_space_for(u, at, false))
                .or_else(|| self.open_landing_for(u, at))
                && spot != at
            {
                if let Some(t) = self.transform.get_mut(u) {
                    t.step_to(spot);
                }
                self.forget_walk(u);
                moved = true;
            }
        }
        if moved {
            self.lay_bodies();
            self.refresh_sight();
        }
    }

    /// The spot nearest `aim` on the line back to `from` that is open ground.
    pub fn open_ground_back(&self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        let step = rules::units(rules::BLINK_STEP_BACK);
        let mut at = aim;
        for _ in 0..rules::BLINK_STEP_TRIES {
            if self.landing_clear(user, at) {
                return Some(at);
            }
            if at == from {
                break;
            }
            at = move_towards(at, from, step);
        }
        None
    }

    /// The tree an item was aimed at.
    ///
    /// The tree nearest the spot aimed at, within [`rules::TREE_RADIUS`] of
    /// it, and within `range` of the one using the item. Aimed at a unit, the
    /// spot is where the unit stands; aimed at nothing, where the user does.
    fn reach_a_tree(&self, user: Entity, target: Target, range: i32) -> Option<Tree> {
        let from = self.pos(user)?;
        let at = match target {
            Target::Pos(pos) => pos,
            Target::Unit(target) => self.pos(self.of_wire(target)?)?,
            Target::None => from,
            Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        let tree = self.trees.nearest(at, rules::units(rules::TREE_RADIUS))?;
        let spot = self.trees.spot(tree)?;
        from.within(spot, rules::units(range)).then_some(tree)
    }

    /// Takes down the tree an item was aimed at.
    pub fn fell_a_tree(&mut self, user: Entity, target: Target, range: i32) -> bool {
        let Some(tree) = self.reach_a_tree(user, target, range) else {
            return false;
        };
        self.fell_tree(tree, user);
        true
    }

    /// Puts a tree up where an item was aimed, on ground that has none.
    pub fn plant_a_tree(&mut self, user: Entity, target: Target, ticks: u32, range: i32) -> bool {
        let Target::Pos(pos) = target else {
            return false;
        };
        let Some(from) = self.pos(user) else {
            return false;
        };
        if !from.within(pos, rules::units(range)) || !self.clearance.stands_clear(pos) {
            return false;
        }
        // Not on top of a tree already standing there.
        if self
            .trees
            .nearest(pos, rules::units(rules::TREE_RADIUS))
            .is_some()
        {
            return false;
        }
        let until = self.tick + ticks;
        self.trees.plant_ironwood(pos, until);
        self.lay_forest();
        self.resolve_npc_overlaps(&[pos], 80);
        true
    }

    /// Whether `entity` is a primary hero body eligible to spend skill or talent points
    /// (excluding illusions, Tempest Doubles, Meepo Clones, and non-heroes).
    pub fn may_learn_directly(&self, entity: Entity) -> bool {
        self.kind.get(entity) == Some(&dotaoss_proto::UnitKind::Hero)
            && !self.wears_illusion(entity)
            && matches!(
                self.hero_body_role.get(entity),
                None | Some(crate::game::HeroBodyRole::MainHero)
            )
    }

    /// Puts an ability point into one slot of an entity's book.
    ///
    /// A point has to be there to spend: a hero has one per level and no more.
    /// Each level of an ability waits for a hero level of its own, and none
    /// goes past its own cap. A point into a slot that shares its level with
    /// others (the razes) levels every slot of the group at once.
    pub fn learn(&mut self, entity: Entity, slot: usize) -> bool {
        self.mark_changed();
        if !self.can_learn(entity, slot) {
            return false;
        }
        let learned = self.apply_learn(entity, slot);
        self.heed(learned).is_some()
    }

    /// Puts a point into a slot that can take one ([`World::can_learn`]).
    pub fn apply_learn(&mut self, entity: Entity, slot: usize) -> Result<(), Drift> {
        let learned = self
            .abilities
            .get_mut(entity)
            .and_then(|book| book.raise_slot(slot))
            .ok_or(Drift::new("an ability to learn left its slot"))?;
        self.sync_shard_abilities();
        self.after_learning(entity, learned);
        Ok(())
    }

    /// Whether an entity could put a point into one slot of its book right now, standing or dead.
    pub fn can_learn(&self, entity: Entity, slot: usize) -> bool {
        let hero_level = self.level.get(entity).map_or(1, |level| level.0);
        self.may_learn_directly(entity)
            && self
                .abilities
                .get(entity)
                .is_some_and(|book| book.can_raise(slot, hero_level))
    }

    /// Takes a talent of an entity's tree, when [`World::can_learn_talent`]
    /// allows it.
    pub fn learn_talent(&mut self, entity: Entity, slot: dotaoss_proto::TalentSlot) -> bool {
        self.mark_changed();
        if !self.can_learn_talent(entity, slot) {
            return false;
        }
        let taken = self.take_talent(entity, slot);
        self.heed(taken).is_some()
    }

    /// Takes a talent that can be learned.
    pub fn take_talent(
        &mut self,
        entity: Entity,
        slot: dotaoss_proto::TalentSlot,
    ) -> Result<(), Drift> {
        if self.is_spirit_bear(entity) {
            return self.take_bear_talent(entity, slot);
        }
        let book = self
            .abilities
            .get_mut(entity)
            .ok_or(Drift::new("a unit that learns a talent has no book"))?;
        book.talents = book
            .talents
            .with(slot)
            .ok_or(Drift::new("a talent to learn is on no tree"))?;
        if self.drafted_kits.enabled
            && let Some(hero) = self.hero.get(entity).copied()
        {
            let mut owned: Vec<AbilityId> = book
                .slots
                .iter()
                .map(|s| s.id)
                .filter(|id| !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit)
                .collect();
            if let Some(innate) = hero_def(hero).and_then(|def| def.innate)
                && !owned.contains(&innate)
            {
                owned.push(innate);
            }
            if !dotaoss_core::talent_slot_applies_to_abilities(hero, slot, &owned) {
                let tier_u8 =
                    (slot.index() / 2).min((dotaoss_core::AD_TALENT_GOLD.len() - 1) as u8);
                let bonus_gold = dotaoss_core::AD_TALENT_GOLD[usize::from(tier_u8)];
                let owner_slot = self.owner.get(entity).copied();
                if let Some(seat_idx) = self
                    .seats
                    .iter()
                    .position(|s| s.unit == Some(entity) || Some(s.slot) == owner_slot)
                {
                    let seat_slot = self.seats[seat_idx].slot;
                    if self.drafted_kits.claim_talent_gold(seat_slot, slot.index()) {
                        self.seats[seat_idx].adjust_gold(bonus_gold);
                    }
                }
            }
        }
        if self.carried_level(entity, AbilityId::SUMMON_FAMILIARS) > 0 {
            self.ensure_stats(entity);
            for familiar in self.visage_familiars_of(entity) {
                self.ensure_stats(familiar);
            }
        }
        Ok(())
    }

    /// Whether a talent could be taken right now: the entity's tree has it,
    /// neither it nor (below [`rules::TALENT_SECOND_LEVELS`]) the other of
    /// its tier is taken, and the hero level has reached the one it opens
    /// at. Since Dota 7.40 a talent spends no skill point: "talents are
    /// learned by using their own talent points available at levels 10, 15,
    /// 20, 25, 27, 28, 29, and 30", so the opening levels are the whole
    /// count and no point counter is kept.
    pub fn can_learn_talent(&self, entity: Entity, slot: dotaoss_proto::TalentSlot) -> bool {
        if self.is_spirit_bear(entity) {
            return self.can_learn_bear_talent(entity, slot);
        }
        if !self.may_learn_directly(entity) {
            return false;
        }
        let Some(book) = self.abilities.get(entity) else {
            return false;
        };
        let hero_level = self.level.get(entity).map_or(0, |level| level.0);
        book.has_tree()
            && slot.index() < dotaoss_proto::TalentSlot::COUNT
            && !book.talents.has(slot)
            && hero_level >= dotaoss_core::talent_floor(slot, book.talents)
    }

    /// Spends a skill point on an entity's Attribute Bonus, when
    /// [`World::can_learn_attribute_bonus`] allows it.
    pub fn learn_attribute_bonus(&mut self, entity: Entity) -> bool {
        self.mark_changed();
        if !self.can_learn_attribute_bonus(entity) {
            return false;
        }
        let learned = self.apply_learn_attribute_bonus(entity);
        self.heed(learned).is_some()
    }

    /// Spends a skill point on an Attribute Bonus that can take one ([`World::can_learn_attribute_bonus`]).
    pub fn apply_learn_attribute_bonus(&mut self, entity: Entity) -> Result<(), Drift> {
        let book = self.abilities.get_mut(entity).ok_or(Drift::new(
            "a unit that learns its Attribute Bonus has no book",
        ))?;
        book.raise_attribute_bonus();
        Ok(())
    }

    /// Whether a skill point could go into an entity's Attribute Bonus
    /// right now, see [`AbilityBook::can_learn_attribute_bonus`].
    pub fn can_learn_attribute_bonus(&self, entity: Entity) -> bool {
        if !self.may_learn_directly(entity) {
            return false;
        }
        let hero_level = self.level.get(entity).map_or(0, |level| level.0);
        self.abilities
            .get(entity)
            .is_some_and(|book| book.can_learn_attribute_bonus(hero_level))
    }

    /// Skill points an entity has spent, see [`AbilityBook::points_spent`].
    pub fn points_spent(&self, entity: Entity) -> u8 {
        self.abilities
            .get(entity)
            .map_or(0, AbilityBook::points_spent)
    }
}
