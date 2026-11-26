//! End-to-end tests for Spectre (`npc_dota_hero_spectre`).

use bota_core::{ModifierKind as Mk, rules};
use bota_proto::{
    AbilityId as Ab, Cheat, DamageKind as Dk, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    Order, RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, Hit, World, wire_id};

fn set_spectre_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::SPECTRAL_DAGGER => q,
                    Ab::SHADOW_STEP => w,
                    Ab::DISPERSION => e,
                    Ab::HAUNT => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
    f.world.sync_shard_abilities();
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn slot_of(world: &World, unit: Entity, id: Ab) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

#[test]
fn spectre_spawn_stats_and_desolate_innate() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 120);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(29));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(s1.move_speed, Fixed::from_int(295));
    assert_eq!(f.world.carried_level(f.hero, Ab::DESOLATE), 1);

    assert_eq!(desolate_attack(&mut f), Some(25));
    learn_slot(&mut f.world, f.hero, 0);
    assert_eq!(desolate_attack(&mut f), Some(35));

    let ally_pos = f.pos(f.foe) + Vec2::from_ints(150, 0);
    f.world
        .spawn_hero(Team::Dire, ally_pos, SlotId(2), HeroId::SVEN);
    f.world.refresh_stats();
    assert_eq!(desolate_attack(&mut f), None);
}

fn desolate_attack(f: &mut HeroTestFixture) -> Option<i32> {
    let target = wire_id(f.foe);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(target),
        },
    );
    let mut bonus = None;
    for _ in 0..70 {
        for event in f.world.advance_trusted(&[]) {
            match event.kind() {
                EventKind::Damaged {
                    target: on,
                    amount,
                    inflictor: Some(bota_proto::Inflictor::Ability(Ab::DESOLATE)),
                    ..
                } if on == target => bonus = Some(amount),
                EventKind::Damaged {
                    source: Some(source),
                    target: on,
                    kind: Dk::Physical,
                    ..
                } if source == wire_id(f.hero) && on == target => return bonus,
                _ => {}
            }
        }
    }
    panic!("the ordered attack never connected");
}

#[test]
fn spectral_dagger_path_haste_free_pathing_slow_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 400);
    set_spectre_skills(&mut f, 20, 4, 0, 0, 0);
    let q_slot = slot_of(&f.world, f.hero, Ab::SPECTRAL_DAGGER);
    let hp_before = f.hp(f.foe);
    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;
    let foe_ms_before = f.world.stats.get(f.foe).unwrap().move_speed;

    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);

    assert!(f.hp(f.foe) < hp_before);
    assert!(f.has_effect(f.foe, Ef::SPECTRAL_DAGGER_TRACK));
    assert!(f.has_effect(f.hero, Ef::SPECTRAL_DAGGER_HASTE));
    let sp_stats = f.world.stats.get(f.hero).unwrap();
    assert!(sp_stats.unobstructed_movement);
    assert!(sp_stats.phased);
    assert!(sp_stats.move_speed > ms_before);
    assert!(f.world.stats.get(f.foe).unwrap().move_speed < foe_ms_before);

    // A ground-targeted dagger travels through spell block while Spectre has BKB.
    let mut f2 = HeroTestFixture::new(HeroId::SPECTRE, 900);
    set_spectre_skills(&mut f2, 7, 4, 0, 0, 0);
    give_item(&mut f2.world, f2.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f2.step(1);
    let q = slot_of(&f2.world, f2.hero, Ab::SPECTRAL_DAGGER);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    give_item(&mut f2.world, f2.hero, SlotId(0), bkb);
    f2.use_item(0, 0, Target::None);
    f2.cast(0, q, Target::Pos(f2.pos(f2.foe)));
    f2.step(55);
    assert!(f2.has_effect(f2.foe, Ef::SPECTRAL_DAGGER_TRACK));
    assert!(f2.world.stats.get(f2.hero).unwrap().unobstructed_movement);
    assert_eq!(
        f2.world.inventory.get(f2.foe).unwrap().slots[0]
            .as_ref()
            .unwrap()
            .cooldown,
        0
    );
}

