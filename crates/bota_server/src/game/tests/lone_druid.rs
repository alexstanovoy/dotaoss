//! Lone Druid (`npc_dota_hero_lone_druid`) and his Spirit Bear, end to end.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId,
    TalentSlot, Talents, Target, Team, Vec2,
};

use crate::game::{Command, Entity, HeroBodyRole, Hit, InventoryRole, Modifier, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, full_mana, give_item, give_item_key, hp_of, push_attack_hit, spawn_creep,
    stats_of,
};

/// Druid slots: Entangle, Spirit Link, Savage Roar, Spirit Bear, True Form.
const ENTANGLE: u8 = 0;
const SAVAGE_ROAR: u8 = 2;
const SPIRIT_BEAR: u8 = 3;
const TRUE_FORM: u8 = 4;

fn druid(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, enemy_offset);
    fx.set_level_and_skills(fx.hero, 1, [0, 0, 0, 1, 0]);
    // The enemy only ever acts when a test makes it.
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(100_000)),
    );
    fx.world.refresh_stats();
    fx
}

fn cast_bear(fx: &mut HeroTestFixture) -> Entity {
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SPIRIT_BEAR), Target::None)
    );
    fx.step(20);
    fx.world
        .spirit_bear_of(fx.hero)
        .expect("the cast puts a bear on the map")
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> AbilitySlot {
    let at = world
        .abilities
        .get(unit)
        .and_then(|book| book.slots.iter().position(|held| held.id == id))
        .expect("the unit holds the ability");
    AbilitySlot(at as u8)
}

fn order_bear(world: &mut World, bear: Entity, order: Order) {
    world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(bear)),
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(world.refused.is_empty(), "{order:?}: {:?}", world.refused);
}

#[test]
fn summon_makes_a_bear_with_the_script_stats() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let stats = stats_of(&fx.world, bear);
    assert_eq!(stats.max_hp, Fixed::from_int(1500));
    assert_eq!(stats.max_mana, Fixed::from_int(300));
    assert_eq!(stats.armor, Fixed::from_int(-1));
    assert_eq!(stats.move_speed, Fixed::from_int(310));
    assert_eq!(stats.attributes, bota_proto::Attributes::ZERO);
    assert_eq!(stats.damage, 28);
    assert_eq!(stats.magic_resist_bp, 2500);
    assert_eq!(
        fx.world.hero_body_role.get(bear),
        Some(&HeroBodyRole::SpiritBear {
            main: fx.hero,
            attack_leash: 1100
        })
    );
    assert_eq!(
        fx.world.inventory_role.get(bear),
        Some(&InventoryRole::BearWealth)
    );
    assert_eq!(fx.world.owner_seat_of(bear), Some(SlotId(0)));
    assert_eq!(fx.world.team.get(bear), Some(&Team::Radiant));
}

/// Fixed-point percent arithmetic lands within a few raw units of the exact value.
#[track_caller]
fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 64,
        "{what}: {} vs expected {} (raw)",
        actual.raw,
        expected.raw
    );
}

/// A value in hundredths, rounded: how the oracle prints armor and the like.
fn hundredths(value: Fixed) -> i32 {
    ((value * Fixed::from_int(100)) + Fixed::from_ratio(1, 2)).to_int()
}

fn stand_by(world: &mut World, unit: Entity, at: Vec2) {
    world.transform.get_mut(unit).expect("placed").pos = at;
    world.settle();
}

fn arm(fx: &mut HeroTestFixture, bear: Entity, key: &str) {
    give_item_key(&mut fx.world, bear, 0, key);
    fx.world.refresh_stats();
}

/// Drops `unit` to `hp`, which the next step keeps.
fn wound(world: &mut World, unit: Entity, hp: i32) {
    world.health.get_mut(unit).expect("alive").hp = Fixed::from_int(hp);
}

fn reset_cast(world: &mut World, druid: Entity, id: AbilityId) {
    let book = world.abilities.get_mut(druid).expect("book");
    book.slots
        .iter_mut()
        .find(|held| held.id == id)
        .expect("held")
        .cooldown = 0;
}

fn kill(fx: &mut HeroTestFixture, unit: Entity) {
    fx.world.push_hit(
        Some(fx.foe),
        unit,
        100_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    fx.step(2);
}

#[test]
fn recasting_while_the_bear_lives_brings_it_back_to_the_druid_at_full_health() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    wound(&mut fx.world, bear, 500);
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(900, 0));
    reset_cast(&mut fx.world, fx.hero, AbilityId::SPIRIT_BEAR);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SPIRIT_BEAR), Target::None)
    );
    fx.step(20);
    assert_eq!(fx.world.spirit_bear_of(fx.hero), Some(bear));
    assert_eq!(fx.hp(bear), Fixed::from_int(1500));
    assert!(fx.pos(bear).within(fx.pos(fx.hero), rules::units(300)));
}

#[test]
fn a_dead_bear_comes_back_with_the_bag_it_carried() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_boots");
    kill(&mut fx, bear);
    assert_eq!(fx.world.spirit_bear_of(fx.hero), None);
    assert!(!fx.world.entities.contains(bear));
    reset_cast(&mut fx.world, fx.hero, AbilityId::SPIRIT_BEAR);
    let again = cast_bear(&mut fx);
    assert_ne!(again, bear);
    assert_eq!(stats_of(&fx.world, again).move_speed, Fixed::from_int(355));
    assert_eq!(fx.hp(again), Fixed::from_int(1500));
}

#[test]
fn the_druid_pays_twenty_percent_of_his_max_health_when_the_bear_dies() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let max = stats_of(&fx.world, fx.hero).max_hp;
    let before = fx.hp(fx.hero);
    kill(&mut fx, bear);
    assert_eq!(
        hundredths(before - fx.hp(fx.hero)),
        hundredths(max * Fixed::from_ratio(1, 5))
    );
}

/// Past 1638 health the backlash's `max_hp * 20` once overflowed before its `/ 100`: a debug
/// build stopped, a release one paid 327. A 2000-health druid pays a fifth of all of it.
#[test]
fn a_druid_with_over_two_thousand_health_pays_a_fifth_of_it_when_the_bear_dies() {
    let mut fx = druid(2000);
    give_item_key(&mut fx.world, fx.hero, 0, "item_heart");
    give_item_key(&mut fx.world, fx.hero, 1, "item_heart");
    let max = stats_of(&fx.world, fx.hero).max_hp;
    fx.world.health.get_mut(fx.hero).expect("alive").hp = max;
    assert!(max >= Fixed::from_int(2000), "{max}");
    let bear = cast_bear(&mut fx);
    fx.world.push_hit(
        Some(fx.foe),
        bear,
        100_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    let backlash = Some(bota_proto::Inflictor::Ability(AbilityId::SPIRIT_BEAR));
    let paid: i32 = (0..2)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .filter_map(|event| match event {
            crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        target,
                        amount,
                        inflictor,
                        ..
                    },
                ..
            } if target == wire_id(fx.hero) && inflictor == backlash => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(paid, max.scale_pct(20).to_int());
    assert_eq!(paid, 440);
}

#[test]
fn the_killer_of_the_bear_is_paid_its_bounty_and_the_druid_seat_does_not_die() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let mut control = fx.world.clone();
    let seat = fx
        .world
        .seats
        .iter()
        .position(|s| s.unit == Some(fx.foe))
        .expect("seat");
    kill(&mut fx, bear);
    control.advance_trusted(&[]);
    control.advance_trusted(&[]);
    assert_eq!(fx.world.seats[seat].gold - control.seats[seat].gold, 300);
    assert!(fx.world.alive(fx.hero));
    assert!(!fx.world.seats[0].dead());
}

#[test]
fn bear_items_count_toward_the_owning_seats_net_worth_alive_and_dead() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let base = fx.world.owned_net_worth(&fx.world.seats[0]);
    arm(&mut fx, bear, "item_boots");
    let worth = fx.world.owned_net_worth(&fx.world.seats[0]) - base;
    let boots = bota_core::item_by_key("item_boots").expect("boots");
    assert_eq!(worth, bota_core::item_def(boots).expect("def").cost);
    kill(&mut fx, bear);
    assert_eq!(fx.world.owned_net_worth(&fx.world.seats[0]) - base, worth);
}

