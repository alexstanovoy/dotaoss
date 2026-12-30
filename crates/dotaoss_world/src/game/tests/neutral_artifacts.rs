//! End-to-end tests for the Tier 1 neutral artifacts (ids 164-175): a real match with the knob
//! on, the artifact crafted and used through orders, its numbers read from the imported data.

use super::neutral_items::{
    DIRE, RADIANT, cheat, duel_world, give, grant_madstone, hero_of, start_game,
};
use crate::game::{Entity, ItemStack, Purpose, World, perspective::visible_events, wire_id};
use dotaoss_core::{MELEE_CREEP, item_by_key, item_def, rules};
use dotaoss_proto::{
    Cheat, ControlKind, CreepSide, DamageKind, EventKind, Fixed, Inflictor, ItemId, Order, SlotId,
    Target, Team, Vec2,
};

/// Center of the mid river, well outside both Tier 1 mid towers' 700-unit attack range.
const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

/// A duel world, started, whose Tier 1 offer holds `artifact_key`, with it crafted (and the
/// first enchantment of the offer) for the Radiant seat.
fn world_with_tier1_artifact(artifact_key: &str) -> (World, ItemId) {
    let want = item_by_key(artifact_key).expect("registered artifact");
    for seed in 1..200_u64 {
        let mut world = duel_world(true, seed);
        start_game(&mut world);
        let offer = world.neutral_crafting.seats[0].offer.expect("tier 1 offer");
        if let Some(idx) = offer.artifacts().iter().position(|&id| id == want) {
            grant_madstone(&mut world, RADIANT, 6);
            give(
                &mut world,
                RADIANT,
                Order::CraftNeutral {
                    artifact: dotaoss_proto::ArtifactIndex::new(idx as u8).unwrap(),
                    enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
                },
            );
            return (world, want);
        }
    }
    panic!("no seed offered {artifact_key}");
}

/// The first level of one of an artifact's script values.
fn value(item: ItemId, key: &str) -> i32 {
    let def = item_def(item).expect("artifact");
    def.values
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, levels)| levels[0].int())
        .unwrap_or_else(|| panic!("{} has no value {key}", def.key))
}

/// Both heroes in the mid river, outside tower range, with lane creeps suppressed.
fn duel_at_river(world: &mut World) {
    cheat(world, RADIANT, Cheat::CreepSpawning { on: false });
    cheat(
        world,
        RADIANT,
        Cheat::KillCreeps {
            which: CreepSide::All,
        },
    );
    for (slot, at) in [(RADIANT, RIVER), (DIRE, RIVER + Vec2::from_ints(150, 0))] {
        cheat(world, slot, Cheat::Teleport { at });
    }
}

fn disarm_dire(world: &mut World, ticks: u32) {
    cheat(
        world,
        DIRE,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Disarm,
            ticks: dotaoss_proto::ModifierTicks::new(ticks).unwrap(),
        },
    );
}

fn run_ticks(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.advance_trusted(&[]);
    }
}

/// The mean of `draws` rolls of `0..=spread` drawn `rolls` times each, the highest kept.
fn mean_damage_roll(world: &mut World, (spread, rolls): (i32, i32), draws: i32) -> i32 {
    let total: i32 = (0..draws).map(|_| world.roll_damage(spread, rolls)).sum();
    total / draws
}

#[test]
fn artifact09_weighted_dice_keep_the_higher_of_two_damage_rolls() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let rolls = value(dice, "roll_count");
    let single = mean_damage_roll(&mut world, (100, 1), 600);
    let double = mean_damage_roll(&mut world, (100, rolls), 600);
    // The mean of the higher of two even draws is two thirds of the spread; of one, a half.
    assert!((45..=55).contains(&single), "one roll averages {single}");
    assert!((61..=72).contains(&double), "two rolls average {double}");
}

#[test]
fn artifact09_weighted_dice_keep_the_higher_of_two_bounty_rolls() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let rolls = value(dice, "roll_count");
    let range = dotaoss_core::GoldRange { min: 0, max: 100 };
    let mean = |world: &mut World, rolls| {
        (0..600)
            .map(|_| world.roll_gold_times(range, rolls))
            .sum::<i32>()
            / 600
    };
    let (single, double) = (mean(&mut world, 1), mean(&mut world, rolls));
    assert!((45..=55).contains(&single), "one roll averages {single}");
    assert!((61..=72).contains(&double), "two rolls average {double}");
}

