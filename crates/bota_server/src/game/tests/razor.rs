//! Razor (`npc_dota_hero_razor`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Talent};
use bota_proto::{EffectId, Fixed, HeroId, Order, Target, Team, UnitKind, Vec2};

use crate::game::{Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{
    HeroTestFixture, grant_scepter, grant_shard, grant_talent, push_attack_hit, spawn_creep,
    stats_of,
};

const PLASMA: u8 = 0;
const LINK: u8 = 1;
const STORM: u8 = 3;

fn razor_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::RAZOR, enemy_offset)
}

fn has_effect(fx: &HeroTestFixture, entity: Entity, effect: EffectId) -> bool {
    fx.has_effect(entity, effect)
}

#[test]
fn razor_base_stats_innate_unstable_current_break_and_generic_talents() {
    let mut fx = razor_fixture(1200);
    let s1 = stats_of(&fx.world, fx.hero);
    // Base 280 MS * (1 + 1% at L1) = 282.8
    assert_eq!(s1.move_speed, Fixed::from_ratio(280 * 101, 100));

    // Level 20: +20% MS from Unstable Current -> 280 * 1.20 = 336.
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 4, 3]);
    fx.step(1);
    let s20 = stats_of(&fx.world, fx.hero);
    assert_eq!(s20.move_speed, Fixed::from_int(336));

    // Break suspends Unstable Current -> back to 280 MS.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.step(1);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(280)
    );
    fx.step(30);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(336)
    );

    // Generic stat talents: L10 +4 Armor and L15 +12 Strength.
    let armor_before = stats_of(&fx.world, fx.hero).armor;
    let str_before = stats_of(&fx.world, fx.hero).attributes.strength;
    grant_talent(&mut fx.world, fx.hero, Talent::Armor4);
    grant_talent(&mut fx.world, fx.hero, Talent::Strength12);
    fx.step(1);
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(after.armor, armor_before + Fixed::from_int(4));
    assert_eq!(after.attributes.strength, str_before + Fixed::from_int(12));
}

