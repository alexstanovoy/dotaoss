//! Items that wait as one: identical items, and items naming the same `AbilitySharedCooldown`,
//! every name from the install's `items.txt` through the catalogue.

use bota_core::rules;
use bota_proto::{EventKind, Fixed, ItemId, ItemSlot, Order, Target};

use crate::game::World;

use super::item_numbers::out_of_fountain_after_buying;
use super::support::*;

/// Two Ghost Scepters carried wait as one (Dota: identical items share their cooldown, and
/// `AbilitySharedCooldown` "ethereal" ties the Ghost Scepter's): one used, the other shows the
/// same 22 seconds and its use is refused.
#[test]
fn two_ghost_scepters_share_one_cooldown() {
    let (mut world, hero) =
        out_of_fountain_after_buying(&[ItemId::GHOST_SCEPTER, ItemId::GHOST_SCEPTER]);
    seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    let wait = |world: &World, at| slot_of(world, hero, at).expect("carried").cooldown;
    // Ghost Scepter's `AbilityCooldown` 22 s, whole on the use's tick.
    assert_eq!(wait(&world, 0), 22 * 30);
    assert_eq!(wait(&world, 1), wait(&world, 0), "the other waits as long");
    run(&mut world, 5 * rules::TICKS_PER_SECOND);
    let events = seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot(1),
            target: Target::None,
        },
    );
    assert!(
        !events.iter().any(|event| matches!(
            event.kind(),
            EventKind::ItemUsed {
                item: ItemId::GHOST_SCEPTER,
                ..
            }
        )),
        "the second is not used while the first waits"
    );
}

/// A Magic Wand and a Magic Stick wait as one (`AbilitySharedCooldown` "magicwand" on both): the
/// wand used, the stick waits as long.
#[test]
fn a_magic_stick_and_a_magic_wand_share_one_cooldown() {
    // The wand first: bought beside a stick it would be built of it.
    let (mut world, hero) =
        out_of_fountain_after_buying(&[ItemId::MAGIC_WAND, ItemId::MAGIC_STICK]);
    for at in 0..2 {
        if let Some(Some(stack)) = world.inventory.get_mut(hero).map(|bag| &mut bag.slots[at]) {
            stack.charges = 5;
        }
    }
    world.health.get_mut(hero).expect("alive").hp = Fixed::from_int(100);
    seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    let wand = slot_of(&world, hero, 0).expect("carried").cooldown;
    // Magic Wand's `AbilityCooldown` 15 s, whole on the use's tick.
    assert_eq!(wand, 15 * 30, "the wand waits");
    assert_eq!(
        slot_of(&world, hero, 1).expect("carried").cooldown,
        wand,
        "and so does the stick"
    );
}

#[test]
fn refresher_orb_and_shard_start_each_others_180_second_wait() {
    let orb = bota_core::item_by_key("item_refresher").expect("Refresher Orb");
    for (first, second) in [
        (orb, ItemId::REFRESHER_SHARD),
        (ItemId::REFRESHER_SHARD, orb),
    ] {
        let mut fixture = super::hero_harness::HeroTestFixture::new(bota_proto::HeroId::SVEN, 600);
        let hero = fixture.hero;
        super::hero_harness::give_item_charges(&mut fixture.world, hero, 0, first, 1);
        super::hero_harness::give_item_charges(&mut fixture.world, hero, 1, second, 1);
        fixture.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(1000);
        assert!(
            fixture
                .world
                .use_item(hero, 0, Target::None, &mut Vec::new())
        );
        assert_eq!(
            slot_of(&fixture.world, hero, 1).unwrap().cooldown,
            180 * rules::TICKS_PER_SECOND
        );
        assert!(
            !fixture
                .world
                .use_item(hero, 1, Target::None, &mut Vec::new())
        );
    }
}

#[test]
fn ground_cooldowns_advance_at_half_rate_except_inventory_only_items() {
    let (mut world, hero) = match_hero();
    let at = world.pos(hero).expect("hero position");
    let mut stack = fresh_stack(bota_core::item_by_key("item_black_king_bar").unwrap(), 0);
    stack.cooldown = 90;
    let bkb = world.lay_loot(stack, at);
    stack.id = ItemId::REFRESHER_SHARD;
    let shard = world.lay_loot(stack, at);
    run(&mut world, 30);
    assert_eq!(world.loot.get(bkb).unwrap().0.cooldown, 75);
    assert_eq!(world.loot.get(shard).unwrap().0.cooldown, 90);
}

