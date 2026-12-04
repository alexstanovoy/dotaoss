//! End-to-end tests for Phoenix (`npc_dota_hero_phoenix`).

use bota_core::{Control, ModifierKind as Mk};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};

fn set_phoenix_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::ICARUS_DIVE => q,
                    Ab::FIRE_SPIRITS => w,
                    Ab::SUN_RAY => e,
                    Ab::SUPERNOVA => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, u: Entity, id: Ab) -> AbilitySlot {
    let idx = world
        .abilities
        .get(u)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot present");
    AbilitySlot(idx as u8)
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn phoenix_spawn_stats_slots_and_dying_light_innate() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 300);
    let s = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s.attributes.strength, Fixed::from_int(23));
    assert_eq!(s.attributes.agility, Fixed::from_int(12));
    assert_eq!(s.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(s.move_speed, Fixed::from_int(280));
    assert_eq!(f.world.carried_level(f.hero, Ab::DYING_LIGHT), 1);

    let view = f.world.view_full();
    let phoenix_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("phoenix in view");
    assert_eq!(
        phoenix_view
            .abilities
            .iter()
            .map(|slot| slot.id)
            .collect::<Vec<_>>(),
        [
            Ab::ICARUS_DIVE,
            Ab::FIRE_SPIRITS,
            Ab::SUN_RAY,
            Ab::SUN_RAY_TOGGLE_MOVE,
            Ab::SUPERNOVA
        ]
    );

    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);
    let hp_before = f.hp(f.foe);
    f.step(30);
    assert!(
        f.hp(f.foe) < hp_before,
        "Dying Light must burn nearby full-health enemies using Phoenix’s missing HP"
    );

    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::ICARUS_DIVE, Some(90));
    f.world.ensure_stats(f.hero);
    f.step(20);
    assert!(
        !f.has_effect(f.foe, Ef::DYING_LIGHT_DEBUFF),
        "Broken Phoenix must not apply Dying Light aura"
    );
}

#[test]
fn phoenix_icarus_dive_arc_stop_preserves_cooldown_and_burns() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 400);
    set_phoenix_skills(&mut f, 7, 4, 0, 0, 0);
    let start = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);

    let dive_slot = slot_of(&f.world, f.hero, Ab::ICARUS_DIVE);
    f.order(
        0,
        Order::Cast {
            slot: dive_slot,
            target: Target::Pos(foe_pos),
        },
    );
    f.step(20);
    assert!(
        f.world.is_phoenix_diving(f.hero),
        "Phoenix should be diving"
    );
    assert!(f.hp(f.hero) < hp_before, "Icarus Dive must cost current HP");

    let stop_slot = slot_of(&f.world, f.hero, Ab::ICARUS_DIVE_STOP);
    assert_eq!(stop_slot, dive_slot);
    let saved = f.world.phoenix.dives[0].cd_end_tick;
    assert_eq!(f.world.abilities.get(f.hero).unwrap().points_spent(), 4);
    f.order(
        0,
        Order::Cast {
            slot: stop_slot,
            target: Target::None,
        },
    );
    f.step(2);
    assert!(
        !f.world.is_phoenix_diving(f.hero),
        "Icarus Dive Stop must end dive immediately"
    );
    assert_ne!(f.pos(f.hero), start, "Phoenix must stop mid-arc");
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(
        book.slots[usize::from(dive_slot.0)].cooldown,
        saved - f.world.tick
    );
    assert_eq!(book.points_spent(), 4);

    f.step(40);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Icarus Dive burn must damage enemy along arc"
    );
}

#[test]
fn phoenix_icarus_dive_does_not_slow_a_bkb_target() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 400);
    set_phoenix_skills(&mut f, 7, 4, 0, 0, 0);
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::ICARUS_DIVE,
        Some(120),
    );
    f.world.ensure_stats(f.foe);
    let speed = f.world.stats.get(f.foe).unwrap().move_speed;
    f.cast(
        0,
        slot_of(&f.world, f.hero, Ab::ICARUS_DIVE).0,
        Target::Pos(f.pos(f.foe)),
    );
    f.step(30);
    assert_eq!(f.world.stats.get(f.foe).unwrap().move_speed, speed);
}

