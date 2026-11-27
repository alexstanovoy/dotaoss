//! Items carried and abilities held: what they add, and what they cost.

use bota_core::{
    AllyUse, Berth, Carried, CarriedItem, Catalogue, DisassembleRule, ITEMS, ItemDef,
    MAX_COMPONENTS, Mend, ModifierKind, Pool, PurchaseCarrier, PurchaseContext, Spends,
    clamp_to_map, effect_def, hero_def, item_def, move_towards, place_shop_purchase, purchase_pool,
    rules, shop_access,
};
use bota_proto::{
    AbilityId, Aim, Attribute, EventKind, Fixed, HeroId, Inflictor, ItemId, RejectReason, SlotId,
    Target, Vec2,
};

use crate::game::{
    AbilityBook, AbilityState, BAG_SLOTS, Entity, Event, EventVisibility, Inventory, ItemStack,
    Modifier, Tree, World, in_backpack, in_inventory, in_stash, in_town_portal, wire_id,
};

/// Missing parts, their total price and an atomic placement or refusal.
pub(crate) struct PurchasePlan {
    pub(crate) parts: Vec<ItemId>,
    pub(crate) cost: i32,
    pub(crate) berths: Result<Vec<Berth>, RejectReason>,
}

/// The slots held that cover a list of parts, one slot to each part.
#[derive(Clone, Copy)]
struct Spent {
    slots: [usize; MAX_COMPONENTS],
    len: usize,
}

impl Spent {
    fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots[..self.len].iter().copied()
    }

    fn contains(&self, slot: usize) -> bool {
        self.slots[..self.len].contains(&slot)
    }

    fn min(&self) -> Option<usize> {
        self.iter().min()
    }
}

/// Which of the slots held cover a list of parts, one slot to each part.
///
/// Nothing at all when any part is missing: a build takes every part or none.
/// A recipe of more parts than [`MAX_COMPONENTS`] builds nothing (the
/// catalog's build-time checks keep any row from asking for them).
fn parts_in(held: &[(usize, ItemStack)], parts: &[ItemId]) -> Option<Spent> {
    if parts.len() > MAX_COMPONENTS {
        return None;
    }
    let mut spent = Spent {
        slots: [0; MAX_COMPONENTS],
        len: 0,
    };
    for part in parts {
        let at = held
            .iter()
            .find(|(at, stack)| stack.id == *part && !spent.contains(*at))
            .map(|(at, _)| *at)?;
        spent.slots[spent.len] = at;
        spent.len += 1;
    }
    Some(spent)
}

/// The charges a build takes: a slot, and how many charges of its stack.
#[derive(Clone, Copy)]
struct Taken {
    from: [(usize, u8); MAX_COMPONENTS],
    len: usize,
}

impl Taken {
    fn iter(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        self.from[..self.len].iter().copied()
    }
}

/// Which charges of the stacks held cover a list of parts, one charge to each
/// part, taken from the lowest slots first.
///
/// Nothing at all when any part is missing: a build takes every part or none.
fn charges_in(held: &[(usize, ItemStack)], parts: &[ItemId]) -> Option<Taken> {
    if parts.len() > MAX_COMPONENTS {
        return None;
    }
    let mut taken = Taken {
        from: [(0, 0); MAX_COMPONENTS],
        len: 0,
    };
    for part in parts {
        let (at, _) = held.iter().find(|(at, stack)| {
            let spent = taken
                .iter()
                .find(|(slot, _)| slot == at)
                .map_or(0, |(_, n)| n);
            stack.id == *part && stack.charges > spent
        })?;
        match taken.from[..taken.len]
            .iter_mut()
            .find(|(slot, _)| slot == at)
        {
            Some((_, spent)) => *spent += 1,
            None => {
                taken.from[taken.len] = (*at, 1);
                taken.len += 1;
            }
        }
    }
    Some(taken)
}

/// Builds one charge of `built` out of the charges the pool holds, by the
/// first of its recipes by charges they cover (Dota's
/// `ItemRecipeConsumesCharges`; the lotuses and Royale with Cheese). The
/// charge joins a stack of `built` that has room, or takes the lowest slot
/// the build emptied, or else the first free slot of the container the
/// lowest part sat in; with no room anywhere the build waits. A part that
/// `assemble_once` left out of `held` (somebody else's, for sale, locked
/// against combining) takes no part. True when it built.
fn build_by_charges(
    owner: SlotId,
    tick: u32,
    pool: &mut [&mut Inventory],
    held: &[(usize, ItemStack)],
    built: ItemId,
    def: &ItemDef,
) -> bool {
    for &parts in def.charge_recipes {
        let Some(taken) = charges_in(held, parts) else {
            continue;
        };
        let emptied = |at: usize, count: u8| {
            held.iter()
                .any(|(slot, stack)| *slot == at && stack.charges == count)
        };
        let joins = held
            .iter()
            .find(|(at, stack)| {
                stack.id == built
                    && stack.charges < def.stack_limit
                    && !taken.iter().any(|(slot, _)| slot == *at)
            })
            .map(|(at, _)| *at);
        let freed = taken
            .iter()
            .filter(|&(at, count)| emptied(at, count))
            .map(|(at, _)| at)
            .min();
        let lowest = taken
            .iter()
            .map(|(at, _)| at)
            .min()
            .expect("a build takes a part");
        let free = || {
            let bag = &*pool[lowest / POOL_STRIDE];
            (0..bag.slots.len())
                .find(|&slot| bag.slots[slot].is_none())
                .map(|slot| lowest / POOL_STRIDE * POOL_STRIDE + slot)
        };
        let Some(landing) = joins.or(freed).or_else(free) else {
            continue;
        };
        let mut backpack = pool[lowest / POOL_STRIDE].slots[lowest % POOL_STRIDE]
            .expect("a consumed part")
            .backpack;
        let min_bought = taken
            .iter()
            .filter_map(|(at, _)| pool[at / POOL_STRIDE].slots[at % POOL_STRIDE])
            .map(|part| part.bought_tick)
            .min()
            .unwrap_or(tick);
        for (at, _) in taken.iter() {
            if let Some(part) = pool[at / POOL_STRIDE].slots[at % POOL_STRIDE] {
                backpack.inherit_build(part.backpack);
            }
        }
        for (at, count) in taken.iter() {
            let cell = &mut pool[at / POOL_STRIDE].slots[at % POOL_STRIDE];
            if let Some(stack) = cell {
                stack.charges -= count;
                if stack.charges == 0 {
                    *cell = None;
                }
            }
        }
        let cell = &mut pool[landing / POOL_STRIDE].slots[landing % POOL_STRIDE];
        match cell {
            Some(stack) => {
                stack.charges += 1;
                stack.bought_tick = stack.bought_tick.min(min_bought);
                stack.backpack.inherit(backpack);
            }
            None => {
                let mut stack = ItemStack::granted(built, owner, min_bought, 1);
                stack.backpack = backpack;
                *cell = Some(stack);
            }
        }
        return true;
    }
    false
}

/// Largest slot count a container of an assembly pool may have.
const POOL_STRIDE: usize = 16;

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
    mut receiver: Option<&mut bota_proto::HeroUpgrades>,
) {
    assert!(pool.iter().all(|bag| bag.slots.len() <= POOL_STRIDE));
    // Each build leaves fewer stacks than it took, so the run ends.
    for _ in 0..pool.iter().map(|bag| bag.slots.len()).sum::<usize>() {
        if !assemble_once(catalogue, owner, tick, fell, pool, receiver.as_deref_mut()) {
            break;
        }
    }
}

