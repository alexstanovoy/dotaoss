//! Regression tests for slot-owned `ItemStack::recharge_left` (AR-6):
//! Hand of Midas, Holy Locket, and Consecrated Wraps preserve recharge across
//! active <-> backpack <-> stash <-> ground moves, tick at 0.5x in backpack,
//! and recharge independently when holding multiple copies.

use bota_core::{NeutralKind, item_def, rules};
use bota_proto::{Cheat, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Vec2};

use super::hero_harness::HeroTestFixture;
use super::support::{advance_validated, on_the_ground, slot_of};
use crate::engine::{Fnv, StateHash};
use crate::game::{ItemStack, wire_id};

fn give_item(world: &mut crate::game::World, hero: crate::game::Entity, slot: usize, id: ItemId) {
    let owner = world.owner.get(hero).copied().unwrap_or(SlotId(0));
    let stack = ItemStack::bought(id, owner, world.tick)
        .unwrap_or_else(|| ItemStack::granted(id, owner, world.tick, 0));
    world.inventory.get_mut(hero).expect("bag").slots[slot] = Some(stack);
    world.settle();
}

#[test]
fn hand_of_midas_backpack_swap_preserves_recharge_and_ticks_at_half_rate() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    // Place hero away from shops so backpack swaps behave normally.
    fx.world.transform.get_mut(hero).expect("pos").pos = Vec2::from_ints(0, 0);
    give_item(&mut fx.world, hero, 0, ItemId::HAND_OF_MIDAS);

    let creep = fx
        .world
        .spawn_neutral(NeutralKind::Kobold, Vec2::from_ints(150, 0), 0, 0);
    fx.world.settle();

    let restore = item_def(ItemId::HAND_OF_MIDAS)
        .expect("midas def")
        .charge_restore_ticks as u16;
    assert_eq!(restore, 90 * 30, "`AbilityChargeRestoreTime` 90 s");

    // Spend the initial charge (1 -> 0).
    let mut events = Vec::new();
    assert!(
        fx.world
            .use_item(hero, 0, Target::Unit(wire_id(creep)), &mut events)
    );
    assert_eq!(slot_of(&fx.world, hero, 0).expect("midas").charges, 0);

    // Tick 300 ticks (10s) in active slot 0 -> 1x recharge rate.
    for _ in 0..300 {
        fx.world.step();
    }
    let after_active = slot_of(&fx.world, hero, 0).expect("midas").recharge_left;
    assert_eq!(
        after_active,
        restore - 300,
        "active slot must tick recharge_left at 1x rate"
    );

    // Move Hand of Midas into backpack slot 6.
    let bp = rules::INVENTORY_SLOTS;
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot(bp as u8),
        },
    );
    let on_enter_bp = slot_of(&fx.world, hero, bp).expect("midas in backpack");
    assert!(
        on_enter_bp.recharge_left > 0 && on_enter_bp.recharge_left <= after_active,
        "moving to backpack must never reset recharge_left"
    );

    // Tick 100 ticks in backpack -> 0.5x rate (50 ticks of progress).
    let before_bp_ticks = on_enter_bp.recharge_left;
    for _ in 0..100 {
        fx.world.step();
    }
    let after_bp_ticks = slot_of(&fx.world, hero, bp).expect("midas in backpack");
    assert_eq!(
        after_bp_ticks.recharge_left,
        before_bp_ticks - 50,
        "backpack slot must tick recharge_left at 0.5x rate"
    );

    // Move Hand of Midas back to active slot 0 -> recharge_left preserved!
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(bp as u8),
            to: ItemSlot(0),
        },
    );
    let back_in_active = slot_of(&fx.world, hero, 0).expect("midas back in active");
    assert!(
        back_in_active.recharge_left == after_bp_ticks.recharge_left
            || back_in_active.recharge_left == after_bp_ticks.recharge_left - 1,
        "moving back from backpack must preserve recharge_left (got {}, expected ~{})",
        back_in_active.recharge_left,
        after_bp_ticks.recharge_left
    );

    // Dropping on the ground and picking back up also preserves recharge_left.
    let before_drop = back_in_active.recharge_left;
    assert!(fx.world.put_item(hero, 0, Target::None));
    fx.world.step();
    let ground = on_the_ground(&fx.world);
    assert_eq!(ground.len(), 1);
    let on_ground = fx.world.loot.get(ground[0]).expect("loot").0.recharge_left;
    assert_eq!(
        on_ground,
        before_drop - 1,
        "ground drop must preserve recharge_left (1 tick elapsed before tick_handling laid it)"
    );
    for _ in 0..10 {
        fx.world.step();
    }
    assert_eq!(
        fx.world.loot.get(ground[0]).expect("loot").0.recharge_left,
        on_ground,
        "item resting on ground preserves recharge_left"
    );
    assert!(fx.world.take_item(hero, wire_id(ground[0])));
    fx.world.step();
    let picked = slot_of(&fx.world, hero, 0).expect("picked up midas");
    assert_eq!(
        picked.recharge_left, on_ground,
        "picking up Midas must preserve recharge_left"
    );

    // Step remaining ticks in active slot -> restores 1 charge!
    let rem = picked.recharge_left;
    for _ in 0..rem {
        fx.world.step();
    }
    let restored = slot_of(&fx.world, hero, 0).expect("midas restored");
    assert_eq!(
        restored.charges, 1,
        "Midas must restore 1 charge when recharge_left hits 0"
    );
}