#[test]
fn phoenix_fire_spirits_five_charges_launch_and_attack_slow() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 600);
    set_phoenix_skills(&mut f, 7, 0, 4, 0, 0);
    let hp_before = f.hp(f.hero);
    let spirits_slot = slot_of(&f.world, f.hero, Ab::FIRE_SPIRITS);
    f.order(
        0,
        Order::Cast {
            slot: spirits_slot,
            target: Target::None,
        },
    );
    f.step(2);
    assert!(
        f.hp(f.hero) < hp_before,
        "Fire Spirits must cost current HP"
    );
    assert!(f.world.has_phoenix_fire_spirits(f.hero));
    assert_eq!(f.world.phoenix.spirits[0].charges, 5);

    let foe_pos = f.pos(f.foe);
    let foe_hp_before = f.hp(f.foe);
    let launch_slot = slot_of(&f.world, f.hero, Ab::LAUNCH_FIRE_SPIRIT);
    f.order(
        0,
        Order::Cast {
            slot: launch_slot,
            target: Target::Pos(foe_pos),
        },
    );
    f.step(30);
    assert_eq!(f.world.phoenix.spirits[0].charges, 4);
    assert!(
        f.has_effect(f.foe, Ef::FIRE_SPIRIT_BURN),
        "Launched Fire Spirit must apply burn debuff"
    );
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().attack_speed,
        Fixed::from_int(20), // attackspeed_slow -140 at rank 4 floors at Dota's minimum 20
        "Fire Spirit burn must reduce enemy attack speed"
    );
    f.step(30);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Fire Spirit DoT must damage enemy"
    );
}

#[test]
fn phoenix_sun_ray_ramping_damage_stop_and_toggle_move() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 500);
    set_phoenix_skills(&mut f, 7, 0, 0, 4, 0);
    let foe_pos = f.pos(f.foe);
    let foe_hp_before = f.hp(f.foe);
    let start_pos = f.pos(f.hero);

    let ray_slot = slot_of(&f.world, f.hero, Ab::SUN_RAY);
    f.order(
        0,
        Order::Cast {
            slot: ray_slot,
            target: Target::Pos(foe_pos),
        },
    );
    f.step(15);
    assert!(f.world.is_phoenix_sun_raying(f.hero));

    let toggle_slot = slot_of(&f.world, f.hero, Ab::SUN_RAY_TOGGLE_MOVE);
    f.order(
        0,
        Order::Cast {
            slot: toggle_slot,
            target: Target::None,
        },
    );
    f.step(20);
    assert_ne!(
        f.pos(f.hero),
        start_pos,
        "Sun Ray toggle move must move forward"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Sun Ray must damage enemy in beam"
    );

    let stop_slot = slot_of(&f.world, f.hero, Ab::SUN_RAY_STOP);
    f.order(
        0,
        Order::Cast {
            slot: stop_slot,
            target: Target::None,
        },
    );
    f.step(2);
    assert!(!f.world.is_phoenix_sun_raying(f.hero));
}

