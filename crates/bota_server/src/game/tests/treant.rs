//! Public orders for Treant Protector's spells.

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, SlotId, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, UnitOrder, wire_id};

fn fixture(distance: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::TREANT, distance);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f
}

fn slot(f: &HeroTestFixture, id: Ab) -> u8 {
    f.world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == id)
        .unwrap() as u8
}

fn teach(f: &mut HeroTestFixture, id: Ab, level: u8) {
    let index = usize::from(slot(f, id));
    let mut levels: Vec<_> = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .map(|s| s.level)
        .collect();
    levels[index] = level;
    f.set_level_and_skills(f.hero, 18, levels);
}

fn cast(f: &mut HeroTestFixture, ability: Ab, target: Target) {
    f.cast(0, slot(f, ability), target);
}

fn offset(f: &HeroTestFixture, x: i32, y: i32) -> Vec2 {
    f.mid + Vec2::from_ints(x, y)
}

fn damage(f: &mut HeroTestFixture, source: Option<Entity>, target: Entity, amount: i32) -> i32 {
    f.world.push_piercing_spell_hit(
        source,
        Ab::NATURES_GRASP,
        target,
        amount,
        DamageKind::Pure,
        r::NOMINAL_BP,
    );
    f.world
        .step()
        .into_iter()
        .find_map(|event| match event.kind() {
            EventKind::Damaged {
                target: id, amount, ..
            } if id == wire_id(target) => Some(amount),
            _ => None,
        })
        .unwrap()
}

#[test]
fn guise_walks_through_trees_after_damage_and_cools_down_on_attack() {
    let mut f = fixture(130);
    let tree = offset(&f, -80, 0);
    f.world.trees.plant(tree, f.world.tick + 600);
    f.step(2);
    let stats = *f.world.stats.get(f.hero).unwrap();
    assert_eq!(stats.move_speed.to_int(), 308);
    assert!(stats.tree_walking && !stats.unobstructed_movement && !stats.hides);
    cast(&mut f, Ab::NATURES_GUISE, Target::None);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    let (hero, foe) = (f.hero, f.foe);
    damage(&mut f, Some(foe), hero, 20);
    assert!(f.world.stats.get(f.hero).unwrap().tree_walking);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let index = usize::from(slot(&f, Ab::NATURES_GUISE));
    for _ in 0..40 {
        if !f.world.stats.get(f.hero).unwrap().hides {
            break;
        }
        f.step(1);
    }
    assert!(!f.world.stats.get(f.hero).unwrap().hides);
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[index].cooldown,
        35 * r::TICKS_PER_SECOND
    );
}

#[test]
fn guise_counts_grasp_vines_and_lingers_one_second_outside_trees() {
    let mut f = fixture(1500);
    let from = f.pos(f.hero);
    let to = offset(&f, 450, 0);
    let away = offset(&f, -550, 0);
    f.world.fell_trees_along(away, to, 225, f.hero);
    teach(&mut f, Ab::NATURES_GRASP, 4);
    cast(&mut f, Ab::NATURES_GRASP, Target::Pos(to));
    f.step(25);
    assert!(f.world.stats.get(f.hero).unwrap().tree_walking);
    cast(&mut f, Ab::NATURES_GUISE, Target::None);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    f.world.move_unit_to(f.hero, away);
    f.step(r::TICKS_PER_SECOND - 1);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    f.step(1);
    assert!(!f.world.stats.get(f.hero).unwrap().hides);
    let index = usize::from(slot(&f, Ab::NATURES_GUISE));
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[index].cooldown,
        18 * r::TICKS_PER_SECOND
    );
    assert_ne!(f.pos(f.hero), from);
}