#[test]
fn dual_hand_of_midas_recharges_second_slot_independently() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    give_item(&mut fx.world, hero, 0, ItemId::HAND_OF_MIDAS);
    give_item(&mut fx.world, hero, 1, ItemId::HAND_OF_MIDAS);

    let def = item_def(ItemId::HAND_OF_MIDAS).expect("midas def");
    let max_charges = def.max_charges;
    let restore = def.charge_restore_ticks;
    assert_eq!(max_charges, 2);

    // Slot 0 is full (2 charges), slot 1 is empty (0 charges).
    {
        let bag = fx.world.inventory.get_mut(hero).expect("bag");
        bag.slots[0].as_mut().expect("s0").charges = max_charges;
        bag.slots[1].as_mut().expect("s1").charges = 0;
    }

    // Step one full recharge cycle -> slot 1 must gain a charge despite slot 0 being full!
    for _ in 0..restore {
        fx.world.step();
    }
    let s0 = slot_of(&fx.world, hero, 0).expect("s0");
    let s1 = slot_of(&fx.world, hero, 1).expect("s1");
    assert_eq!(s0.charges, max_charges);
    assert_eq!(s0.recharge_left, 0);
    assert_eq!(
        s1.charges, 1,
        "second Midas at 0 charges must recharge even when first Midas is full"
    );
    assert_eq!(
        s1.recharge_left, restore as u16,
        "second Midas must immediately start recharging its second charge"
    );

    // Step a second full recharge cycle -> slot 1 reaches max charges and stops.
    for _ in 0..restore {
        fx.world.step();
    }
    let s1_full = slot_of(&fx.world, hero, 1).expect("s1");
    assert_eq!(s1_full.charges, max_charges);
    assert_eq!(s1_full.recharge_left, 0);
}

#[test]
fn holy_locket_and_consecrated_wraps_backpack_swap_preserves_recharge() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    fx.world.transform.get_mut(hero).expect("pos").pos = Vec2::from_ints(0, 0);
    give_item(&mut fx.world, hero, 0, ItemId::HOLY_LOCKET);
    give_item(&mut fx.world, hero, 1, ItemId::CONSECRATED_WRAPS);

    // Start Holy Locket at 1 charge (period 300 ticks = 10s), Wraps at 0 charges (period 120 ticks = 4s).
    {
        let bag = fx.world.inventory.get_mut(hero).expect("bag");
        bag.slots[0].as_mut().expect("locket").charges = 1;
        bag.slots[1].as_mut().expect("wraps").charges = 0;
    }

    // Step 60 ticks (2s) in active slots.
    for _ in 0..60 {
        fx.world.step();
    }
    assert_eq!(
        slot_of(&fx.world, hero, 0).expect("locket").recharge_left,
        240
    );
    assert_eq!(
        slot_of(&fx.world, hero, 1).expect("wraps").recharge_left,
        60
    );

    // Move both into backpack slots 6 and 7.
    let bp0 = rules::INVENTORY_SLOTS;
    let bp1 = rules::INVENTORY_SLOTS + 1;
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot(bp0 as u8),
        },
    );
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(1),
            to: ItemSlot(bp1 as u8),
        },
    );

    let locket_bp = slot_of(&fx.world, hero, bp0)
        .expect("locket bp")
        .recharge_left;
    let wraps_bp = slot_of(&fx.world, hero, bp1)
        .expect("wraps bp")
        .recharge_left;
    assert!(locket_bp > 0 && locket_bp <= 240);
    assert!(wraps_bp > 0 && wraps_bp <= 60);

    // Step 40 ticks in backpack -> 20 ticks of recharge progress at 0.5x rate.
    for _ in 0..40 {
        fx.world.step();
    }
    assert_eq!(
        slot_of(&fx.world, hero, bp0)
            .expect("locket bp")
            .recharge_left,
        locket_bp - 20,
        "Holy Locket must tick at 0.5x in backpack without resetting"
    );
    assert_eq!(
        slot_of(&fx.world, hero, bp1)
            .expect("wraps bp")
            .recharge_left,
        wraps_bp - 20,
        "Consecrated Wraps must tick at 0.5x in backpack without resetting"
    );

    // Move both back to active slots and finish remaining recharge ticks.
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(bp0 as u8),
            to: ItemSlot(0),
        },
    );
    advance_validated(
        &mut fx.world,
        None,
        Order::Swap {
            from: ItemSlot(bp1 as u8),
            to: ItemSlot(1),
        },
    );
    let wraps_rem = slot_of(&fx.world, hero, 1).expect("wraps").recharge_left;
    for _ in 0..wraps_rem {
        fx.world.step();
    }
    assert_eq!(
        slot_of(&fx.world, hero, 1).expect("wraps").charges,
        1,
        "Consecrated Wraps must finish recharging after returning from backpack"
    );
    let locket_rem = slot_of(&fx.world, hero, 0).expect("locket").recharge_left;
    for _ in 0..locket_rem {
        fx.world.step();
    }
    assert_eq!(
        slot_of(&fx.world, hero, 0).expect("locket").charges,
        2,
        "Holy Locket must finish recharging after returning from backpack"
    );
}

