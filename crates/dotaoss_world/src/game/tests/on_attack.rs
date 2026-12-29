//! Item passives that lay something on whatever their carrier's attacks strike: Dota's attack
//! modifiers, every number from the install's `items.txt` through the catalogue.

use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{DamageKind, ItemId, Team, Vec2};

use crate::game::{Entity, Hit, HitEffect, Laid, World};

use super::item_internals::item_numbers::{foe_hero, out_of_fountain_after_buying};

/// A swing's blow of 100 physical damage from `by` on `on`, laying `item`'s passive.
fn swing_laying(by: Entity, on: Entity, item: ItemId) -> Hit {
    let mut laid = Laid::NONE;
    laid.add(item);
    Hit {
        proc: None,
        blockable_source_team: None,
        source: Some(by),
        credit: dotaoss_core::Credit::Attack,
        target: on,
        amount: 100.into(),
        kind: DamageKind::Physical,
        amp: dotaoss_core::AmpRule::Attack(rules::NOMINAL_BP),
        origin: crate::game::CastOrigin::Primary,
        attack: true,
        spell: false,
        striker: Some(dotaoss_core::Striker::RangedHero),
        pierces: true,
        uphill: false,
        effect: HitEffect::None,
        laid,
        removal: false,
        spares: false,
        reflected: false,
        pierces_immunity: false,
        riders: crate::game::Riders::NONE,
        category: crate::game::Category::Plain,
        no_lifesteal: false,
        chaos_strike: false,
        vendetta: None,
        tidebringer: None,
        proc_item: None,
        reflect_debuff_amp_pct: 0,
    }
}

fn corruption_sources() -> (World, Entity, Entity, Entity) {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::BLIGHT_STONE]);
    let at = world.transform.get(hero).expect("standing").pos;
    let other = world.spawn_hero(
        Team::Radiant,
        at + Vec2::from_ints(0, 140),
        dotaoss_proto::SlotId::of::<2>(),
        dotaoss_proto::HeroId::SHADOW_FIEND,
    );
    let target = foe_hero(&mut world, at + Vec2::from_ints(120, 70));
    for unit in [hero, other, target] {
        world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    world.step();
    (world, hero, other, target)
}

fn land_corruption(
    world: &mut World,
    source: Entity,
    target: Entity,
    potency: dotaoss_core::ItemPotency,
) {
    let mut attack = swing_laying(source, target, ItemId::BLIGHT_STONE);
    attack.laid.potency = potency;
    world.hits.push_back(attack);
    world.step();
}

#[test]
fn attack_potency_changes_the_world_hash() {
    // Queued attack potency
    let (mut world, hero, _, target) = corruption_sources();
    let mut hit = swing_laying(hero, target, ItemId::BLIGHT_STONE);
    hit.laid.potency = dotaoss_core::ItemPotency::ILLUSION;
    world.hits.push_back(hit);
    let before = world.hash();
    world.hits.back_mut().expect("queued strike").laid.potency =
        dotaoss_core::ItemPotency::ILLUSION_RUNE;
    assert_ne!(world.hash(), before, "queued attack potency");

    // Active debuff attack potency
    let (mut world, hero, _, target) = corruption_sources();
    land_corruption(
        &mut world,
        hero,
        target,
        dotaoss_core::ItemPotency::ILLUSION,
    );
    let before = world.hash();
    let potency = world
        .modifiers
        .get_mut(target)
        .expect("modifiers")
        .iter_mut()
        .find_map(|held| match &mut held.kind {
            ModifierKind::Laid {
                item: ItemId::BLIGHT_STONE,
                potency,
                ..
            } => Some(potency),
            _ => None,
        })
        .expect("Corruption");
    *potency = dotaoss_core::ItemPotency::ILLUSION_RUNE;
    assert_ne!(world.hash(), before, "debuff attack potency");

    // Illusion item potency
    let (mut world, hero, _, _) = corruption_sources();
    let at = world.transform.get(hero).expect("standing").pos;
    let illusion =
        super::illusions::stand_in_illusion(&mut world, hero, at + Vec2::from_ints(0, 140));
    let before = world.hash();
    world
        .illusion
        .get_mut(illusion)
        .expect("illusion")
        .item_potency = dotaoss_core::ItemPotency::FULL;
    assert_ne!(world.hash(), before, "illusion attack potency");
}

// https://www.dota2.com/wanderingwaters adds Poison Attack's cooldown.
// https://www.dota2.com/patches/7.42 limits it to hero targets.
// World::laid_by books the cooldown at the attack point.