#[test]
fn artifact09_weighted_dice_real_swings_roll_damage_twice_through_world_tick() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let (hero, enemy) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
    disarm_dire(&mut world, 2_000);
    duel_at_river(&mut world);
    let stats = *world.stats.get(hero).expect("hero stats");
    assert_eq!(stats.roll_count, value(dice, "roll_count"));
    assert!(stats.damage_spread > 0);
    let span = u32::try_from(stats.damage_spread + 1).expect("span");
    // The target is a level-one Shadow Fiend with 25/6 armor.
    let report = |roll| {
        dotaoss_core::Damage::whole(stats.damage + roll)
            .ratio(100, 125)
            .ceil()
    };
    give(
        &mut world,
        RADIANT,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(wire_id(enemy)),
        },
    );

    let mut swings = 0;
    let mut second_roll_won = 0;
    let mut rng_probe = world.rng.clone();
    // Predict the next swing's two DamageRoll draws (each swing advances DamageRoll by 2).
    let next_draws = |probe: &mut crate::game::MatchRng| -> (i32, i32) {
        let r1 = probe.global(Purpose::DamageRoll).below(span) as i32;
        let r2 = probe.global(Purpose::DamageRoll).below(span) as i32;
        (r1, r2)
    };
    let mut expected_pair = next_draws(&mut rng_probe);

    for _ in 0..800 {
        // Keep enemy alive so Radiant swings repeatedly.
        world.health.get_mut(enemy).expect("enemy hp").hp =
            world.stats.get(enemy).expect("enemy stats").max_hp;
        let events = world.advance_trusted(&[]);
        for event in visible_events(&events, None) {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                amount,
                inflictor: None,
                ..
            } = event
                && by == wire_id(hero)
                && target == wire_id(enemy)
            {
                let (r1, r2) = expected_pair;
                let single_dmg = report(r1);
                let double_dmg = report(r1.max(r2));
                assert_eq!(
                    amount, double_dmg,
                    "swing {swings} must use max(r1={r1}, r2={r2}) (double={double_dmg}, single={single_dmg})"
                );
                if double_dmg > single_dmg {
                    second_roll_won += 1;
                }
                swings += 1;
                expected_pair = next_draws(&mut rng_probe);
            }
        }
        if swings >= 15 && second_roll_won >= 3 {
            break;
        }
    }
    assert!(swings >= 10, "expected >=10 real swings, got {swings}");
    assert!(
        second_roll_won >= 1,
        "at least one real swing must strictly beat the first roll (would fail if roll_count were unwired)"
    );
}

#[test]
fn artifact09_weighted_dice_real_creep_last_hits_roll_bounty_twice_through_world_tick() {
    let (mut world, dice) = world_with_tier1_artifact("item_weighted_dice");
    let hero = hero_of(&world, RADIANT);
    duel_at_river(&mut world);
    disarm_dire(&mut world, 3_000);
    assert_eq!(
        world.stats.get(hero).expect("stats").roll_count,
        value(dice, "roll_count")
    );
    let range = rules::MELEE_CREEP_BOUNTY;
    let span = u32::try_from(range.max - range.min + 1).expect("bounty span");

    let mut kills = 0;
    let mut second_roll_won = 0;
    for _ in 0..20 {
        let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, RIVER + Vec2::from_ints(120, 0));
        world.settle();
        world.health.get_mut(creep).expect("creep hp").hp = Fixed::from_int(1);
        // Snapshot RNG immediately before the kill so we know the exact two Bounty draws.
        let mut probe = world.rng.clone();
        let g1 = range.min + probe.global(Purpose::Bounty).below(span) as i32;
        let g2 = range.min + probe.global(Purpose::Bounty).below(span) as i32;
        give(
            &mut world,
            RADIANT,
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(wire_id(creep)),
            },
        );
        let mut paid = None;
        for _ in 0..120 {
            let events = world.advance_trusted(&[]);
            for event in visible_events(&events, None) {
                if let EventKind::Paid {
                    payment: dotaoss_proto::Payment::Gold { amount, .. },
                    from: Some(unit),
                    ..
                } = event
                    && unit == wire_id(creep)
                {
                    paid = Some(amount);
                }
            }
            if paid.is_some() {
                break;
            }
        }
        let amount = paid.expect("creep kill bounty awarded");
        assert_eq!(
            amount,
            g1.max(g2),
            "creep last hit {kills} must pay max(g1={g1}, g2={g2})"
        );
        if g2 > g1 {
            second_roll_won += 1;
        }
        kills += 1;
    }
    assert_eq!(kills, 20);
    assert!(
        second_roll_won >= 1,
        "at least one real creep last hit must strictly beat the first bounty roll (would fail if roll_count were unwired)"
    );
}