#[test]
fn phoenix_supernova_rebirth_bkb_piercing_stun_and_sun_destruction() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 400);
    set_phoenix_skills(&mut f, 18, 4, 4, 4, 3);
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(100);
    }
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        for s in &mut book.slots {
            if s.id == Ab::ICARUS_DIVE {
                s.cooldown = 300;
            }
        }
    }
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::SUPERNOVA,
        Some(300),
    );
    f.world.ensure_stats(f.foe);

    let nova_slot = slot_of(&f.world, f.hero, Ab::SUPERNOVA);
    f.order(
        0,
        Order::Cast {
            slot: nova_slot,
            target: Target::None,
        },
    );
    f.step(5);
    assert!(f.world.is_phoenix_in_supernova(f.hero));
    assert!(f.world.is_out_of_world(f.hero));

    f.step(185);
    assert!(!f.world.is_phoenix_in_supernova(f.hero));
    assert!(f.world.alive(f.hero));
    assert_eq!(
        f.hp(f.hero),
        f.max_hp(f.hero),
        "Supernova rebirth must restore 100% HP"
    );
    let dive_cd = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id == Ab::ICARUS_DIVE)
        .unwrap()
        .cooldown;
    assert_eq!(dive_cd, 0, "Supernova rebirth must refresh basic cooldowns");
    assert!(
        f.world.controlled(f.foe, Control::Stun),
        "Supernova explosion stun must pierce BKB"
    );

    // Destruction path: killing the Sun kills Phoenix cleanly.
    let mut f2 = HeroTestFixture::new(HeroId::PHOENIX, 400);
    set_phoenix_skills(&mut f2, 6, 1, 1, 1, 1);
    let nova_slot2 = slot_of(&f2.world, f2.hero, Ab::SUPERNOVA);
    f2.order(
        0,
        Order::Cast {
            slot: nova_slot2,
            target: Target::None,
        },
    );
    f2.step(5);
    let sun = f2.world.phoenix.novas[0].sun;
    f2.world.health.get_mut(sun).unwrap().hp = Fixed::from_int(4);
    f2.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            can_miss: false,
            ..crate::game::InstantAttackSpec::with_procs(f2.foe, sun)
        });
    let mut events = f2.world.step();
    events.extend(f2.world.step());
    assert!(
        events
            .iter()
            .any(|event| matches!(event, crate::game::Event::Fact {
        kind: bota_proto::EventKind::Died { unit, killer: Some(killer), .. }, ..
    } if *unit == wire_id(f2.hero) && *killer == wire_id(f2.foe)))
    );
    assert!(!f2.world.alive(f2.hero), "Destroying Sun must kill Phoenix");
    assert!(f2.world.phoenix.novas.is_empty());
}

#[test]
fn phoenix_scepter_shard_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 500);
    set_phoenix_skills(&mut f, 25, 4, 4, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    let hp_regen_before = f.world.stats.get(f.hero).unwrap().hp_regen;
    learn_slot(&mut f.world, f.hero, 2);
    let hp_regen_after = f.world.stats.get(f.hero).unwrap().hp_regen;
    assert!(
        (hp_regen_after - hp_regen_before - Fixed::from_ratio(25, 30))
            .abs()
            .raw
            <= 2,
        "L15L +25 HP regen talent must add 25 / 30 HP per tick, got {hp_regen_before:?} -> {hp_regen_after:?}"
    );
    learn_slot(&mut f.world, f.hero, 7);

    let nova_slot = slot_of(&f.world, f.hero, Ab::SUPERNOVA);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (240, 0));
    f.world
        .apply_ability_mod(ally, Mk::Stunned, Some(f.foe), Ab::ICARUS_DIVE, Some(120));
    f.world.ensure_stats(ally);
    f.cast(0, nova_slot.0, Target::Unit(wire_id(ally)));
    f.step(12);
    assert!(f.world.is_phoenix_in_supernova(f.hero));
    assert_eq!(f.world.phoenix.novas[0].ally, Some(ally));
    assert!(!f.world.controlled(ally, Control::Stun));
    assert_eq!(f.pos(ally), f.pos(f.hero));
    assert!(f.world.is_out_of_world(ally));
    let sun = f.world.phoenix.novas[0].sun;
    assert_eq!(
        f.max_hp(sun).to_int(),
        60,
        "Scepter + L25R Sun must require 15 hero attacks (60 pip HP)"
    );

    let foe_pos = f.pos(f.foe);
    let ray_slot = slot_of(&f.world, f.hero, Ab::SUN_RAY);
    f.order(
        0,
        Order::Cast {
            slot: ray_slot,
            target: Target::Pos(foe_pos),
        },
    );
    f.step(12);
    assert!(
        f.world.is_phoenix_sun_raying(f.hero),
        "Shard must allow casting Sun Ray during Supernova"
    );

    let anchor = f.pos(sun);
    super::hero_harness::give_item_slot(&mut f.world, f.hero, ItemId::PHASE_BOOTS);
    f.order(
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    f.order(
        2,
        Order::Move {
            target: Target::Pos(anchor + Vec2::from_ints(500, 0)),
        },
    );
    f.step(8);
    assert_eq!(f.pos(ally), anchor);
    assert_eq!(f.pos(f.hero), anchor);
    assert_eq!(
        f.world.inventory.get(f.hero).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0
    );
    let stop = slot_of(&f.world, f.hero, Ab::SUN_RAY_STOP);
    f.cast(0, stop.0, Target::None);
    assert!(!f.world.is_phoenix_sun_raying(f.hero));
    f.world.teardown_phoenix(f.hero, true);
    assert!(f.world.phoenix.is_empty());
}