#[test]
fn cheats_refresh_refills_midas_but_refresher_orb_does_not() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    let refresher = bota_core::item_by_key("item_refresher").expect("refresher");
    give_item(&mut fx.world, hero, 0, ItemId::HAND_OF_MIDAS);
    give_item(&mut fx.world, hero, 1, refresher);
    fx.world.mana.get_mut(hero).expect("mana").mana = bota_proto::Fixed::from_int(1000);

    {
        let bag = fx.world.inventory.get_mut(hero).expect("bag");
        let midas = bag.slots[0].as_mut().expect("midas");
        midas.charges = 0;
        midas.recharge_left = 1500;
    }

    // Refresher Orb must NOT refill Hand of Midas charges or reset recharge_left.
    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, 1, Target::None, &mut events));
    let after_orb = slot_of(&fx.world, hero, 0).expect("midas");
    assert_eq!(after_orb.charges, 0, "Refresher Orb must not refill Midas");
    assert_eq!(
        after_orb.recharge_left, 1500,
        "Refresher Orb must not clear Midas recharge_left"
    );

    // `-refresh` cheat DOES refill Midas charges and clear recharge_left.
    fx.world.cheats = true;
    fx.world.cheat(SlotId(0), None, Cheat::Refresh, &mut events);
    let after_cheat = slot_of(&fx.world, hero, 0).expect("midas");
    assert_eq!(after_cheat.charges, 2, "Cheat::Refresh must refill Midas");
    assert_eq!(
        after_cheat.recharge_left, 0,
        "Cheat::Refresh must clear recharge_left"
    );
}

#[test]
fn item_stack_recharge_left_only_hashes_when_nonzero() {
    let base = ItemStack::bought(ItemId::HAND_OF_MIDAS, SlotId(0), 0).expect("midas");
    assert_eq!(base.recharge_left, 0);

    let mut nonzero = base;
    nonzero.recharge_left = 42;

    let hash_of = |s: &ItemStack| {
        let mut fnv = Fnv::new();
        s.state_hash(&mut fnv);
        fnv.done()
    };
    assert_ne!(
        hash_of(&base),
        hash_of(&nonzero),
        "nonzero recharge_left must change ItemStack StateHash"
    );
}

#[test]
fn projected_ability_charges_follow_shrapnel_and_are_private() {
    use bota_proto::{AbilityId, Team};
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 400);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);
    let charges = |f: &HeroTestFixture, viewer| {
        let view = f.world.view(viewer);
        let unit = view.unit(wire_id(f.hero)).unwrap();
        let ability = unit
            .abilities
            .iter()
            .find(|ability| ability.id == AbilityId::SHRAPNEL)
            .unwrap();
        (ability.charges, ability.charge_restore_left)
    };
    let capacity = rules::SHRAPNEL_CHARGES;
    assert_eq!(charges(&f, Team::Radiant), (capacity, 0));
    f.cast_hero_projected(AbilityId::SHRAPNEL, Target::Pos(f.pos(f.foe)));
    f.step(20);
    let (available, restoring) = charges(&f, Team::Radiant);
    assert_eq!(available, capacity - 1);
    assert!(restoring > 0);
    assert_eq!(charges(&f, Team::Dire), (0, 0));
}

