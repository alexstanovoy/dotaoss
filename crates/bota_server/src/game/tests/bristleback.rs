//! Bristleback (`npc_dota_hero_bristleback`) Dota 7.42 end-to-end tests.

use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, facing_towards};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, HeroId, ItemId, Order, TalentSlot, Target,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Entity, Hit, ItemStack, Modifier, TeardownReason, World, wire_id};

fn bristleback_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::BRISTLEBACK, enemy_offset)
}

fn set_bb_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::VISCOUS_NASAL_GOO => q,
                    AbilityId::QUILL_SPRAY => w,
                    AbilityId::BRISTLEBACK => e,
                    AbilityId::WARPATH => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn viscous_nasal_goo_stacks_armor_slow_linkens_and_cast_range_talent() {
    let mut f = bristleback_arena(350);
    set_bb_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let armor_before = stats_of(&f.world, f.foe).armor.to_int();
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    let q_slot = slot_of(&f.world, f.hero, AbilityId::VISCOUS_NASAL_GOO);

    // Cast 1st Nasal Goo (L4: base 4 + 4/stack = -8 armor, base 12% + 12%/stack = -24% slow).
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        f.has_effect(f.foe, EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO),
        "Nasal Goo debuff must be applied on projectile impact"
    );
    let armor_after_1 = stats_of(&f.world, f.foe).armor.to_int();
    let ms_after_1 = stats_of(&f.world, f.foe).move_speed.to_int();
    assert_eq!(
        armor_before - armor_after_1,
        8,
        "1 stack at L4 reduces armor by 8"
    );
    assert!(ms_after_1 < ms_before, "Nasal Goo must slow enemy");

    // Cast 2nd Nasal Goo -> stacks to 2 (-12 armor).
    f.world.refresh_cooldowns(f.hero, false);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    let armor_after_2 = stats_of(&f.world, f.foe).armor.to_int();
    assert_eq!(
        armor_before - armor_after_2,
        12,
        "2 stacks at L4 reduces armor by 12"
    );

    // L15R talent (+250 cast range): 650 -> 900.
    grant_talent(&mut f.world, f.hero, 3);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::VISCOUS_NASAL_GOO, 4, false),
        900
    );

    // Linken's Sphere blocks Nasal Goo on impact.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.inventory.get_mut(f.foe).expect("inv").slots[0] = Some(ItemStack::granted(
        ItemId::LINKENS_SPHERE,
        bota_proto::SlotId(1),
        f.world.tick,
        0,
    ));
    f.world.refresh_stats();
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        !f.has_effect(f.foe, EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO),
        "Linken's Sphere must block Viscous Nasal Goo on impact"
    );
}

#[test]
fn quill_spray_stacks_physical_pierces_bkb_and_caps_at_max() {
    let mut f = bristleback_arena(250);
    set_bb_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give foe BKB — Quill Spray is Physical and pierces BKB.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::STUNNED,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::QUILL_SPRAY);
    let hp0 = f.hp(f.foe).to_int();
    f.cast(0, w_slot, Target::None);
    f.step(2);
    let dmg1 = hp0 - f.hp(f.foe).to_int();
    assert!(
        dmg1 > 0,
        "Quill Spray must pierce BKB and deal Physical damage"
    );

    // Second cast deals base + 1 stack (> dmg1).
    f.world.refresh_cooldowns(f.hero, false);
    let hp1 = f.hp(f.foe).to_int();
    f.cast(0, w_slot, Target::None);
    f.step(2);
    let dmg2 = hp1 - f.hp(f.foe).to_int();
    assert!(
        dmg2 > dmg1,
        "Second Quill Spray must deal more damage due to stacking debuff ({dmg2} vs {dmg1})"
    );

    // Bounded independent stack cap (20): 25 waves must never exceed 20 Quill Spray modifiers
    // or evict an unrelated modifier on the victim.
    f.world.fill_pools(f.foe);
    f.set_level_and_skills(f.foe, 25, []);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::WARCRY,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            None,
            None,
            Some(600),
        ),
    );
    for _ in 0..25 {
        f.world.fill_pools(f.hero);
        f.world.fill_pools(f.foe);
        f.world.refresh_cooldowns(f.hero, false);
        f.cast(0, w_slot, Target::None);
        f.step(1);
    }
    let quill_count = f.world.modifiers.get(f.foe).map_or(0, |m| {
        m.active()
            .filter(|h| h.kind.effect_id() == EffectId::BRISTLEBACK_QUILL_SPRAY)
            .count()
    });
    assert!(
        quill_count <= 20,
        "Quill Spray active stack modifiers must be capped at 20 (got {quill_count})"
    );
    assert!(
        f.has_effect(f.foe, EffectId::WARCRY),
        "Capped Quill Spray stacks must never evict unrelated modifiers"
    );
}

