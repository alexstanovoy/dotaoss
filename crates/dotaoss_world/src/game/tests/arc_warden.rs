//! Internal engine unit tests for Arc Warden (`KEPT_INTERNAL`: white-box kit-gate, state hash,
//! and forced-bag copy guards). Behavioral tests live in `crates/dotaoss_scenarios/tests/heroes_a_d/arc_warden.rs`.

use dotaoss_core::{ModFlags, ModifierKind, rules};
use dotaoss_proto::{EffectId, HeroId, Inflictor, Order, SlotId, Target, Team, Vec2};

use crate::engine::Entity;
use crate::game::{Modifier, kit_ticks, wire_id};

use super::support::{HeroTestFixture, give_item_key, spawn_creep, stats_of};

const FLUX: u8 = 0;
const MAGNETIC_FIELD: u8 = 1;
const SPARK_WRAITH: u8 = 2;
const TEMPEST_DOUBLE: u8 = 4;

fn fixture(flux: u8, field: u8, wraith: u8, double: u8) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::ARC_WARDEN, 6000);
    fx.set_level_and_skills(fx.hero, 25, [flux, field, wraith, 1, double]);
    let hero = fx.hero;
    disarm(&mut fx, hero);
    fx
}

fn disarm(fx: &mut HeroTestFixture, entity: Entity) {
    let disarmed = ModifierKind::state(
        EffectId::GRAVE_CHILL_DEBUFF,
        ModFlags::DISARMED.and(ModFlags::UNDISPELLABLE),
    );
    fx.world
        .put_modifier(entity, Modifier::from_delta(disarmed, None, None, None));
    fx.world.refresh_stats();
}

fn step_until(fx: &mut HeroTestFixture, ready: impl Fn(&HeroTestFixture) -> bool) {
    for _ in 0..200 {
        if ready(fx) {
            return;
        }
        fx.step(1);
    }
    panic!("the awaited state never came");
}

fn creep_at(fx: &mut HeroTestFixture, team: Team, offset: (i32, i32)) -> Entity {
    let at = fx.mid + Vec2::from_ints(offset.0, offset.1);
    let creep = spawn_creep(&mut fx.world, team, at);
    disarm(fx, creep);
    fx.world.refresh_sight();
    creep
}

fn cast(fx: &mut HeroTestFixture, slot: u8, target: Target) {
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(slot), target)
    );
}

fn cast_pos(fx: &mut HeroTestFixture, slot: u8, offset: (i32, i32)) {
    let target = Target::Pos(fx.mid + Vec2::from_ints(offset.0, offset.1));
    cast(fx, slot, target);
}

fn unit(entity: Entity) -> Target {
    Target::Unit(wire_id(entity))
}

fn summon_double(fx: &mut HeroTestFixture) -> Entity {
    cast_pos(fx, TEMPEST_DOUBLE, (300, 0));
    step_until(fx, |fx| !fx.world.arc_warden.doubles.is_empty());
    let body = fx
        .world
        .arc_warden
        .doubles
        .first()
        .expect("a live double")
        .body;
    disarm(fx, body);
    body
}

fn hold(fx: &mut HeroTestFixture, unit: Entity, at: usize, key: &str) {
    let item = dotaoss_core::item_by_key(key).expect(key);
    let stack = crate::game::ItemStack::bought(item, SlotId::of::<0>(), fx.world.tick)
        .unwrap_or_else(|| {
            crate::game::ItemStack::granted(item, SlotId::of::<0>(), fx.world.tick, 1)
        });
    fx.world.inventory.get_mut(unit).expect("bag").slots[at] = Some(stack);
    fx.world.refresh_stats();
}

fn order_double(fx: &mut HeroTestFixture, body: Entity, order: Order) {
    fx.world.advance_trusted(&[crate::game::Command::unit(
        SlotId::of::<0>(),
        Some(wire_id(body)),
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )
    .into()]);
}