fn mind_breaker_silence_ticks(
    enchantment: &str,
    curio: bool,
    potency: Option<dotaoss_core::ItemPotency>,
) -> Option<u32> {
    let mut world = duel_world(true, 19);
    start_game(&mut world);
    duel_at_river(&mut world);
    let attacker = hero_of(&world, RADIANT);
    let victim = hero_of(&world, DIRE);
    let item = item_by_key("item_mind_breaker").unwrap();
    let enchantment = item_by_key(enchantment).unwrap();
    world.inventory.get_mut(attacker).unwrap().neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(item, RADIANT, 0, 1),
        enchantment: ItemStack::granted(enchantment, RADIANT, 0, 1),
        tier: 4,
    });
    if curio {
        world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    }
    world.ensure_stats(attacker);
    let mut attack =
        crate::game::InstantAttackSpec::with_procs(attacker, victim, dotaoss_core::Credit::Attack);
    attack.can_miss = false;
    attack.item_potency = potency;
    world.perform_instant_attack(attack);
    world.step();

    world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| m.inflictor == Some(Inflictor::Item(item)))
        .unwrap()
        .ticks_total
        .get()
}

#[test]
fn curio_and_explicit_attack_potency_multiply_mind_breaker_silence() {
    assert_eq!(
        mind_breaker_silence_ticks(
            "item_enhancement_brawny",
            true,
            Some(dotaoss_core::ItemPotency::from_percent(50)),
        ),
        Some(39),
    );
}

/// Radiant at the river with `artifact` in its neutral slot (Quickened beside it), Dire 150 away,
/// and Dormant Curio's boost on Radiant when `curio`.
fn armed_duel(artifact: &str, curio: bool) -> (World, Entity, Entity, ItemId) {
    let mut world = duel_world(true, 19);
    start_game(&mut world);
    duel_at_river(&mut world);
    let hero = hero_of(&world, RADIANT);
    let foe = hero_of(&world, DIRE);
    let item = item_by_key(artifact).expect("registered artifact");
    let enchantment = item_by_key("item_enhancement_quickened").expect("registered enchantment");
    world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(item, RADIANT, 0, 1),
        enchantment: ItemStack::granted(enchantment, RADIANT, 0, 1),
        tier: 4,
    });
    if curio {
        world.neutral_items_rt.curio_boost.push((RADIANT, 30));
    }
    world.ensure_stats(hero);
    run_ticks(&mut world, 2);
    (world, hero, foe, item)
}

/// A hit past 21.47 million hit points no longer fits `i32` in hundredths; the soak takes it in
/// `i64` and lets what the bubble cannot hold through, where it once overflowed.
#[test]
fn safety_bubble_soaks_a_hit_too_large_to_count_in_hundredths_as_i32() {
    let (mut world, hero, enemy, _) = armed_duel("item_safety_bubble", false);
    assert!(world.neutral_items_rt.safety_bubbles.iter().any(|entry| {
        entry.entity == hero
            && world
                .modifiers
                .barrier_pool(entry.pool)
                .is_some_and(|pool| pool.remaining > Fixed::ZERO)
    }));
    world.push_hit(Some(enemy), hero, 30_000_000, DamageKind::Pure, None);
    world.step();
    assert!(!world.alive(hero));
}

#[test]
fn only_flagged_artifact_values_receive_curio_potency() {
    let storm = item_by_key("item_stormcrafter").and_then(item_def).unwrap();
    let kit = item_by_key("item_foragers_kit").and_then(item_def).unwrap();
    let mana = item_by_key("item_mana_draught").and_then(item_def).unwrap();
    assert_eq!(
        storm.curio_value("damage", storm.value_int("damage"), 120),
        108
    );
    assert_eq!(
        kit.curio_value("gold_amount", kit.value_int("gold_amount"), 130),
        kit.value_int("gold_amount")
    );
    assert_eq!(
        mana.curio_value("mana_restore", mana.value_int("mana_restore"), 130),
        mana.value_int("mana_restore")
    );
    assert_eq!(mana.curio_value("mana_restore_pct", 100, 130), 130);
}

// Item review wave I3: runtime regressions, each reproduced before its fix.

/// Puts `artifact` in `unit`'s neutral slot, owned by `slot`.
fn arm(world: &mut World, unit: Entity, slot: SlotId, artifact: &str) -> ItemId {
    let item = item_by_key(artifact).expect("registered artifact");
    let enchantment = item_by_key("item_enhancement_quickened").expect("registered enchantment");
    world.inventory.get_mut(unit).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: ItemStack::granted(item, slot, 0, 1),
        enchantment: ItemStack::granted(enchantment, slot, 0, 1),
        tier: 4,
    });
    world.ensure_stats(unit);
    item
}

fn hold_still(world: &mut World, units: &[Entity]) {
    for &unit in units {
        world.set_order(unit, crate::game::UnitOrder::Stand);
    }
}

/// The damage `item` dealt to `unit` among `events`.
fn item_damage_to(events: &[crate::game::Event], unit: Entity, item: ItemId) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Item(by)),
                ..
            } if target == wire_id(unit) && by == item => Some(amount),
            _ => None,
        })
        .sum()
}