#[test]
fn charge_capacity_follows_rank_and_clears_when_the_grant_is_replaced() {
    use bota_proto::AbilityId as Ab;
    let mut f = HeroTestFixture::new(HeroId::DEATH_PROPHET, 2000);
    let unit = f.hero;
    let ability = Ab::SPIRIT_SIPHON;
    f.set_level_and_skills(unit, 15, [1, 1, 1, 1]);
    let rank = |world: &mut crate::game::World, level| {
        assert!(world.edit_ability_book(unit, |book| {
            book.slots
                .iter_mut()
                .find(|held| held.id == ability)
                .unwrap()
                .level = level;
            true
        }));
    };
    assert_eq!(f.world.remaining_charges(unit, ability), Some(1));
    assert!(f.world.consume_ability_charge(unit, ability).is_some());
    rank(&mut f.world, 4);
    assert_eq!(f.world.remaining_charges(unit, ability), Some(3));

    let held = *f
        .world
        .abilities
        .get(unit)
        .unwrap()
        .slots
        .iter()
        .find(|held| held.id == ability)
        .unwrap();
    assert!(f.world.edit_ability_book(unit, |book| {
        book.slots.retain(|slot| slot.id != ability);
        true
    }));
    assert!(f.world.edit_ability_book(unit, |book| {
        book.slots.push(held);
        true
    }));
    assert_eq!(f.world.project_ability_charges(unit, &held), (4, 0));
}

#[test]
fn scepter_pounce_drops_its_pool_when_the_upgrade_is_lost() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 2000);
    let unit = f.hero;
    let ability = bota_proto::AbilityId::POUNCE;
    f.set_level_and_skills(unit, 6, [1, 1, 1, 1]);
    assert_eq!(f.world.remaining_charges(unit, ability), None);
    super::hero_harness::grant_scepter(&mut f.world, unit);
    assert!(f.world.consume_ability_charge(unit, ability).is_some());
    assert_eq!(f.world.remaining_charges(unit, ability), Some(1));
    f.world.seats[0].upgrades.scepter_blessing = false;
    f.step(1);
    assert_eq!(f.world.remaining_charges(unit, ability), None);
    super::hero_harness::grant_scepter(&mut f.world, unit);
    assert_eq!(f.world.remaining_charges(unit, ability), Some(2));
}

#[test]
fn demonic_cleanse_shares_the_learned_purge_pool_and_can_hold_its_own_grant() {
    use bota_proto::AbilityId as Ab;
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 2000);
    let unit = f.hero;
    for upgrade in [
        bota_core::HeroUpgrade::Scepter,
        bota_core::HeroUpgrade::Shard,
    ] {
        assert!(f.world.grant_upgrade_on(unit, upgrade));
    }
    let set_level = |world: &mut crate::game::World, id, level| {
        world
            .abilities
            .get_mut(unit)
            .unwrap()
            .slots
            .iter_mut()
            .find(|slot| slot.id == id)
            .unwrap()
            .level = level;
    };
    set_level(&mut f.world, Ab::DEMONIC_PURGE, 1);
    set_level(&mut f.world, Ab::DEMONIC_CLEANSE, 1);

    let full = f.world.remaining_charges(unit, Ab::DEMONIC_PURGE).unwrap();
    assert!(
        f.world
            .consume_ability_charge(unit, Ab::DEMONIC_CLEANSE)
            .is_some()
    );
    assert_eq!(
        f.world.remaining_charges(unit, Ab::DEMONIC_PURGE),
        Some(full - 1)
    );
    assert_eq!(
        f.world.remaining_charges(unit, Ab::DEMONIC_CLEANSE),
        Some(full - 1)
    );

    assert!(f.world.edit_ability_book(unit, |book| {
        book.slots.retain(|slot| slot.id != Ab::DEMONIC_PURGE);
        true
    }));
    assert_eq!(
        f.world.remaining_charges(unit, Ab::DEMONIC_CLEANSE),
        Some(full)
    );
    assert!(
        f.world
            .consume_ability_charge(unit, Ab::DEMONIC_CLEANSE)
            .is_some()
    );
    assert_eq!(
        f.world.remaining_charges(unit, Ab::DEMONIC_CLEANSE),
        Some(full - 1)
    );
    assert_eq!(f.world.remaining_charges(unit, Ab::DEMONIC_PURGE), None);
}