#[test]
fn boots_of_speed_take_the_bear_from_310_to_355_movement_speed() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    assert_eq!(stats_of(&fx.world, bear).move_speed, Fixed::from_int(310));
    arm(&mut fx, bear, "item_boots");
    assert_eq!(stats_of(&fx.world, bear).move_speed, Fixed::from_int(355));
}

#[test]
fn diffusal_blade_gives_the_bear_420_mana_and_one_and_a_half_armor() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_diffusal_blade");
    let stats = stats_of(&fx.world, bear);
    assert_eq!(stats.max_mana, Fixed::from_int(420));
    assert_eq!(hundredths(stats.armor), 150);
}

#[test]
fn abyssal_blade_takes_the_bear_to_2100_health() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_abyssal_blade");
    assert_eq!(stats_of(&fx.world, bear).max_hp, Fixed::from_int(2100));
}

#[test]
fn ultimate_orb_gives_the_bear_1800_health_480_mana_and_48_damage() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_ultimate_orb");
    let stats = stats_of(&fx.world, bear);
    assert_eq!(stats.max_hp, Fixed::from_int(1800));
    assert_eq!(stats.max_mana, Fixed::from_int(480));
    assert_eq!(hundredths(stats.armor), 150);
    assert_eq!(stats.damage, 48);
}

#[test]
fn energy_booster_takes_the_bear_to_550_mana_with_no_attributes() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_energy_booster");
    let stats = stats_of(&fx.world, bear);
    assert_eq!(stats.max_mana, Fixed::from_int(550));
    assert_eq!(stats.attributes, bota_proto::Attributes::ZERO);
}

#[test]
fn the_bear_gains_attributes_with_the_druid_level_after_the_first() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    fx.set_level_and_skills(fx.hero, 11, [0, 0, 0, 1, 0]);
    fx.step(2);
    let stats = stats_of(&fx.world, bear);
    assert_eq!(stats.attributes.strength, Fixed::from_int(45));
    assert_eq!(stats.attributes.agility, Fixed::from_int(45));
    assert_eq!(stats.attributes.intelligence, Fixed::from_int(5));
}

/// A Healing Lotus waits as a kind (`shared_wait`): a seat keeps that wait for its hero, and the
/// bear, holding no seat, keeps its own. It once kept none and fed a stack a tick at a time.
#[test]
fn spirit_bear_shared_wait_lotus_cooldown() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    give_item_key(&mut fx.world, bear, 0, "item_famango");
    give_item_key(&mut fx.world, bear, 1, "item_famango");
    for held in &mut fx.world.inventory.get_mut(bear).expect("bag").slots[..2] {
        held.as_mut().expect("a lotus").charges = 1;
    }
    let beside = fx.pos(fx.hero) + Vec2::from_ints(150, 0);
    stand_by(&mut fx.world, bear, beside);
    wound(&mut fx.world, fx.hero, 200);
    let regen = regen_of_one_step(&fx, fx.hero);
    order_bear(
        &mut fx.world,
        bear,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(fx.hero)),
        },
    );
    fx.step(1);
    // replenish_amount 125, with the regeneration of the two ticks stepped.
    assert_near(
        fx.hp(fx.hero),
        Fixed::from_int(325) + regen * Fixed::from_int(2),
        "the bear fed the druid",
    );
    let lotus = bota_core::item_by_key("item_famango").expect("Healing Lotus");
    let def = bota_core::item_def(lotus).expect("Healing Lotus");
    assert!(def.shared_wait);
    assert!(fx.world.owes_wait(bear, lotus));
    let bag = fx.world.inventory.get(bear).expect("the bear's bag");
    let next = bag.slots[1].expect("the second lotus");
    assert!(fx.world.ready(bear, &next, def, false).is_err());
    assert!(
        !fx.world.owes_wait(fx.hero, lotus),
        "the druid owes nothing"
    );
}

#[test]
fn travel_boots_one_refuse_the_bear_and_travel_boots_two_accept_it() {
    for (boots, accepted) in [
        (ItemId::TRAVEL_BOOTS, false),
        (ItemId::TRAVEL_BOOTS_2, true),
    ] {
        let mut fx = druid(2000);
        let bear = cast_bear(&mut fx);
        stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(3000, 0));
        give_item(&mut fx.world, fx.hero, SlotId(0), boots);
        let order = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(wire_id(bear)),
        };
        assert_eq!(
            fx.world.validate_order(SlotId(0), None, &order).is_ok(),
            accepted,
            "{boots:?}"
        );
    }
}

#[test]
fn return_teleports_the_bear_to_the_druid_after_three_seconds() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(2500, 0));
    let slot = slot_of(&fx.world, bear, AbilityId::SPIRIT_BEAR_RETURN);
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(bear)),
        order: Order::Cast {
            slot,
            target: Target::None,
        },
        queue: false,
        seq: 0,
    }]);
    fx.step(60);
    assert!(!fx.pos(bear).within(fx.pos(fx.hero), rules::units(500)));
    fx.step(45);
    assert!(fx.pos(bear).within(fx.pos(fx.hero), rules::units(300)));
}

/// Only the resummon refills the bear: Return is a teleport, not a free heal for a bear that
/// tanked creeps or a tower (whose blows never lock Return).
#[test]
fn return_teleports_the_bear_without_restoring_its_health_or_mana() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(2500, 0));
    wound(&mut fx.world, bear, 500);
    fx.world.mana.get_mut(bear).expect("has mana").mana = Fixed::from_int(50);
    let slot = slot_of(&fx.world, bear, AbilityId::SPIRIT_BEAR_RETURN);
    order_bear(
        &mut fx.world,
        bear,
        Order::Cast {
            slot,
            target: Target::None,
        },
    );
    fx.step(105);
    assert!(fx.pos(bear).within(fx.pos(fx.hero), rules::units(300)));
    assert!(fx.hp(bear) < Fixed::from_int(600), "hp {:?}", fx.hp(bear));
    let mana = fx.world.mana.get(bear).expect("has mana").mana;
    assert!(mana < Fixed::from_int(100), "mana {mana:?}");
}

#[test]
fn return_is_refused_for_three_seconds_after_an_enemy_hero_hurt_the_bear() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(2500, 0));
    crate::game::tests::hero_harness::push_attack_hit(&mut fx.world, fx.foe, bear, 10);
    let slot = slot_of(&fx.world, bear, AbilityId::SPIRIT_BEAR_RETURN);
    assert!(!fx.world.begin_ability(bear, slot, Target::None));
    fx.step(95);
    assert!(fx.world.begin_ability(bear, slot, Target::None));
}

fn learn(fx: &mut HeroTestFixture, level: u8, skills: [u8; 5]) {
    fx.set_level_and_skills(fx.hero, level, skills);
    fx.step(2);
}

fn close_in(fx: &mut HeroTestFixture, unit: Entity) {
    let at = fx.pos(fx.foe) - Vec2::from_ints(120, 0);
    stand_by(&mut fx.world, unit, at);
}

fn stacks_on(world: &World, target: Entity) -> u8 {
    world
        .lone_druid
        .counters
        .iter()
        .find(|counter| counter.target == target)
        .map_or(0, |counter| counter.stacks)
}

/// What `unit` mends over one step with nothing else happening to it.
fn regen_of_one_step(fx: &HeroTestFixture, unit: Entity) -> Fixed {
    let mut quiet = fx.world.clone();
    let before = hp_of(&quiet, unit);
    quiet.step();
    hp_of(&quiet, unit) - before
}

/// An attack blow that armor leaves whole, so what it steals is a round number.
fn pure_attack(fx: &mut HeroTestFixture, by: Entity, amount: i32) {
    let mut blow = Hit::spell(
        Some(by),
        None,
        fx.foe,
        amount,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    blow.attack = true;
    blow.spell = false;
    fx.world.hits.push_back(blow);
    fx.world.step();
}

fn druid_hit(fx: &mut HeroTestFixture) {
    let hero = fx.hero;
    hit(fx, hero);
}

fn hit(fx: &mut HeroTestFixture, by: Entity) {
    push_attack_hit(&mut fx.world, by, fx.foe, 28);
}

#[test]
fn each_bear_attack_on_an_enemy_hero_adds_one_entangle_stack() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    for expected in 1..=4 {
        hit(&mut fx, bear);
        assert_eq!(stacks_on(&fx.world, fx.foe), expected);
    }
}