#[test]
fn prophets_pendulum_repays_one_carriers_debt_while_another_carrier_queues_past_sixty_four() {
    let (mut world, hero, foe, pendulum) = armed_duel("item_prophets_pendulum", false);
    arm(&mut world, foe, DIRE, "item_prophets_pendulum");
    hold_still(&mut world, &[hero, foe]);
    world.push_hit(Some(foe), hero, 300, DamageKind::Pure, None);
    let mut repaid = [0, 0];
    for tick in 0..400 {
        // Ninety distinct hit ticks hold ninety debts before the first debt finishes.
        // Each four-point hit defers 1.2 health and pays it in eight whole-point reports of 1.
        if tick < 90 {
            world.push_hit(Some(hero), foe, 4, DamageKind::Pure, None);
        }
        world.fill_pools(hero);
        world.fill_pools(foe);
        let events = world.step();
        repaid[0] += item_damage_to(&events, hero, pendulum);
        repaid[1] += item_damage_to(&events, foe, pendulum);
    }
    assert_eq!(repaid[0], 8 * 12, "90 ÷ 8 = 11.25 per pulse");
    assert_eq!(repaid[1], 90 * 8, "1.2 ÷ 8 = 0.15 per pulse");
}

#[test]
fn prophets_pendulum_repays_every_share_one_carrier_delays_past_sixty_four_pools() {
    let (mut world, hero, foe, pendulum) = armed_duel("item_prophets_pendulum", false);
    hold_still(&mut world, &[hero, foe]);
    world.push_hit(Some(foe), hero, 100, DamageKind::Pure, None);
    world.step(); // Separate the big hit from the first small debt.
    let mut repaid = 0;
    for tick in 0..400 {
        if tick < 90 {
            world.push_hit(Some(foe), hero, 4, DamageKind::Pure, None);
        }
        world.fill_pools(hero);
        repaid += item_damage_to(&world.step(), hero, pendulum);
    }
    assert_eq!(repaid, 8 * 4 + 90 * 8, "30 ÷ 8 = 3.75 and 1.2 ÷ 8 = 0.15");
}

#[test]
fn neutral_runtime_item_names_match_the_registry() {
    use crate::game::systems::item_runtime::neutral as rt;
    for (id, key) in [
        (rt::DORMANT_CURIO, "item_dormant_curio"),
        (rt::RED_LEDGER, "item_red_ledger"),
        (rt::SEEDS_OF_SERENITY, "item_seeds_of_serenity"),
        (rt::FORAGERS_KIT, "item_foragers_kit"),
        (rt::STONEFEATHER_SATCHEL, "item_stonefeather_satchel"),
        (rt::PSYCHIC_HEADBAND, "item_psychic_headband"),
        (rt::SAFETY_BUBBLE, "item_safety_bubble"),
        (rt::JIDI_POLLEN_BAG, "item_jidi_pollen_bag"),
        (rt::BRICK, "item_brick"),
        (rt::GUNPOWDER_GAUNTLETS, "item_gunpowder_gauntlets"),
        (rt::SPELLSLINGER, "item_spellslinger"),
        (rt::MANA_DRAUGHT, "item_mana_draught"),
        (rt::PROPHETS_PENDULUM, "item_prophets_pendulum"),
        (rt::BALMHOOK, "item_balmhook"),
        (rt::RATTLECAGE, "item_rattlecage"),
        (rt::STORMCRAFTER, "item_stormcrafter"),
        (rt::VILE_PHIAL, "item_vile_phial"),
        (rt::SERRATED_SHIV, "item_serrated_shiv"),
        (rt::FALLEN_SKY, "item_fallen_sky"),
        (rt::FLICKER, "item_flicker"),
        (rt::HEAVY_BLADE, "item_heavy_blade"),
        (rt::GIANTS_RING, "item_giants_ring"),
        (rt::RIFTSHADOW_PRISM, "item_riftshadow_prism"),
        (rt::BOOK_OF_THE_DEAD, "item_demonicon"),
    ] {
        assert_eq!(item_by_key(key), Some(id), "{key}");
    }
}

#[test]
fn neutral_runtime_keeps_entries_its_callbacks_add_after_the_kept_ones() {
    let (mut world, hero, foe, _) = armed_duel("item_giants_ring", false);
    world.neutral_items_rt.trample_next = vec![(hero, 10), (foe, 20)];
    world.retain_item_records(
        |world| &mut world.neutral_items_rt.trample_next,
        |world, &mut (unit, due)| {
            world.neutral_items_rt.trample_next.push((unit, due + 1));
            unit == hero
        },
    );
    assert_eq!(
        world.neutral_items_rt.trample_next,
        vec![(hero, 10), (hero, 11), (foe, 21)]
    );
}
