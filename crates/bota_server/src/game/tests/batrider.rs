//! Public orders for Batrider's spells.

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, SlotId, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter};
use crate::game::{Entity, UnitOrder, wire_id};

fn fixture(distance: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::BATRIDER, distance);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f
}

fn teach(f: &mut HeroTestFixture, napalm: u8, flamebreak: u8, firefly: u8, lasso: u8) {
    f.set_level_and_skills(f.hero, 18, [napalm, flamebreak, firefly, 1, lasso]);
}

fn damage_from(events: &[crate::game::Event], victim: Entity, inflictor: Inflictor) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(id),
                ..
            } if target == wire_id(victim) && id == inflictor => Some(amount),
            _ => None,
        })
        .sum()
}

fn report_napalm(raw: i32, keep: i32) -> i32 {
    bota_core::Damage::whole(raw).basis_points(keep).ceil()
}

#[test]
fn napalm_casts_without_turning_and_only_earlier_stacks_amplify_application() {
    let mut f = fixture(300);
    teach(&mut f, 4, 0, 0, 0);
    let target = f.pos(f.foe);
    let turn_rate = f.world.stats.get(f.foe).unwrap().turn_rate;
    let facing = Angle { brads: 32768 };
    f.world.transform.get_mut(f.hero).unwrap().facing = facing;
    let before = f.hp(f.foe);
    // Ordered as it is, without the harness turning the caster to its aim first.
    super::hero_harness::order_for(
        &mut f.world,
        0,
        Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: Target::Pos(target),
        },
    );
    assert_eq!(f.world.transform.get(f.hero).unwrap().facing, facing);
    assert!(f.has_effect(f.foe, Ef::STICKY_NAPALM));
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().turn_rate,
        (u32::from(turn_rate) * 45 / 100) as u16
    );
    let keep = r::NOMINAL_BP - f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    let application = 28 * keep / r::NOMINAL_BP;
    assert_eq!((before - f.hp(f.foe)).to_int(), application);

    assert!(f.world.cast_sticky_napalm(f.hero, 3, Target::Pos(target)));
    let events = f.world.step();
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::STICKY_NAPALM)),
        report_napalm(24, keep)
    );
}

#[test]
fn napalm_excludes_radiance_and_uses_each_casters_stacks() {
    let mut f = fixture(300);
    teach(&mut f, 4, 0, 0, 0);
    let other = f.spawn_seated(2, Team::Radiant, HeroId::BATRIDER, (0, 100));
    f.set_level_and_skills(other, 18, [1, 0, 0, 1, 0]);
    let point = f.pos(f.foe);
    f.cast(0, 0, Target::Pos(point));
    f.cast(2, 0, Target::Pos(point));
    let resist = f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    let radiance = bota_core::item_by_key("item_radiance").unwrap();
    for (source, excluded, expected) in [(f.hero, true, 0), (f.hero, false, 24), (other, false, 6)]
    {
        if excluded {
            f.world.push_hit(
                Some(source),
                f.foe,
                40,
                DamageKind::Magical,
                Some(Inflictor::Item(radiance)),
            );
        } else {
            f.world.push_piercing_spell_hit(
                Some(source),
                Ab::FLAMEBREAK,
                f.foe,
                40,
                DamageKind::Magical,
                r::NOMINAL_BP,
            );
        }
        let events = f.world.step();
        let actual = damage_from(&events, f.foe, Inflictor::Ability(Ab::STICKY_NAPALM));
        assert_eq!(actual, report_napalm(expected, r::NOMINAL_BP - resist));
    }
}

#[test]
fn flamebreak_knockback_takes_time_and_stops_at_a_valid_landing() {
    let mut f = fixture(400);
    teach(&mut f, 0, 4, 0, 0);
    let from = f.pos(f.foe);
    let aim = from + Vec2::from_ints(-50, 0);
    f.world
        .fell_trees_along(aim, from + Vec2::from_ints(300, 0), 55, f.hero);
    f.cast(0, 1, Target::Pos(aim));
    for _ in 0..30 {
        if f.world.push.contains(f.foe) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.push.contains(f.foe));
    assert_eq!(f.pos(f.foe), from);
    f.step(4);
    let during = f.pos(f.foe);
    // batrider_flamebreak: 250 units over knockback_duration 0.35 s, which the 30 Hz clock
    // (10.5 ticks) runs as 11 ticks, four of them in.
    assert_eq!(during.y, from.y);
    let moved = (during.x - from.x).to_f32();
    assert!((moved - 4.0 * 250.0 / 11.0).abs() < 1e-2, "{moved}");
    f.step(12);
    assert!(!f.world.push.contains(f.foe));
    assert_eq!(f.pos(f.foe), from + Vec2::from_ints(250, 0));
    assert!(f.has_effect(f.foe, Ef::FLAMEBREAK_BURN));
}