#[test]
fn the_fifth_stack_roots_the_hero_and_clears_the_counter() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    for _ in 0..5 {
        hit(&mut fx, bear);
    }
    assert!(fx.has_effect(fx.foe, EffectId::LONE_DRUID_ENTANGLED));
    assert!(fx.world.rooted(fx.foe));
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
}

#[test]
fn a_rooted_hero_gains_no_stacks_and_the_root_burns_ninety_per_second_for_the_rank() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    for _ in 0..5 {
        hit(&mut fx, bear);
    }
    wound(&mut fx.world, fx.foe, 400);
    let regen = stats_of(&fx.world, fx.foe).hp_regen;
    hit(&mut fx, bear);
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
    let before = fx.hp(fx.foe);
    fx.step(40);
    let lost = before - fx.hp(fx.foe) + regen * Fixed::from_int(40);
    // 1.2 s at 90 DPS is six beats of 18. Pudge's 27% resistance leaves 13.14 per beat.
    let expected = bota_core::Damage::whole(18)
        .basis_points(7300)
        .ratio(6, 1)
        .health();
    assert_eq!(hundredths(lost), hundredths(expected));
}

#[test]
fn the_druid_stacks_only_while_entangle_empowers_him() {
    let mut fx = druid(650);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    druid_hit(&mut fx);
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
    full_mana(&mut fx.world, fx.hero);
    let aim = Target::Pos(fx.pos(fx.foe));
    assert!(fx.world.begin_ability(fx.hero, AbilitySlot(ENTANGLE), aim));
    fx.step(15);
    assert_eq!(stacks_on(&fx.world, fx.foe), 2);
    assert!(fx.has_effect(fx.hero, EffectId::LONE_DRUID_ENTANGLE_BUFF));
    druid_hit(&mut fx);
    assert_eq!(stacks_on(&fx.world, fx.foe), 3);
}

#[test]
fn entangle_roots_a_creep_on_cast_and_heroes_get_two_stacks() {
    let mut fx = druid(500);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let beside = fx.pos(fx.foe) + Vec2::from_ints(50, 0);
    let creep = spawn_creep(&mut fx.world, Team::Dire, beside);
    full_mana(&mut fx.world, fx.hero);
    let aim = Target::Pos(fx.pos(fx.foe));
    assert!(fx.world.begin_ability(fx.hero, AbilitySlot(ENTANGLE), aim));
    fx.step(15);
    assert!(fx.has_effect(creep, EffectId::LONE_DRUID_ENTANGLED));
    assert_eq!(stacks_on(&fx.world, fx.foe), 2);
    assert!(!fx.has_effect(fx.foe, EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn entangle_stacks_expire_after_the_rank_duration() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    hit(&mut fx, bear);
    fx.step(7 * rules::TICKS_PER_SECOND - 5);
    assert_eq!(stacks_on(&fx.world, fx.foe), 1);
    fx.step(10);
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
}

#[test]
fn spirit_link_adds_flat_speed_to_both_bodies_while_the_bear_lives() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(300)
    );
    let bear = cast_bear(&mut fx);
    fx.step(2);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(315)
    );
    assert_eq!(stats_of(&fx.world, bear).move_speed, Fixed::from_int(330));
    kill(&mut fx, bear);
    fx.step(2);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(300)
    );
}

#[test]
fn a_bear_attack_heals_the_druid_by_fifteen_percent_of_the_damage_at_rank_one() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    wound(&mut fx.world, fx.hero, 300);
    let before = fx.hp(fx.hero);
    let regen = regen_of_one_step(&fx, fx.hero);
    pure_attack(&mut fx, bear, 100);
    assert_eq!(hundredths(fx.hp(fx.hero) - before - regen), 1500);
}

#[test]
fn a_druid_attack_heals_the_bear_by_fifteen_percent_of_the_damage_at_rank_one() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    wound(&mut fx.world, bear, 900);
    let regen = regen_of_one_step(&fx, bear);
    let hero = fx.hero;
    pure_attack(&mut fx, hero, 100);
    assert_eq!(hundredths(fx.hp(bear) - Fixed::from_int(900) - regen), 1500);
}

#[test]
fn shared_lifesteal_from_a_creep_is_cut_by_the_script_penalty() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    let beside = fx.pos(fx.foe) + Vec2::from_ints(60, 0);
    let creep = spawn_creep(&mut fx.world, Team::Dire, beside);
    wound(&mut fx.world, fx.hero, 300);
    let before = fx.hp(fx.hero);
    let regen = regen_of_one_step(&fx, fx.hero);
    let mut blow = Hit::spell(
        Some(bear),
        None,
        creep,
        100,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    blow.attack = true;
    blow.spell = false;
    fx.world.hits.push_back(blow);
    fx.world.step();
    // 15 percent of 100, less the 40 percent creep penalty.
    assert_eq!(hundredths(fx.hp(fx.hero) - before - regen), 900);
}

#[test]
fn savage_roar_fears_enemy_heroes_for_the_rank_duration_and_spares_creeps() {
    let mut fx = druid(200);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let beside = fx.pos(fx.foe) + Vec2::from_ints(50, 0);
    let creep = spawn_creep(&mut fx.world, Team::Dire, beside);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SAVAGE_ROAR), Target::None)
    );
    fx.step(4);
    assert!(fx.world.feared(fx.foe));
    assert!(!fx.world.feared(creep));
    fx.step(33);
    assert!(!fx.world.feared(fx.foe));
}

#[test]
fn savage_roar_makes_the_feared_enemy_twenty_percent_faster_and_leaves_the_druid_and_bear_alone() {
    let mut fx = druid(200);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let bear = cast_bear(&mut fx);
    close_in(&mut fx, bear);
    let foe_speed = stats_of(&fx.world, fx.foe).move_speed;
    let druid_speed = stats_of(&fx.world, fx.hero).move_speed;
    let bear_speed = stats_of(&fx.world, bear).move_speed;
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SAVAGE_ROAR), Target::None)
    );
    fx.step(4);
    assert!(fx.world.feared(fx.foe));
    // Pudge's 280 movement speed, 20 percent faster.
    assert_eq!(foe_speed, Fixed::from_int(280));
    assert_eq!(stats_of(&fx.world, fx.foe).move_speed, Fixed::from_int(336));
    assert_eq!(stats_of(&fx.world, fx.hero).move_speed, druid_speed);
    assert_eq!(stats_of(&fx.world, bear).move_speed, bear_speed);
}

#[test]
fn the_bears_savage_roar_fears_around_the_bear() {
    let mut fx = druid(3000);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let bear = cast_bear(&mut fx);
    close_in(&mut fx, bear);
    let slot = slot_of(&fx.world, bear, AbilityId::SAVAGE_ROAR_BEAR);
    full_mana(&mut fx.world, bear);
    assert!(fx.world.begin_ability(bear, slot, Target::None));
    fx.step(4);
    assert!(fx.world.feared(fx.foe));
}

#[test]
fn true_form_makes_the_druid_melee_with_the_rank_bonuses_and_keeps_his_health_share() {
    let mut fx = druid(2000);
    learn(&mut fx, 6, [0, 0, 0, 1, 1]);
    let base = stats_of(&fx.world, fx.hero);
    let half = base.max_hp.to_int() / 2;
    wound(&mut fx.world, fx.hero, half);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TRUE_FORM), Target::None)
    );
    fx.step(70);
    let form = stats_of(&fx.world, fx.hero);
    assert_eq!(form.attack_range, Fixed::from_int(150));
    assert!(form.projectile_speed.is_none());
    assert_eq!(form.max_hp, base.max_hp + Fixed::from_int(500));
    assert_eq!(hundredths(form.armor - base.armor), 1000);
    assert_eq!(form.damage - base.damage, 50);
    let share = fx.hp(fx.hero) / form.max_hp;
    assert!(
        (hundredths(share) - hundredths(Fixed::from_ratio(half, base.max_hp.to_int()))).abs() <= 1
    );
}

#[test]
fn true_form_ends_after_twenty_five_seconds() {
    let mut fx = druid(2000);
    learn(&mut fx, 6, [0, 0, 0, 1, 1]);
    let base = stats_of(&fx.world, fx.hero);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TRUE_FORM), Target::None)
    );
    fx.step(60 + 25 * rules::TICKS_PER_SECOND + 5);
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(after.attack_range, base.attack_range);
    assert_eq!(after.max_hp, base.max_hp);
    assert!(fx.world.lone_druid.forms.is_empty());
}

