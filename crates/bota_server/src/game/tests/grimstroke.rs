//! End-to-end tests for Grimstroke (`npc_dota_hero_grimstroke`).

use bota_core::ModifierKind as Mk;
use bota_core::heroes::grimstroke::data::{GRIMSTROKE_DARK_ARTISTRY, GRIMSTROKE_DARK_PORTRAIT};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, ItemId, Order, RejectReason,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};

fn set_grim_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::STROKE_OF_FATE => q,
                    Ab::PHANTOMS_EMBRACE => w,
                    Ab::INK_SWELL => e,
                    Ab::SOULBIND => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn reset_cds(world: &mut World, hero: Entity) {
    if let Some(book) = world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.cooldown = 0;
        }
    }
}

#[test]
fn grimstroke_742a_uses_exact_damage_movement_bonus_and_cast_ranges() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 400);
    assert_eq!(
        std::array::from_fn(|rank| GRIMSTROKE_DARK_ARTISTRY.value("damage").at(rank).int()),
        [110, 160, 210, 260],
    );
    assert_eq!(
        GRIMSTROKE_DARK_PORTRAIT
            .value("images_movespeed_bonus")
            .at(0)
            .int(),
        25
    );
    for level in 1..=3 {
        set_grim_skills(&mut f, 18, 0, 0, 0, level);
        assert_eq!(
            f.world
                .ability_cast_range(f.hero, Ab::SOULBIND, level, false),
            800
        );
    }
    let phantom = bota_core::heroes::grimstroke::PHANTOM_UNIT;
    assert_eq!((phantom.day_vision, phantom.night_vision), (200, 200));
}

#[test]
fn grimstroke_spawn_stats_and_ink_trail_innate() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 400);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(18));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(25));
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(f.world.carried_level(f.hero, Ab::INK_TRAIL), 1);

    // Attacking enemy hero applies Ink Trail reveal debuff.
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(f.hero, f.foe));
    f.step(2);
    assert!(f.has_effect(f.foe, Ef::INK_TRAIL_DEBUFF));

    // Break suppresses Ink Trail application.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::INK_TRAIL_DEBUFF
        });
    f.world.apply_ability_mod(
        f.hero,
        Mk::Broken,
        Some(f.foe),
        Ab::STROKE_OF_FATE,
        Some(90),
    );
    f.world.refresh_stats_of(f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(f.hero, f.foe));
    f.step(2);
    assert!(!f.has_effect(f.foe, Ef::INK_TRAIL_DEBUFF));
}

#[test]
fn stroke_of_fate_escalates_per_target_slows_and_hits_bkb_with_dormant_slow() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 1200);
    set_grim_skills(&mut f, 7, 4, 0, 0, 0);
    let foe1 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (700, 0));
    let foe2 = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (950, 0));
    let hp1_before = f.hp(foe1);
    let hp2_before = f.hp(foe2);

    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(0),
        },
    );
    f.cast(0, 0, Target::Pos(f.pos(foe2)));
    f.step(40);

    let dmg1 = hp1_before - f.hp(foe1);
    let dmg2 = hp2_before - f.hp(foe2);
    assert!(dmg1 > Fixed::ZERO);
    assert!(
        dmg2 > dmg1,
        "second hero hit should take escalated damage: {dmg1:?} vs {dmg2:?}"
    );
    assert!(f.has_effect(foe1, Ef::STROKE_OF_FATE_SLOW));
    assert!(f.has_effect(foe2, Ef::STROKE_OF_FATE_SLOW));

    // BKB enemy takes Magical damage (with +60% MR) while slow stays dormant.
    let bkb_foe = f.spawn_seated(4, Team::Dire, HeroId::LION, (750, 0));
    f.world.apply_ability_mod(
        bkb_foe,
        Mk::SpellImmunity,
        Some(bkb_foe),
        Ab::STROKE_OF_FATE,
        Some(300),
    );
    f.world.refresh_stats_of(bkb_foe);
    let ms_bkb_before = f.world.stats.get(bkb_foe).unwrap().move_speed;
    let hp_bkb_before = f.hp(bkb_foe);
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 0, Target::Pos(f.pos(bkb_foe)));
    f.step(40);
    assert!(
        f.hp(bkb_foe) < hp_bkb_before,
        "7.42 BKB takes magical damage"
    );
    assert_eq!(
        f.world.stats.get(bkb_foe).unwrap().move_speed,
        ms_bkb_before,
        "slow suppressed under BKB"
    );
}