#[test]
fn shadow_step_haunt_reality_swap_and_scepter_fear() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 800);
    set_spectre_skills(&mut f, 18, 0, 4, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    let w_slot = slot_of(&f.world, f.hero, Ab::SHADOW_STEP);
    let d_slot = slot_of(&f.world, f.hero, Ab::REALITY);
    let r_slot = slot_of(&f.world, f.hero, Ab::HAUNT);
    assert_eq!(f.world.carried_level(f.hero, Ab::REALITY), 1);

    let second = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (1600, 0));
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    let shadow = f.world.spectre.illusions[0].illusion;
    assert_eq!(
        f.world
            .illusion
            .get(shadow)
            .unwrap()
            .item_potency
            .basis_points(),
        2500
    );
    f.cast(0, d_slot, Target::Pos(f.pos(shadow)));
    f.step(2);
    assert!(f.world.spectre.illusions.is_empty());
    assert!(!f.has_effect(f.foe, Ef::HAUNT_FEAR));

    f.cast(0, r_slot, Target::None);
    f.step(70);
    assert_eq!(f.world.spectre.illusions.len(), 2);
    assert!(!f.has_effect(f.foe, Ef::HAUNT_FEAR));
    assert!(!f.has_effect(second, Ef::HAUNT_FEAR));
    let first = f.world.spectre.illusions[0].illusion;
    assert_eq!(
        f.world
            .illusion
            .get(first)
            .unwrap()
            .item_potency
            .basis_points(),
        4000
    );
    assert!(f.world.stats.get(first).unwrap().unobstructed_movement);

    f.cast(0, d_slot, Target::Pos(f.pos(first)));
    f.step(2);
    assert!(f.has_effect(f.foe, Ef::HAUNT_FEAR));
    assert!(!f.has_effect(second, Ef::HAUNT_FEAR));
    let other = f.world.spectre.illusions[0].illusion;
    f.step(65);
    f.cast(0, d_slot, Target::Pos(f.pos(other)));
    f.step(2);
    assert!(!f.has_effect(second, Ef::HAUNT_FEAR));
}

#[test]
fn dispersion_pre_mitigation_reduction_aoe_reflection_shard_and_no_bounce() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 300);
    set_spectre_skills(&mut f, 25, 0, 0, 4, 0);
    f.world.despawn(f.foe);
    f.world.seats.pop();
    f.foe = f.spawn_seated(1, Team::Dire, HeroId::SPECTRE, (300, 0));
    f.set_level_and_skills(f.foe, 25, [0, 0, 4, 0, 0, 1]);
    f.step(1);

    // Pure 500 damage hit on Spectre -> L4 Dispersion (18%) reduces damage to 410 and reflects 90 Pure to nearby foe.
    let sp_hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        500,
        Dk::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    let sp_lost1 = (sp_hp_before - f.hp(f.hero)).to_int();
    let foe_lost1 = (foe_hp_before - f.hp(f.foe)).to_int();
    assert!(
        (408..=410).contains(&sp_lost1),
        "expected ~410, got {sp_lost1}"
    );
    assert!(
        (88..=90).contains(&foe_lost1),
        "expected ~90, got {foe_lost1}"
    );

    // Aghanim's Shard active boosts Dispersion by +50% (18% -> 27%): 500 Pure -> 365 taken, 135 reflected.
    grant_shard(&mut f.world, f.hero);
    let e_slot = slot_of(&f.world, f.hero, Ab::DISPERSION);
    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::DISPERSION_BOOST));
    let sp_hp_b2 = f.hp(f.hero);
    let foe_hp_b2 = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        500,
        Dk::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    let sp_lost2 = (sp_hp_b2 - f.hp(f.hero)).to_int();
    let foe_lost2 = (foe_hp_b2 - f.hp(f.foe)).to_int();
    assert!(
        (363..=365).contains(&sp_lost2),
        "expected ~365, got {sp_lost2}"
    );
    assert!(
        (133..=135).contains(&foe_lost2),
        "expected ~135, got {foe_lost2}"
    );

    // Break disables Dispersion completely.
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::DISPERSION, Some(60));
    f.world.refresh_stats_of(f.hero);
    let sp_hp_b3 = f.hp(f.hero);
    let foe_hp_b3 = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        Dk::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    let sp_lost3 = (sp_hp_b3 - f.hp(f.hero)).to_int();
    assert!(
        (198..=200).contains(&sp_lost3),
        "expected ~200, got {sp_lost3}"
    );
    assert!((foe_hp_b3 - f.hp(f.foe)).to_int() <= 0);
}