#[test]
fn a_bear_beyond_the_leash_cannot_attack() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(1000, 0));
    assert!(!fx.world.disarmed(bear));
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(1200, 0));
    assert!(fx.world.disarmed(bear));
}

#[test]
fn demolish_adds_twenty_percent_of_the_blow_against_buildings() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let at = fx.mid + Vec2::from_ints(300, 300);
    let barracks = fx
        .world
        .spawn_unit(&bota_core::BARRACKS_MELEE, Team::Dire, at);
    fx.world.refresh_stats();
    let mut control = fx.world.clone();
    let mut events = super::hero_harness::attack_hit_events(&mut fx.world, bear, barracks, 100);
    events.extend(fx.world.step());
    let control_events =
        super::hero_harness::attack_hit_events(&mut control, fx.hero, barracks, 100);
    // Barracks armor is 15: the base 100 and Demolish’s separate 20 both pay 1/1.9.
    assert_eq!(
        super::hero_harness::hits_on(&control_events, barracks).collect::<Vec<_>>(),
        [53]
    );
    assert_eq!(
        super::hero_harness::hits_on(&events, barracks).collect::<Vec<_>>(),
        [53, 11]
    );
}

#[test]
fn a_druid_reset_takes_the_bear_and_its_state_with_it() {
    let mut fx = druid(2000);
    learn(&mut fx, 6, [1, 1, 1, 1, 1]);
    fx.world.cheats = true;
    let bear = cast_bear(&mut fx);
    fx.step(2);
    hit(&mut fx, bear);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TRUE_FORM), Target::None)
    );
    fx.step(2);
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    fx.step(2);
    assert!(!fx.world.entities.contains(bear));
    assert!(fx.world.lone_druid.bears.is_empty() && fx.world.lone_druid.forms.is_empty());
    assert!(fx.world.specialist.is_idle());
    fx.world.assert_carrier_index();
}

#[test]
fn an_axe_drafted_with_spirit_bear_summons_a_working_bear() {
    let mut fx = HeroTestFixture::new(HeroId::AXE, 2000);
    let book = fx.world.abilities.get_mut(fx.hero).expect("book");
    book.slots[0] = crate::game::AbilityState {
        id: AbilityId::SPIRIT_BEAR,
        level: 1,
        cooldown: 0,
        auto_cast: false,
    };
    fx.world.refresh_stats();
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(0), Target::None)
    );
    fx.step(20);
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    assert_eq!(stats_of(&fx.world, bear).max_hp, Fixed::from_int(1500));
    assert_eq!(fx.world.owner_seat_of(bear), Some(SlotId(0)));
}

/// A bear standing at the foe's feet, 900 from the druid so that he stays out of it.
fn bear_at_the_foe() -> (HeroTestFixture, Entity) {
    let mut fx = druid(900);
    let bear = cast_bear(&mut fx);
    close_in(&mut fx, bear);
    (fx, bear)
}

fn bear_attacks_for(fx: &mut HeroTestFixture, bear: Entity, ticks: u32) {
    let order = Order::Attack {
        target: Target::Unit(wire_id(fx.foe)),
    };
    order_bear(&mut fx.world, bear, order);
    fx.step(ticks);
}

fn use_on(fx: &mut HeroTestFixture, unit: Entity, target: Target) -> bool {
    fx.world.use_item(unit, 0, target, &mut Vec::new())
}

fn use_on_foe(fx: &mut HeroTestFixture, unit: Entity) -> bool {
    let target = Target::Unit(wire_id(fx.foe));
    use_on(fx, unit, target)
}

#[test]
fn orb_of_venom_on_the_bear_poisons_the_target_it_attacks() {
    let (mut fx, bear) = bear_at_the_foe();
    arm(&mut fx, bear, "item_orb_of_venom");
    bear_attacks_for(&mut fx, bear, 25);
    assert!(fx.has_effect(fx.foe, EffectId::POISON_ATTACK));
}