#[test]
fn razor_plasma_field_double_hit_distance_scaling_dispel_immunity_and_talents() {
    let mut fx = razor_fixture(650);
    fx.set_level_and_skills(fx.hero, 12, [4, 0, 0, 0]);
    let near = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (120, 0));
    let far = fx.foe;
    // Keep Razor and both targets stationary at 120u and 650u without auto-attacks during the scaling test.
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    super::support::put_on(&mut fx.world, near, ModifierKind::Rooted, 100);
    super::support::put_on(&mut fx.world, far, ModifierKind::Rooted, 100);
    let near_hp0 = fx.hp(near);
    let far_hp0 = fx.hp(far);

    // Cast Plasma Field (immediate): sweeps out 38 ticks, back 38 ticks (76 ticks total).
    fx.cast(0, PLASMA, Target::None);
    fx.step(38);
    let near_mid = fx.hp(near);
    let far_mid = fx.hp(far);
    let near_dmg1 = near_hp0 - near_mid;
    let far_dmg1 = far_hp0 - far_mid;
    assert!(near_dmg1 > Fixed::ZERO, "near enemy hit on outward pass");
    assert!(
        far_dmg1 > near_dmg1,
        "far enemy ({far_dmg1:?}) takes more damage than near ({near_dmg1:?})"
    );
    // Slow is Basic dispellable.
    assert!(has_effect(&fx, far, EffectId::PLASMA_FIELD_SLOW));
    fx.world.dispel(far, Dispel::Debuffs, DispelPower::Basic);
    assert!(!has_effect(&fx, far, EffectId::PLASMA_FIELD_SLOW));

    // Inward pass hits both enemies a second time.
    fx.step(40);
    assert!(
        fx.hp(near) < near_mid,
        "near enemy hit again on inward pass"
    );
    assert!(fx.hp(far) < far_mid, "far enemy hit again on inward pass");

    // Under 7.33+ Debuff Immunity: Magical damage passes through with +60% MR (reduced),
    // while the slow debuff is suppressed.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Disarmed, far, 400);
    fx.step(310); // wait for CD
    super::support::put_from(&mut fx.world, far, ModifierKind::SpellImmunity, far, 100);
    fx.world.refresh_stats();
    let immune_hp = fx.hp(far);
    let immune_ms = stats_of(&fx.world, far).move_speed;
    fx.cast(0, PLASMA, Target::None);
    fx.step(80);
    let immune_lost = (immune_hp - fx.hp(far)).to_int();
    let non_immune_lost = far_dmg1.to_int();
    assert!(
        immune_lost < non_immune_lost,
        "Debuff Immunity reduces Plasma Field magical damage via +60% MR: immune={immune_lost}, normal={non_immune_lost}"
    );
    assert_eq!(
        stats_of(&fx.world, far).move_speed,
        immune_ms,
        "Plasma Field slow is suppressed while Debuff Immune"
    );

    // L10 slow duration (+0.75s -> 2.25s = 68 ticks) + L25 second ring after 0.8s (-30% dmg).
    let mut fx2 = razor_fixture(650);
    fx2.set_level_and_skills(fx2.hero, 25, [4, 0, 0, 0]);
    grant_talent(&mut fx2.world, fx2.hero, Talent::PlasmaFieldSlowDuration);
    grant_talent(&mut fx2.world, fx2.hero, Talent::PlasmaFieldSecondRing);
    super::support::put_from(&mut fx2.world, fx2.foe, ModifierKind::Rooted, fx2.hero, 120);
    super::support::put_from(&mut fx2.world, fx2.hero, ModifierKind::Rooted, fx2.foe, 120);
    super::support::put_from(
        &mut fx2.world,
        fx2.hero,
        ModifierKind::Disarmed,
        fx2.foe,
        120,
    );
    let hp_before = fx2.hp(fx2.foe);
    fx2.cast(0, PLASMA, Target::None);
    fx2.step(105); // both rings complete (76 + 24 = 100 ticks)
    let total_two_rings = hp_before - fx2.hp(fx2.foe);
    assert!(
        total_two_rings > far_dmg1 * Fixed::from_int(3),
        "L25 2nd ring deals additional 70% damage (got {total_two_rings:?} vs 1-pass {far_dmg1:?})"
    );
    // Slow still active past base 45 ticks thanks to L10 +0.75s talent.
    assert!(has_effect(&fx2, fx2.foe, EffectId::PLASMA_FIELD_SLOW));
}

#[test]
fn razor_plasma_field_ring_width_76_tick_round_trip_and_storm_hull_reach() {
    // [C3] Plasma Field reaches out to 700 + 200 ring width + 24 hero hull = 924u over 38t out + 38t back.
    let mut fx = razor_fixture(910);
    fx.set_level_and_skills(fx.hero, 12, [4, 0, 0, 0]);
    let close = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (0, 60));
    let out_of_range = fx.spawn_seated(3, Team::Dire, HeroId::PUDGE, (960, 0));
    for unit in [fx.hero, fx.foe, close, out_of_range] {
        super::support::put_from(&mut fx.world, unit, ModifierKind::Rooted, fx.hero, 120);
        super::support::put_from(&mut fx.world, unit, ModifierKind::Disarmed, fx.hero, 120);
    }

    let edge_hp0 = fx.hp(fx.foe);
    let oor_hp0 = fx.hp(out_of_range);
    fx.cast(0, PLASMA, Target::None); // cast runs in Actions -> elapsed_ticks = 0

    // At dt = 37 (cur = 681, outer = 881 + 24 = 905 < 910), outer-edge hero is not yet hit.
    fx.step(37);
    assert!(
        fx.hp(fx.foe) >= edge_hp0,
        "hero at 910u must not be hit before peak outward tick 38"
    );

    // At dt = 38 (cur = 700, outer = 900 + 24 = 924 >= 910), outer-edge hero is struck!
    fx.step(1);
    let edge_hp1 = fx.hp(fx.foe);
    assert!(
        edge_hp1 < edge_hp0 - Fixed::from_int(100),
        "hero at 910u must take full outward Plasma Field damage at dt = 38"
    );
    assert!(
        fx.hp(out_of_range) >= oor_hp0,
        "hero at 960u (beyond 924u) must not be hit"
    );

    // At dt = 39 (inward pass starts), outer-edge hero takes 2nd hit.
    fx.step(1);
    assert!(
        fx.hp(fx.foe) < edge_hp1 - Fixed::from_int(100),
        "hero at 910u must take inward Plasma Field hit"
    );

    // Close hero at 60u is NOT hit on inward pass by old cutoff dt = 66, and IS hit by dt = 76!
    fx.step(27); // dt = 66
    let close_at_66 = fx.hp(close);
    assert!(
        !fx.world.owned_effects.records.plasma_rings.is_empty(),
        "Plasma Field ring must still be active past tick 66"
    );
    fx.step(10); // dt = 76
    assert!(
        fx.hp(close) < close_at_66,
        "close hero must be struck by inward pass between ticks 67..=76"
    );
    assert!(
        fx.world.owned_effects.records.plasma_rings.is_empty(),
        "Plasma Field ring must finish after 76 ticks"
    );

    assert_eye_of_the_storm_uses_hull_radius();
}