#[test]
fn phantoms_embrace_silences_deals_dot_rends_and_refreshes_cd_if_unbroken() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    set_grim_skills(&mut f, 7, 0, 4, 0, 0);
    let hp_before = f.hp(f.foe);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::PHANTOMS_EMBRACE_DEBUFF));
    assert!(f.world.silenced(f.foe));

    // Let full 5s latch expire -> rend burst + cooldown refresh.
    let hp_mid = f.hp(f.foe);
    f.step(180);
    assert!(f.hp(f.foe) < hp_mid);
    assert!(f.hp(f.foe) < hp_before - Fixed::from_int(300));
    assert!(!f.has_effect(f.foe, Ef::PHANTOMS_EMBRACE_DEBUFF));
    let cd = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id == Ab::PHANTOMS_EMBRACE)
        .unwrap()
        .cooldown;
    assert_eq!(
        cd, 0,
        "unbroken phantom refreshes Phantom's Embrace cooldown"
    );
}

#[test]
fn ink_swell_friendly_only_tendrils_expiry_stun_and_shard_heal_dispel() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 200);
    set_grim_skills(&mut f, 7, 0, 0, 4, 0);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    grant_shard(&mut f.world, f.hero);

    // Cannot cast Ink Swell on an enemy.
    assert_eq!(
        f.world.check_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(2),
                target: Target::Unit(wire_id(f.foe)),
            },
            false
        ),
        Err(RejectReason::WrongTargetKind),
    );

    // Cast on self with a basic-dispellable slow on Grimstroke.
    f.world.apply_ability_mod(
        f.hero,
        Mk::StatMod {
            effect: Ef::STROKE_OF_FATE_SLOW,
            dispel: bota_core::Dispel::Basic,
            stackable: false,
            delta: bota_core::StatDelta {
                move_speed_pct: -30,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
        },
        Some(f.foe),
        Ab::STROKE_OF_FATE,
        Some(120),
    );
    f.world.health.get_mut(f.hero).unwrap().hp -= Fixed::from_int(200);
    let grim_hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);

    f.cast(0, 2, Target::Unit(wire_id(f.hero)));
    f.step(10);
    assert!(f.has_effect(f.hero, Ef::INK_SWELL_BUFF));
    assert!(
        !f.has_effect(f.hero, Ef::STROKE_OF_FATE_SLOW),
        "Shard basic dispels on cast"
    );

    // Step through full 3s duration -> periodic tendrils + explosion stun & burst + Shard heal.
    f.step(90);
    assert!(f.hp(f.foe) < foe_hp_before - Fixed::from_int(200));
    assert!(f.has_effect(f.foe, Ef::STUNNED));
    assert!(f.hp(f.hero) > grim_hp_before, "Shard heals buffed ally");
}

#[test]
fn dark_portrait_scepter_spawns_debuff_immune_illusion_and_respects_cap() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 400);
    set_grim_skills(&mut f, 12, 4, 4, 4, 2);
    grant_scepter(&mut f.world, f.hero);

    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(5);

    assert_eq!(f.world.grimstroke.portraits.len(), 1);
    let ill = f.world.grimstroke.portraits[0].illusion;
    assert!(f.world.alive(ill));
    assert_eq!(f.world.team.get(ill), Some(&Team::Radiant));
    assert!(f.has_effect(ill, Ef::DARK_PORTRAIT_BUFF));
    assert!(f.world.is_debuff_immune(ill));
    assert_eq!(f.world.carried_level(ill, Ab::INK_TRAIL), 1);
    assert_eq!(f.world.illusion.get(ill).unwrap().dealt_bp, 12_500);
    assert_eq!(f.world.illusion.get(ill).unwrap().taken_bp, 27_500);

    // Casting 3 times respects MAX_PORTRAITS_PER_OWNER = 2.
    for _ in 0..2 {
        reset_cds(&mut f.world, f.hero);
        f.cast(0, 3, Target::Unit(wire_id(f.foe)));
        f.step(5);
    }
    assert!(f.world.grimstroke.portraits.len() <= 2);
}