#[test]
fn diffusal_blade_on_the_bear_burns_about_forty_mana_per_attack() {
    let (mut fx, bear) = bear_at_the_foe();
    let mut control = fx.world.clone();
    arm(&mut fx, bear, "item_diffusal_blade");
    bear_attacks_for(&mut fx, bear, 25);
    order_bear(
        &mut control,
        bear,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
    super::hero_harness::step_ticks(&mut control, 25);
    let burned = control.mana.get(fx.foe).expect("mana").mana
        - fx.world.mana.get(fx.foe).expect("mana").mana;
    // Oracle B17: 291 -> 251 on one hit, within what the target's own regeneration moves.
    assert!((hundredths(burned) - 4000).abs() <= 100);
}

#[test]
fn diffusal_blade_active_on_the_bear_slows_and_starts_a_fifteen_second_cooldown() {
    let (mut fx, bear) = bear_at_the_foe();
    arm(&mut fx, bear, "item_diffusal_blade");
    let speed = stats_of(&fx.world, fx.foe).move_speed;
    assert!(use_on_foe(&mut fx, bear));
    fx.step(5);
    assert!(stats_of(&fx.world, fx.foe).move_speed < speed);
    let cooldown = fx.world.inventory.get(bear).expect("bag").slots[0]
        .expect("item")
        .cooldown;
    assert_eq!(cooldown.div_ceil(rules::TICKS_PER_SECOND), 15);
}

#[test]
fn radiance_on_the_bear_burns_nearby_enemies_and_toggles_off() {
    let (mut fx, bear) = bear_at_the_foe();
    arm(&mut fx, bear, "item_radiance");
    let radiance = bota_core::item_by_key("item_radiance").expect("Radiance");
    // Radiance’s 60 Magical per second through Pudge’s 27% resistance.
    let damage = fx.step_hits_of(60, fx.foe, bota_proto::Inflictor::Item(radiance));
    assert!(!damage.is_empty());
    assert!(damage.iter().all(|&amount| amount == 44), "{damage:?}");
    assert!(
        fx.world.inventory.get(bear).expect("bag").slots[0]
            .expect("item")
            .active
    );
    assert!(use_on(&mut fx, bear, Target::None));
    fx.step(2);
    assert!(
        !fx.world.inventory.get(bear).expect("bag").slots[0]
            .expect("item")
            .active
    );
}

#[test]
fn abyssal_blade_active_on_the_bear_stuns_and_starts_a_thirty_five_second_cooldown() {
    let (mut fx, bear) = bear_at_the_foe();
    arm(&mut fx, bear, "item_abyssal_blade");
    assert!(use_on_foe(&mut fx, bear));
    fx.step(5);
    assert!(fx.world.held(fx.foe));
    let cooldown = fx.world.inventory.get(bear).expect("bag").slots[0]
        .expect("item")
        .cooldown;
    assert_eq!(cooldown.div_ceil(rules::TICKS_PER_SECOND), 35);
}

#[test]
fn hand_of_midas_on_the_bear_pays_the_owning_seat_what_the_druids_own_midas_pays() {
    let (mut fx, bear) = bear_at_the_foe();
    let beside = fx.pos(bear) + Vec2::from_ints(100, 0);
    let creep = spawn_creep(&mut fx.world, Team::Dire, beside);
    arm(&mut fx, bear, "item_hand_of_midas");
    give_item_key(&mut fx.world, fx.hero, 0, "item_hand_of_midas");
    let mut solo = fx.world.clone();
    let seats = fx.world.seats.len();
    let gold = fx.world.seats[0].gold;
    let xp = fx.world.seats[0].xp;
    // The transmuted creep is despawned once it falls, so its place is read before.
    let next_to = fx.pos(creep) - Vec2::from_ints(100, 0);
    fx.world.refresh_sight();
    assert!(use_on(&mut fx, bear, Target::Unit(wire_id(creep))));
    fx.step(3);
    // At least the 160 of Midas: this base also pays the creep's own bounty with it.
    assert!(fx.world.seats[0].gold - gold >= 160);
    stand_by(&mut solo, fx.hero, next_to);
    solo.refresh_sight();
    assert!(use_on_hero(&mut solo, fx.hero, creep));
    super::hero_harness::step_ticks(&mut solo, 3);
    assert_eq!(fx.world.seats[0].gold, solo.seats[0].gold);
    assert_eq!(fx.world.seats[0].xp, solo.seats[0].xp);
    assert!(fx.world.seats[0].xp > xp);
    assert_eq!(fx.world.seats.len(), seats);
}

fn use_on_hero(world: &mut World, hero: Entity, creep: Entity) -> bool {
    world.use_item(hero, 0, Target::Unit(wire_id(creep)), &mut Vec::new())
}

#[test]
fn an_axe_drafted_with_savage_roar_fears_an_enemy_hero_through_the_drafted_slot() {
    let mut fx = HeroTestFixture::drafted(
        [
            AbilityId::LONE_DRUID_ENTANGLE,
            AbilityId::LONE_DRUID_SPIRIT_LINK,
            AbilityId::LONE_DRUID_SAVAGE_ROAR,
        ],
        AbilityId::LONE_DRUID_TRUE_FORM,
    );
    let book = fx.world.abilities.get_mut(fx.hero).expect("book");
    for held in &mut book.slots {
        held.level = held.level.max(1);
    }
    let near = fx.pos(fx.hero) + Vec2::from_ints(200, 0);
    stand_by(&mut fx.world, fx.foe, near);
    fx.world.refresh_stats();
    full_mana(&mut fx.world, fx.hero);
    fx.cast_hero_projected(AbilityId::LONE_DRUID_SAVAGE_ROAR, Target::None);
    fx.step(6);
    assert!(fx.world.feared(fx.foe));
}

fn cooldown_of(world: &World, unit: Entity, id: AbilityId) -> u32 {
    world
        .abilities
        .get(unit)
        .and_then(|book| book.slots.iter().find(|held| held.id == id))
        .expect("the unit holds the ability")
        .cooldown
}

fn drafted_axe_with_true_form() -> HeroTestFixture {
    let mut fx = HeroTestFixture::drafted(
        [
            AbilityId::LONE_DRUID_ENTANGLE,
            AbilityId::LONE_DRUID_SPIRIT_LINK,
            AbilityId::LONE_DRUID_SAVAGE_ROAR,
        ],
        AbilityId::LONE_DRUID_TRUE_FORM,
    );
    let book = fx.world.abilities.get_mut(fx.hero).expect("book");
    for held in &mut book.slots {
        held.level = held.level.max(1);
    }
    fx.world.refresh_stats();
    full_mana(&mut fx.world, fx.hero);
    fx
}

#[test]
fn true_form_on_a_drafted_axe_keeps_axes_own_unit_and_returns_his_stats_afterwards() {
    let mut fx = drafted_axe_with_true_form();
    let own_unit = fx.world.def.get(fx.hero).expect("def").0 as *const _;
    // Axe's own solo innate settles on the first steps, before True Form is measured against.
    fx.step(5);
    let before = stats_of(&fx.world, fx.hero);
    fx.cast_hero_projected(AbilityId::LONE_DRUID_TRUE_FORM, Target::None);
    fx.step(70);
    let form = stats_of(&fx.world, fx.hero);
    let data = &bota_core::heroes::lone_druid::data::LONE_DRUID_TRUE_FORM;
    // Axe's strength innate rides along with the cast and adds one damage per point.
    let strength = (form.attributes.strength - before.attributes.strength).to_int();
    assert_eq!(
        form.damage - before.damage,
        data.value("bonus_attack_damage").at(0).int() + strength
    );
    assert_eq!(hundredths(form.armor - before.armor), 1000);
    assert!(form.projectile_speed.is_none());
    assert_eq!(form.move_speed, before.move_speed);
    assert_eq!(form.attack_range, before.attack_range);
    assert!(std::ptr::eq(
        fx.world.def.get(fx.hero).expect("def").0,
        own_unit
    ));
    fx.step(25 * rules::TICKS_PER_SECOND + 5);
    let after = stats_of(&fx.world, fx.hero);
    assert!(std::ptr::eq(
        fx.world.def.get(fx.hero).expect("def").0,
        own_unit
    ));
    assert_eq!(after.damage, before.damage);
    assert_eq!(after.move_speed, before.move_speed);
    assert_eq!(after.attack_range, before.attack_range);
    assert_eq!(after.max_hp, before.max_hp);
    assert_eq!(after.attributes, before.attributes);
}

#[test]
fn true_form_makes_a_ranged_drafted_caster_melee_and_returns_the_range_afterwards() {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, 2000);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 1, 1]);
    let before = stats_of(&fx.world, fx.hero);
    assert!(before.projectile_speed.is_some());
    full_mana(&mut fx.world, fx.hero);
    fx.cast_hero_projected(AbilityId::LONE_DRUID_TRUE_FORM, Target::None);
    fx.step(70);
    let form = stats_of(&fx.world, fx.hero);
    assert!(form.projectile_speed.is_none());
    assert_eq!(form.attack_range, Fixed::from_int(150));
    fx.step(25 * rules::TICKS_PER_SECOND + 5);
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(after.projectile_speed, before.projectile_speed);
    assert_eq!(after.attack_range, before.attack_range);
}

#[test]
fn bear_claws_never_root_while_the_druid_has_not_learned_entangle() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    for _ in 0..5 {
        hit(&mut fx, bear);
    }
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
    assert!(!fx.has_effect(fx.foe, EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn bear_claws_add_no_stacks_while_the_bear_is_broken() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    fx.world.put_modifier(
        bear,
        Modifier::new(ModifierKind::Broken, None, None, Some(1000)),
    );
    assert!(fx.world.broken(bear));
    for _ in 0..5 {
        hit(&mut fx, bear);
    }
    assert_eq!(stacks_on(&fx.world, fx.foe), 0);
    assert!(!fx.has_effect(fx.foe, EffectId::LONE_DRUID_ENTANGLED));
}

#[test]
fn the_druids_savage_roar_puts_the_bears_savage_roar_on_the_same_cooldown() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let bear = cast_bear(&mut fx);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SAVAGE_ROAR), Target::None)
    );
    fx.step(4);
    let own = cooldown_of(&fx.world, fx.hero, AbilityId::LONE_DRUID_SAVAGE_ROAR);
    // Rank one's 29 seconds, less the four ticks stepped since the cast.
    assert_eq!(own, 29 * rules::TICKS_PER_SECOND - 4);
    assert_eq!(
        cooldown_of(&fx.world, bear, AbilityId::SAVAGE_ROAR_BEAR),
        own
    );
}

#[test]
fn the_bears_savage_roar_puts_the_druids_savage_roar_on_the_same_cooldown() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let bear = cast_bear(&mut fx);
    let slot = slot_of(&fx.world, bear, AbilityId::SAVAGE_ROAR_BEAR);
    full_mana(&mut fx.world, bear);
    assert!(fx.world.begin_ability(bear, slot, Target::None));
    fx.step(4);
    let own = cooldown_of(&fx.world, bear, AbilityId::SAVAGE_ROAR_BEAR);
    // The bear's own rank one cooldown is 38 seconds, less the four ticks stepped since the cast.
    assert_eq!(own, 38 * rules::TICKS_PER_SECOND - 4);
    assert_eq!(
        cooldown_of(&fx.world, fx.hero, AbilityId::LONE_DRUID_SAVAGE_ROAR),
        own
    );
}

#[test]
fn spirit_link_heals_nothing_when_the_bear_hits_an_enemy_tower() {
    let mut fx = druid(2000);
    learn(&mut fx, 1, [0, 1, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    let at = fx.mid + Vec2::from_ints(300, 300);
    let tower = fx.world.spawn_unit(bota_core::tower_def(1), Team::Dire, at);
    fx.world.refresh_stats();
    wound(&mut fx.world, fx.hero, 300);
    let before = fx.hp(fx.hero);
    let tower_before = fx.hp(tower);
    let regen = regen_of_one_step(&fx, fx.hero);
    let mut blow = Hit::spell(
        Some(bear),
        None,
        tower,
        100,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    blow.attack = true;
    blow.spell = false;
    fx.world.hits.push_back(blow);
    fx.world.step();
    assert!(
        fx.hp(tower) < tower_before,
        "the blow must land for the test to mean anything"
    );
    assert_eq!(fx.hp(fx.hero) - before - regen, Fixed::ZERO);
}

#[test]
fn savage_roar_reaches_forty_further_with_a_chasm_stone() {
    let mut fx = druid(410);
    learn(&mut fx, 1, [0, 0, 1, 1, 0]);
    let mut plain = fx.world.clone();
    give_item_key(&mut fx.world, fx.hero, 0, "item_chasm_stone");
    fx.world.refresh_stats();
    full_mana(&mut fx.world, fx.hero);
    full_mana(&mut plain, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SAVAGE_ROAR), Target::None)
    );
    assert!(plain.begin_ability(fx.hero, AbilitySlot(SAVAGE_ROAR), Target::None));
    fx.step(4);
    for _ in 0..4 {
        plain.step();
    }
    assert!(fx.world.feared(fx.foe));
    assert!(!plain.feared(fx.foe));
}

#[test]
fn a_return_that_finishes_after_the_druid_died_does_not_move_the_bear() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let far = fx.mid + Vec2::from_ints(2500, 0);
    stand_by(&mut fx.world, bear, far);
    let hero = fx.hero;
    kill(&mut fx, hero);
    assert!(!fx.world.alive(fx.hero));
    fx.world.bear_returns(bear, Target::None);
    assert!(fx.pos(bear).within(far, rules::units(100)));
}

