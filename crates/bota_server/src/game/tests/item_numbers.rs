//! Retired 7.41f Guardian Greaves modifier internal check + shared test helpers used by `on_attack`.
//! Behavioral item stat & defense tests live in `crates/bota_e2e/tests/items_shop/`.

use bota_core::{ModifierKind, rules};
use bota_proto::{EventKind, Fixed, HeroId, ItemId, Order, SlotId, Team, Vec2};

use crate::game::{Entity, World};

use super::support::*;

fn hero_out_of_fountain(hero: HeroId) -> (World, Entity) {
    let mut cfg = config();
    cfg.picks[0].hero = hero;
    let mut world = World::for_match(&cfg, cfg.rng());
    let unit = world.seats[0].unit.expect("stood up");
    world.transform.get_mut(unit).expect("standing").pos = Vec2::from_ints(9000, 9216);
    run(&mut world, rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
    (world, unit)
}

/// A hero walked out of the fountain past its lingering mending, after its seat bought `items`
/// through the shop, one a tick, into its first slots.
pub(super) fn out_of_fountain_after_buying(items: &[ItemId]) -> (World, Entity) {
    let (mut world, hero) = a_hero_with_gold(30_000);
    for (slot, &item) in items.iter().enumerate() {
        let gold_before = world.seats[0].gold;
        let events = seat_order(&mut world, Order::Buy { item });
        assert!(
            events.iter().any(|event| matches!(
                event.kind(),
                EventKind::ItemBought { item: bought, .. } if bought == item
            )),
            "{item:?} is sold"
        );
        assert_eq!(
            gold_before - world.seats[0].gold,
            price_of(item),
            "{item:?}"
        );
        assert_eq!(slot_of(&world, hero, slot).map(|held| held.id), Some(item));
    }
    if items.is_empty() {
        world.step();
    }
    world.transform.get_mut(hero).expect("standing").pos = Vec2::from_ints(9000, 9216);
    run(&mut world, rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
    (world, hero)
}

/// An enemy hero at a spot.
pub(super) fn foe_hero(world: &mut World, at: Vec2) -> Entity {
    world.spawn_hero(Team::Dire, at, SlotId(1), HeroId::SHADOW_FIEND)
}

/// 7.41f's Guardian Greaves low-health bonus (effect 112) stays in the rules, laid by no aura since
/// 7.42: put on a hero (as a test attaches retired content), it mends 14.5 a second less the
/// Guardian Aura's own share, as 7.41f's did on top of that aura.
#[test]
fn the_kept_greaves_low_health_bonus_mends_what_it_did_where_it_is_laid() {
    let greaves = ItemId(144);
    let (mut world, hero) = hero_out_of_fountain(HeroId::SHADOW_FIEND);
    let bare = world.stats.get(hero).expect("derived").hp_regen;
    let bonus = ModifierKind::ItemBuff {
        item: greaves,
        index: 1,
        amount: 0,
        since: 0,
    };
    assert_eq!(bonus.effect_id(), bota_proto::EffectId(112));
    put_on(&mut world, hero, bonus, 300);
    world.step();
    let aura = bota_core::item_def(greaves)
        .expect("a row")
        .values
        .iter()
        .find(|(key, _)| *key == "aura_health_regen")
        .expect("the Guardian Aura's regeneration")
        .1[0]
        .hundredths();
    let tenths = (1450 - aura) / 10;
    assert_eq!(
        world.stats.get(hero).expect("derived").hp_regen - bare,
        Fixed::from_ratio(10 * tenths, 100 * rules::TICKS_PER_SECOND as i32)
    );
}