#[test]
fn grasp_latches_after_creation_and_tree_contact_does_not_change_damage() {
    for plant in [false, true] {
        let mut f = fixture(350);
        let from = f.pos(f.hero);
        let target = f.pos(f.foe);
        f.world.fell_trees_along(from, target, 250, f.hero);
        if plant {
            f.world
                .trees
                .plant(target + Vec2::from_ints(0, 90), f.world.tick + 600);
        }
        teach(&mut f, Ab::NATURES_GRASP, 4);
        cast(&mut f, Ab::NATURES_GRASP, Target::Pos(target));
        let mut first = None;
        for _ in 0..35 {
            for event in f.world.step() {
                if let EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(Ab::NATURES_GRASP)),
                    ..
                } = event.kind()
                    && target == wire_id(f.foe)
                {
                    assert!(f.has_effect(f.foe, Ef::NATURES_GRASP));
                    first.get_or_insert(amount);
                }
            }
        }
        assert_eq!(first, Some(30)); // 40 DPS × 73% = 29.2.
    }
}

#[test]
fn leech_seed_manual_and_autocast_land_attack_then_apply_control_and_heal() {
    for manual in [true, false] {
        let mut f = fixture(110);
        teach(&mut f, Ab::LEECH_SEED, 4);
        f.world.health.get_mut(f.hero).unwrap().hp -= Fixed::from_int(300);
        let before = f.hp(f.hero);
        let attacker = *f.world.stats.get(f.hero).unwrap();
        let armor = f.world.stats.get(f.foe).unwrap().armor;
        let roll = f
            .world
            .clone()
            .roll_damage(attacker.damage_spread, attacker.roll_count);
        let block = super::support::next_innate_block(&f.world, f.foe);
        let damage = bota_core::Damage::whole(attacker.damage + roll - block).mitigate(
            DamageKind::Physical,
            armor,
            0,
        );
        let heal = Fixed::from_int(45) + damage.percent(25).health();
        let target = Target::Unit(wire_id(f.foe));
        let order = if manual {
            Order::Cast {
                slot: AbilitySlot(slot(&f, Ab::LEECH_SEED)),
                target,
            }
        } else {
            f.order(
                0,
                Order::ToggleAuto {
                    slot: AbilitySlot(slot(&f, Ab::LEECH_SEED)),
                },
            );
            Order::Attack { target }
        };
        let mut events = f.world.advance_checked(&[crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order,
            queue: false,
            seq: 0,
        }]);
        assert!(f.world.refused.is_empty());
        events.extend((0..25).flat_map(|_| f.world.step()));
        assert!(f.world.rooted(f.foe) && f.world.disarmed(f.foe));
        let attack = events
            .iter()
            .find_map(|event| match event.kind() {
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    amount,
                    kind: DamageKind::Physical,
                    ..
                } if source == wire_id(f.hero) && target == wire_id(f.foe) => Some(amount),
                _ => None,
            })
            .expect("a real attack lands before the seed");
        let pulse = f.world.treant.leech_pulses.first().unwrap();
        assert_eq!(attack, damage.ceil());
        assert_eq!(pulse.heal_per_pulse, heal);
        assert_eq!(pulse.pulses_left, 1);
        assert!(f.hp(f.hero) >= before + heal);
        f.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        let mut no_second_pulse = f.world.clone();
        no_second_pulse.treant.leech_pulses.clear();
        for _ in 0..49 {
            f.step(1);
            no_second_pulse.step();
        }
        let control_hp = no_second_pulse.health.get(f.hero).unwrap().hp;
        assert_eq!(f.hp(f.hero) - control_hp, heal);
        assert!(!f.has_effect(f.foe, Ef::LEECH_SEED));
        assert!(f.world.treant.leech_pulses.is_empty());
    }
}

#[test]
fn leech_seed_consumes_linkens_on_the_hit_and_lotus_reflects_the_seed() {
    let mut f = fixture(110);
    teach(&mut f, Ab::LEECH_SEED, 4);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    let target = Target::Unit(wire_id(f.foe));
    let health = f.hp(f.foe);
    cast(&mut f, Ab::LEECH_SEED, target);
    f.step(25);
    assert!(f.hp(f.foe) < health);
    assert!(!f.has_effect(f.foe, Ef::LEECH_SEED));
    assert!(
        f.world
            .inventory
            .get(f.foe)
            .unwrap()
            .slots
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::LINKENS_SPHERE && item.cooldown > 0)
    );

    let mut f = fixture(110);
    teach(&mut f, Ab::LEECH_SEED, 4);
    f.world
        .apply_ability_mod(f.foe, Mk::EchoShell, Some(f.foe), Ab::LEECH_SEED, Some(150));
    let target = Target::Unit(wire_id(f.foe));
    cast(&mut f, Ab::LEECH_SEED, target);
    f.step(20);
    assert!(f.has_effect(f.hero, Ef::LEECH_SEED));
    assert!(f.has_effect(f.foe, Ef::LEECH_SEED));
}