#[test]
fn summoning_a_bear_without_a_seated_druid_fails_and_leaves_no_bear_behind() {
    let mut fx = druid(2000);
    let bodies = fx.world.entities.len();
    fx.world.seats[0].unit = None;
    full_mana(&mut fx.world, fx.hero);
    assert!(!fx.world.cast_spirit_bear(fx.hero, 0));
    assert_eq!(fx.world.entities.len(), bodies);
    assert!(fx.world.lone_druid.bears.is_empty());
}

/// A druid reset after his bear died holding a Radiance summons a bear with an empty bag:
/// the stashed bag goes with the reset.
#[test]
fn a_reset_druid_summons_a_bear_with_an_empty_bag() {
    let mut fx = druid(2000);
    fx.world.cheats = true;
    let bear = cast_bear(&mut fx);
    arm(&mut fx, bear, "item_radiance");
    kill(&mut fx, bear);
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    fx.step(2);
    assert!(fx.world.lone_druid.bears.is_empty());
    learn(&mut fx, 1, [0, 0, 0, 1, 0]);
    let again = cast_bear(&mut fx);
    let bag = fx.world.inventory.get(again).expect("bag");
    assert!(
        bag.slots.iter().all(Option::is_none),
        "no Radiance comes back"
    );
}

fn true_form(fx: &mut HeroTestFixture) -> i32 {
    learn(fx, 6, [1, 1, 1, 1, 1]);
    let max_hp = |fx: &HeroTestFixture| fx.world.stat_bonus.get(fx.hero).map_or(0, |b| b.max_hp);
    let before = max_hp(fx);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TRUE_FORM), Target::None)
    );
    fx.step(3 * 30);
    let run = fx.world.lone_druid.forms[0];
    assert!(run.changed);
    assert_eq!(run.added_hp, 500, "rank one's bonus_hp");
    assert_eq!(max_hp(fx) - before, 500);
    before
}

/// True Form takes back exactly the health its change added, when it runs out.
#[test]
fn true_form_takes_back_exactly_the_health_it_added() {
    let mut fx = druid(2000);
    let before = true_form(&mut fx);
    fx.step(30 * 30);
    assert!(fx.world.lone_druid.forms.is_empty());
    let max_hp = fx.world.stat_bonus.get(fx.hero).map_or(0, |b| b.max_hp);
    assert_eq!(max_hp, before);
}

/// A reset mid-form ends True Form with the reset, its health given back.
#[test]
fn a_reset_mid_true_form_gives_its_health_back() {
    let mut fx = druid(2000);
    fx.world.cheats = true;
    let before = true_form(&mut fx);
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(fx.world.lone_druid.forms.is_empty());
    let max_hp = fx.world.stat_bonus.get(fx.hero).map_or(0, |b| b.max_hp);
    assert_eq!(max_hp, before);
}

#[test]
fn spirit_bear_drops_rapier_and_gem_on_death() {
    let mut fx = druid(2000);
    let bear = cast_bear(&mut fx);
    let at = fx.mid + Vec2::from_ints(700, 0);
    stand_by(&mut fx.world, bear, at);
    give_item_key(&mut fx.world, bear, 0, "item_rapier");
    give_item_key(&mut fx.world, bear, 1, "item_gem");
    give_item_key(&mut fx.world, bear, 2, "item_boots");
    fx.world.refresh_stats();
    kill(&mut fx, bear);
    assert!(!fx.world.entities.contains(bear));
    let dropped: Vec<(ItemId, Vec2)> = fx
        .world
        .loot
        .iter()
        .map(|(unit, loot)| (loot.0.id, fx.world.pos(unit).expect("on the ground")))
        .collect();
    for item in [ItemId::RAPIER, ItemId::GEM_OF_TRUE_SIGHT] {
        let (_, lies) = dropped
            .iter()
            .find(|(id, _)| *id == item)
            .unwrap_or_else(|| panic!("{item:?} dropped: {dropped:?}"));
        assert!(
            lies.within(at, rules::units(200)),
            "{item:?} lies where the bear fell"
        );
    }
    let kept = fx.world.lone_druid.bears[0]
        .bag
        .as_ref()
        .expect("the bear's bag is kept");
    let held: Vec<ItemId> = kept.held().map(|stack| stack.id).collect();
    assert_eq!(held, [ItemId::BOOTS], "the rest waits for the next summon");
}

/// A druid at `level` with Entangle and Spirit Bear learned, and his bear.
fn bear_at_level(level: u8) -> (HeroTestFixture, Entity) {
    let mut fx = druid(2000);
    learn(&mut fx, level, [1, 0, 0, 1, 0]);
    let bear = cast_bear(&mut fx);
    fx.step(2);
    (fx, bear)
}

fn learned(slots: &[u8]) -> Talents {
    slots.iter().fold(Talents::default(), |held, &slot| {
        held.with(TalentSlot(slot))
    })
}

/// The bear's book carries `npc_dota_lone_druid_bear1`'s eight talents, two a tier.
#[test]
fn the_bears_book_names_its_eight_talents_two_a_tier() {
    let (fx, bear) = bear_at_level(1);
    let book = fx.world.abilities.get(bear).expect("the bear's book");
    let tree = [
        "special_bonus_magic_resistance_10",
        "special_bonus_movement_speed_15",
        "special_bonus_armor_4",
        "special_bonus_unique_lone_druid_spirit_bear_return_cd",
        "special_bonus_hp_500",
        "special_bonus_attack_damage_30",
        "special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled",
        "special_bonus_unique_lone_druid_spirit_bear_demolish",
    ];
    for (slot, key) in (0u8..).zip(tree) {
        assert_eq!(book.talent_key(TalentSlot(slot)), Some(key), "{slot}");
    }
    assert_eq!(fx.world.bear_talents(bear), Some(Talents::default()));
}

/// Each tier opens at the druid's talent level (10, 15, 20, 25), one talent of its two.
#[test]
fn the_bear_learns_each_tier_at_the_druids_talent_level() {
    let (mut fx, bear) = bear_at_level(9);
    assert!(!fx.world.can_learn_bear_talent(bear, TalentSlot(0)));
    for (level, tier) in [(10, 0u8), (15, 1), (20, 2), (25, 3)] {
        learn(&mut fx, level, [1, 0, 0, 1, 0]);
        if tier < 3 {
            let next = TalentSlot(2 * tier + 2);
            assert!(
                !fx.world.can_learn_bear_talent(bear, next),
                "{next:?} waits"
            );
        }
        assert!(fx.world.learn_bear_talent(bear, TalentSlot(2 * tier)));
        let other = TalentSlot(2 * tier + 1);
        assert!(
            !fx.world.can_learn_bear_talent(bear, other),
            "{other:?} waits"
        );
    }
    assert_eq!(fx.world.bear_talents(bear), Some(learned(&[0, 2, 4, 6])));
}

/// What the bear learned stays with its slot: the bear summoned after its death wears it.
#[test]
fn the_bears_talents_outlive_its_death_and_come_back_with_the_next_summon() {
    let (mut fx, bear) = bear_at_level(20);
    assert!(fx.world.learn_bear_talent(bear, TalentSlot(4)));
    kill(&mut fx, bear);
    assert!(fx.world.spirit_bear_of(fx.hero).is_none());
    assert!(
        !fx.world.learn_bear_talent(bear, TalentSlot(0)),
        "a dead bear learns nothing"
    );
    reset_cast(&mut fx.world, fx.hero, AbilityId::SPIRIT_BEAR);
    let again = cast_bear(&mut fx);
    assert_ne!(again, bear, "a new body");
    assert_eq!(fx.world.bear_talents(again), Some(learned(&[4])));
    let book = fx.world.abilities.get(again).expect("the bear's book");
    assert!(book.has_talent_key("special_bonus_hp_500"));
    assert!(!fx.world.can_learn_bear_talent(again, TalentSlot(4)));
}