fn assert_eye_of_the_storm_uses_hull_radius() {
    // [C2] Eye of the Storm includes victim hull radius (+24u for heroes -> 524u reach).
    let mut fx2 = razor_fixture(515);
    fx2.set_level_and_skills(fx2.hero, 18, [0, 0, 0, 3]);
    let too_far = fx2.spawn_seated(2, Team::Dire, HeroId::PUDGE, (535, 0));
    super::support::put_from(
        &mut fx2.world,
        fx2.hero,
        ModifierKind::Disarmed,
        fx2.foe,
        60,
    );
    let hp_edge = fx2.hp(fx2.foe);
    let hp_far = fx2.hp(too_far);
    fx2.cast(0, STORM, Target::None);
    fx2.step(16);
    assert!(
        fx2.hp(fx2.foe) < hp_edge,
        "Eye of the Storm must hit hero at 515u (within 500 + 24 hull)"
    );
    assert!(
        fx2.hp(too_far) >= hp_far,
        "Eye of the Storm must not hit hero at 535u (beyond 500 + 24 hull)"
    );
}

#[test]
fn razor_static_link_drain_linger_break_immunity_talents_and_move_attack() {
    let mut fx = razor_fixture(350);
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::StaticLinkDrainRate);
    grant_talent(&mut fx.world, fx.hero, Talent::StaticLinkAttackSpeed);

    // Enemy is Debuff Immune: Static Link still pierces!
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        200,
    );
    let razor_dmg0 = stats_of(&fx.world, fx.hero).damage;
    let razor_as0 = stats_of(&fx.world, fx.hero).attack_speed;
    let enemy_dmg0 = stats_of(&fx.world, fx.foe).damage;

    fx.cast(0, LINK, Target::Unit(wire_id(fx.foe)));
    // Wait cast point (9 ticks) + 2 seconds (60 ticks) -> 2 drains of (24 + 6) = 60 dmg & 60 AS.
    fx.step(75);
    assert!(has_effect(&fx, fx.hero, EffectId::STATIC_LINK_BUFF));
    assert!(has_effect(&fx, fx.foe, EffectId::STATIC_LINK_DEBUFF));
    assert_eq!(stats_of(&fx.world, fx.hero).damage, razor_dmg0 + 60);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        razor_as0 + Fixed::from_int(60)
    );
    assert_eq!(stats_of(&fx.world, fx.foe).damage, enemy_dmg0 - 60);

    // Undispellable by Strong Dispel.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(has_effect(&fx, fx.foe, EffectId::STATIC_LINK_DEBUFF));

    // Move while attacking linked target: issue Move order and verify Razor moves AND deals attack damage!
    let start_pos = fx.world.pos(fx.hero).expect("razor pos");
    let enemy_hp_before = fx.hp(fx.foe);
    fx.order(
        0,
        Order::Move {
            target: Target::Pos(fx.mid + Vec2::from_ints(0, 400)),
        },
    );
    fx.step(30);
    let moved_pos = fx.world.pos(fx.hero).expect("razor moved pos");
    assert!(
        moved_pos.y > start_pos.y + Fixed::from_int(150),
        "Razor moved while linked"
    );
    assert!(
        fx.hp(fx.foe) < enemy_hp_before,
        "Razor attacked linked enemy while moving"
    );

    // Break link by exceeding 800 break range -> buff/debuff lingers for 18s (540 ticks).
    let stolen_before_break = stats_of(&fx.world, fx.hero).damage - razor_dmg0;
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = fx.mid + Vec2::from_ints(1200, 0);
    }
    fx.step(2);
    assert_eq!(fx.world.static_link_target(fx.hero), None);
    assert_eq!(
        stats_of(&fx.world, fx.hero).damage,
        razor_dmg0 + stolen_before_break,
        "stolen damage lingers after break"
    );
    // Still lingering at 17s, gone after 18s.
    fx.step(510);
    assert!(has_effect(&fx, fx.hero, EffectId::STATIC_LINK_BUFF));
    fx.step(35);
    assert!(!has_effect(&fx, fx.hero, EffectId::STATIC_LINK_BUFF));
    assert_eq!(stats_of(&fx.world, fx.hero).damage, razor_dmg0);
}