#[test]
fn soulbind_pierces_bkb_duplicates_single_target_spell_without_loop_and_respects_linkens() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 400);
    set_grim_skills(&mut f, 18, 4, 4, 4, 3);
    learn_slot(&mut f.world, f.hero, 3); // L15R +25% Soulbind reflected spell damage
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::LION, (550, 0));

    // Give primary BKB -> Soulbind still pierces!
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::SOULBIND,
        Some(300),
    );
    f.world.refresh_stats_of(f.foe);

    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(10);

    assert!(f.has_effect(f.foe, Ef::SOULBIND));
    assert!(f.has_effect(foe2, Ef::SOULBIND));
    assert!(f.world.leashed(f.foe));
    assert!(f.world.leashed(foe2));

    // Phantom falls off the debuff-immune primary while the bind itself persists.
    f.cast(0, 1, Target::Unit(wire_id(foe2)));
    f.step(20);
    assert!(f.has_effect(foe2, Ef::PHANTOMS_EMBRACE_DEBUFF));
    assert!(!f.has_effect(f.foe, Ef::PHANTOMS_EMBRACE_DEBUFF));
    assert!(!f.world.grimstroke.duplicating_soulbind);

    // Linken's Sphere blocks Soulbind.
    let foe3 = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (350, 100));
    give_item(&mut f.world, foe3, SlotId(3), ItemId::LINKENS_SPHERE);
    f.world.refresh_stats();
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 4, Target::Unit(wire_id(foe3)));
    f.step(10);
    assert!(!f.has_effect(foe3, Ef::SOULBIND));
}

#[test]
fn soulbind_item_copy_resolves_shields_and_applies_exact_talent_damage() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    set_grim_skills(&mut f, 18, 0, 0, 0, 3);
    learn_slot(&mut f.world, f.hero, 3);
    let secondary = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (450, 0));
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::DAGON);
    give_item(&mut f.world, secondary, SlotId(2), ItemId::LINKENS_SPHERE);
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(8);
    let target = Target::Unit(wire_id(f.foe));
    assert!(f.world.begin_item(f.hero, 0, target));
    assert_eq!(
        f.world
            .hits
            .iter()
            .filter(|hit| hit.target == secondary)
            .count(),
        0
    );
    assert!(
        f.world.inventory.get(secondary).unwrap().slots[0]
            .unwrap()
            .cooldown
            > 0
    );
    f.step(1);

    let inventory = f.world.inventory.get_mut(f.hero).unwrap();
    inventory.slots[0].as_mut().unwrap().cooldown = 0;
    f.world.apply_ability_mod(
        secondary,
        Mk::EchoShell,
        Some(secondary),
        Ab::SOULBIND,
        Some(90),
    );
    assert!(f.world.begin_item(f.hero, 0, target));
    let original = f
        .world
        .hits
        .iter()
        .find(|hit| hit.target == f.foe)
        .expect("original hit");
    let copy = f
        .world
        .hits
        .iter()
        .find(|hit| hit.target == secondary)
        .expect("copied hit");
    assert_eq!(copy.amount, original.amount);
    assert_eq!(copy.damage_amp_bp, original.damage_amp_bp + 2500);
    assert!(
        f.world
            .hits
            .iter()
            .any(|hit| hit.target == f.hero && hit.source == Some(secondary))
    );
    let events = f.world.advance_trusted(&[]);
    let damage = |unit| {
        events.iter().find_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Item(ItemId::DAGON)),
                ..
            } if target == wire_id(unit) => Some(amount),
            _ => None,
        })
    };
    for (on, raw) in [(f.foe, 400), (secondary, 500)] {
        let resist = f.world.stats.get(on).unwrap().magic_resist_bp;
        let expected =
            bota_core::mitigate(raw, bota_proto::DamageKind::Magical, Fixed::ZERO, resist);
        assert_eq!(damage(on), Some(expected));
    }
}