#[test]
fn living_armor_blocks_only_player_damage_and_ends_on_the_exhausting_hit() {
    let mut f = fixture(350);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1600, 0));
    teach(&mut f, Ab::LIVING_ARMOR, 4);
    cast(&mut f, Ab::LIVING_ARMOR, Target::Unit(wire_id(ally)));
    f.step(30);
    assert!(f.has_effect(ally, Ef::LIVING_ARMOR));
    assert_eq!(damage(&mut f, None, ally, 100), 100);
    let foe = f.foe;
    for block in [120, 100, 80, 60, 40, 20] {
        assert_eq!(damage(&mut f, Some(foe), ally, 140), 140 - block);
        assert_eq!(f.has_effect(ally, Ef::LIVING_ARMOR), block > 20);
    }
    assert_eq!(damage(&mut f, Some(foe), ally, 140), 140);
}

#[test]
fn living_armor_on_another_unit_ends_when_its_source_is_despawned() {
    let mut f = fixture(350);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1600, 0));
    teach(&mut f, Ab::LIVING_ARMOR, 4);
    cast(&mut f, Ab::LIVING_ARMOR, Target::Unit(wire_id(ally)));
    f.step(30);
    assert!(f.has_effect(ally, Ef::LIVING_ARMOR));
    f.world.despawn(f.hero);
    assert!(!f.has_effect(ally, Ef::LIVING_ARMOR));
}

#[test]
fn eyes_keep_their_host_when_another_tree_is_cut_and_lose_vision_with_it() {
    let mut f = fixture(1550);
    teach(&mut f, Ab::OVERGROWTH, 3);
    grant_shard(&mut f.world, f.hero);
    let tree = offset(&f, 100, 0);
    let other = offset(&f, -100, 0);
    let from = f.pos(f.hero);
    f.world.fell_trees_along(other, tree, 70, f.hero);
    f.world.trees.plant(other, f.world.tick + 1200);
    f.world.trees.plant(tree, f.world.tick + 1200);
    cast(&mut f, Ab::EYES_IN_THE_FOREST, Target::Pos(tree));
    f.step(20);
    let eye = f.world.treant.eyes[0];
    assert_eq!(eye.at, tree);
    f.world
        .move_unit_to(f.hero, from + Vec2::from_ints(-2600, 0));
    f.world.move_unit_to(f.foe, tree + Vec2::from_ints(225, 0));
    f.world.all_vision = false;
    f.world.refresh_sight();
    assert!(f.world.can_see(Team::Radiant, f.foe));
    assert!(!f.world.can_see(Team::Dire, eye.unit));
    let other = f.world.trees.nearest(other, Fixed::ONE).unwrap();
    f.world.fell_tree(other, f.hero);
    assert!(f.world.alive(eye.unit));
    cast(&mut f, Ab::OVERGROWTH, Target::None);
    f.step(20);
    assert!(!f.has_effect(f.foe, Ef::OVERGROWTH));
    f.world.fell_tree(eye.tree, f.foe);
    assert!(!f.world.entities.contains(eye.unit));
    assert!(!f.world.can_see(Team::Radiant, f.foe));
}