/// One build of [`assemble_pool`].
fn assemble_once(
    catalogue: Catalogue,
    owner: SlotId,
    tick: u32,
    fell: Option<u32>,
    pool: &mut [&mut Inventory],
    mut receiver: Option<&mut bota_proto::HeroUpgrades>,
) -> bool {
    let held: Vec<(usize, ItemStack)> = pool
        .iter()
        .enumerate()
        .flat_map(|(at, bag)| {
            bag.slots
                .iter()
                .enumerate()
                .filter_map(move |(slot, held)| held.map(|stack| (at * POOL_STRIDE + slot, stack)))
        })
        .filter(|(_, stack)| stack.owner == owner && !stack.for_sale && !stack.locked)
        .collect();
    for (index, def) in ITEMS
        .iter()
        .enumerate()
        .take(usize::from(catalogue.items()))
    {
        let Some((spent, mode)) = def
            .recipes()
            .filter(|recipe| !recipe.by_charges)
            .find_map(|recipe| parts_in(&held, recipe.parts).map(|spent| (spent, recipe.mode)))
        else {
            if build_by_charges(owner, tick, pool, &held, ItemId(index as u16), def) {
                return true;
            }
            continue;
        };
        if let Some(grant) = def
            .permanent
            .filter(|grant| grant.on == bota_core::UpgradeOn::Assemble)
        {
            if !receiver
                .as_deref_mut()
                .is_some_and(|receiver| grant.upgrade.grant(receiver))
            {
                continue;
            }
            for at in spent.iter() {
                pool[at / POOL_STRIDE].slots[at % POOL_STRIDE] = None;
            }
            return true;
        }
        let Some(landing) = spent.min() else {
            continue;
        };
        // A build that holds charges takes over whatever its parts held.
        let cast_charges = held
            .iter()
            .filter(|(at, _)| spent.contains(*at))
            .filter(|(_, stack)| item_def(stack.id).is_some_and(|part| part.cast_charges > 0))
            .map(|(_, stack)| stack.charges)
            .sum::<u8>()
            .max(def.charges)
            .min(def.cast_charges);
        let death_charges = held
            .iter()
            .filter(|(at, _)| spent.contains(*at))
            .filter(|(_, stack)| item_def(stack.id).is_some_and(|part| part.death_charge.is_some()))
            .map(|(_, stack)| stack.charges)
            .fold(0u8, u8::saturating_add);
        let mut backpack = held
            .iter()
            .find(|(at, _)| *at == landing)
            .expect("a consumed part lands the build")
            .1
            .backpack;
        for (_, part) in held.iter().filter(|(at, _)| spent.contains(*at)) {
            backpack.inherit_build(part.backpack);
        }
        let passive_wait = held
            .iter()
            .filter(|(at, _)| spent.contains(*at))
            .map(|(_, part)| part.passive_wait)
            .max()
            .unwrap_or(0);
        let bought_tick = held
            .iter()
            .filter(|(at, _)| spent.contains(*at))
            .map(|(_, part)| part.bought_tick)
            .min()
            .unwrap_or(tick);
        let built = ItemStack {
            active: true,
            passive_wait,
            level: 1,
            id: ItemId(index as u16),
            charges: if def.cast_charges > 0 {
                cast_charges
            } else if def.death_charge.is_some() {
                death_charges
            } else {
                def.charges
            },
            cooldown: if def.attack_break.is_some() {
                passive_wait
            } else {
                0
            },
            mute: 0,
            mode,
            bought_tick,
            touched: true,
            owner,
            for_sale: false,
            free_charges: 0,
            sentries: 0,
            sentry_active: false,
            locked: false,
            disassemble_until: match def.disassemble {
                DisassembleRule::Window if fell.is_none_or(|fell| bought_tick >= fell) => {
                    tick + rules::DISASSEMBLY_WINDOW_TICKS
                }
                DisassembleRule::Window | DisassembleRule::Always | DisassembleRule::Never => 0,
            },
            life: 0,
            rune: None,
            backpack,
            recharge_left: 0,
        };
        let mut empty_landing: Option<usize> = None;
        for at in spent.iter() {
            let slot = &mut pool[at / POOL_STRIDE].slots[at % POOL_STRIDE];
            let keep_stack = slot.as_ref().is_some_and(|st| {
                item_def(st.id).is_some_and(|p| p.stack_limit > 0) && st.charges > 1
            });
            if keep_stack && let Some(st) = slot.as_mut() {
                st.charges -= 1;
                st.free_charges = st.free_charges.min(st.charges);
            } else {
                *slot = None;
                empty_landing = Some(empty_landing.map_or(at, |best| best.min(at)));
            }
        }
        let target_slot = if pool[landing / POOL_STRIDE].slots[landing % POOL_STRIDE].is_none() {
            landing
        } else {
            empty_landing.unwrap_or(landing)
        };
        pool[target_slot / POOL_STRIDE].slots[target_slot % POOL_STRIDE] = Some(built);
        return true;
    }
    false
}

