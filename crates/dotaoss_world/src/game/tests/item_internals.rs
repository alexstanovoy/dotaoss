//! Internal white-box state-hash, RNG, slot-charge, and order-edge tests for items.

/// Retired 7.41f Guardian Greaves modifier internal check + shared test helpers used by `on_attack`.
/// Behavioral item stat & defense tests live in `crates/dotaoss_scenarios/tests/items_shop/`.
pub(super) mod item_numbers {
    use dotaoss_core::{ModifierKind, rules};
    use dotaoss_proto::{EventKind, Fixed, HeroId, ItemId, Order, SlotId, Team, Vec2};

    use crate::game::{Entity, World};

    use super::super::support::*;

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
    pub(crate) fn out_of_fountain_after_buying(items: &[ItemId]) -> (World, Entity) {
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
    pub(crate) fn foe_hero(world: &mut World, at: Vec2) -> Entity {
        world.spawn_hero(Team::Dire, at, SlotId::of::<1>(), HeroId::SHADOW_FIEND)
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
        assert_eq!(bonus.effect_id(), dotaoss_proto::EffectId(112));
        put_on(&mut world, hero, bonus, 300);
        world.step();
        let aura = dotaoss_core::item_def(greaves)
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

    /// A match hero of the plain kind beside its fountain, its seat holding
    /// `gold`, one tick on.
    fn a_hero_with_gold(gold: i32) -> (crate::game::World, crate::game::Entity) {
        let (mut world, hero) = super::super::support::match_hero();
        world.seats[0].gold = gold;
        world.settle();
        // A tick past settling, so the fountain's effect is already on.
        world.step();
        (world, hero)
    }

    fn price_of(item: dotaoss_proto::ItemId) -> i32 {
        dotaoss_core::ITEMS[usize::from(item.0)].cost
    }
}

/// Internal `backwards` tie-break & attack-proc wait-group helper tests for Item Wave C.
/// Behavioral Item Wave C tests live in `crates/dotaoss_scenarios/tests/items_shop/item_wave_c.rs`.
mod item_wave_c {
    use dotaoss_core::item_def;
    use dotaoss_proto::{HeroId, ItemId, Target, Team, Vec2};

    use crate::game::{Entity, World};

    use super::super::support::spawn_seated;
    use super::super::support::{hand_item, run as step_ticks};

    fn spawn_hero(world: &mut World, team: Team, hero: HeroId, at: Vec2) -> Entity {
        let e = spawn_seated(world, world.seats.len() as u8, team, hero, at);
        world.settle();
        e
    }

    fn two_heroes(h1: HeroId, team2: Team, h2: HeroId, dx: i32) -> (World, Entity, Entity) {
        let mut world = World::new();
        let a = spawn_hero(&mut world, Team::Radiant, h1, Vec2::from_ints(5000, 5000));
        let b = spawn_hero(&mut world, team2, h2, Vec2::from_ints(5000 + dx, 5000));
        (world, a, b)
    }

    #[test]
    fn smoke_spread_takes_newcomers_in_tick_order() {
        let (mut world, user, ally) = two_heroes(HeroId::LION, Team::Radiant, HeroId::SVEN, 200);
        let first = spawn_hero(
            &mut world,
            Team::Radiant,
            HeroId::PUDGE,
            Vec2::from_ints(7000, 5000),
        );
        let second = spawn_hero(
            &mut world,
            Team::Radiant,
            HeroId::AXE,
            Vec2::from_ints(7100, 5000),
        );
        hand_item(&mut world, user, ItemId::SMOKE_OF_DECEIT, 1);
        world.settle();
        assert!(world.use_item(user, 0, Target::None, &mut Vec::new()));
        assert_eq!(world.item_wave_c.smoke_spreads[0].affected, [user, ally]);
        world.transform.get_mut(first).unwrap().pos = Vec2::from_ints(5250, 5000);
        world.transform.get_mut(second).unwrap().pos = Vec2::from_ints(5000, 5250);

        for (backwards, newcomers) in [(true, [second, first]), (false, [first, second])] {
            let mut spread = world.clone();
            spread.backwards = backwards;
            spread.tick_smoke_disguise();
            assert_eq!(
                spread.item_wave_c.smoke_spreads[0].affected,
                [user, ally, newcomers[0], newcomers[1]],
                "backwards = {backwards}",
            );
        }
    }

    #[test]
    fn item_proc_wait_follows_the_carrier_across_related_item_copies() {
        let (mut world, carrier, other) = two_heroes(HeroId::LION, Team::Dire, HeroId::SVEN, 300);
        let chain = |id| {
            let def = item_def(id).unwrap();
            def.carried
                .strikes
                .iter()
                .find_map(|&strike| def.attack_proc_wait_group(strike))
        };
        let group = chain(ItemId::MAELSTROM).expect("Maelstrom group");
        assert_eq!(chain(ItemId::MJOLLNIR), Some(group));
        world.start_item_attack_proc_wait(carrier, group, 6);
        assert!(world.item_attack_proc_waiting(carrier, group));
        assert!(!world.item_attack_proc_waiting(other, group));
        step_ticks(&mut world, 5);
        assert!(world.item_attack_proc_waiting(carrier, group));
        world.step();
        assert!(!world.item_attack_proc_waiting(carrier, group));
    }
}

/// Internal Static Charge RNG draw-cache invariant for Item Wave E.
/// Behavioral Item Wave E tests live in `crates/dotaoss_scenarios/tests/items_shop/item_wave_e.rs`.
mod item_wave_e {
    use dotaoss_proto::HeroId;

    use crate::game::World;

    use super::super::support::HeroTestFixture;

    /// Static Charge once keyed its roll by `tick % 251`, so a holder hit 251 ticks apart drew
    /// the same number, and every blow of one tick drew the same number too.
    #[test]
    fn static_charge_rolls_never_repeat_across_ticks_251_apart_or_within_a_tick() {
        let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
        let hero = fx.hero;
        let base = fx.world.tick;
        let window = |world: &mut World, start: u32| -> Vec<u32> {
            (0..64)
                .map(|offset| {
                    world.tick = start + offset;
                    world.roll_static_charge(hero)
                })
                .collect()
        };
        let first = window(&mut fx.world, base);
        let later = window(&mut fx.world, base + 251);
        assert_ne!(
            first, later,
            "rolls 251 ticks apart must come from different draws"
        );

        fx.world.tick = base + 1000;
        let same_tick: Vec<u32> = (0..8).map(|_| fx.world.roll_static_charge(hero)).collect();
        assert!(
            same_tick.iter().any(|&roll| roll != same_tick[0]),
            "blows of one tick take successive draws, got {same_tick:?}"
        );
        fx.world.tick = base + 1001;
        fx.world.roll_static_charge(hero);
        assert_eq!(
            fx.world.item_wave_e.static_charge_draws.len(),
            1,
            "only the latest tick's draw counts are kept"
        );
        fx.world.tick = base + 1000;
        assert_eq!(
            fx.world.roll_static_charge(hero),
            same_tick[0],
            "a tick's first roll is a pure function of holder and tick"
        );
    }
}

/// Internal `replenish_mana` non-positive amount guard.
/// Behavioral shop, stash, ground drop, and handling tests live in
/// `crates/dotaoss_scenarios/tests/items_shop/`.
mod shop {
    use dotaoss_proto::{ItemId, Target};

    use super::super::support::match_hero;

    /// A restoration of no mana is no use of the item: refused, never a panic.
    #[test]
    fn restoring_no_mana_is_refused_not_a_panic() {
        let (mut world, hero) = match_hero();
        for mana in [0, -1] {
            let with = dotaoss_proto::Inflictor::Item(ItemId::MANGO);
            assert!(!world.replenish_mana(hero, Target::None, mana, (with, 0)));
        }
    }
}

/// Internal `ItemStack` state-hash invariant for slot recharge timer.
/// Behavioral slot-charge tests live in `crates/dotaoss_scenarios/tests/items_shop/`.
mod slot_charges {
    use dotaoss_proto::{ItemId, SlotId};

    use crate::engine::StateHash;
    use crate::game::{Fnv, ItemStack};

    #[test]
    fn item_stack_recharge_left_only_hashes_when_nonzero() {
        let base = ItemStack::bought(ItemId::HAND_OF_MIDAS, SlotId::of::<0>(), 0).expect("midas");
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
}