#[test]
fn bristleback_passive_rear_side_reduction_and_auto_quill_release() {
    let mut f = bristleback_arena(250);
    set_bb_skills(&mut f, 18, 0, 4, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let hero_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    let toward_foe = facing_towards(hero_pos, foe_pos);
    let away_from_foe = Angle {
        brads: toward_foe.brads.wrapping_add(32_768),
    };

    // Front hit: 0% reduction.
    f.world.transform.get_mut(f.hero).expect("t").facing = toward_foe;
    let hp_front_before = f.hp(f.hero).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let front_taken = hp_front_before - f.hp(f.hero).to_int();
    assert_eq!(front_taken, 200, "Front Pure hit must take full 200 damage");

    // Rear hit: L4 Bristleback reduces by 40% -> 120 damage taken.
    f.world.fill_pools(f.hero);
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    let hp_rear_before = f.hp(f.hero).to_int();
    let foe_hp_before = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let rear_taken = hp_rear_before - f.hp(f.hero).to_int();
    assert_eq!(
        rear_taken, 120,
        "Rear Pure hit at L4 must be reduced by 40% (120)"
    );

    // Second rear hit pushes accumulated rear damage past 200 threshold -> auto Quill Spray!
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(2);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Crossing rear damage threshold must automatically release free Quill Spray"
    );

    // Enemy tower rear damage is ALSO reduced by 40% (per VPK 6989).
    let tower_pos = bota_proto::Vec2 {
        x: hero_pos.x + bota_proto::Fixed::from_int(250),
        y: hero_pos.y,
    };
    let tower = f
        .world
        .spawn_unit(&bota_core::TOWERS[0], bota_proto::Team::Dire, tower_pos);
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    let hp_tower_before = f.hp(f.hero).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(tower),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    assert_eq!(
        hp_tower_before - f.hp(f.hero).to_int(),
        120,
        "Bristleback must reduce rear tower damage by 40% at L4"
    );

    // Break disables rear reduction.
    f.world.fill_pools(f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    let hp_broken_before = f.hp(f.hero).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    assert_eq!(
        hp_broken_before - f.hp(f.hero).to_int(),
        200,
        "Break must disable Bristleback passive reduction"
    );
}

#[test]
fn bristleback_scepter_barrage_and_shard_hairball() {
    let mut f = bristleback_arena(300);
    set_bb_skills(&mut f, 18, 4, 4, 4, 3);
    f.set_level_and_skills(f.foe, 20, []);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let e_slot = slot_of(&f.world, f.hero, AbilityId::BRISTLEBACK);
    let foe_pos = f.pos(f.foe);

    // Without Scepter, casting Bristleback must be refused.
    assert!(
        !f.world.begin_ability(
            f.hero,
            bota_proto::AbilitySlot(e_slot),
            Target::Pos(foe_pos)
        ),
        "Bristleback active must be rejected without Aghanim's Scepter"
    );

    // With Scepter, Bristleback faces away from target and fires 5 directional Quill Sprays.
    grant_scepter(&mut f.world, f.hero);
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);
    f.cast(0, e_slot, Target::Pos(foe_pos));
    f.step(5);
    assert!(
        f.has_effect(f.hero, EffectId::BRISTLEBACK_ACTIVE),
        "Scepter Bristleback must apply active modifier"
    );
    f.step(70);
    assert!(
        f.hp(f.foe) < hp_before,
        "Scepter Bristleback directional Quill Spray barrage must damage enemy behind him"
    );

    // Shard Hairball: applies 2 Nasal Goo stacks + 1 Quill Spray wave in AoE on arrival.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();

    let d_slot = slot_of(&f.world, f.hero, AbilityId::HAIRBALL);
    let hp_hb_before = f.hp(f.foe);
    f.cast(0, d_slot, Target::Pos(foe_pos));
    f.step(35);
    assert!(
        f.hp(f.foe) < hp_hb_before,
        "Hairball must deal Quill Spray damage on impact"
    );
    assert!(
        f.has_effect(f.foe, EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO),
        "Hairball must apply Viscous Nasal Goo stacks on impact"
    );
}