#[test]
fn spirit_bear_active_inventory_ticks_and_recharges_at_the_full_rate() {
    use super::hero_harness::{HeroTestFixture, full_mana};
    use bota_proto::{AbilitySlot, HeroId};
    let mut fixture = HeroTestFixture::new(HeroId::LONE_DRUID, 2000);
    let druid = fixture.hero;
    fixture.set_level_and_skills(druid, 1, [0, 0, 0, 1, 0]);
    full_mana(&mut fixture.world, druid);
    assert!(
        fixture
            .world
            .begin_ability(druid, AbilitySlot(3), Target::None)
    );
    fixture.step(20);
    let bear = fixture.world.spirit_bear_of(druid).expect("Spirit Bear");
    let mut midas = fresh_stack(ItemId::HAND_OF_MIDAS, 0);
    midas.cooldown = 90;
    midas.recharge_left = 2;
    fixture.world.inventory.get_mut(bear).unwrap().slots[0] = Some(midas);
    let mut refresher = fresh_stack(ItemId::REFRESHER_SHARD, 1);
    refresher.cooldown = 90;
    fixture.world.inventory.get_mut(bear).unwrap().slots[1] = Some(refresher);
    fixture.step(2);
    assert_eq!(slot_of(&fixture.world, bear, 0).unwrap().cooldown, 88);
    assert_eq!(slot_of(&fixture.world, bear, 0).unwrap().charges, 1);
    assert_eq!(slot_of(&fixture.world, bear, 1).unwrap().cooldown, 88);

    let fountain = fixture.mid + bota_proto::Vec2::from_ints(400, 0);
    fixture
        .world
        .spawn_unit(&bota_core::FOUNTAIN, bota_proto::Team::Radiant, fountain);
    fixture.world.transform.get_mut(bear).unwrap().pos =
        fountain + bota_proto::Vec2::from_ints(200, 0);
    fixture.world.inventory.get_mut(bear).unwrap().slots[2] = Some(fresh_stack(ItemId::BOTTLE, 0));
    fixture.step(rules::TICKS_PER_SECOND + 1);
    assert_eq!(slot_of(&fixture.world, bear, 2).unwrap().charges, 3);
}

#[test]
fn dropped_refresher_shard_still_waits_for_orb_and_refresh_clears_other_item_clocks() {
    use super::hero_harness::{HeroTestFixture, full_mana};
    use bota_proto::{AbilitySlot, HeroId};

    let mut fx = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    let (void, victim) = (fx.hero, fx.foe);
    fx.set_level_and_skills(void, 6, [1, 4, 1, 1]);
    fx.set_level_and_skills(victim, 18, [1, 1, 1, 1]);
    full_mana(&mut fx.world, void);
    full_mana(&mut fx.world, victim);

    let mut orb = fresh_stack(bota_core::item_by_key("item_refresher").unwrap(), 1);
    orb.owner = bota_proto::SlotId(1);
    let mut shard = fresh_stack(ItemId::REFRESHER_SHARD, 1);
    shard.owner = bota_proto::SlotId(1);
    let bag = fx.world.inventory.get_mut(victim).unwrap();
    bag.slots[0] = Some(orb);
    bag.slots[1] = Some(shard);

    // Drop Refresher Shard, use Refresher Orb, then pick Shard back up: mutual wait must hold.
    let dropped = fx.world.inventory.get_mut(victim).unwrap().slots[1]
        .take()
        .unwrap();
    let loot = fx.world.lay_loot(dropped, fx.pos(victim));
    assert!(fx.world.use_item(victim, 0, Target::None, &mut Vec::new()));
    fx.world.despawn(loot);
    fx.world.inventory.get_mut(victim).unwrap().slots[1] = Some(dropped);
    assert!(fx.world.owes_wait(victim, ItemId::REFRESHER_SHARD));
    assert!(!fx.world.use_item(victim, 1, Target::None, &mut Vec::new()));

    // Refresh with items=true clears non-Refresher item_clocks (e.g. TP Scroll) but keeps Refresher.
    fx.world.seats[1]
        .item_clocks
        .push((ItemId::TOWN_PORTAL_SCROLL, 600));
    assert!(fx.world.refresh_cooldowns(victim, true));
    assert!(!fx.world.owes_wait(victim, ItemId::TOWN_PORTAL_SCROLL));
    assert!(fx.world.owes_wait(victim, ItemId::REFRESHER_SHARD));

    // Time Dilation slows ability cooldowns alone: shared item waits run at full rate.
    let wait = |w: &World| {
        w.seats[1]
            .item_clocks
            .iter()
            .find(|&&(id, _)| id == ItemId::REFRESHER_SHARD)
            .unwrap()
            .1
    };
    let before = wait(&fx.world);
    assert!(fx.world.begin_ability(void, AbilitySlot(1), Target::None));
    fx.step(60);
    assert!(
        fx.world
            .has_effect(victim, bota_proto::EffectId::TIME_DILATION_SLOW)
    );
    assert_eq!(before - wait(&fx.world), 60);
}