#[test]
fn phoenix_dive_and_final_spirit_charge_preserve_fractional_hp_and_cooldowns() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 500);
    set_phoenix_skills(&mut f, 7, 1, 1, 0, 0);
    let start = Fixed::from_ratio(1001, 2);
    f.world.health.get_mut(f.hero).unwrap().hp = start;
    let dive = slot_of(&f.world, f.hero, Ab::ICARUS_DIVE);
    assert!(
        f.world
            .begin_ability(f.hero, dive, Target::Pos(f.pos(f.foe)))
    );
    let after_dive = Fixed {
        raw: start.raw - start.raw * 15 / 100,
    };
    assert_eq!(f.hp(f.hero), after_dive);
    let spirits = slot_of(&f.world, f.hero, Ab::FIRE_SPIRITS);
    assert!(f.world.begin_ability(f.hero, spirits, Target::None));
    assert_eq!(
        f.hp(f.hero),
        Fixed {
            raw: after_dive.raw - after_dive.raw / 5
        }
    );
    f.world.tick_phoenix();
    let saved = f.world.phoenix.spirits[0].cd_end_tick;
    for _ in 0..5 {
        assert!(
            f.world
                .begin_ability(f.hero, spirits, Target::Pos(f.pos(f.foe)))
        );
    }
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slots[usize::from(spirits.0)].id, Ab::FIRE_SPIRITS);
    assert_eq!(
        book.slots[usize::from(spirits.0)].cooldown,
        saved - f.world.tick
    );
    assert_eq!(book.points_spent(), 2);
}

#[test]
fn phoenix_sun_ray_first_pulse_uses_exact_percent_of_current_and_max_hp() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 700);
    set_phoenix_skills(&mut f, 7, 0, 0, 1, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (600, 0));
    let start = Fixed::from_ratio(1001, 2);
    f.world.health.get_mut(f.hero).unwrap().hp = start;
    f.world.health.get_mut(ally).unwrap().hp = start;
    let max_ally = f.max_hp(ally);
    let max_foe = f.max_hp(f.foe);
    let ray = slot_of(&f.world, f.hero, Ab::SUN_RAY);
    assert!(
        f.world
            .begin_ability(f.hero, ray, Target::Pos(f.pos(f.foe)))
    );
    for _ in 0..6 {
        f.world.tick_phoenix();
    }
    assert_eq!(
        f.hp(f.hero),
        Fixed {
            raw: start.raw - start.raw / 100
        }
    );
    // The first pulse is six of 180 ticks into the ray, raising both rates by 31/30.
    let dose = |base, max: Fixed, per_mille| {
        ((i64::from(Fixed::from_int(base).raw) * 100_000 + i64::from(max.raw) * per_mille) * 31
            / 15_000_000) as i32
    };
    assert_eq!(f.hp(ally).raw - start.raw, dose(7, max_ally, 400));
    let hit = f.world.hits.iter().find(|hit| hit.target == f.foe).unwrap();
    assert_eq!(hit.amount, dose(20, max_foe, 1500));
    assert!(f.world.begin_ability(f.hero, ray, Target::None));
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slots[usize::from(ray.0)].id, Ab::SUN_RAY);
    assert!(book.slots[usize::from(ray.0)].cooldown > 0);
}