#[test]
fn soulbind_waits_for_two_targets_clamps_both_and_rebinds_after_death() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    set_grim_skills(&mut f, 18, 0, 0, 0, 3);
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(8);
    assert!(!f.world.leashed(f.foe));

    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let offset = (f.pos(f.foe).x - f.mid.x).to_int() + 550;
    let second = f.spawn_seated(2, Team::Dire, HeroId::LION, (offset, 0));
    f.world.set_order(second, crate::game::UnitOrder::Stand);
    f.step(1);
    assert!(f.world.leashed(f.foe) && f.world.leashed(second));
    let before = f.pos(f.foe);
    let other = before + Vec2::from_ints(660, 0);
    f.world.transform.get_mut(second).unwrap().pos = other;
    f.step(1);
    assert!(f.pos(f.foe).x > before.x);
    assert!(f.pos(second).x < other.x);

    f.world.kill_by_hp_removal(f.hero, second);
    f.step(1);
    assert!(!f.world.leashed(f.foe));
    let third = f.spawn_seated(3, Team::Dire, HeroId::LION, (550, 0));
    f.world.set_order(third, crate::game::UnitOrder::Stand);
    f.step(1);
    assert!(f.world.leashed(f.foe) && f.world.leashed(third));
}

#[test]
fn phantom_returns_before_refreshing_on_death_but_drops_immunity_latch() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 500);
    set_grim_skills(&mut f, 7, 0, 4, 0, 0);
    let cooldown = |world: &World, hero| world.abilities.get(hero).unwrap().slots[1].cooldown;
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::PHANTOMS_EMBRACE_DEBUFF));
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::SOULBIND,
        Some(300),
    );
    f.world.refresh_stats_of(f.foe);
    f.step(1);
    assert!(!f.has_effect(f.foe, Ef::PHANTOMS_EMBRACE_DEBUFF));
    assert!(cooldown(&f.world, f.hero) > 0);

    let target = f.spawn_seated(2, Team::Dire, HeroId::LION, (500, 0));
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 1, Target::Unit(wire_id(target)));
    f.step(25);
    f.world.kill_by_hp_removal(f.hero, target);
    f.step(1);
    assert!(cooldown(&f.world, f.hero) > 0);
    f.step(20);
    assert_eq!(cooldown(&f.world, f.hero), 0);
}

#[test]
fn dark_portrait_reflects_using_the_original_scepter() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    grant_scepter(&mut f.world, f.hero);
    f.world
        .apply_ability_mod(f.foe, Mk::EchoShell, Some(f.foe), Ab::SOULBIND, Some(90));
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(8);
    assert_eq!(f.world.grimstroke.portraits.len(), 2);
    assert!(
        f.world
            .grimstroke
            .portraits
            .iter()
            .any(|record| record.owner == f.hero)
    );
    assert!(
        f.world
            .grimstroke
            .portraits
            .iter()
            .any(|record| record.owner == f.foe)
    );
}

#[test]
fn stroke_default_bends_and_leaves_two_seconds_of_path_vision() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 1500);
    set_grim_skills(&mut f, 7, 4, 0, 0, 0);
    let off_axis = f.spawn_seated(2, Team::Dire, HeroId::LION, (650, 240));
    f.world.set_order(off_axis, crate::game::UnitOrder::Stand);
    let aim = Target::Pos(f.mid + Vec2::from_ints(1300, 0));
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(0),
        },
    );
    f.cast(0, 0, aim);
    f.step(45);
    assert!(!f.has_effect(off_axis, Ef::STROKE_OF_FATE_SLOW));
    reset_cds(&mut f.world, f.hero);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(0),
        },
    );
    f.cast(0, 0, aim);
    f.step(45);
    assert!(f.has_effect(off_axis, Ef::STROKE_OF_FATE_SLOW));
    assert!(
        f.world
            .fow_viewers
            .iter()
            .any(|viewer| viewer.side == Team::Radiant
                && viewer.at.y > f.mid.y
                && viewer.until > f.world.tick + 45)
    );
}

