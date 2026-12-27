//! Internal white-box state-hash, RNG, slot-charge, and order-edge tests for items.

/// Retired 7.41f Guardian Greaves modifier internal check + shared test helpers used by `on_attack`.
/// Behavioral item stat & defense tests live in `crates/dotaoss_scenarios/tests/items_shop/`.
pub mod item_numbers {
    use dotaoss_core::{ModifierKind, rules};
    use dotaoss_proto::{EventKind, Fixed, HeroId, ItemId, Order, SlotId, Team, Vec2};

    use crate::game::{Entity, World};

    use super::super::support::*;

    fn hero_out_of_fountain(hero: HeroId) -> (World, Entity) {
        let mut cfg = config();
        cfg.picks[0].hero = hero;
        let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
        let unit = world.seats[0].unit.expect("stood up");
        world.transform.get_mut(unit).expect("standing").pos = Vec2::from_ints(9000, 9216);
        run(&mut world, rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        (world, unit)
    }

    /// A hero walked out of the fountain past its lingering mending, after its seat bought `items`
    /// through the shop, one a tick, into its first slots.
    pub fn out_of_fountain_after_buying(items: &[ItemId]) -> (World, Entity) {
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
    pub fn foe_hero(world: &mut World, at: Vec2) -> Entity {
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
        let mut world = World::new(&crate::KITS);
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

/// Spell shields that come between a spell and the unit it was cast at, wherever the spell is on
/// its way (Dota 7.42a build 7029, headless server).
mod spell_shields {
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::{
        AbilityId, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order, SlotId, Target,
        Team,
    };

    use crate::game::{Entity, UnitOrder, wire_id};

    use super::super::support::{
        HeroTestFixture, give_item, grant_shard, projected_slot, put_on, set_level_and_skills,
    };

    /// A spell that takes its caster to the target, and what it deals its damage with.
    #[derive(Clone, Copy, Debug)]
    struct Leap {
        hero: HeroId,
        spell: AbilityId,
        deals: AbilityId,
    }

    const LIFE_BREAK: Leap = Leap {
        hero: HeroId::HUSKAR,
        spell: AbilityId::LIFE_BREAK,
        deals: AbilityId::LIFE_BREAK,
    };
    const SNOWBALL: Leap = Leap {
        hero: HeroId::TUSK,
        spell: AbilityId::SNOWBALL,
        deals: AbilityId::SNOWBALL,
    };
    const DEATH_SEEKER: Leap = Leap {
        hero: HeroId::NECROPHOS,
        spell: AbilityId::DEATH_SEEKER,
        deals: AbilityId::DEATH_PULSE,
    };

    /// A caster of `leap` with every spell learned, 450 from an Anti-Mage with his.
    fn leaper(leap: Leap) -> (HeroTestFixture, Entity) {
        let mut f = HeroTestFixture::new(leap.hero, 2000);
        let target = f.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (450, 0));
        for unit in [f.hero, target] {
            set_level_and_skills(&mut f.world, unit, 25, [4, 4, 4, 3]);
            grant_shard(&mut f.world, unit);
            f.world.fill_pools(unit);
            f.world.set_order(unit, UnitOrder::Stand);
        }
        (f, target)
    }

    fn flies(f: &HeroTestFixture, unit: Entity) -> bool {
        f.world.huskar.leaps.iter().any(|leap| leap.caster == unit)
            || f.world.tusk.snowballs.iter().any(|ball| ball.owner == unit)
            || f.has_modifier(unit, |held| held.kind == ModifierKind::DeathSeekerHide)
    }

    /// Runs until the caster is on its way, or fails.
    fn set_off(f: &mut HeroTestFixture, leap: Leap, target: Entity) {
        f.cast_hero_projected(leap.spell, Target::Unit(wire_id(target)));
        for _ in 0..30 {
            if flies(f, f.hero) {
                return;
            }
            f.step(1);
        }
        panic!("{leap:?} never set off");
    }

    /// Damage the fixture's hero deals `victim` with `with` over `ticks`.
    fn taken(f: &mut HeroTestFixture, victim: Entity, with: AbilityId, ticks: u32) -> i32 {
        let dealer = wire_id(f.hero);
        let mut taken = 0;
        for _ in 0..ticks {
            for event in f.world.advance_trusted(&[]) {
                if let EventKind::Damaged {
                    source: Some(source),
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(ability)),
                    ..
                } = event.kind()
                    && source == dealer
                    && target == wire_id(victim)
                    && ability == with
                {
                    taken += amount;
                }
            }
        }
        taken
    }

    fn linkens_left(f: &HeroTestFixture, unit: Entity) -> u32 {
        let bag = f.world.inventory.get(unit).expect("a bag");
        bag.slots
            .iter()
            .flatten()
            .find(|held| held.id == ItemId::LINKENS_SPHERE)
            .expect("a Linken's Sphere")
            .cooldown
    }

    #[test]
    fn a_block_gained_in_flight_stops_no_spell_that_takes_its_caster_to_the_target() {
        for leap in [LIFE_BREAK, SNOWBALL, DEATH_SEEKER] {
            let (mut f, target) = leaper(leap);
            set_off(&mut f, leap, target);
            give_item(
                &mut f.world,
                target,
                SlotId::of::<2>(),
                ItemId::LINKENS_SPHERE,
            );
            let hurt = taken(&mut f, target, leap.deals, 150);
            assert!(hurt > 0, "{leap:?} lands past a carried Linken's Sphere");
            assert_eq!(linkens_left(&f, target), 0, "{leap:?} leaves it unspent");

            let (mut f, target) = leaper(leap);
            set_off(&mut f, leap, target);
            put_on(&mut f.world, target, ModifierKind::SpellBlock, 300);
            let hurt = taken(&mut f, target, leap.deals, 150);
            assert!(hurt > 0, "{leap:?} lands past a transferred one");
            assert!(
                f.has_modifier(target, |held| held.kind == ModifierKind::SpellBlock),
                "{leap:?} leaves it unspent"
            );
        }
    }

    #[test]
    fn a_block_worn_as_a_spell_is_cast_keeps_its_caster_from_setting_off() {
        for leap in [LIFE_BREAK, SNOWBALL, DEATH_SEEKER] {
            let (mut f, target) = leaper(leap);
            give_item(
                &mut f.world,
                target,
                SlotId::of::<2>(),
                ItemId::LINKENS_SPHERE,
            );
            f.cast_hero_projected(leap.spell, Target::Unit(wire_id(target)));
            for _ in 0..40 {
                assert!(!flies(&f, f.hero), "{leap:?} sets off past a block");
                f.step(1);
            }
            assert!(linkens_left(&f, target) > 0, "{leap:?} spends it");
        }
    }

    #[test]
    fn a_counterspell_raised_in_flight_lets_a_leap_land_and_answers_it() {
        for (leap, answers) in [(LIFE_BREAK, true), (SNOWBALL, true), (DEATH_SEEKER, false)] {
            let (mut f, target) = leaper(leap);
            set_off(&mut f, leap, target);
            put_on(
                &mut f.world,
                target,
                ModifierKind::Marker {
                    effect: EffectId::COUNTERSPELL,
                },
                300,
            );
            let mut hurt = 0;
            let mut answered = false;
            for _ in 0..150 {
                hurt += taken(&mut f, target, leap.deals, 1);
                answered |= flies(&f, target);
            }
            assert!(hurt > 0, "{leap:?} lands");
            assert_eq!(answered, answers, "{leap:?} is sent back");
        }
    }

    #[test]
    fn a_leap_sent_back_spends_its_first_casters_linkens_before_the_wearer_sets_off() {
        for leap in [LIFE_BREAK, SNOWBALL] {
            for own_block in [false, true] {
                let (mut f, target) = leaper(leap);
                let caster = f.hero;
                if own_block {
                    give_item(
                        &mut f.world,
                        caster,
                        SlotId::of::<0>(),
                        ItemId::LINKENS_SPHERE,
                    );
                }
                put_on(&mut f.world, target, ModifierKind::EchoShell, 300);
                set_off(&mut f, leap, target);
                let stood_at = f.pos(target);
                let mut came_back = false;
                let mut spent_on = None;
                let mut landed_on = None;
                for tick in 0..150 {
                    f.step(1);
                    came_back |= flies(&f, target);
                    if landed_on.is_none() && !flies(&f, caster) {
                        landed_on = Some(tick);
                    }
                    if own_block && spent_on.is_none() && linkens_left(&f, caster) > 0 {
                        spent_on = Some(tick);
                    }
                }
                assert_eq!(came_back, !own_block, "{leap:?}, own block: {own_block}");
                if own_block {
                    assert_eq!(spent_on, landed_on, "{leap:?} meets it as it is sent back");
                    assert_eq!(f.pos(target), stood_at, "{leap:?} leaves its wearer be");
                }
            }
        }
    }

    /// A hero out of reach of a Spirit Breaker with a Linken's Sphere, who draws spells off an
    /// ally of his before it; another enemy stands by him.
    fn pocketed(caster: HeroId) -> (HeroTestFixture, [Entity; 3]) {
        let mut f = HeroTestFixture::new(caster, 500);
        let ally = f.foe;
        let breaker = f.spawn_seated(2, Team::Dire, HeroId::SPIRIT_BREAKER, (1300, 0));
        let beside = f.spawn_seated(3, Team::Dire, HeroId::AXE, (1500, 0));
        for unit in [f.hero, breaker] {
            set_level_and_skills(&mut f.world, unit, 25, [4, 4, 4, 3]);
            grant_shard(&mut f.world, unit);
            f.world.fill_pools(unit);
        }
        for unit in [f.hero, ally, breaker, beside] {
            f.world.set_order(unit, UnitOrder::Stand);
        }
        give_item(
            &mut f.world,
            breaker,
            SlotId::of::<2>(),
            ItemId::LINKENS_SPHERE,
        );
        f.world.settle();
        let slot = projected_slot(&f.world, breaker, AbilityId::PLANAR_POCKET);
        f.order(
            2,
            Order::Cast {
                slot,
                target: Target::Unit(wire_id(ally)),
            },
        );
        f.step(20);
        assert!(
            f.has_effect(breaker, EffectId::PLANAR_POCKET),
            "the pocket is open"
        );
        assert!(
            f.pos(f.hero).x + Fixed::from_int(1200) < f.pos(breaker).x,
            "he stands past the spell's reach"
        );
        (f, [ally, breaker, beside])
    }

    #[test]
    fn what_a_pocket_draws_onto_a_block_goes_on_from_there_past_its_casters_reach() {
        let (mut f, [ally, breaker, beside]) = pocketed(HeroId::ZEUS);
        f.cast_hero_projected(AbilityId::ARC_LIGHTNING, Target::Unit(wire_id(ally)));
        let hurt = taken(&mut f, beside, AbilityId::ARC_LIGHTNING, 60);
        assert!(linkens_left(&f, breaker) > 0, "the block is spent");
        assert!(hurt > 0, "the lightning jumps on past him");
    }

    #[test]
    fn a_finger_of_death_a_pocket_draws_onto_a_block_still_grants_its_punch() {
        let (mut f, [ally, breaker, _]) = pocketed(HeroId::LION);
        f.cast_hero_projected(AbilityId::FINGER_OF_DEATH, Target::Unit(wire_id(ally)));
        f.step(20);
        assert!(linkens_left(&f, breaker) > 0, "the block is spent");
        assert!(f.has_modifier(f.hero, |held| matches!(
            held.kind,
            ModifierKind::FingerPunch { .. }
        )));
    }
}

/// A Meteor Hammer that leaves its slot in the middle of its own channel: the channel is of the
/// item, not of the slot it was begun from.
mod channelled_items {
    use dotaoss_proto::{ItemSlot, Order, Target, Vec2};

    use crate::game::{Entity, World};

    use super::super::support::{give_item_key, match_hero, seat_order};

    /// A hero in its own fountain in the middle of its Meteor Hammer's channel, begun from its
    /// first slot. The second slot holds `second`.
    fn channelling(second: Option<&str>) -> (World, Entity) {
        let (mut world, hero) = match_hero();
        world.step();
        let at = world.pos(hero).expect("stands");
        give_item_key(&mut world, hero, 0, "item_meteor_hammer");
        if let Some(key) = second {
            give_item_key(&mut world, hero, 1, key);
        }
        world.fill_pools(hero);
        world.settle();
        seat_order(
            &mut world,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(at + Vec2::from_ints(400, 0)),
            },
        );
        for _ in 0..30 {
            world.step();
        }
        assert!(world.is_channelling(hero), "the hammer channels");
        (world, hero)
    }

    /// Whether a meteor of the hero's hammer is on its way down within the next five seconds.
    fn meteor_falls(world: &mut World) -> bool {
        (0..150).any(|_| {
            world.step();
            world
                .owned_effects
                .records
                .pending_meteors
                .iter()
                .next()
                .is_some()
        })
    }

    fn swap<const FROM: u8, const TO: u8>() -> Order {
        Order::Swap {
            from: ItemSlot::of::<FROM>(),
            to: ItemSlot::of::<TO>(),
        }
    }

    fn sell<const AT: u8>() -> Order {
        Order::Sell {
            slot: ItemSlot::of::<AT>(),
        }
    }

    fn assert_goes_on(label: &str, second: Option<&str>, orders: &[Order]) {
        let (mut world, hero) = channelling(second);
        for &order in orders {
            seat_order(&mut world, order);
            assert!(world.is_channelling(hero), "{label}: {order:?}");
        }
        assert!(meteor_falls(&mut world), "{label}");
        assert!(world.item_wave_e.channeling_meteors.is_empty(), "{label}");
    }

    fn assert_ends(label: &str, second: Option<&str>, orders: &[Order]) {
        let (mut world, hero) = channelling(second);
        for &order in orders {
            seat_order(&mut world, order);
        }
        assert!(!world.is_channelling(hero), "{label}");
        assert!(world.item_wave_e.channeling_meteors.is_empty(), "{label}");
        assert!(!meteor_falls(&mut world), "{label}");
    }

    #[test]
    fn a_channel_goes_on_with_its_item_wherever_the_bag_holds_it() {
        let twin = Some("item_meteor_hammer");
        assert_goes_on("left alone", None, &[]);
        assert_goes_on("moved to a free slot", None, &[swap::<0, 3>()]);
        assert_goes_on("put in the backpack", None, &[swap::<0, 6>()]);
        assert_goes_on(
            "swapped with a sword",
            Some("item_broadsword"),
            &[swap::<1, 0>()],
        );
        assert_goes_on("its twin sold", twin, &[sell::<1>()]);
        assert_goes_on(
            "swapped with its twin, the twin sold",
            twin,
            &[swap::<0, 1>(), sell::<0>()],
        );
        assert_goes_on(
            "swapped with its twin, the twin stashed",
            twin,
            &[swap::<1, 0>(), swap::<0, 9>()],
        );
    }

    #[test]
    fn a_channel_ends_with_its_item_out_of_the_bag() {
        let twin = Some("item_meteor_hammer");
        let sword = Some("item_broadsword");
        assert_ends("sold", None, &[sell::<0>()]);
        assert_ends("stashed", None, &[swap::<0, 9>()]);
        assert_ends(
            "stashed for what the stash held",
            sword,
            &[swap::<1, 14>(), swap::<0, 14>()],
        );
        assert_ends("sold beside its twin", twin, &[sell::<0>()]);
        assert_ends(
            "swapped with its twin and sold",
            twin,
            &[swap::<0, 1>(), sell::<1>()],
        );
        assert_ends(
            "swapped with its twin and stashed",
            twin,
            &[swap::<0, 1>(), swap::<1, 9>()],
        );
    }
}