#[test]
fn phoenix_supernova_validates_ally_again_and_refreshes_swapped_spirits() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 1500);
    set_phoenix_skills(&mut f, 6, 0, 1, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (250, 0));
    let nova = slot_of(&f.world, f.hero, Ab::SUPERNOVA);
    let order = Order::Cast {
        slot: nova,
        target: Target::Unit(wire_id(ally)),
    };
    assert!(f.world.validate_order(SlotId(0), None, &order).is_ok());
    f.world.apply_ability_mod(
        ally,
        Mk::FountainInvulnerable,
        Some(ally),
        Ab::SUPERNOVA,
        Some(20),
    );
    f.world.ensure_stats(ally);
    assert!(
        !f.world
            .begin_ability(f.hero, nova, Target::Unit(wire_id(ally)))
    );
    f.world
        .remove_modifiers_where(ally, crate::game::RemovalReason::Replaced, |held| {
            held.kind == Mk::FountainInvulnerable
        });
    f.world.ensure_stats(ally);
    f.world.transform.get_mut(ally).unwrap().pos = f.mid + Vec2::from_ints(900, 0);
    assert!(
        !f.world
            .begin_ability(f.hero, nova, Target::Unit(wire_id(ally)))
    );
    f.world.transform.get_mut(ally).unwrap().pos = f.mid + Vec2::from_ints(250, 0);
    let spirits = slot_of(&f.world, f.hero, Ab::FIRE_SPIRITS);
    assert!(f.world.begin_ability(f.hero, spirits, Target::None));
    f.step(1);
    assert!(
        f.world
            .begin_ability(f.hero, nova, Target::Unit(wire_id(ally)))
    );
    f.step(181);
    assert_eq!(f.world.phoenix.spirits[0].cd_end_tick, 0);
    assert!(
        f.world
            .begin_ability(f.hero, spirits, Target::Pos(f.pos(ally)))
    );
}

#[test]
fn phoenix_dying_light_uses_entry_hp_and_regen_in_supernova() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 200);
    set_phoenix_skills(&mut f, 6, 0, 0, 0, 1);
    let max_hp = f.max_hp(f.hero);
    let missing = Fixed::from_int(500);
    let regen = f.world.stats.get(f.hero).unwrap().hp_regen;
    f.world.health.get_mut(f.hero).unwrap().hp = max_hp - missing;
    let nova = slot_of(&f.world, f.hero, Ab::SUPERNOVA);
    assert!(f.world.begin_ability(f.hero, nova, Target::None));
    f.world.health.get_mut(f.hero).unwrap().hp = max_hp;
    f.world.stats.get_mut(f.hero).unwrap().hp_regen = Fixed::from_int(20);
    f.world.tick += 6;
    f.world.tick_phoenix();
    let hit = f
        .world
        .hits
        .iter()
        .find(|hit| hit.inflictor == Some(bota_proto::Inflictor::Ability(Ab::DYING_LIGHT)))
        .unwrap();
    let missing_at_pulse = i64::from(missing.raw) - i64::from(regen.raw) * 6;
    assert_eq!(i64::from(hit.amount), missing_at_pulse * 7 / 1000);
}

#[test]
fn supernova_restores_a_passengers_basic_ability_pool_and_preserves_the_ultimate_pool() {
    let mut f = HeroTestFixture::new(HeroId::PHOENIX, 1500);
    set_phoenix_skills(&mut f, 6, 0, 0, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::VOID_SPIRIT, (250, 0));
    f.set_level_and_skills(ally, 6, [1, 1, 1, 1]);
    grant_scepter(&mut f.world, ally);
    for id in [Ab::RESONANT_PULSE, Ab::ASTRAL_STEP] {
        assert_eq!(f.world.remaining_charges(ally, id), Some(2));
        assert!(f.world.consume_ability_charge(ally, id).is_some());
    }
    let nova = slot_of(&f.world, f.hero, Ab::SUPERNOVA);
    assert!(
        f.world
            .begin_ability(f.hero, nova, Target::Unit(wire_id(ally)))
    );
    f.step(181);

    assert_eq!(f.world.remaining_charges(ally, Ab::RESONANT_PULSE), Some(2));
    assert_eq!(f.world.remaining_charges(ally, Ab::ASTRAL_STEP), Some(1));
}