#[test]
fn spectre_linked_sub_ability_and_reset_teardown() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 400);
    set_spectre_skills(&mut f, 12, 4, 4, 0, 1);
    let d_idx = usize::from(slot_of(&f.world, f.hero, Ab::REALITY));
    assert!(!f.world.abilities.get(f.hero).unwrap().can_raise(d_idx, 12));

    let q_slot = slot_of(&f.world, f.hero, Ab::SPECTRAL_DAGGER);
    let r_slot = slot_of(&f.world, f.hero, Ab::HAUNT);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    f.cast(0, r_slot, Target::None);
    f.step(15);
    assert!(!f.world.spectre.paths.is_empty());
    assert!(!f.world.spectre.illusions.is_empty());

    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(f.world.spectre.daggers.is_empty());
    assert!(f.world.spectre.paths.is_empty());
    assert!(f.world.spectre.illusions.is_empty());
}

#[test]
fn haunt_orders_are_scripted_and_fog_uses_illusion_sight() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 3000);
    set_spectre_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.all_vision = false;
    let distant_pos = f.pos(f.foe) + Vec2::from_ints(0, 600);
    let distant = super::hero_harness::spawn_creep(&mut f.world, Team::Dire, distant_pos);
    f.world.refresh_sight();
    assert!(
        !f.world
            .view(Team::Radiant)
            .units
            .iter()
            .any(|unit| unit.id == wire_id(f.foe))
    );

    let haunt = slot_of(&f.world, f.hero, Ab::HAUNT);
    f.cast(0, haunt, Target::None);
    f.step(15);
    let illusion = f.world.spectre.illusions[0].illusion;
    let view = f.world.view(Team::Radiant);
    assert!(view.units.iter().any(|unit| unit.id == wire_id(f.foe)));
    assert!(view.units.iter().all(|unit| unit.id != wire_id(distant)));
    assert_eq!(
        f.world.validate_order(
            SlotId(0),
            Some(wire_id(illusion)),
            &Order::Move {
                target: Target::None
            }
        ),
        Err(RejectReason::NotYourUnit),
    );
    assert!(
        !f.world
            .view(Team::Dire)
            .units
            .iter()
            .any(|unit| unit.id == wire_id(f.hero))
    );
}

#[test]
fn illusion_damage_talent_changes_existing_manta_illusions() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 400);
    set_spectre_skills(&mut f, 25, 0, 0, 0, 0);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::MANTA);
    f.use_item(0, 0, Target::None);
    f.step(15);
    let illusion = f
        .world
        .entities
        .iter()
        .find(|&unit| {
            f.world
                .illusion
                .get(unit)
                .is_some_and(|illusion| illusion.of == f.hero)
        })
        .expect("Manta illusion");
    let nominal = f.world.stats.get(illusion).unwrap().physical_amp_bp;
    learn_slot(&mut f.world, f.hero, 7);
    assert_eq!(
        f.world.stats.get(illusion).unwrap().physical_amp_bp,
        nominal + 1200
    );
}

#[test]
fn dispersion_splits_amplified_damage_before_a_barrier() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 300);
    set_spectre_skills(&mut f, 7, 0, 0, 4, 0);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.put_modifier(
        f.hero,
        crate::game::Modifier::new(Mk::RuneShield { left: 600 }, Some(f.hero), None, Some(90)),
    );
    f.world
        .hits
        .push_back(Hit::spell(Some(f.foe), None, f.hero, 500, Dk::Pure, 14_000));
    let events = f.world.advance_trusted(&[]);
    assert!(
        f.world
            .modifiers
            .get(f.hero)
            .unwrap()
            .active()
            .any(|held| { matches!(held.kind, Mk::RuneShield { left: 26 }) })
    );
    assert!(events.iter().any(|event| matches!(
        event.kind(), EventKind::Damaged {
            target, amount: 126, inflictor: Some(bota_proto::Inflictor::Ability(Ab::DISPERSION)), ..
        } if target == wire_id(f.foe)
    )));
}