#[test]
fn ink_trail_tracks_a_hidden_hero_only_for_the_source_team() {
    use bota_core::{Dispel, ModFlags, StatDelta};
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    f.world.all_vision = false;
    f.world.apply_ink_trail(f.hero, f.foe);
    f.world.apply_ability_mod(
        f.foe,
        Mk::StatMod {
            effect: Ef::STROKE_OF_FATE_SLOW,
            dispel: Dispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::INVISIBLE,
        },
        Some(f.foe),
        Ab::STROKE_OF_FATE,
        Some(300),
    );
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(2300, 0);
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(f.world.stats.get(f.foe).unwrap().hides);
    assert!(f.world.can_see(Team::Radiant, f.foe));
    assert!(!f.world.can_see(Team::Neutral, f.foe));
}

fn cast_test_soulbind(f: &mut HeroTestFixture) {
    set_grim_skills(f, 18, 0, 0, 0, 3);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Unit(wire_id(f.foe)))
    );
}

#[test]
fn soulbind_grips_both_victims_for_one_channel() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    let partner = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (460, 0));
    let bane = f.spawn_seated(3, Team::Radiant, HeroId::BANE, (100, 0));
    f.set_level_and_skills(bane, 6, [0, 0, 0, 0, 1, 0]);
    cast_test_soulbind(&mut f);
    let health = [f.hp(f.foe), f.hp(partner)];
    f.cast(3, 4, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert!(f.world.is_channelling(bane));
    for (unit, hp) in [f.foe, partner].into_iter().zip(health) {
        assert!(f.has_effect(unit, Ef::BANE_FIENDS_GRIP));
        assert!(f.hp(unit) < hp);
    }
}

#[test]
fn soulbind_lassoes_and_drags_both_victims() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    let partner = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (460, 0));
    let batrider = f.spawn_seated(3, Team::Radiant, HeroId::BATRIDER, (100, 0));
    f.set_level_and_skills(batrider, 6, [0, 0, 0, 0, 1]);
    cast_test_soulbind(&mut f);
    let positions = [f.pos(f.foe), f.pos(partner)];
    assert!(
        f.world
            .begin_ability(batrider, AbilitySlot(4), Target::Unit(wire_id(f.foe)))
    );
    f.world.transform.get_mut(batrider).unwrap().pos -= Vec2::from_ints(180, 0);
    f.step(2);
    for (unit, at) in [f.foe, partner].into_iter().zip(positions) {
        assert!(f.has_effect(unit, Ef::FLAMING_LASSO));
        assert_ne!(f.pos(unit), at);
    }
}

#[test]
fn soulbind_ignores_nearby_illusions() {
    let mut f = HeroTestFixture::new(HeroId::GRIMSTROKE, 300);
    let partner = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (600, 0));
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::MANTA);
    f.use_item(1, 0, Target::None);
    f.step(25);
    let illusion = f
        .world
        .entities
        .iter()
        .find(|&e| f.world.wears_illusion(e))
        .unwrap();
    let close = f.pos(f.foe) + Vec2::from_ints(50, 0);
    f.world.transform.get_mut(illusion).unwrap().pos = close;
    assert!(f.world.is_hero(illusion) && f.world.foes(f.hero, illusion));
    assert!(f.world.entities.contains(illusion));
    cast_test_soulbind(&mut f);
    assert!(f.has_effect(partner, Ef::SOULBIND));
    assert!(!f.has_effect(illusion, Ef::SOULBIND));
}