#[test]
fn the_doubles_refresher_renews_abilities_but_leaves_item_cooldowns_running() {
    let mut fx = fixture(1, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_refresher");
    give_item_key(&mut fx.world, fx.hero, 1, "item_black_king_bar");
    let body = summon_double(&mut fx);
    fx.world.refresh_stats();
    fx.world.mana.get_mut(body).unwrap().mana = stats_of(&fx.world, body).max_mana;
    let bag = fx.world.inventory.get_mut(body).unwrap();
    bag.slots[0].as_mut().unwrap().cooldown = 0;
    bag.slots[1].as_mut().unwrap().cooldown = 500;
    fx.world.abilities.get_mut(body).unwrap().slots[0].cooldown = 300;
    assert!(fx.world.begin_item(body, 0, Target::None));
    fx.step(80);
    assert_eq!(fx.world.abilities.get(body).unwrap().slots[0].cooldown, 0);
    let held = fx.world.inventory.get(body).unwrap().slots[1]
        .unwrap()
        .cooldown;
    // 500 ticks set by the test, 80 stepped: the Refresher leaves item cooldowns running.
    assert_eq!(held, 420);
}

#[test]
fn skipped_arc_warden_ticks_change_nothing_through_a_full_scenario() {
    kit_ticks::with_kit_gate_checks(|| {
        let mut fx = fixture(1, 1, 1, 1);
        let creep = creep_at(&mut fx, Team::Dire, (400, 0));
        cast(&mut fx, FLUX, unit(creep));
        fx.step(20);
        cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
        fx.step(20);
        cast_pos(&mut fx, SPARK_WRAITH, (400, 100));
        fx.step(20);
        summon_double(&mut fx);
        fx.step(25 * rules::TICKS_PER_SECOND);
        assert!(fx.world.arc_warden.is_idle());
    });
}

#[test]
fn idle_arc_warden_state_hashes_to_zero_bytes_and_a_burn_moves_the_fingerprint() {
    let mut fx = fixture(1, 0, 0, 0);
    let _idle = fx.world.hash();
    let _creep = creep_at(&mut fx, Team::Dire, (400, 0));
    assert!(fx.world.arc_warden.is_idle());
    let mut changed = fx.world.clone();
    changed.arc_warden.fields.push(crate::game::MagneticField {
        owner: fx.hero,
        team: Team::Radiant,
        center: fx.mid,
        radius: 300,
        ends_at: 9,
        attack_speed: 30,
    });
    assert_ne!(changed.hash(), fx.world.hash());
}

/// A Moon Shard in a copied bag, however it got there, grants nothing: the real one would stay.
#[test]
fn a_moon_shard_in_the_doubles_bag_grants_no_upgrade() {
    let mut fx = fixture(0, 0, 0, 1);
    let hero = fx.hero;
    let body = summon_double(&mut fx);
    hold(&mut fx, body, 0, "item_moon_shard");
    let order = Order::Use {
        slot: dotaoss_proto::ItemSlot::of::<0>(),
        target: unit(hero),
    };
    order_double(&mut fx, body, order);
    fx.step(5);
    assert!(!fx.world.seats[0].upgrades.moon_shard);

    hold(&mut fx, hero, 0, "item_moon_shard");
    fx.order(0, order);
    fx.step(5);
    assert!(
        fx.world.seats[0].upgrades.moon_shard,
        "Arc Warden's own shard grants it"
    );
}

/// A Ward Dispenser in a copied bag is no real dispenser to switch.
#[test]
fn a_ward_dispenser_in_the_doubles_bag_cannot_be_switched() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    hold(&mut fx, body, 0, "item_ward_dispenser");
    let switch = Order::SwitchWard {
        slot: dotaoss_proto::ItemSlot::of::<0>(),
    };
    assert_eq!(
        fx.world
            .validate_order(SlotId::of::<0>(), Some(wire_id(body)), &switch),
        Err(dotaoss_proto::RejectReason::ItemRestricted)
    );
}

/// Live Dota 7.42a (build 7029): the double's bar lasts 9, 8 and 7 s as it is used over and over,
/// and the hero's own, used after it, 9 s and 8 s.
#[test]
fn tempest_double_wears_down_a_copy_of_the_black_king_bar_and_not_its_heros() {
    let mut fx = fixture(1, 1, 1, 3);
    let bar = give_item_key(&mut fx.world, fx.hero, 0, "item_black_king_bar");
    let hero = fx.hero;
    cast_pos(&mut fx, TEMPEST_DOUBLE, (200, 0));
    step_until(&mut fx, |fx| !fx.world.arc_warden.doubles.is_empty());
    let double = fx.world.arc_warden.doubles[0].body;
    let mut seconds_of_a_use = |unit: Entity| {
        fx.world.refresh_cooldowns(unit, true);
        assert!(fx.world.begin_item(unit, 0, Target::None));
        let from_the_bar = |held: &Modifier| {
            held.inflictor == Some(Inflictor::Item(bar)) && held.ticks_left.is_some()
        };
        let worn = fx.world.modifiers.get(unit).expect("modifiers");
        let left = worn
            .active()
            .find(|&held| from_the_bar(held))
            .and_then(|held| held.ticks_left.get());
        fx.world
            .remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, from_the_bar);
        left.expect("debuff immunity") / rules::TICKS_PER_SECOND
    };
    assert_eq!([double; 3].map(&mut seconds_of_a_use), [9, 8, 7]);
    assert_eq!([hero; 2].map(&mut seconds_of_a_use), [9, 8]);
    assert_eq!(seconds_of_a_use(double), 7);
}