#[test]
fn reality_with_shard_leaves_no_spectral_dagger_trail() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 450);
    set_spectre_skills(&mut f, 18, 4, 4, 4, 3);
    grant_shard(&mut f.world, f.hero);

    f.cast(
        0,
        slot_of(&f.world, f.hero, Ab::SHADOW_STEP),
        Target::Unit(wire_id(f.foe)),
    );
    f.step(15);
    let illusion = f.world.spectre.illusions[0].illusion;
    f.cast(
        0,
        slot_of(&f.world, f.hero, Ab::REALITY),
        Target::Pos(f.pos(illusion)),
    );
    f.step(2);

    assert!(!f.world.alive(illusion));
    assert!(f.world.spectre.daggers.is_empty());
    assert!(f.world.spectre.paths.is_empty());
    assert!(!f.has_effect(f.foe, Ef::SPECTRAL_DAGGER_TRACK));
}

#[test]
fn dispersion_is_disabled_by_viper_strike_break() {
    let mut f = HeroTestFixture::new(HeroId::SPECTRE, 300);
    set_spectre_skills(&mut f, 7, 0, 0, 4, 0);
    let viper = f.spawn_seated(2, Team::Dire, HeroId::VIPER, (0, 300));
    f.set_level_and_skills(viper, 6, [0, 0, 0, 0, 1]);
    let ult = slot_of(&f.world, viper, Ab::VIPER_STRIKE);
    f.cast(2, ult, Target::Unit(wire_id(f.hero)));
    f.step(24);
    assert!(f.world.broken(f.hero));
    f.world.push_hit(Some(f.foe), f.hero, 200, Dk::Pure, None);
    let damage = f
        .world
        .step()
        .iter()
        .filter_map(|e| match e.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: None,
                ..
            } if target == wire_id(f.hero) => Some(amount),
            _ => None,
        })
        .sum::<i32>();
    assert_eq!(damage, 200);
}

#[test]
fn spectral_dagger_unit_impact_consumes_linkens_without_lotus_reflection() {
    for (unit_target, linkens, lotus) in [
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, true, true),
    ] {
        let mut f = HeroTestFixture::new(HeroId::SPECTRE, 600);
        set_spectre_skills(&mut f, 7, 4, 0, 0, 0);
        f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
        f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
        let target = if unit_target {
            Target::Unit(wire_id(f.foe))
        } else {
            Target::Pos(f.pos(f.foe))
        };
        let linkens_cooldown = |f: &HeroTestFixture| {
            f.world.inventory.get(f.foe).unwrap().slots[0]
                .as_ref()
                .unwrap()
                .cooldown
        };
        if linkens {
            give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
        }
        f.cast(0, 0, target);
        f.step(10);
        assert!(!f.world.spectre.daggers.is_empty());
        if linkens {
            assert_eq!(linkens_cooldown(&f), 0);
        }
        if lotus {
            f.world.put_modifier(
                f.foe,
                crate::game::Modifier::new(Mk::EchoShell, None, None, Some(100)),
            );
        }
        let damaged: Vec<_> = (0..65)
            .flat_map(|_| f.world.step())
            .filter_map(|event| match event.kind() {
                EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Ability(Ab::SPECTRAL_DAGGER)),
                    ..
                } => Some(target),
                _ => None,
            })
            .collect();
        let blocked = unit_target && linkens;
        if linkens {
            assert_eq!(linkens_cooldown(&f) > 0, blocked);
        }
        assert_eq!(f.has_effect(f.foe, Ef::SPECTRAL_DAGGER_TRACK), !blocked);
        assert_eq!(damaged, (!blocked).then_some(wire_id(f.foe)).as_slice());
    }
}