#[test]
fn prd_invariants_for_uphill_evasion_multiple_damage_blocks_and_crit_slot_swap() {
    use dotaoss_proto::{HeroId, ItemSlot, Order, SlotId, UnitKind};

    // 1. Uphill miss against a 0% evasion target must not initialize or advance PrdBank.evasion.
    let mut world = World::new(&crate::KITS);
    world.all_vision = true;
    let sniper = super::support::spawn_seated(
        &mut world,
        0,
        Team::Radiant,
        HeroId::SNIPER,
        Vec2::from_ints(8000, 5000),
    );
    let axe = super::support::spawn_seated(
        &mut world,
        1,
        Team::Dire,
        HeroId::AXE,
        Vec2::from_ints(8250, 5000),
    );
    world.settle();
    world.prd.remove(axe);
    for _ in 0..5 {
        let mut hit = Hit::spell_damage(
            Some(sniper),
            dotaoss_core::Credit::World,
            axe,
            50,
            DamageKind::Physical,
        )
        .at_share(rules::NOMINAL_BP);
        hit.attack = true;
        hit.spell = false;
        hit.uphill = true;
        hit.striker = Some(dotaoss_core::Striker::of(UnitKind::Hero, true));
        world.hits.push_back(hit);
    }
    super::support::run(&mut world, 2);
    assert!(
        !world
            .prd
            .get(axe)
            .is_some_and(|b| b.get_prd(crate::game::PrdBankKey::Evasion).is_some()),
        "uphill miss against 0% evasion must not touch PrdBank.evasion"
    );

    // 2. Multiple Damage Block sources (2x Vanguard) use independent PRD counters.
    for seed in 1u8..25 {
        let make = |vanguards: usize| {
            let mut cfg = super::support::config_on(dotaoss_core::DOTA_ID);
            cfg.master_key = [seed; 32];
            cfg.picks = vec![
                dotaoss_proto::Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::AXE,
                },
                dotaoss_proto::Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::SVEN,
                },
            ];
            let mut w = World::for_match(&crate::KITS, &cfg, cfg.rng());
            let a = w.seats[0].unit.unwrap();
            let s = w.seats[1].unit.unwrap();
            w.transform.get_mut(a).unwrap().pos = Vec2::from_ints(8000, 5000);
            w.transform.get_mut(s).unwrap().pos = Vec2::from_ints(8250, 5000);
            for _ in 0..vanguards {
                super::support::give_item(&mut w, a, SlotId::of::<0>(), ItemId::VANGUARD);
            }
            super::support::run(&mut w, 2);
            let mut hit = Hit::spell_damage(
                Some(s),
                dotaoss_core::Credit::World,
                a,
                100,
                DamageKind::Physical,
            )
            .at_share(rules::NOMINAL_BP);
            hit.attack = true;
            hit.spell = false;
            hit.striker = Some(dotaoss_core::Striker::of(UnitKind::Hero, false));
            w.hits.push_back(hit);
            w.step();
            w.prd
                .get(a)
                .and_then(|p| p.get_prd(crate::game::PrdBankKey::Block))
                .map(|p| format!("{p:?}"))
        };
        let b1 = make(1);
        let b2 = make(2);
        assert!(
            b1.is_none() || b1 == b2,
            "second Vanguard must not mutate first Vanguard's shared PrdBank.block on seed {seed}"
        );
    }

    // 3. Swapping Crystalys from slot 0 to slot 1 relocates its PRD state with the item.
    let mut swap_w = World::new(&crate::KITS);
    swap_w.all_vision = true;
    let a = super::support::spawn_seated(
        &mut swap_w,
        0,
        Team::Radiant,
        HeroId::AXE,
        Vec2::from_ints(8000, 5000),
    );
    let s = super::support::spawn_seated(
        &mut swap_w,
        1,
        Team::Dire,
        HeroId::SVEN,
        Vec2::from_ints(8120, 5000),
    );
    super::support::give_item(&mut swap_w, a, SlotId::of::<0>(), ItemId::CRYSTALYS);
    super::support::give_item(&mut swap_w, s, SlotId::of::<1>(), ItemId::HEART);
    super::support::give_item(&mut swap_w, s, SlotId::of::<1>(), ItemId::HEART);
    swap_w.settle();
    super::support::seat_order(
        &mut swap_w,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(crate::game::wire_id(s)),
        },
    );
    super::support::run(&mut swap_w, 60);
    let opened = swap_w
        .prd
        .get(a)
        .and_then(|p| p.first_crit_place())
        .expect("Crystalys initialized PrdBank.crit");
    let before = swap_w
        .prd
        .get(a)
        .and_then(|p| p.get_prd(crate::game::PrdBankKey::Crit(opened as u16)))
        .map(|pr| format!("{pr:?}"));
    super::support::seat_order(
        &mut swap_w,
        Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<1>(),
        },
    );
    swap_w.step();
    let after = swap_w
        .prd
        .get(a)
        .and_then(|p| p.get_prd(crate::game::PrdBankKey::Crit(opened as u16)))
        .map(|pr| format!("{pr:?}"));
    assert_ne!(
        after, before,
        "swapping Crystalys out of slot 0 must move its PRD state off slot index {opened}"
    );
}