#[test]
fn razor_storm_surge_spell_target_attack_proc_break_l20_and_shard_in_storm() {
    let mut fx = razor_fixture(1200);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 3]);
    let sven = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (350, 0));
    fx.set_level_and_skills(sven, 1, [1, 0, 0, 0]);
    // Spawn 4 extra creeps within 450 (inside both Storm Surge 700 and Eye of the Storm 500).
    let creeps: Vec<Entity> = (0..4)
        .map(|i| {
            spawn_creep(
                &mut fx.world,
                Team::Dire,
                fx.mid + Vec2::from_ints(200 + i * 40, 80),
            )
        })
        .collect();

    // Enemy Sven casts unit-targeted Storm Bolt (slot 0) on Razor -> 100% Storm Surge proc!
    let sven_hp0 = fx.hp(sven);
    fx.cast(2, 0, Target::Unit(wire_id(fx.hero)));
    fx.step(15);
    assert!(
        fx.hp(sven) < sven_hp0,
        "Storm Surge struck spell caster (100% chance)"
    );
    assert!(has_effect(&fx, sven, EffectId::STORM_SURGE_SLOW));
    // Base target cap is 3 total (Sven + 2 closest creeps).
    let slowed_creeps = creeps
        .iter()
        .filter(|&&c| has_effect(&fx, c, EffectId::STORM_SURGE_SLOW))
        .count();
    assert_eq!(
        slowed_creeps, 2,
        "base Storm Surge hits at most 3 targets total"
    );

    // Break disables Storm Surge.
    fx.step(80); // internal CD ready
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, sven, 60);
    let hp_broken = fx.hp(sven);
    for _ in 0..10 {
        push_attack_hit(&mut fx.world, sven, fx.hero, 5);
    }
    assert!(fx.hp(sven) >= hp_broken, "Break disables Storm Surge");
    fx.step(60);

    // L20 talent (+35% damage & slow) + Shard while Eye of the Storm is active:
    // internal CD drops to 0.5s (15 ticks) and hits ALL enemies inside Eye of the Storm!
    grant_talent(&mut fx.world, fx.hero, Talent::StormSurgeDamageAndSlow);
    grant_shard(&mut fx.world, fx.hero);
    fx.cast(0, STORM, Target::None);
    let mut procced = false;
    for _ in 0..25 {
        push_attack_hit(&mut fx.world, sven, fx.hero, 5);
        if creeps
            .iter()
            .all(|&c| !fx.world.alive(c) || has_effect(&fx, c, EffectId::STORM_SURGE_SLOW))
        {
            procced = true;
            break;
        }
    }
    assert!(
        procced,
        "Shard Storm Surge during Eye of the Storm must strike ALL enemies inside storm radius"
    );
}