/// The druid's tree and the bear's are learned apart, each through its own route.
#[test]
fn the_bears_tree_and_the_druids_are_learned_apart() {
    let (mut fx, bear) = bear_at_level(10);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(
        fx.world.can_learn_bear_talent(bear, TalentSlot(0)),
        "the druid's pick leaves the bear's tier open"
    );
    assert!(fx.world.learn_bear_talent(bear, TalentSlot(1)));
    let druid_talents = fx.world.abilities.get(fx.hero).expect("book").talents;
    assert_eq!(druid_talents, learned(&[0]));
    assert_eq!(fx.world.bear_talents(bear), Some(learned(&[1])));
    assert!(
        !fx.world.learn_talent(bear, TalentSlot(0)),
        "the hero route refuses the bear"
    );
    assert!(
        !fx.world.learn_bear_talent(fx.hero, TalentSlot(0)),
        "the bear route refuses the druid"
    );
}

/// Return's talent: a 2.5 s channel, and a 0.2 s cooldown for double tapping.
#[test]
fn the_return_talent_channels_two_and_a_half_seconds_and_recharges_in_a_fifth() {
    let (mut fx, bear) = bear_at_level(15);
    let timing = |world: &World| {
        let id = AbilityId::SPIRIT_BEAR_RETURN;
        (
            world.ability_duration(bear, id, 1),
            world.ability_cooldown(bear, id, 1),
        )
    };
    let second = rules::TICKS_PER_SECOND;
    assert_eq!(timing(&fx.world), (3 * second, 30 * second));
    assert!(fx.world.learn_bear_talent(bear, TalentSlot(3)));
    assert_eq!(timing(&fx.world), (5 * second / 2, second / 5));
    stand_by(&mut fx.world, bear, fx.mid + Vec2::from_ints(2500, 0));
    let slot = slot_of(&fx.world, bear, AbilityId::SPIRIT_BEAR_RETURN);
    let cast = Order::Cast {
        slot,
        target: Target::None,
    };
    order_bear(&mut fx.world, bear, cast);
    fx.step(5 * second / 2 - 8);
    assert!(!fx.pos(bear).within(fx.pos(fx.hero), rules::units(500)));
    fx.step(12);
    assert!(fx.pos(bear).within(fx.pos(fx.hero), rules::units(300)));
}

/// The bear's generic talents are stats of the bear's, none of the druid's.
#[test]
fn the_bears_hp_armor_and_resistance_talents_add_to_the_bear_alone() {
    let (mut fx, bear) = bear_at_level(20);
    let before = stats_of(&fx.world, bear);
    let druid_before = stats_of(&fx.world, fx.hero);
    for slot in [0, 2, 4] {
        assert!(fx.world.learn_bear_talent(bear, TalentSlot(slot)));
    }
    fx.step(1);
    let after = stats_of(&fx.world, bear);
    assert_eq!(after.max_hp, before.max_hp + Fixed::from_int(500));
    assert_eq!(after.armor, before.armor + Fixed::from_int(4));
    // The bear's own resistance (more than its 25% `bear_magic_resistance`: real Dota shows
    // 26.1875%) and special_bonus_magic_resistance_10 multiply: 1 - (1 - before) * 0.90.
    assert_eq!(
        after.magic_resist_bp,
        10_000 - (10_000 - before.magic_resist_bp) * 9 / 10
    );
    let druid_after = stats_of(&fx.world, fx.hero);
    assert_eq!(druid_after.max_hp, druid_before.max_hp);
    assert_eq!(druid_after.armor, druid_before.armor);
}

/// The other sides of the first and third tiers: fifteen speed and thirty damage.
#[test]
fn the_bears_speed_and_damage_talents_add_fifteen_speed_and_thirty_damage() {
    let (mut fx, bear) = bear_at_level(20);
    let before = stats_of(&fx.world, bear);
    for slot in [1, 5] {
        assert!(fx.world.learn_bear_talent(bear, TalentSlot(slot)));
    }
    fx.step(1);
    let after = stats_of(&fx.world, bear);
    assert_eq!(after.move_speed, before.move_speed + Fixed::from_int(15));
    assert_eq!(after.damage, before.damage + 30);
}

/// What `target` loses over one step of a copy of `world`, with an attack of 100 by `by` on it.
fn lost_in_a_step(world: &World, by: Option<Entity>, target: Entity) -> Fixed {
    let mut world = world.clone();
    let before = hp_of(&world, target);
    if let Some(by) = by {
        push_attack_hit(&mut world, by, target, 100);
    }
    world.step();
    before - hp_of(&world, target)
}

/// What one bear attack of 100 takes off `target` in `world`, and nothing else.
fn bear_blow(world: &World, bear: Entity, target: Entity) -> i32 {
    hundredths(lost_in_a_step(world, Some(bear), target) - lost_in_a_step(world, None, target))
}

/// Demolish's talent takes its building bonus from 20% to 35%.
#[test]
fn the_demolish_talent_takes_the_building_bonus_to_thirty_five_percent() {
    let (mut fx, bear) = bear_at_level(25);
    let at = fx.mid + Vec2::from_ints(300, 300);
    let barracks = fx
        .world
        .spawn_unit(&bota_core::BARRACKS_MELEE, Team::Dire, at);
    fx.world.refresh_stats();
    let blows = |world: &World| {
        let mut world = world.clone();
        let mut events = super::hero_harness::attack_hit_events(&mut world, bear, barracks, 100);
        events.extend(world.step());
        super::hero_harness::hits_on(&events, barracks).collect::<Vec<_>>()
    };
    // Separate 20 and 35 bonus damage packets both pay the barracks’ 15 armor.
    assert_eq!(blows(&fx.world), [53, 11]);
    assert!(fx.world.learn_bear_talent(bear, TalentSlot(7)));
    assert_eq!(blows(&fx.world), [53, 19]);
}

/// The entangled talent: the bear's attacks deal 15% more to an entangled unit, none more to
/// one that is not, and none more without it.
#[test]
fn the_entangled_talent_adds_fifteen_percent_against_entangled_units() {
    let (mut fx, bear) = bear_at_level(25);
    let free = bear_blow(&fx.world, bear, fx.foe);
    let mut plain = fx.world.clone();
    assert!(fx.world.learn_bear_talent(bear, TalentSlot(6)));
    assert_eq!(
        bear_blow(&fx.world, bear, fx.foe),
        free,
        "the foe is not entangled"
    );
    for world in [&mut fx.world, &mut plain] {
        for _ in 0..5 {
            push_attack_hit(world, bear, fx.foe, 28);
            world.step();
        }
        assert!(world.wears_effect(fx.foe, EffectId::LONE_DRUID_ENTANGLED));
    }
    let bonus = |world: &mut World| {
        let mut events = super::hero_harness::attack_hit_events(world, bear, fx.foe, 100);
        events.extend(world.step());
        let inflictor = Some(bota_proto::Inflictor::Ability(
            AbilityId::SPIRIT_BEAR_DEMOLISH,
        ));
        super::hero_harness::damage_from(&events, bear, fx.foe, inflictor)
    };
    // The talent adds a separate 15% attack packet. The 15 Physical
    // through Pudge’s 13/6 armor reports 14.
    assert_eq!(bonus(&mut plain), None);
    assert_eq!(bonus(&mut fx.world), Some(14));
}