#[test]
fn firefly_ramps_speed_and_burns_the_start_of_a_long_path_after_death() {
    let mut f = fixture(150);
    teach(&mut f, 0, 0, 4, 0);
    let start = f.pos(f.hero);
    let planted = start + Vec2::from_ints(0, 40);
    f.world.trees.plant(planted, f.world.tick + 600);
    let base = f.world.stats.get(f.hero).unwrap().move_speed;
    f.cast(0, 2, Target::None);
    let initial = f.world.stats.get(f.hero).unwrap();
    assert!(initial.flies && initial.unobstructed_movement);
    assert_eq!(initial.move_speed, base);
    assert!(f.world.trees.nearest(planted, Fixed::ONE).is_none());
    f.order(
        0,
        Order::Move {
            target: Target::Pos(start + Vec2::from_ints(4100, 0)),
        },
    );
    f.step(200);
    let midway = f.world.stats.get(f.hero).unwrap().move_speed;
    // batrider_firefly movement_speed_pct_total 30 at rank 4 is reached at the end of its 15 s
    // (450 ticks): 30 * 200 / 450 = 13.3, whole percents 13, so 310 * 1.13.
    assert!((midway.to_f32() - 350.3).abs() < 1e-2, "{midway}");
    assert!(!f.pos(f.hero).within(start, r::units(1600)));
    f.world.kill_by_hp_removal(f.foe, f.hero);
    f.step(1);
    assert!(!f.world.alive(f.hero));
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::FIREFLY)),
        30, // Rank 4: 80 DPS × 0.5 s × 73% = 29.2.
    );
    f.step(250);
    assert_eq!(
        damage_from(&f.world.step(), f.foe, Inflictor::Ability(Ab::FIREFLY)),
        0
    );
}

/// Dota's server (`wsb_per1`): Firefly burns a foe in its trail on the third tick after the cast
/// and then every half second, not at the end of the first interval.
#[test]
fn firefly_burns_on_the_third_tick_after_the_cast_then_every_fifteenth() {
    let mut f = fixture(150);
    teach(&mut f, 0, 0, 4, 0);
    let mut burns = Vec::new();
    for tick in 0..50u32 {
        let commands = [crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: bota_proto::AbilitySlot(2),
                target: Target::None,
            },
            queue: false,
            seq: 0,
        }];
        let events = f
            .world
            .advance_trusted(if tick == 0 { &commands } else { &[] });
        let amount = damage_from(&events, f.foe, Inflictor::Ability(Ab::FIREFLY));
        if amount > 0 {
            burns.push((tick, amount));
        }
    }
    assert_eq!(burns, [(3, 30), (18, 30), (33, 30), (48, 30)]);
}

#[test]
fn flaming_lasso_delivers_the_listed_total_and_recast_keeps_the_new_tether() {
    for (level, total) in [(1, 125), (2, 250), (3, 375)] {
        let mut f = fixture(150);
        teach(&mut f, 0, 0, 0, level);
        f.world.wtf = true;
        static TARGET: bota_core::UnitDef = bota_core::UnitDef {
            magic_resist_pct: -100,
            ..bota_core::PUDGE
        };
        f.world.def.insert(f.foe, crate::game::Def(&TARGET));
        f.world.ensure_stats(f.foe);
        assert_eq!(f.world.stats.get(f.foe).unwrap().magic_resist_bp, 0);
        let target = Target::Unit(wire_id(f.foe));
        let damage = |events: &[crate::game::Event]| {
            damage_from(events, f.foe, Inflictor::Ability(Ab::FLAMING_LASSO))
        };
        let windup = crate::game::Command {
            slot: SlotId(0),
            unit: None,
            queue: false,
            seq: 0,
            order: Order::Cast {
                slot: bota_proto::AbilitySlot(4),
                target,
            },
        };
        let first = f.world.advance_trusted(&[windup]);
        assert!(f.world.refused.is_empty());
        let mut hits = damage(&first);
        for _ in 0..120 {
            hits += damage(&f.world.step());
        }
        assert_eq!(hits, total);
        assert!(!f.has_effect(f.foe, Ef::FLAMING_LASSO));
        f.cast(0, 4, target);
        f.step(12);
        assert!(f.has_effect(f.foe, Ef::FLAMING_LASSO));
        f.cast(0, 4, target);
        f.step(12);
        assert!(f.has_effect(f.foe, Ef::FLAMING_LASSO));
    }
}