#[test]
fn razor_eye_of_the_storm_priority_armor_l20_scepter_buildings_and_stacking() {
    let mut fx = razor_fixture(300);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 0, 3]);
    let low_creep = spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(200, 0));
    if let Some(h) = fx.world.health.get_mut(low_creep) {
        h.hp = Fixed::from_int(300);
    }

    // Disarm Razor so auto-attacks do not confound Eye of the Storm strike timing.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Disarmed, fx.foe, 60);
    // Without Static Link: Eye of the Storm deals 0 damage at dt = 0 and first strikes at dt = 15 (0.5s).
    let armor0 = stats_of(&fx.world, low_creep).armor;
    fx.cast(0, STORM, Target::None);
    assert_eq!(
        stats_of(&fx.world, low_creep).armor,
        armor0,
        "no strike at dt = 0"
    );
    assert!(
        fx.hp(low_creep) >= Fixed::from_int(300),
        "0 damage at dt = 0"
    );
    fx.step(14);
    assert_eq!(
        stats_of(&fx.world, low_creep).armor,
        armor0,
        "still no strike before dt = step (15t)"
    );
    fx.step(1);
    assert_eq!(
        stats_of(&fx.world, low_creep).armor,
        armor0 - Fixed::from_int(1),
        "first strike fires at dt = step (15t) and reduces armor by 1"
    );
    assert!(fx.hp(low_creep) < Fixed::from_int(300));

    // Cast Static Link on enemy hero -> Eye of the Storm now prioritizes linked hero over low creep!
    let hero_armor0 = stats_of(&fx.world, fx.foe).armor;
    fx.cast(0, LINK, Target::Unit(wire_id(fx.foe)));
    fx.step(30); // link cast point (9) + next storm interval (15)
    assert!(
        stats_of(&fx.world, fx.foe).armor < hero_armor0,
        "Eye of the Storm prioritizes Static Linked hero"
    );

    // L20 talent (-0.1s -> 0.4s = 12 ticks) + Scepter (2 targets per interval + strikes buildings!).
    let mut fx2 = razor_fixture(300);
    fx2.set_level_and_skills(fx2.hero, 20, [0, 0, 0, 3]);
    grant_talent(&mut fx2.world, fx2.hero, Talent::EyeOfTheStormInterval);
    grant_scepter(&mut fx2.world, fx2.hero);
    super::support::put_from(
        &mut fx2.world,
        fx2.hero,
        ModifierKind::Disarmed,
        fx2.foe,
        60,
    );
    let tower = fx2.world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        fx2.mid + Vec2::from_ints(250, 0),
    );
    fx2.world.refresh_stats();
    assert_eq!(fx2.world.kind.get(tower), Some(&UnitKind::Tower));
    let tower_hp0 = fx2.hp(tower);
    let hero_hp0 = fx2.hp(fx2.foe);
    fx2.cast(0, STORM, Target::None);
    assert_eq!(fx2.hp(tower), tower_hp0, "0 tower damage at dt = 0");
    assert!(fx2.hp(fx2.foe) >= hero_hp0, "0 hero damage at dt = 0");
    fx2.step(12); // first strike at dt = 12 (0.4s with L20 talent)
    assert!(
        fx2.hp(tower) < tower_hp0,
        "Scepter Eye of the Storm damages buildings"
    );
    assert!(
        fx2.hp(fx2.foe) < hero_hp0,
        "Scepter strikes 2 distinct targets per interval"
    );

    // Stacking two Eye of the Storm casts.
    if let Some(book) = fx2.world.abilities.get_mut(fx2.hero) {
        book.slots[usize::from(STORM)].cooldown = 0;
    }
    fx2.cast(0, STORM, Target::None);
    let active_storms = fx2.world.modifiers.get(fx2.hero).map_or(0, |m| {
        m.active()
            .filter(|h| matches!(h.kind, ModifierKind::EyeOfTheStorm { .. }))
            .count()
    });
    assert_eq!(active_storms, 2, "multiple Eye of the Storm casts stack");
}