#[test]
fn eyes_are_revealed_by_true_sight_and_take_two_hero_hits() {
    let mut f = fixture(175);
    grant_shard(&mut f.world, f.hero);
    let at = offset(&f, 100, 0);
    f.world.fell_trees_along(at, at, 40, f.hero);
    f.world.trees.plant(at, f.world.tick + 600);
    cast(&mut f, Ab::EYES_IN_THE_FOREST, Target::Pos(at));
    f.step(20);
    let eye = f.world.treant.eyes[0];
    f.world.all_vision = false;
    f.world.add_fow_viewer(Team::Dire, at, 200, 180);
    f.world.refresh_sight();
    assert!(!f.world.can_see(Team::Dire, eye.unit));
    let sentry = f
        .world
        .spawn_unit(&bota_core::SENTRY_WARD, Team::Dire, offset(&f, 180, 100));
    f.world.ensure_stats(sentry);
    f.world.refresh_sight();
    assert!(f.world.can_see(Team::Dire, eye.unit));
    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(eye.unit)),
        },
    );
    for _ in 0..60 {
        if f.hp(eye.unit) < f.max_hp(eye.unit) {
            break;
        }
        f.step(1);
    }
    assert_eq!(f.hp(eye.unit), Fixed::from_int(bota_core::QUARTERS_A_PIP));
    f.step(95);
    assert!(!f.world.alive(eye.unit));
    assert!(f.world.trees.spot(eye.tree).is_some());
}

#[test]
fn overgrowth_suppresses_invisibility_and_pierces_immunity_gained_before_or_after() {
    for immune_at_cast in [false, true] {
        let mut f = fixture(350);
        teach(&mut f, Ab::OVERGROWTH, 3);
        grant_scepter(&mut f.world, f.hero);
        give_item(&mut f.world, f.hero, SlotId(0), ItemId::BOOTS);
        give_item(
            &mut f.world,
            f.foe,
            SlotId(1),
            bota_core::item_by_key("item_black_king_bar").unwrap(),
        );
        if immune_at_cast {
            f.use_item(1, 0, Target::None);
        }
        let strength = f.world.stats.get(f.hero).unwrap().attributes.strength;
        cast(&mut f, Ab::OVERGROWTH, Target::None);
        f.step(20);
        if !immune_at_cast {
            f.world.apply_ability_mod(
                f.foe,
                Mk::SpellImmunity,
                Some(f.foe),
                Ab::OVERGROWTH,
                Some(100),
            );
        }
        f.world.apply_ability_mod(
            f.foe,
            Mk::RuneInvisibility,
            Some(f.foe),
            Ab::NATURES_GUISE,
            Some(100),
        );
        f.step(1);
        let foe = f.world.stats.get(f.foe).unwrap();
        assert!(foe.spell_immune && !foe.hides);
        assert!(f.world.rooted(f.foe) && f.world.disarmed(f.foe));
        let bloom = f.world.stats.get(f.hero).unwrap();
        assert_eq!(bloom.attributes.strength, strength * Fixed::from_int(2));
        assert_eq!(bloom.move_speed, Fixed::from_int(345));
        assert!(bloom.phased);
    }
}

#[test]
fn grasp_recast_uses_its_own_damage_while_the_first_vines_are_still_active() {
    let mut f = fixture(350);
    f.world.wtf = true;
    let aim = f.pos(f.foe);
    teach(&mut f, Ab::NATURES_GRASP, 1);
    cast(&mut f, Ab::NATURES_GRASP, Target::Pos(aim));
    f.step(25);
    teach(&mut f, Ab::NATURES_GRASP, 4);
    cast(&mut f, Ab::NATURES_GRASP, Target::Pos(aim));
    let damage: Vec<_> = (0..45)
        .flat_map(|_| f.world.step())
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::NATURES_GRASP)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        damage.contains(&13),
        "the first cast keeps its level-one damage"
    );
    assert!(
        damage.contains(&30),
        "the second cast uses its level-four damage"
    );
}

#[test]
fn an_autocast_leech_seed_spends_soul_ring_mana_first() {
    let mut f = fixture(110);
    teach(&mut f, Ab::LEECH_SEED, 4);
    super::hero_harness::use_soul_ring(&mut f);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(slot(&f, Ab::LEECH_SEED)),
        },
    );
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    for _ in 0..60 {
        if f.has_effect(f.foe, Ef::LEECH_SEED) {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.foe, Ef::LEECH_SEED));
    let cost = f.world.ability_mana_cost(f.hero, Ab::LEECH_SEED, 4);
    assert_eq!(
        super::hero_harness::soul_ring_grant_left(&f.world, f.hero),
        Some(170 - cost)
    );
}