#[test]
fn stashed_bear_bag_respects_backpack_pause_half_rate_and_bottle_rune_expiry() {
    let (mut fx, bear) = bear_at_level(12);
    let tps = rules::TICKS_PER_SECOND;
    let mut bottle =
        crate::game::ItemStack::bought(ItemId::BOTTLE, SlotId(0), fx.world.tick).expect("bottle");
    bottle.cooldown = 30 * tps;
    bottle.rune = Some(crate::game::HeldRune {
        kind: bota_proto::RuneKind::Haste,
        ticks_left: 40 * tps,
        gold: 0,
        was_full: true,
    });
    let refresher_id = bota_core::item_by_key("item_refresher").unwrap();
    let mut refresher =
        crate::game::ItemStack::bought(refresher_id, SlotId(0), fx.world.tick).expect("refresher");
    refresher.cooldown = 120 * tps;
    let mut bkb = crate::game::ItemStack::bought(
        bota_core::item_by_key("item_black_king_bar").unwrap(),
        SlotId(0),
        fx.world.tick,
    )
    .expect("bkb");
    bkb.cooldown = 120 * tps;
    let bag = fx.world.inventory.get_mut(bear).unwrap();
    bag.slots[0] = Some(bottle);
    bag.slots[6] = Some(refresher);
    bag.slots[7] = Some(bkb);

    kill(&mut fx, bear);
    let stashed_from = fx.world.tick;
    fx.step(60 * tps);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[3].cooldown = 0;
    let reborn = cast_bear(&mut fx);
    let bag = fx.world.inventory.get(reborn).unwrap();
    let bottle_after = bag.slots[0].expect("bottle");
    assert_eq!(bottle_after.cooldown, 0, "active slot ticked at full rate");
    assert!(
        bottle_after.rune.is_none(),
        "bottled rune expired while bear was dead"
    );
    assert_eq!(
        bag.slots[6].expect("refresher").cooldown,
        120 * tps,
        "cooldown_in_inventory item stayed paused in backpack"
    );
    let bkb_after = bag.slots[7].expect("bkb").cooldown;
    let stashed = fx.world.tick - stashed_from;
    assert_eq!(
        bkb_after,
        120 * tps - stashed / 2,
        "ordinary backpack item ticked at half rate over {stashed} ticks"
    );
}

#[test]
fn bear_helm_use_transfers_custody_and_locks_the_bears_item_clock() {
    let mut fx = druid(600);
    let bear = cast_bear(&mut fx);
    let facing = fx.world.transform.get(bear).unwrap().facing;
    let at = bota_core::point_ahead(fx.pos(bear), facing, Fixed::from_int(120));
    let creep = spawn_creep(&mut fx.world, Team::Dire, at);
    give_item(
        &mut fx.world,
        bear,
        SlotId(0),
        ItemId::HELM_OF_THE_DOMINATOR,
    );
    give_item(&mut fx.world, bear, SlotId(0), ItemId::ENERGY_BOOSTER);
    fx.world.settle();
    full_mana(&mut fx.world, bear);
    let use_helm = Order::Use {
        slot: ItemSlot(0),
        target: Target::Unit(wire_id(creep)),
    };
    fx.world
        .validate_order(SlotId(0), Some(wire_id(bear)), &use_helm)
        .unwrap();
    order_bear(&mut fx.world, bear, use_helm);
    fx.step(30);
    assert_eq!(
        fx.world.team.get(creep),
        Some(&Team::Radiant),
        "{:?}",
        fx.world.refused
    );
    assert!(fx.has_modifier(creep, |held| {
        matches!(held.kind, ModifierKind::Dominated { .. }) && held.source == Some(bear)
    }));
    fx.world.inventory.get_mut(bear).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .cooldown = 0;
    fx.world
        .push_hit(Some(fx.foe), creep, 25, bota_proto::DamageKind::Pure, None);
    fx.step(1);
    assert!(fx.world.owes_wait(bear, ItemId::HELM_OF_THE_DOMINATOR));
    assert!(!fx.world.owes_wait(fx.hero, ItemId::HELM_OF_THE_DOMINATOR));
}

#[test]
fn bear_carries_passive_gem_sight_and_loses_sale_windows_when_druid_dies() {
    let mut fx = druid(600);
    let bear = cast_bear(&mut fx);
    give_item(&mut fx.world, bear, SlotId(0), ItemId::GEM_OF_TRUE_SIGHT);
    give_item(&mut fx.world, bear, SlotId(0), ItemId::POWER_TREADS);
    fx.world.refresh_stats();
    let gem = bota_core::item_def(ItemId::GEM_OF_TRUE_SIGHT)
        .unwrap()
        .passive_true_sight;
    assert!(gem > 0);
    assert_eq!(stats_of(&fx.world, bear).true_sight, Fixed::from_int(gem));
    let stack = fx.world.inventory.get_mut(bear).unwrap().slots[1]
        .as_mut()
        .unwrap();
    stack.for_sale = true;
    stack.disassemble_until = fx.world.tick + 100;
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    let stack = super::support::slot_of(&fx.world, bear, 1).expect("living bear keeps the item");
    assert!(!stack.for_sale);
    assert_eq!(stack.disassemble_until, 0);
}

#[test]
fn spirit_bear_neutral_copy_syncs_on_summon_keeps_independent_cd_and_ticks_while_stashed() {
    let mut fx = druid(600);
    let tps = rules::TICKS_PER_SECOND;
    let cup = bota_core::item_by_key("item_kobold_cup").expect("kobold cup");
    let brawny = bota_core::item_by_key("item_enhancement_brawny").expect("brawny");
    let mystical = bota_core::item_by_key("item_enhancement_mystical").expect("mystical");
    let equip = |world: &mut World, entity: Entity, artifact: ItemId, ench: ItemId| {
        let mut a = crate::game::ItemStack::granted(artifact, SlotId(0), world.tick, 0);
        a.level = 1;
        let mut e = crate::game::ItemStack::granted(ench, SlotId(0), world.tick, 0);
        e.level = 1;
        world.inventory.get_mut(entity).unwrap().neutral = Some(crate::game::NeutralSlot {
            artifact: a,
            enchantment: e,
            tier: 1,
        });
    };

    equip(&mut fx.world, fx.hero, cup, brawny);
    fx.world.settle();

    // 1. Summon tick: bear must immediately receive the neutral copy before tick_lone_druid runs
    // and start at full HP including Brawny's bonus health.
    assert!(fx.world.cast_spirit_bear(fx.hero, 3));
    let bear = fx.world.spirit_bear_of(fx.hero).expect("bear summoned");
    assert_eq!(
        fx.world
            .inventory
            .get(bear)
            .and_then(|bag| bag.neutral)
            .map(|n| (n.artifact.id, n.enchantment.id)),
        Some((cup, brawny)),
        "summon_bear must copy Lone Druid's neutral slot immediately on summon"
    );
    assert_eq!(
        fx.hp(bear),
        stats_of(&fx.world, bear).max_hp,
        "summoned bear must start at full HP including neutral enchantment health"
    );

    // 2. Bear uses its neutral artifact -> independent body_item_clocks cooldown, druid stays ready.
    fx.step(1);
    assert!(
        fx.world.use_item(
            bear,
            bota_proto::NEUTRAL_SLOT,
            Target::None,
            &mut Vec::new()
        ),
        "bear must be able to activate its copied Kobold Cup"
    );
    assert!(fx.world.owes_wait(bear, cup));
    assert!(!fx.world.owes_wait(fx.hero, cup));
    let bear_cd_before = fx
        .world
        .inventory
        .get(bear)
        .unwrap()
        .neutral
        .unwrap()
        .artifact
        .cooldown;
    assert_eq!(bear_cd_before, 40 * tps, "Kobold Cup cooldown 40 s");

    // 3. Swapping only the enchantment must preserve the bear's artifact cooldown.
    equip(&mut fx.world, fx.hero, cup, mystical);
    fx.step(1);
    let after_swap = fx.world.inventory.get(bear).unwrap().neutral.unwrap();
    assert_eq!(after_swap.enchantment.id, mystical);
    assert_eq!(
        after_swap.artifact.cooldown,
        bear_cd_before - 1,
        "enchantment-only swap must preserve bear's artifact cooldown (one tick elapsed)"
    );

    // 4. Killing and resummoning bear after 10s must advance the stashed neutral artifact cooldown.
    let cd_at_death = after_swap.artifact.cooldown;
    kill(&mut fx, bear);
    fx.step(10 * tps);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[3].cooldown = 0;
    let reborn = cast_bear(&mut fx);
    let cd_reborn = fx
        .world
        .inventory
        .get(reborn)
        .unwrap()
        .neutral
        .unwrap()
        .artifact
        .cooldown;
    assert!(
        cd_reborn <= cd_at_death.saturating_sub(9 * tps),
        "stashed bear neutral cooldown must tick down while bear is dead: death={cd_at_death}, reborn={cd_reborn}"
    );

    // 5. Unequipping druid's neutral cleans up the bear's copy.
    fx.world.inventory.get_mut(fx.hero).unwrap().neutral = None;
    fx.step(1);
    assert!(
        fx.world.inventory.get(reborn).unwrap().neutral.is_none(),
        "removing druid's neutral must clear bear's copy"
    );
}