#[test]
fn lasso_pierces_immunity_tethers_two_and_consumes_linkens() {
    let mut f = fixture(150);
    teach(&mut f, 0, 0, 0, 3);
    let secondary = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (220, 80));
    grant_scepter(&mut f.world, f.hero);
    let target = Target::Unit(wire_id(f.foe));
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    let linkens_cooldown = |f: &HeroTestFixture| {
        f.world
            .inventory
            .get(f.foe)
            .unwrap()
            .slots
            .iter()
            .flatten()
            .find(|item| item.id == ItemId::LINKENS_SPHERE)
            .expect("Linken's Sphere is still carried")
            .cooldown
    };
    f.cast(0, 4, target);
    let mut when_popped = 0;
    for _ in 0..15 {
        f.step(1);
        if when_popped == 0 {
            when_popped = linkens_cooldown(&f);
        }
    }
    assert!(!f.has_effect(f.foe, Ef::FLAMING_LASSO));
    assert_eq!(
        when_popped,
        14 * 30,
        "the sphere that took the lasso waits its block_cooldown 14 s"
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::FLAMING_LASSO,
        Some(200),
    );
    f.cast(0, 4, target);
    f.step(15);
    assert!(f.world.controlled(f.foe, bota_core::Control::Stun));
    assert!(f.has_effect(secondary, Ef::FLAMING_LASSO));
    let victim_start = f.pos(f.foe);
    let destination = f.mid + Vec2::from_ints(-500, 0);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(destination),
        },
    );
    f.step(45);
    assert!(f.pos(f.foe).within(f.pos(f.hero), r::units(312)));
    assert!(f.pos(f.foe).x < victim_start.x - r::units(100));
    assert!(f.world.disarmed(f.hero));
    f.world.despawn(f.hero);
    assert!(!f.has_effect(f.foe, Ef::FLAMING_LASSO));
    assert!(!f.has_effect(secondary, Ef::FLAMING_LASSO));
}

#[test]
fn recasting_firefly_keeps_each_trails_damage_until_its_own_expiry() {
    let mut f = fixture(150);
    f.world.wtf = true;
    teach(&mut f, 0, 0, 1, 0);
    f.cast(0, 2, Target::None);
    f.step(15);
    f.world
        .move_unit_to(f.hero, f.mid + Vec2::from_ints(500, 0));
    f.step(1);
    teach(&mut f, 0, 0, 4, 0);
    f.cast(0, 2, Target::None);
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::FIREFLY)),
        8, // Rank 1: 20 DPS × 0.5 s × 73% = 7.3.
    );
    f.world.move_unit_to(f.foe, f.mid + Vec2::from_ints(640, 0));
    f.step(1);
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::FIREFLY)),
        38, // One report from each trail: 8 + 30.
    );
}

#[test]
fn lasso_against_a_banished_or_motion_immune_victim_leaves_no_tether() {
    for banished in [false, true] {
        let mut f = fixture(150);
        teach(&mut f, 0, 0, 0, 3);
        let target = Target::Unit(wire_id(f.foe));
        f.cast(0, 4, target);
        if banished {
            f.world.apply_ability_mod(
                f.foe,
                Mk::DeathSeekerHide,
                Some(f.foe),
                Ab::DEATH_SEEKER,
                Some(100),
            );
        } else {
            static IMMUNE: bota_core::UnitDef = bota_core::UnitDef {
                forced_move_immune: true,
                ..bota_core::PUDGE
            };
            f.world.def.insert(f.foe, crate::game::Def(&IMMUNE));
        }
        f.step(25);
        assert!(!f.has_effect(f.foe, Ef::FLAMING_LASSO));
        assert!(!f.world.disarmed(f.hero));
    }
}

#[test]
fn napalm_triggers_on_an_attack_and_the_seed_damage_it_causes() {
    let mut f = fixture(110);
    teach(&mut f, 4, 4, 0, 0);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].id = Ab::LEECH_SEED;
    let enemy = f.pos(f.foe);
    f.cast(0, 0, Target::Pos(enemy));
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    let keep = r::NOMINAL_BP - f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    let events = (0..20)
        .map(|_| f.world.step())
        .find(|events| damage_from(events, f.foe, Inflictor::Ability(Ab::LEECH_SEED)) > 0)
        .expect("the seed lands with the attack");
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::LEECH_SEED)),
        report_napalm(80, keep)
    );
    assert_eq!(
        damage_from(&events, f.foe, Inflictor::Ability(Ab::STICKY_NAPALM)),
        2 * report_napalm(24, keep)
    );
}