#[test]
fn warpath_stacks_on_casts_and_prickly_amps_rear_damage_and_debuffs() {
    let mut f = bristleback_arena(250);
    set_bb_skills(&mut f, 25, 4, 4, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // L25L: +18 Warpath damage per stack.
    grant_talent(&mut f.world, f.hero, 6);
    f.world.refresh_stats();

    let dmg_before = stats_of(&f.world, f.hero).damage;
    let w_slot = slot_of(&f.world, f.hero, AbilityId::QUILL_SPRAY);
    f.cast(0, w_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::BRISTLEBACK_WARPATH),
        "Casting Quill Spray must grant Warpath stack"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).damage - dmg_before,
        38,
        "L3 Warpath (20) + L25L talent (+18) must grant +38 bonus damage per stack"
    );

    // Prickly innate: face AWAY from enemy so enemy is behind Bristleback.
    let hero_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    let toward_foe = facing_towards(hero_pos, foe_pos);
    let away_from_foe = Angle {
        brads: toward_foe.brads.wrapping_add(32_768),
    };

    // Compare front vs rear Pure hit from Bristleback (at L25, amp = 5% + 12.5% = 17.5%).
    f.world.transform.get_mut(f.hero).expect("t").facing = toward_foe;
    let hp_front = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let front_dealt = hp_front - f.hp(f.foe);

    f.world.fill_pools(f.foe);
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    let hp_rear = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let rear_dealt = hp_rear - f.hp(f.foe);
    assert!(
        rear_dealt > front_dealt,
        "Prickly innate must amplify damage against enemy heroes behind Bristleback ({rear_dealt} vs {front_dealt})"
    );

    // Prickly innate does NOT amplify damage against non-hero creeps.
    let creep = super::hero_harness::spawn_creep(
        &mut f.world,
        bota_proto::Team::Dire,
        bota_proto::Vec2 {
            x: hero_pos.x + bota_proto::Fixed::from_int(250),
            y: hero_pos.y,
        },
    );
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    let creep_hp_before = f.hp(creep).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        creep,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    assert_eq!(
        creep_hp_before - f.hp(creep).to_int(),
        100,
        "Prickly must NOT amplify damage against creeps (enemy heroes only)"
    );

    // Prickly innate also amplifies debuff duration (base 14s = 420 ticks -> > 420 ticks).
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.refresh_cooldowns(f.hero, false);
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    f.world.transform.get_mut(f.hero).expect("t").facing = away_from_foe;
    f.cast(0, w_slot, Target::None);
    f.step(1);
    let quill_ticks = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::BRISTLEBACK_QUILL_SPRAY)
                .and_then(|h| h.ticks_left)
        })
        .expect("quill stack");
    assert!(
        quill_ticks > 420,
        "Prickly must extend debuff duration against enemies behind Bristleback (got {quill_ticks})"
    );

    // Teardown cleans all Bristleback state.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(f.world.bristleback.is_empty());
}

/// Rank two Warpath's `move_speed_per_stack` is `2.5`: two stacks are a whole 5%, not twice a
/// truncated 2%.
#[test]
fn rank_two_warpath_keeps_its_half_percent_move_speed_per_stack() {
    let mut f = bristleback_arena(3000);
    set_bb_skills(&mut f, 12, 0, 0, 0, 2);
    let before = stats_of(&f.world, f.hero).move_speed;
    f.world.on_ability_cast_warpath(f.hero);
    f.world.on_ability_cast_warpath(f.hero);
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        before * bota_proto::Fixed::from_int(105) / bota_proto::Fixed::from_int(100)
    );
}