/// The slots a hero of this kind carries, all unlearned.
pub fn hero_kit(hero: HeroId) -> AbilityBook {
    let carried = hero_def(hero).map_or(&[] as &[AbilityId], |def| def.abilities);
    let tree = hero_def(hero).and_then(|def| def.talents);
    let talent_keys = if tree.is_none() {
        bota_core::hero_talent_keys(hero)
    } else {
        None
    };
    let mut book = AbilityBook {
        tree,
        talent_keys,
        talents: bota_proto::Talents::default(),
        attribute_bonus: 0,
        free_levels: 0,
        edda_skill: None,
        slots: carried
            .iter()
            .chain(carried.iter().flat_map(|&parent| {
                bota_core::linked_sub_abilities(parent)
                    .iter()
                    .filter(|&&child| {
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
///
/// Only what sits in the inventory proper counts; what is in the backpack is
/// carried inert, and so is a muted stack. Of the boots carried only the
/// fastest counts, and of the laces only the fastest, the two added up. A
/// `ranged` carrier wears what an item adds to one.
pub fn carried_bonus(inventory: &Inventory, ranged: bool) -> Carried {
    carried_bonus_for(inventory, ranged, false)
}

/// Illusions keep breakable passives dormant.
pub fn carried_bonus_for(inventory: &Inventory, ranged: bool, illusion: bool) -> Carried {
    carried_bonus_for_holder(inventory, ranged, illusion, None)
}

/// Carried item stats for a holder slot, skipping muted original Rapiers.
pub fn carried_bonus_for_holder(
    inventory: &Inventory,
    ranged: bool,
    illusion: bool,
    holder: Option<SlotId>,
) -> Carried {
    carried_bonus_for_holder_neutral(inventory, ranged, illusion, holder, false)
}

/// Carried item stats including neutral-slot modifiers (Stonefeather Satchel toggle,
/// Enchanter's Bauble enchantment amplification, and Divine Regalia broken state).
pub(crate) fn carried_bonus_for_holder_neutral(
    inventory: &Inventory,
    ranged: bool,
    illusion: bool,
    holder: Option<SlotId>,
    regalia_broken: bool,
) -> Carried {
    use super::neutral_items_rt::{
        DIVINE_REGALIA, ENCHANTERS_BAUBLE, STONEFEATHER_SATCHEL, scale_enchantment_carried,
        stonefeather_bonus,
    };
    let bauble = inventory
        .neutral
        .as_ref()
        .filter(|n| n.artifact.id == ENCHANTERS_BAUBLE && !illusion)
        .map(|n| (n.artifact.level, n.enchantment.level));
    let stonefeather = inventory
        .neutral
        .as_ref()
        .filter(|n| n.artifact.id == STONEFEATHER_SATCHEL)
        .map(|n| n.artifact.active);
    let neutral = inventory
        .neutral
        .iter()
        .flat_map(|slot| [&slot.artifact, &slot.enchantment])
        .filter(|stack| !(regalia_broken && stack.id == DIVINE_REGALIA))
        .filter(|stack| {
            !(bauble.is_some()
                && inventory
                    .neutral
                    .as_ref()
                    .is_some_and(|n| stack.id == n.enchantment.id))
        });
    let mut total = bota_core::carried_bonus(
        inventory
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|stack| stack.mute == 0 && !super::item_wave_e::rapier_muted_for(holder, stack))
            .chain(neutral)
            .map(|stack| CarriedItem {
                id: stack.id,
                level: stack.level,
                charges: stack.charges,
                passive: stack.passive_wait == 0 && !illusion,
                mode: stack.mode,
            }),
        ranged,
    );
    if let Some(active) = stonefeather {
        let sf = stonefeather_bonus(active);
        total.flat_move_speed += sf.flat_move_speed;
        total.armor += sf.armor;
        total.knockback_resist_bp =
            bota_core::resist_both(total.knockback_resist_bp, sf.knockback_resist_bp);
    }
    if let (Some((art_lvl, ench_lvl)), Some(n)) = (bauble, inventory.neutral.as_ref())
        && let Some(def) = item_def(n.enchantment.id)
    {
        let raw = *def.carried_at(ranged, n.enchantment.level);
        let scaled = scale_enchantment_carried(raw, art_lvl, ench_lvl);
        // Merge scaled enchantment stats on top of base carried total.
        total.attributes += scaled.attributes;
        total.move_speed = total.move_speed.max(scaled.move_speed);
        total.flat_move_speed += scaled.flat_move_speed;
        total.move_speed_pct += scaled.move_speed_pct;
        total.damage += scaled.damage;
        total.base_damage_pct += scaled.base_damage_pct;
        total.attack_speed += scaled.attack_speed;
        total.armor += scaled.armor;
        total.hp += scaled.hp;
        total.hp_pct += scaled.hp_pct;
        total.mana += scaled.mana;
        total.mana_pct += scaled.mana_pct;
        total.hp_regen += scaled.hp_regen;
        total.mana_regen += scaled.mana_regen;
        total.evasion = total.evasion.or(scaled.evasion);
        total.magic_resist_bp =
            bota_core::resist_both(total.magic_resist_bp, scaled.magic_resist_bp);
        total.lifesteal_pct += scaled.lifesteal_pct;
        total.spell_lifesteal_pct += scaled.spell_lifesteal_pct;
        total.restoration_amp_bp =
            bota_core::amp_both(total.restoration_amp_bp, scaled.restoration_amp_bp);
        total.spell_amp_pct += scaled.spell_amp_pct;
        total.status_resist_bp =
            bota_core::resist_both(total.status_resist_bp, scaled.status_resist_bp);
        total.mana_cost_cut_bp =
            bota_core::resist_both(total.mana_cost_cut_bp, scaled.mana_cost_cut_bp);
        total.cast_speed_pct += scaled.cast_speed_pct;
        total.cast_range_bonus += scaled.cast_range_bonus;
        total.cooldown_cut_bp =
            bota_core::resist_both(total.cooldown_cut_bp, scaled.cooldown_cut_bp);
        total.melee_range += scaled.melee_range;
        total.ranged_range += scaled.ranged_range;
        total.night_vision += scaled.night_vision;
        total.max_hp_regen_bp += scaled.max_hp_regen_bp;
        total.bonus_gpm += scaled.bonus_gpm;
        total.primary_stat += scaled.primary_stat;
        total.primary_stat_universal += scaled.primary_stat_universal;
        total.bonus_potency_pct += scaled.bonus_potency_pct;
        total.debuff_amp_pct += scaled.debuff_amp_pct;
        total.attack_magic_damage += scaled.attack_magic_damage;
        total.incoming_damage_pct += scaled.incoming_damage_pct;
        total.bat_reduce_pct += scaled.bat_reduce_pct;
        total.intelligence_pct += scaled.intelligence_pct;
        total.vision_reduce_pct += scaled.vision_reduce_pct;
        total.knockback_resist_bp =
            bota_core::resist_both(total.knockback_resist_bp, scaled.knockback_resist_bp);
    }
    total
}

/// Advances a slot's passive charge recharge by one tick. Returns `true` when a charge was gained.
fn tick_slot_charge(stack: &mut ItemStack, max_charges: u8, period: u16) -> bool {
    if stack.charges >= max_charges {
        stack.recharge_left = 0;
        return false;
    }
    if stack.recharge_left == 0 {
        stack.recharge_left = period;
    }
    stack.recharge_left -= 1;
    if stack.recharge_left == 0 {
        stack.charges = stack.charges.saturating_add(1).min(max_charges);
        if stack.charges < max_charges {
            stack.recharge_left = period;
        }
        return true;
    }
    false
}

impl World {
    /// Reconcile residence independently of how a stack arrived (purchase,
    /// courier, ground pickup, assembly or a swap). A later order in the same
    /// tick sees the first entry too.
    pub(crate) fn track_backpack(&mut self, unit: Entity) {
        let hero = self
            .seats
            .iter()
            .find(|seat| seat.unit == Some(unit))
            .map(|seat| seat.slot);
        let Some(bag) = self.inventory.get_mut(unit) else {
            return;
        };
        for (slot, stack) in bag.slots.iter_mut().enumerate() {
            let Some(stack) = stack else { continue };
            if let Some(hero) = hero.filter(|_| in_backpack(slot)) {
                stack.backpack.enter(hero, self.tick);
            } else {
                stack.backpack.leave();
            }
        }
    }

    /// Runs down ability and item cooldowns, inactivity, and timed modifiers,
    /// including the waits of dead heroes.
    pub fn tick_gear(&mut self) {
        let half_rate_tick = (self.tick & 1) == 0;
        for seat in self.seats.iter_mut() {
            seat.item_clocks.retain_mut(|(_, left)| {
                *left = left.saturating_sub(1);
                *left > 0
            });
            for stack in seat.stash.slots.iter_mut().flatten() {
                let paused = item_def(stack.id).is_some_and(|def| def.cooldown_in_inventory);
                if !paused && half_rate_tick {
                    stack.cooldown = stack.cooldown.saturating_sub(1);
                }
            }
            seat.stash.lapse();
        }
        self.lapse_loot();
        let mut expired = Vec::new();
        let mut delayed = Vec::new();
        let mut consecrated_speed: Vec<(Entity, u8, u32)> = Vec::new();
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            self.tick_expiring_item_intervals(entity);
            let at_shop = self.at_any_shop(entity);
            let allow_cd_tick = self.time_dilation_allows_cd_tick(entity);
            if allow_cd_tick && let Some(book) = self.abilities.get_mut(entity) {
                for slot in book.slots.iter_mut() {
                    slot.cooldown = slot.cooldown.saturating_sub(1);
                }
            }
            let hero = self.kind.get(entity) == Some(&bota_proto::UnitKind::Hero);
            let real_hero = self.is_real_hero(entity);
            let alive = self.alive(entity);
            let cd_rate = self
                .stats
                .get(entity)
                .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
            let entity_pos = self.pos(entity);
            let entity_team = self.team.get(entity).copied();
            // Pre-check if any active inventory item has proximity cooldown acceleration.
            let prox_info: Option<(i32, i32)> = self.inventory.get(entity).and_then(|bag| {
                bag.slots
                    .iter()
                    .take(rules::INVENTORY_SLOTS)
                    .flatten()
                    .find_map(|stack| {
                        (stack.cooldown > 0 && stack.mute == 0)
                            .then(|| item_def(stack.id)?.proximity_cooldown)
                            .flatten()
                            .map(|p| (p.radius, p.accel_pct))
                    })
            });
            let enemy_hero_close = prox_info.is_some_and(|(radius, _)| {
                let (Some(at), Some(side)) = (entity_pos, entity_team) else {
                    return false;
                };
                let reach = rules::units(radius);
                entities.iter().copied().any(|other| {
                    other != entity
                        && self.alive(other)
                        && self.kind.get(other) == Some(&bota_proto::UnitKind::Hero)
                        && self.team.get(other).is_some_and(|&t| t != side)
                        && self.pos(other).is_some_and(|p| p.within(at, reach))
                })
            });
            if let Some(bag) = self.inventory.get_mut(entity) {
                let tp_slot = bag.slots.len();
                for (slot, held) in bag
                    .slots
                    .iter_mut()
                    .chain(bag.town_portal.iter_mut())
                    .enumerate()
                {
                    let Some(stack) = held else {
                        continue;
                    };
                    let def = item_def(stack.id);
                    let active_slot = hero && (in_inventory(slot) || slot == tp_slot);
                    let paused = def.is_some_and(|def| def.cooldown_in_inventory)
                        && !(hero && in_inventory(slot));
                    if !paused && (active_slot || half_rate_tick) {
                        let extra = if enemy_hero_close
                            && in_inventory(slot)
                            && stack.mute == 0
                            && let Some(prox) = def.and_then(|d| d.proximity_cooldown)
                        {
                            let a = u64::from(prox.accel_pct.max(0) as u32);
                            let now = u64::from(self.tick) * a / 100;
                            let prev = u64::from(self.tick.saturating_sub(1)) * a / 100;
                            now.saturating_sub(prev) as u32
                        } else {
                            0
                        };
                        stack.cooldown = stack.cooldown.saturating_sub(1 + extra);
                    }
                    // Slot-owned passive charge recharge (Hand of Midas, Holy Locket, Consecrated Wraps):
                    // 1x in active inventory slots, 0.5x in backpack slots (never reset on swap).
                    if real_hero
                        && (in_inventory(slot) || (in_backpack(slot) && half_rate_tick))
                        && let Some(def) = def
                    {
                        if let bota_core::UseSpec::HolyLocket(spec) = def.effect {
                            if alive && spec.recharge_ticks > 0 {
                                let period =
                                    spec.recharge_ticks.clamp(1, u32::from(u16::MAX)) as u16;
                                tick_slot_charge(stack, def.cast_charges, period);
                            }
                        } else if let Some(cb) = def.charge_barrier {
                            if alive && cb.recharge_ticks > 0 {
                                let period = cb.recharge_ticks.clamp(1, u32::from(u16::MAX)) as u16;
                                if tick_slot_charge(stack, cb.max_charges, period)
                                    && in_inventory(slot)
                                    && stack.mute == 0
                                {
                                    consecrated_speed.push((
                                        entity,
                                        cb.move_speed_pct,
                                        cb.duration_ticks,
                                    ));
                                }
                            }
                        } else if def.max_charges > 0 && def.charge_restore_ticks > 0 {
                            let period =
                                bota_core::cooldown_after(def.charge_restore_ticks, cd_rate)
                                    .clamp(1, u32::from(u16::MAX))
                                    as u16;
                            tick_slot_charge(stack, def.max_charges, period);
                        }
                    }
                    stack.mute = if at_shop {
                        0
                    } else {
                        stack.mute.saturating_sub(1)
                    };
                }
                if let Some(neutral) = bag.neutral.as_mut() {
                    let water_extra = if neutral.artifact.id
                        == super::neutral_items_rt::MANA_DRAUGHT
                        && neutral.artifact.cooldown > 0
                        && entity_pos.is_some_and(|p| self.ground.water(p))
                        && let Some(def) = item_def(neutral.artifact.id)
                    {
                        let accel = u64::from(def.value_int("water_acceleration").max(0) as u32);
                        let now = u64::from(self.tick) * accel / 100;
                        let prev = u64::from(self.tick.saturating_sub(1)) * accel / 100;
                        now.saturating_sub(prev) as u32
                    } else {
                        0
                    };
                    neutral.artifact.cooldown =
                        neutral.artifact.cooldown.saturating_sub(1 + water_extra);
                    neutral.enchantment.cooldown = neutral.enchantment.cooldown.saturating_sub(1);
                }
                bag.lapse_with(|stack| expired.push((entity, stack)));
            }
            let mut lapsed = false;
            let pause_dilation =
                !self.faceless_void.chronospheres.is_empty() && self.time_dilation_paused(entity);
            if let Some(on_it) = self.modifiers.get_mut(entity) {
                for held in &mut on_it.0 {
                    if pause_dilation
                        && held.kind.effect_id() == bota_proto::EffectId::TIME_DILATION_SLOW
                    {
                        continue;
                    }
                    held.ticks_left = held.ticks_left.map(|left| left.saturating_sub(1));
                    let over = held.ticks_left == Some(0);
                    if over
                        && let bota_core::ModifierKind::DelayedSpell { ability, level } = held.kind
                    {
                        delayed.push((entity, ability, level));
                    }
                    lapsed |= over
                        && effect_def(held.kind.effect_id()).is_some_and(|def| def.ends_its_wearer);
                }
            }
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Expired, |held| {
                held.ticks_left == Some(0)
            });
            if lapsed {
                self.lapsed_lives.push(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
        for (entity, move_pct, duration_ticks) in consecrated_speed {
            self.put_modifier(
                entity,
                Modifier::new(
                    ModifierKind::ConsecratedSpeed { move_pct },
                    Some(entity),
                    Some(Inflictor::Item(ItemId::CONSECRATED_WRAPS)),
                    Some(duration_ticks),
                ),
            );
        }
        for (entity, ability, level) in delayed {
            self.finish_delayed_spell(entity, ability, level);
        }
        for (entity, stack) in expired {
            self.recover_expired_item(entity, stack.id);
        }
        self.tick_teleports();
    }

    /// Runs down the life of an item lying on the ground, and takes away one that has run out.
    fn lapse_loot(&mut self) {
        let lying: Vec<Entity> = self
            .entities
            .iter()
            .filter(|entity| {
                self.loot
                    .get(*entity)
                    .is_some_and(|loot| loot.0.life > 0 || loot.0.passive_wait > 0)
            })
            .collect();
        for entity in lying {
            let gone = self.loot.get_mut(entity).is_some_and(|loot| {
                loot.0.passive_wait = loot.0.passive_wait.saturating_sub(1);
                if loot.0.life == 0 {
                    return false;
                }
                loot.0.life -= 1;
                loot.0.life == 0
            });
            if gone {
                self.loot.remove(entity);
                self.despawn(entity);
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
        for seat in 0..self.seats.len() {
            for carrier in [self.seats[seat].unit, self.seats[seat].courier]
                .into_iter()
                .flatten()
            {
                self.track_backpack(carrier);
                if let Some(bag) = self.inventory.get_mut(carrier) {
                    bag.combine_wards();
                }
            }
            let (catalogue, owner, tick) = (self.catalogue, self.seats[seat].slot, self.tick);
            let dead = self.seats[seat].dead();
            let fell = dead.then_some(self.seats[seat].fell);
            if let Some(bag) = self.seats[seat]
                .courier
                .and_then(|courier| self.inventory.get_mut(courier))
            {
                assemble_pool(catalogue, owner, tick, fell, &mut [bag], None);
            }
            let stash_in_reach = self.seats[seat].unit.is_some_and(|unit| self.at_shop(unit));
            let seat_state = &mut self.seats[seat];
            let stash = &mut seat_state.stash;
            let hero = seat_state
                .unit
                .and_then(|unit| self.inventory.get_mut(unit));
            match hero {
                Some(hero) if stash_in_reach || dead => {
                    assemble_pool(
                        catalogue,
                        owner,
                        tick,
                        fell,
                        &mut [hero, stash],
                        Some(&mut seat_state.upgrades),
                    );
                }
                Some(hero) => {
                    assemble_pool(
                        catalogue,
                        owner,
                        tick,
                        fell,
                        &mut [hero],
                        Some(&mut seat_state.upgrades),
                    );
                    assemble_pool(catalogue, owner, tick, fell, &mut [stash], None);
                }
                None => {
                    assemble_pool(catalogue, owner, tick, fell, &mut [stash], None);
                }
            }
        }
    }

    /// Whether the seat already holds the upgrade the item grants, so that buying it again is refused.
    pub(crate) fn upgrade_purchase_restricted(
        &self,
        seat: &crate::game::Seat,
        item: ItemId,
    ) -> bool {
        item_def(item)
            .and_then(|def| def.permanent)
            .is_some_and(|grant| {
                grant.upgrade != bota_core::HeroUpgrade::MoonShard
                    && grant.upgrade.held(seat.upgrades)
            })
    }

    /// The upgrades of the seat whose hero this is (or whose Scepter Strong Illusion this is);
    /// none for any other unit.
    pub(crate) fn upgrades_of(&self, hero: Entity) -> bota_proto::HeroUpgrades {
        if let Some(seat) = self.seats.iter().find(|seat| seat.unit == Some(hero)) {
            return seat.upgrades;
        }
        if self.is_vengeance_illusion(hero)
            && let Some(owner) = self.illusion.get(hero).map(|ill| ill.owner())
            && let Some(seat) = self.seats.iter().find(|seat| seat.unit == Some(owner))
        {
            return seat.upgrades;
        }
        bota_proto::HeroUpgrades::default()
    }

    /// Whether the hero has a Scepter effect: the consumed blessing, or the item in an active slot.
    pub(crate) fn has_scepter(&self, hero: Entity) -> bool {
        self.upgrades_of(hero).scepter_blessing
            || self.inventory.get(hero).is_some_and(|bag| {
                bag.slots
                    .iter()
                    .take(rules::INVENTORY_SLOTS)
                    .flatten()
                    .any(|stack| stack.id == bota_core::SCEPTER_ITEM && stack.mute == 0)
            })
    }

    /// Effective upgrades of `hero`, including an active Aghanim's Scepter in inventory.
    pub(crate) fn effective_upgrades_of(&self, hero: Entity) -> bota_proto::HeroUpgrades {
        bota_proto::HeroUpgrades {
            shard: self.has_shard(hero),
            scepter_blessing: self.has_scepter(hero),
            moon_shard: self.upgrades_of(hero).moon_shard,
        }
    }

    /// Whether the hero has consumed an Aghanim's Shard.
    pub(crate) fn has_shard(&self, hero: Entity) -> bool {
        self.upgrades_of(hero).shard
    }

    /// Grants the upgrade to the hero's seat; false when the hero has no seat or the seat already holds it.
    pub(crate) fn grant_upgrade_on(
        &mut self,
        hero: Entity,
        upgrade: bota_core::HeroUpgrade,
    ) -> bool {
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
    /// [`bota_core::place_shop_purchase`] is the same rule a client asks.
    pub fn buy(&mut self, slot: SlotId, item: ItemId, events: &mut Vec<Event>) -> bool {
        let Some(index) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        let unit = self.seats[index].unit;
        if self.catalogue.sold(item).is_none()
            || self.upgrade_purchase_restricted(&self.seats[index], item)
        {
            return false;
        }
        let Some(plan) = self.purchase_plan(slot, item) else {
            return false;
        };
        if !self.purchase_in_stock(self.seats[index].team, &plan.parts) {
            return false;
        }
        let Ok(berths) = plan.berths else {
            return false;
        };
        if self.seats[index].gold < plan.cost {
            return false;
        }
        let Some(stacks) = plan
            .parts
            .iter()
            .map(|part| ItemStack::bought(*part, slot, self.tick))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        for (bought, berth) in stacks.into_iter().zip(berths) {
            match berth {
                Berth::Consumed => {
                    let upgrade = item_def(bought.id)
                        .and_then(|def| def.permanent)
                        .expect("an immediately consumed purchase has an upgrade");
                    assert!(upgrade.upgrade.grant(&mut self.seats[index].upgrades));
                }
                Berth::Bag(at) => self
                    .inventory
                    .get_mut(unit.expect("a bag berth is the hero's"))
                    .expect("a bag berth is a bag")
                    .put_in(at, bought),
                Berth::Stash(at) => self.seats[index].stash.put_in(at, bought),
                Berth::Courier(at) => self
                    .inventory
                    .get_mut(
                        self.seats[index]
                            .courier
                            .expect("a courier berth has a courier"),
                    )
                    .expect("a courier berth has a bag")
                    .put_in(at, bought),
            }
        }
        self.finish_purchase(index, item, plan.cost, &plan.parts, events);
        true
    }

    /// Resolves each part's shop access and storage before changing the world.
    pub(crate) fn purchase_plan(&self, slot: SlotId, item: ItemId) -> Option<PurchasePlan> {
        let seat = self.seats.iter().position(|seat| seat.slot == slot)?;
        let unit = self.seats[seat].unit;
        item_def(item)?;
        let parts = self.missing_parts(seat, unit, item);
        let cost = parts
            .iter()
            .map(|part| item_def(*part).map(|def| def.cost))
            .sum::<Option<i32>>()?;
        let cost = if self.map.free_purchases { 0 } else { cost };
        let context = PurchaseContext {
            hero: self.purchase_carrier(unit),
            courier: self.purchase_carrier(self.seats[seat].courier),
            stash: self.seats[seat].stash.shelf(),
            universal_shop: self.map.universal_shop,
            respawning: self.seats[seat].dead() && self.seats[seat].reincarnating_at.is_none(),
        };
        let berths = place_shop_purchase(slot, &parts, &context);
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
                if self.kind.get(unit) == Some(&bota_proto::UnitKind::Courier) {
                    bota_core::courier_shop_access(self.map, pos, hull.bound)
                } else {
                    shop_access(self.map, pos, hull.bound)
                }
            })
            .unwrap_or_default();
        Some(PurchaseCarrier {
            bag: self.inventory.get(unit)?.shelf(),
            shops,
        })
    }

    /// Pays for a completed purchase, takes it off the shelf, and emits its
    /// team-visible event.
    fn finish_purchase(
        &mut self,
        seat: usize,
        item: ItemId,
        price: i32,
        parts: &[ItemId],
        events: &mut Vec<Event>,
    ) {
        assert!(!parts.is_empty(), "a purchase must place at least one part");
        debug_assert!(price >= 0 && self.seats[seat].gold >= price);
        self.seats[seat].spend_gold(price);
        for part in parts {
            self.take_from_stock(self.seats[seat].team, *part);
        }
        events.push(Event::Fact {
            kind: EventKind::ItemBought {
                slot: self.seats[seat].slot,
                item,
            },
            visible_to: EventVisibility::OneTeam(self.seats[seat].team),
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    /// What a seat still has to buy for one item to be had.
    ///
    /// An item bought whole is the whole of the answer, held already or not:
    /// asking for a second one buys a second one. One that is built answers
    /// with the parts it lacks, each of those asked the same question in turn,
    /// so a part that is itself built is bought as its own parts. A part
    /// already waiting in the bag, the stash or on the courier is spent on the build and so is
    /// bought no second time. Of several recipes the cheapest is bought, and parts waiting
    /// apart that already make a copy are that copy, see [`bota_core::purchase_parts`].
    /// While the hero lies dead, what it carries counts as held, as in Dota.
    fn missing_parts(&self, seat: usize, unit: Option<Entity>, item: ItemId) -> Vec<ItemId> {
        let bag = unit.and_then(|unit| self.inventory.get(unit));
        let held = purchase_pool(
            self.seats[seat].slot,
            bag.into_iter()
                .flat_map(|bag| bag.slots.iter().take(BAG_SLOTS).flatten())
                .chain(self.seats[seat].stash.slots.iter().flatten())
                .chain(
                    self.seats[seat]
                        .courier
                        .and_then(|courier| self.inventory.get(courier))
                        .into_iter()
                        .flat_map(|bag| bag.slots.iter().flatten()),
                ),
        );
        let primary = match unit {
            Some(unit) => self.def.get(unit).and_then(|kind| kind.0.primary),
            None => bota_core::hero_def(self.seats[seat].hero).and_then(|hero| hero.unit.primary),
        };
        bota_core::purchase_parts(item, &held, primary)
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
        if !bota_core::can_use_item_slot(slot, def)
            || !control.allows(bota_core::control::Act::Item)
            || (def.behavior.has(bota_core::Behavior::ROOT_DISABLES) && !control.allows_teleport())
        {
            return false;
        }
        if stack.id == bota_core::SCEPTER_ITEM
            && matches!(target, Target::Unit(_))
            && self.carried_level(entity, bota_proto::AbilityId::GOBLINS_GREED) > 0
            && !self.broken(entity)
        {
            return self.try_gift_scepter(entity, slot, target);
        }
        if self.usable(entity, &stack, def).is_err() {
            return false;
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
        {
            return false;
        }
        let cost = self.item_mana_cost(entity, stack.id);
        if !self.use_effect(entity, slot, (stack.id, def), target) {
            return false;
        }
        self.end_mischief(entity);
        self.pay_for_use(entity, slot, &stack, def, cost);
        self.on_item_cast_ogre_magi(entity, stack.id, target);
        if stack.rune.is_none() && !def.behavior.has(bota_core::Behavior::IGNORE_INVISIBLE) {
            self.break_vendetta(entity);
        }
        if def.behavior.has(bota_core::Behavior::UNIT_TARGET) {
            self.with_soulbind_copy(entity, target, |world, partner| {
                world.use_effect(entity, slot, (stack.id, def), partner);
            });
        }
        self.encore_repeat_item(entity, (stack.id, def), target);
        true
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
    ) {
        if cost > 0
            && !self.pay_blood_magic_cost(entity, cost)
            && let Some(pool) = self.mana.get_mut(entity)
        {
            pool.mana -= Fixed::from_int(cost);
            self.consume_temp_mana(entity, cost);
            self.on_mana_spent_nether_ward(entity, cost);
            self.on_mana_spent_largo(entity, cost);
        }
        if def.health_cost > 0
            && let Some(pool) = self.health.get_mut(entity)
        {
            pool.hp = (pool.hp - Fixed::from_int(def.health_cost)).max(Fixed::ONE);
        }
        let cooldown = self.item_cooldown(entity, used.id);
        let waits_as = def.wait_key.unwrap_or(used.id);
        if def.shared_wait {
            self.owe_wait(entity, waits_as, cooldown);
        } else if let Some(bag) = self.inventory.get_mut(entity) {
            // Every other stack the unit holds that waits as this one waits as long: an identical
            // item, or one naming the same `AbilitySharedCooldown` (Dota: identical items share
            // their cooldown; the Magic Stick and the Magic Wand share "magicwand").
            for stack in bag.every_stack_mut() {
                let waits_with = item_def(stack.id).and_then(|other| other.wait_key);
                if waits_with.unwrap_or(stack.id) == waits_as {
                    stack.cooldown = stack.cooldown.max(cooldown);
                }
            }
        }
        if let Some(bag) = self.inventory.get_mut(entity)
            && let Some(stack) = bag.usable_stack_mut(slot)
        {
            stack.cooldown = if def.shared_wait { 0 } else { cooldown };
            stack.touched = true;
            stack.disassemble_until = 0;
            // A use that lets a rune out spent nothing: the rune refilled it.
            let spends = if used.rune.is_some() {
                Spends::Nothing
            } else {
                def.spends
            };
            stack.charges = match spends {
                Spends::Nothing => stack.charges,
                Spends::One => stack.charges.saturating_sub(1),
                Spends::All => 0,
            };
            // What gains charges again is kept when the last one goes;
            // what does not is gone with it (never empties the neutral slot).
            if stack.charges == 0
                && def.cast_charges == 0
                && !def.kept_empty
                && spends != Spends::Nothing
                && let Some(held) = bag.slot_mut(slot)
            {
                *held = None;
                if def.permanent.is_some() {
                    self.refresh_stats_of(entity);
                }
            }
        }
    }

    /// Whether a unit may use a stack at all: one just out of the backpack
    /// does nothing until it has woken up, a passive has no use, and an
    /// illusion uses nothing. The aim of its use when it may. The order's
    /// check and the use itself both read this, and [`World::ready`].
    pub(crate) fn usable(
        &self,
        unit: Entity,
        stack: &ItemStack,
        def: &ItemDef,
    ) -> Result<Aim, RejectReason> {
        if def.permanent.is_some_and(|grant| {
            grant.on == bota_core::UpgradeOn::Use
                && grant.upgrade != bota_core::HeroUpgrade::MoonShard
                && self
                    .seats
                    .iter()
                    .find(|seat| seat.unit == Some(unit))
                    .is_none_or(|seat| grant.upgrade.held(seat.upgrades))
        }) {
            return Err(RejectReason::ItemRestricted);
        }
        let aim = if stack.id == ItemId::CHAINMAIL && self.can_consume_chainmail(unit) {
            Some(Aim::Unit)
        } else {
            def.aim
        };
        bota_core::item_usability(aim, stack.mute, self.wears_illusion(unit))
    }

    /// Whether a usable stack is ready: its cooldown and any wait it shares
    /// are over, unless it is given away, which waits for nothing, and it
    /// holds a charge, unless it holds a rune, which it lets out for none.
    pub(crate) fn ready(
        &self,
        unit: Entity,
        stack: &ItemStack,
        def: &ItemDef,
        gives: bool,
    ) -> Result<(), RejectReason> {
        bota_core::item_readiness(
            stack.cooldown > 0
                || (def.shared_wait && self.owes_wait(unit, def.wait_key.unwrap_or(stack.id))),
            gives,
            def.charges > 0 || def.cast_charges > 0 || def.death_charge.is_some(),
            stack.charges,
            stack.rune.is_some(),
        )
    }

    /// Whether a unit holds less mana than a use of the item costs it.
    pub(crate) fn short_of_mana_for(&self, unit: Entity, id: ItemId) -> bool {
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
        let Some(on) = self.mana_receiver(user, target) else {
            return false;
        };
        if !self.alive(user) || !self.alive(on) {
            return false;
        }
        let (Some(stats), Some(pool)) = (self.stats.get(on), self.mana.get(on)) else {
            return false;
        };
        stats.max_mana > Fixed::ZERO && pool.mana >= Fixed::ZERO && pool.mana < stats.max_mana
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
        if amount <= 0 || !self.can_replenish_mana(user, target) {
            return false;
        }
        let on = self
            .mana_receiver(user, target)
            .expect("validated mana receiver");
        if on != user && !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        if !self.is_debuff_immune(on)
            && self.has_effect(on, bota_proto::EffectId::EMPOWERED_MANA_BREAK_DEBUFF)
        {
            return true;
        }
        let maximum = self
            .stats
            .get(on)
            .expect("validated mana capacity")
            .max_mana;
        let pool = self.mana.get_mut(on).expect("validated mana pool");
        let restored = pool.restore(Fixed::from_int(amount), maximum).to_int();
        if restored > 0 {
            self.tell_healed((user, with), on, 0, restored);
        }
        true
    }

    /// Gives one charge of the stack in a slot to an allied unit within `range`: one ward of a
    /// stack or of the kind a dispenser is switched to, or the `item` the stack makes (a Tango
    /// leaves a Tango (Shared)). What the ally's bag cannot take lies at its feet, as in Dota.
    pub fn give_one(
        &mut self,
        user: Entity,
        slot: usize,
        to: bota_proto::EntityId,
        (range, item): (i32, Option<ItemId>),
    ) -> bool {
        let Some(to) = self.of_wire(to) else {
            return false;
        };
        if to == user
            || !self.alive(to)
            || self.team.get(to) != self.team.get(user)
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
        let (restored, refilled) = self.refill_pools(on, on, hp, mana);
        if restored > 0 || refilled > 0 {
            self.tell_healed((on, with), on, restored, refilled);
        }
        true
    }

    /// Adds up to `hp` health and `mana` mana to a unit's pools, never past
    /// their maxima. Answers what each pool took.
    pub(crate) fn refill_pools(
        &mut self,
        source: Entity,
        on: Entity,
        hp: i32,
        mana: i32,
    ) -> (i32, i32) {
        let ceiling = self.stats.get(on).copied();
        let restored = super::restoration::heal_from(
            Some(source),
            on,
            Fixed::from_int(hp),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        )
        .to_int();
        let mut refilled = 0;
        if (self.is_debuff_immune(on)
            || !self.has_effect(on, bota_proto::EffectId::EMPOWERED_MANA_BREAK_DEBUFF))
            && let Some(pool) = self.mana.get_mut(on)
            && let Some(most) = ceiling.map(|stats| stats.max_mana)
        {
            refilled = pool.restore(Fixed::from_int(mana), most).to_int();
        }
        (restored, refilled)
    }

    /// Walks whoever used an item faster, and through whatever is in the way.
    pub fn walk_through(&mut self, user: Entity, pct: i32, ticks: u32, with: Inflictor) -> bool {
        for kind in [ModifierKind::Hastened { pct }, ModifierKind::Phased] {
            self.put_modifier(
                user,
                Modifier::new(kind, Some(user), Some(with), Some(ticks)),
            );
        }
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
        // A toggle is a use of the item: it ends the window to take it apart.
        stack.disassemble_until = 0;
        // Dota's wheel: strength, intelligence, agility.
        stack.mode = Some(match mode {
            Attribute::Strength => Attribute::Intelligence,
            Attribute::Intelligence => Attribute::Agility,
            Attribute::Agility => Attribute::Strength,
        });
        true
    }

    /// Whether whoever holds this entity still owes a wait on a kind of item.
    pub fn owes_wait(&self, entity: Entity, item: ItemId) -> bool {
        self.seat_of(entity).is_some_and(|seat| {
            self.seats[seat]
                .item_clocks
                .iter()
                .any(|(held, _)| *held == item)
        })
    }

    /// Starts the wait a kind of item owes its user.
    fn owe_wait(&mut self, entity: Entity, item: ItemId, ticks: u32) {
        let Some(seat) = self.seat_of(entity) else {
            return;
        };
        let seat = &mut self.seats[seat];
        seat.item_clocks.retain(|(held, _)| *held != item);
        if ticks > 0 {
            seat.item_clocks.push((item, ticks));
        }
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
        let on = match target {
            Target::Unit(target) => match self.of_wire(target) {
                Some(on) => on,
                None => return false,
            },
            Target::None | Target::Pos(..) => user,
            Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        if !self.alive(on)
            || self.team.get(on) != self.team.get(user)
            || (combatants_only
                && !self
                    .kind
                    .get(on)
                    .is_some_and(|kind| bota_core::is_mendable_unit(*kind)))
        {
            return false;
        }
        if !self.within_reach(
            user,
            on,
            rules::units(range + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return false;
        }
        // What eats a tree is paid for by one: with none in reach nothing is
        // eaten and nothing is spent. One that was put up feeds twice as long
        // as one the map grew.
        if eats_a_tree {
            let Some(tree) = self.reach_a_tree(user, target, range) else {
                return false;
            };
            if matches!(tree, Tree::Planted(_)) {
                ticks *= 2;
                total *= 2;
            }
            self.fell_tree(tree, user);
        }
        let per_tick = bota_core::mend_per_tick(total, ticks);
        self.put_modifier(
            on,
            Modifier::new(
                match pool {
                    Pool::Health => ModifierKind::Mending { per_tick, breaks },
                    Pool::Mana => ModifierKind::Clarity { per_tick, breaks },
                },
                Some(user),
                Some(with),
                Some(ticks),
            ),
        );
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
    pub(crate) fn tell_healed(
        &mut self,
        (source, inflictor): (Entity, Inflictor),
        on: Entity,
        amount: i32,
        mana: i32,
    ) {
        if amount == 0 && mana == 0 {
            return;
        }
        self.events.push(Event::Fact {
            kind: EventKind::Healed {
                source: Some(wire_id(source)),
                target: wire_id(on),
                amount,
                mana,
                inflictor: Some(inflictor),
            },
            visible_to: self.who_may_know(on, None),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(source)),
        });
    }

    /// Burns one charge of what sits in a slot, clearing the slot when the
    /// last one goes.
    pub fn spend_charge(&mut self, entity: Entity, slot: usize) {
        if let Some(bag) = self.inventory.get_mut(entity)
            && let Some(held) = bag.slot_mut(slot)
            && let Some(stack) = held
        {
            stack.touched = true;
            stack.disassemble_until = 0;
            stack.spend_one();
            if stack.charges == 0 {
                *held = None;
            }
        }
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
        let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        if self
            .swap_refusal(unit, &self.seats[seat], from, to)
            .is_some()
        {
            return false;
        }
        self.track_backpack(unit);
        if !in_stash(from) && !in_stash(to) {
            let backpack_mute = if self.at_any_shop(unit) {
                0
            } else {
                rules::BACKPACK_MUTE_TICKS
            };
            let changed = self.inventory.get_mut(unit).is_some_and(|bag| {
                bag.swap_slots_with_backpack_mute(from, to, backpack_mute, self.tick)
            });
            self.track_backpack(unit);
            return changed;
        }
        if in_town_portal(to) {
            return self.stow_scroll(unit, seat, from);
        }
        if self.slot_of(unit, seat, from).is_none() || self.slot_of(unit, seat, to).is_none() {
            return false;
        }
        let Some(mut moved) = self.take_slot(unit, seat, from) else {
            return false;
        };
        let displaced = self.take_slot(unit, seat, to);
        if let Some(mut target) = displaced
            && target.merge_from(&mut moved, !in_stash(to))
        {
            target.touched = true;
            moved.touched = true;
            self.put_slot(unit, seat, to, Some(target));
            self.put_slot(unit, seat, from, (moved.charges > 0).then_some(moved));
            self.track_backpack(unit);
            return true;
        }
        self.put_slot(unit, seat, to, Some(moved));
        self.put_slot(unit, seat, from, displaced);
        self.track_backpack(unit);
        for landed in [from, to] {
            if let Some(stack) = self.slot_mut(unit, seat, landed) {
                stack.touched = true;
            }
        }
        true
    }

    /// Why two of a unit's slots may not swap what they hold, or nothing when
    /// they may: its bag's, a standing hero's or a dead one's, and the seat's
    /// stash, which is reachable at a base shop or during the hero's normal
    /// respawn. The town portal slot takes a scroll stack
    /// from another slot, merging it, and gives nothing up: Dota's scrolls
    /// never leave it but to be read.
    pub(crate) fn swap_refusal(
        &self,
        unit: Entity,
        seat: &crate::game::Seat,
        from: usize,
        to: usize,
    ) -> Option<bota_proto::RejectReason> {
        if from == bota_proto::NEUTRAL_SLOT || to == bota_proto::NEUTRAL_SLOT {
            return Some(bota_proto::RejectReason::ItemRestricted);
        }
        bota_core::swap_refusal(
            from,
            to,
            self.stack_at(unit, seat, from).map(Into::into),
            self.stack_at(unit, seat, to).map(Into::into),
            bota_core::SwapConditions {
                copied: self.copied_inventory(unit),
                stash_slots: seat.stash.slots.len(),
                stash_access: self.at_shop(unit)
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
    pub(crate) fn stack_at(
        &self,
        unit: Entity,
        seat: &crate::game::Seat,
        at: usize,
    ) -> Option<ItemStack> {
        if in_stash(at) {
            seat.stash.slots.get(at - BAG_SLOTS).copied().flatten()
        } else {
            self.held_in_bag(unit, at)
        }
    }

    /// Merges a scroll stack from one of a seat's slots into its hero's town
    /// portal slot, whole or not at all.
    fn stow_scroll(&mut self, unit: Entity, seat: usize, from: usize) -> bool {
        let Some(mut moved) = self.take_slot(unit, seat, from) else {
            return false;
        };
        assert!(moved.is_scroll());
        moved.touched = true;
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
    /// Whether `unit` stands at a shop where items may be sold or auto-settled.
    fn can_sell_at(&self, unit: Entity) -> bool {
        self.at_any_shop(unit)
    }

    pub fn sell_item(&mut self, slot: SlotId, unit: Entity, at: usize) -> bool {
        if !in_stash(at) && self.copied_inventory(unit) {
            return false;
        }
        let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        let Some(held) = self.stack_at(unit, &self.seats[seat], at) else {
            return false;
        };
        if held.owner != slot || held.free_charges > 0 || held.rune.is_some() {
            return false;
        }
        if in_town_portal(at) && !self.can_sell_at(unit) {
            return false;
        }
        if !in_stash(at) && !self.can_sell_at(unit) {
            if let Some(stack) = self.slot_mut(unit, seat, at) {
                stack.for_sale = !stack.for_sale;
                return true;
            }
            return false;
        }
        let Some(stack) = self.take_slot(unit, seat, at) else {
            return false;
        };
        if item_def(stack.id).is_none() {
            self.put_slot(unit, seat, at, Some(stack));
            return false;
        }
        let back = self.sale_price(&stack);
        self.seats[seat].adjust_gold(back);
        true
    }

    /// Carries out a seat order or learning while its hero lies dead.
    pub(crate) fn take_order_while_down(
        &mut self,
        slot: SlotId,
        order: bota_proto::Order,
        events: &mut Vec<Event>,
    ) {
        match order {
            bota_proto::Order::Learn { slot: ability } => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.learn(hero, usize::from(ability.0));
                }
            }
            bota_proto::Order::LearnTalent { talent } => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.learn_talent(hero, talent);
                }
            }
            bota_proto::Order::LearnAttributeBonus => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.learn_attribute_bonus(hero);
                }
            }
            bota_proto::Order::Buy { item } => {
                self.buy(slot, item, events);
            }
            bota_proto::Order::Swap { from, to } => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.move_item(slot, hero, usize::from(from.0), usize::from(to.0));
                }
            }
            bota_proto::Order::Sell { slot: at } => self.sell_while_down(slot, usize::from(at.0)),
            bota_proto::Order::Disassemble { slot: at } => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.disassemble_item(slot, hero, usize::from(at.0));
                }
            }
            bota_proto::Order::SetCombineLock { slot: at, locked } => {
                if let Some(hero) = self.seat(slot).and_then(|seat| seat.unit) {
                    self.set_combine_lock(slot, hero, usize::from(at.0), locked);
                }
            }
            bota_proto::Order::CraftNeutral {
                artifact,
                enchantment,
            } => self.craft_neutral(slot, artifact, enchantment),
            bota_proto::Order::Cheat { cheat } => self.cheat(slot, None, cheat, events),
            _ => {}
        }
    }

    fn sell_while_down(&mut self, slot: SlotId, at: usize) {
        let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
            return;
        };
        let Ok(at) = self.sale_while_down(&self.seats[seat], at) else {
            return;
        };
        let Some(hero) = self.seats[seat].unit else {
            return;
        };
        let Some(stack) = self.take_slot(hero, seat, at) else {
            return;
        };
        let back = self.sale_price(&stack);
        self.seats[seat].adjust_gold(back);
    }

    fn sale_price(&self, stack: &ItemStack) -> i32 {
        let fresh = !stack.touched
            && self.tick.saturating_sub(stack.bought_tick) <= rules::SELL_REFUND_TICKS;
        let cost = stack.purchase_value();
        if fresh {
            cost
        } else {
            cost * rules::SELL_PCT / 100
        }
    }

    /// Sells every stack marked for sale that has reached the shop.
    ///
    /// A marked stack sells in a stash, or in any bag standing within
    /// the map's shop range ([`bota_core::MapDef::shop_range`]) of either fountain, however it got there;
    /// the gold goes to its owner.
    pub fn settle_sales(&mut self) {
        for seat in 0..self.seats.len() {
            for at in 0..self.seats[seat].stash.slots.len() {
                let Some(stack) = self.seats[seat].stash.slots[at] else {
                    continue;
                };
                if !stack.for_sale {
                    continue;
                }
                let owner = self.seats.iter().position(|s| s.slot == stack.owner);
                if let Some(owner) = owner
                    && self.seats[owner].dead()
                    && stack.bought_tick < self.seats[owner].fell
                {
                    if let Some(held) = self.seats[seat].stash.slots[at].as_mut() {
                        held.for_sale = false;
                    }
                    continue;
                }
                let back = self.sale_price(&stack);
                self.seats[seat].stash.slots[at] = None;
                if let Some(owner) = owner {
                    self.seats[owner].adjust_gold(back);
                }
            }
        }
        let entities = self.take_entity_snapshot();
        for holder in entities.iter().copied() {
            if !self.physical_inventory(holder) || !self.can_sell_at(holder) {
                continue;
            }
            let Some(bag) = self.inventory.get(holder) else {
                continue;
            };
            let marked: Vec<(usize, ItemStack)> = bag
                .slots
                .iter()
                .enumerate()
                .filter_map(|(at, held)| held.filter(|stack| stack.for_sale).map(|s| (at, s)))
                .collect();
            for (at, stack) in marked {
                let Some(owner) = self.seats.iter().position(|s| s.slot == stack.owner) else {
                    continue;
                };
                if self.seats[owner].dead() && stack.bought_tick < self.seats[owner].fell {
                    if let Some(held) = self
                        .inventory
                        .get_mut(holder)
                        .and_then(|bag| bag.slots.get_mut(at))
                        .and_then(Option::as_mut)
                    {
                        held.for_sale = false;
                    }
                    continue;
                }
                let back = self.sale_price(&stack);
                self.take_from_bag(holder, at);
                self.seats[owner].adjust_gold(back);
            }
        }
        self.recycle_entity_snapshot(entities);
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

    pub(crate) fn slot_mut(
        &mut self,
        unit: Entity,
        seat: usize,
        slot: usize,
    ) -> Option<&mut ItemStack> {
        self.slot_of(unit, seat, slot)?.as_mut()
    }

    /// One slot of a seat's slots, wherever it lives.
    fn slot_of(
        &mut self,
        unit: Entity,
        seat: usize,
        slot: usize,
    ) -> Option<&mut Option<ItemStack>> {
        if in_stash(slot) {
            self.seats[seat].stash.slots.get_mut(slot - BAG_SLOTS)
        } else {
            self.inventory.get_mut(unit)?.slot_mut(slot)
        }
    }

    /// Carries whoever used an item to a point.
    ///
    /// Aimed further off than `range`, it clamps to `range` along the same line
    /// (Dota 7.42 removed the 4/5 overshoot penalty). A landing spot on closed
    /// ground steps back along that line until it finds open ground, and the
    /// blink fails when it finds none.
    pub fn blink_to(&mut self, user: Entity, target: Target, range: i32) -> bool {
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

    pub(super) fn blink_on_line(&mut self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        let desired = self.open_ground_back(user, from, aim)?;
        let landed = self
            .relocate_unit(user, desired, crate::game::RelocateSpec::TELEPORT)
            .landing()?;
        if landed != from
            && let Some(transform) = self.transform.get_mut(user)
        {
            transform.facing = bota_core::facing_towards(from, landed);
        }
        Some(landed)
    }

    /// The spot nearest `aim` on the line back to `from` that is open ground.
    pub(crate) fn open_ground_back(&self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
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
        self.trees.plant(pos, until);
        self.lay_sight_block();
        self.lay_passability();
        true
    }

    /// Puts an ability point into one slot of an entity's book.
    ///
    /// A point has to be there to spend: a hero has one per level and no more.
    /// Each level of an ability waits for a hero level of its own, and none
    /// goes past its own cap. A point into a slot that shares its level with
    /// others (the razes) levels every slot of the group at once.
    pub fn learn(&mut self, entity: Entity, slot: usize) -> bool {
        let hero_level = self.level.get(entity).map_or(1, |level| level.0);
        let Some(book) = self.abilities.get_mut(entity) else {
            return false;
        };
        if !book.can_raise(slot, hero_level) {
            return false;
        }
        book.raise_slot(slot);
        self.sync_shard_abilities();
        true
    }

    /// Takes a talent of an entity's tree, when [`World::can_learn_talent`]
    /// allows it.
    pub fn learn_talent(&mut self, entity: Entity, slot: bota_proto::TalentSlot) -> bool {
        if !self.can_learn_talent(entity, slot) {
            return false;
        }
        let Some(book) = self.abilities.get_mut(entity) else {
            return false;
        };
        book.talents = book.talents.with(slot);
        if self.drafted_kits.enabled
            && let Some(hero) = self.hero.get(entity).copied()
        {
            let mut owned: Vec<AbilityId> = book
                .slots
                .iter()
                .map(|s| s.id)
                .filter(|id| !bota_core::ABILITIES[usize::from(id.0)].every_unit)
                .collect();
            if let Some(innate) = hero_def(hero).and_then(|def| def.innate)
                && !owned.contains(&innate)
            {
                owned.push(innate);
            }
            if !bota_core::talent_slot_applies_to_abilities(hero, slot, &owned) {
                let tier_u8 = (slot.0 / 2).min((bota_core::AD_TALENT_GOLD.len() - 1) as u8);
                let bonus_gold = bota_core::AD_TALENT_GOLD[usize::from(tier_u8)];
                let owner_slot = self.owner.get(entity).copied();
                if let Some(seat_idx) = self
                    .seats
                    .iter()
                    .position(|s| s.unit == Some(entity) || Some(s.slot) == owner_slot)
                {
                    let seat_slot = self.seats[seat_idx].slot;
                    if self.drafted_kits.claim_talent_gold(seat_slot, slot.0) {
                        self.seats[seat_idx].adjust_gold(bonus_gold);
                    }
                }
            }
        }
        if self.carried_level(entity, AbilityId::SUMMON_FAMILIARS) > 0 {
            self.refresh_stats_of(entity);
            for familiar in self.visage_familiars_of(entity) {
                self.refresh_stats_of(familiar);
            }
        }
        true
    }

    /// Whether a talent could be taken right now: the entity's tree has it,
    /// neither it nor (below [`rules::TALENT_SECOND_LEVELS`]) the other of
    /// its tier is taken, and the hero level has reached the one it opens
    /// at. Since Dota 7.40 a talent spends no skill point: "talents are
    /// learned by using their own talent points available at levels 10, 15,
    /// 20, 25, 27, 28, 29, and 30", so the opening levels are the whole
    /// count and no point counter is kept.
    pub fn can_learn_talent(&self, entity: Entity, slot: bota_proto::TalentSlot) -> bool {
        let Some(book) = self.abilities.get(entity) else {
            return false;
        };
        let hero_level = self.level.get(entity).map_or(0, |level| level.0);
        book.has_tree()
            && slot.0 < bota_proto::TalentSlot::COUNT
            && !book.talents.has(slot)
            && hero_level >= bota_core::talent_floor(slot, book.talents)
    }

    /// Spends a skill point on an entity's Attribute Bonus, when
    /// [`World::can_learn_attribute_bonus`] allows it.
    pub fn learn_attribute_bonus(&mut self, entity: Entity) -> bool {
        let hero_level = self.level.get(entity).map_or(0, |level| level.0);
        self.abilities
            .get_mut(entity)
            .is_some_and(|book| book.learn_attribute_bonus(hero_level))
    }

    /// Whether a skill point could go into an entity's Attribute Bonus
    /// right now, see [`AbilityBook::can_learn_attribute_bonus`].
    pub fn can_learn_attribute_bonus(&self, entity: Entity) -> bool {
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
