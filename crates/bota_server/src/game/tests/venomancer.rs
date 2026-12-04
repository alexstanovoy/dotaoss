//! Venomancer (`npc_dota_hero_venomancer`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, UnitKind, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{
    Dispel, DispelPower, Entity, MAX_PLAGUE_WARDS_PER_OWNER, Modifier, World, wire_id,
};

fn veno_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::VENOMANCER, enemy_offset)
}

fn set_veno_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::VENOMOUS_GALE => q,
                    AbilityId::SNAKEBITE => w,
                    AbilityId::PLAGUE_WARD => e,
                    AbilityId::NOXIOUS_PLAGUE => r,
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
fn venomancer_l1_stats_match_replay() {
    let f = veno_arena(500);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.move_speed, Fixed::from_int(280));
    assert_eq!(st.max_mana, Fixed::from_int(303));
    // `AttackDamageMin` 18 + 0.45 of every attribute (19 + 25 + 19): 28.35.
    assert_eq!(st.damage, 46, "L1 Universal damage");
}

#[test]
fn venomous_gale_damage_slow_dot_bkb_talent_and_shard_wards() {
    let mut f = veno_arena(400);
    set_veno_skills(&mut f, 10, 4, 0, 2, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let ms_before = stats_of(&f.world, f.foe).move_speed;
    let hp_before = f.hp(f.foe);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::VENOMOUS_GALE);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(20);

    assert!(f.hp(f.foe) < hp_before, "Gale must deal strike damage");
    assert!(
        f.world
            .has_effect(f.foe, EffectId::VENOMANCER_VENOMOUS_GALE),
        "Gale debuff must be applied"
    );
    assert!(
        stats_of(&f.world, f.foe).move_speed < ms_before,
        "Gale must slow enemy"
    );
    let hp_after_strike = f.hp(f.foe);
    f.step(100);
    assert!(
        f.hp(f.foe) < hp_after_strike,
        "Gale periodic 3s Magical DoT must tick"
    );

    // L10 talent (slot 1): -5s Venomous Gale cooldown (18s -> 13s).
    grant_talent(&mut f.world, f.hero, 1);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::VENOMOUS_GALE, 4),
        13 * rules::TICKS_PER_SECOND
    );

    // Shard: Gale spawns 2 Plague Wards on enemy hero hit & 7.42 BKB still takes magical damage.
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::VENOMANCER_PLAGUE_WARD,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let hp_bkb_before = f.hp(f.foe);
    let wards_before = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.ability == AbilityId::PLAGUE_WARD)
        .count();
    f.cast(0, q_slot, Target::Pos(f.pos(f.foe)));
    f.step(20);

    assert!(
        f.hp(f.foe) < hp_bkb_before,
        "7.42 BKB must still take Gale Magical strike damage"
    );
    let wards_after = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.ability == AbilityId::PLAGUE_WARD)
        .count();
    assert_eq!(
        wards_after - wards_before,
        2,
        "Gale Shard must spawn 2 Plague Wards on hero hit"
    );
}

#[test]
fn snakebite_damage_dot_linkens_dispel_and_l20_undispellable() {
    let mut f = veno_arena(400);
    set_veno_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::SNAKEBITE);

    // Linken's Sphere blocks Snakebite.
    give_spell_block(&mut f.world, f.foe);
    let hp0 = f.hp(f.foe);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(f.hp(f.foe), hp0, "Linken's must block Snakebite");
    assert!(!f.world.has_effect(f.foe, EffectId::VENOMANCER_SNAKEBITE));

    // Normal cast: instant damage + periodic DoT, removable by Basic Dispel.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(10);
    assert!(f.hp(f.foe) < hp0, "Snakebite must deal instant base damage");
    assert!(f.world.has_effect(f.foe, EffectId::VENOMANCER_SNAKEBITE));
    let hp_mid = f.hp(f.foe);
    f.step(20);
    assert!(f.hp(f.foe) < hp_mid, "Snakebite 0.5s DoT must tick");

    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        !f.world.has_effect(f.foe, EffectId::VENOMANCER_SNAKEBITE),
        "Base Snakebite must be basic-dispellable"
    );

    // L20 talent (slot 5): Snakebite becomes undispellable.
    grant_talent(&mut f.world, f.hero, 5);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(10);
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(
        f.world.has_effect(f.foe, EffectId::VENOMANCER_SNAKEBITE),
        "L20 talent must make Snakebite undispellable"
    );
}

#[test]
fn plague_ward_summon_talents_cap_and_poison_sting_innate() {
    let mut f = veno_arena(350);
    set_veno_skills(&mut f, 25, 0, 0, 4, 0);

    // Hero attack applies Poison Sting (non-lethal Magical DoT + slow + L10 regen cut).
    grant_talent(&mut f.world, f.hero, 0); // L10L: +15% regen reduction
    grant_talent(&mut f.world, f.hero, 2); // L15L: +10% slow
    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(35);
    assert!(
        f.world.has_effect(f.foe, EffectId::VENOMANCER_POISON_STING),
        "Hero attack must apply Poison Sting"
    );
    // Poison Sting `movement_speed` 8 + 10 (special_bonus_unique_venomancer_2).
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        ms_before.mul_ratio(82, 100)
    );
    assert!(f.hp(f.foe) < hp_before);

    // Break suppresses Poison Sting on hero attack.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    f.world.refresh_stats();
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(35);
    assert!(
        !f.world.has_effect(f.foe, EffectId::VENOMANCER_POISON_STING),
        "Break must prevent Poison Sting application"
    );

    // Plague Ward: L20 -2s CD (5s -> 3s) and L25 2.5x HP/damage (450 -> 1125 HP, 40 -> 100 dmg).
    grant_talent(&mut f.world, f.hero, 4); // L20L: -2s ward CD
    grant_talent(&mut f.world, f.hero, 6); // L25L: 2.5x ward HP/damage
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::PLAGUE_WARD, 4),
        3 * rules::TICKS_PER_SECOND
    );
    let e_slot = slot_of(&f.world, f.hero, AbilityId::PLAGUE_WARD);
    let spot = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(150),
        y: f.pos(f.hero).y,
    };
    f.cast(0, e_slot, Target::Pos(spot));
    f.step(5);

    let ward = f
        .world
        .timed_summons
        .iter()
        .find(|s| s.ability == AbilityId::PLAGUE_WARD)
        .map(|s| s.entity)
        .expect("Plague Ward spawned");
    assert_eq!(f.world.kind.get(ward), Some(&UnitKind::Ward));
    let wst = stats_of(&f.world, ward);
    assert_eq!(wst.max_hp, Fixed::from_int(1125));
    assert_eq!(wst.damage, 100);
    assert!(
        f.world.is_debuff_immune(ward),
        "Plague Ward is magic immune"
    );

    // Ward attacks apply VENOMANCER_POISON_STING_WARD (50% potency) on a fresh creep.
    let creep_pos = Vec2 {
        x: spot.x + Fixed::from_int(200),
        y: spot.y,
    };
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    f.world.set_order(
        ward,
        crate::game::UnitOrder::Attack {
            target: creep,
            last_seen: creep_pos,
        },
    );
    f.world.set_target(ward, creep);
    f.step(60);
    assert!(
        f.world
            .has_effect(creep, EffectId::VENOMANCER_POISON_STING_WARD),
        "Plague Ward attacks must apply Poison Sting Ward"
    );

    // Cap enforcement: spawning beyond MAX_PLAGUE_WARDS_PER_OWNER evicts oldest.
    for i in 0..(MAX_PLAGUE_WARDS_PER_OWNER + 4) {
        f.world.spawn_plague_ward(
            f.hero,
            Vec2 {
                x: spot.x + Fixed::from_int((i as i32) * 5),
                y: spot.y,
            },
            3,
            1200,
        );
    }
    let ward_count = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && s.ability == AbilityId::PLAGUE_WARD)
        .count();
    assert!(ward_count <= MAX_PLAGUE_WARDS_PER_OWNER);
}

#[test]
fn noxious_plague_dot_aura_spread_and_scepter_upgrade() {
    let mut f = veno_arena(400);
    set_veno_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let foe_p = f.pos(f.foe);
    let foe2 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: foe_p.x + Fixed::from_int(200),
            y: foe_p.y,
        },
    );

    // Scepter: -35s CD (80s -> 45s), -20% magic resist, and spread deals full impact damage.
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::NOXIOUS_PLAGUE, 3),
        45 * rules::TICKS_PER_SECOND
    );

    let mr_before = stats_of(&f.world, f.foe).magic_resist_bp;
    let hp_foe_before = f.hp(f.foe);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::NOXIOUS_PLAGUE);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(20);

    assert!(f.hp(f.foe) < hp_foe_before, "Noxious Plague impact damage");
    assert!(
        f.world
            .has_effect(f.foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
        "Primary Noxious Plague debuff must apply"
    );
    assert!(
        stats_of(&f.world, f.foe).magic_resist_bp < mr_before,
        "Scepter must reduce magic resistance on infected target"
    );
    assert!(
        !f.world
            .has_effect(foe2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS),
        "A nearby enemy is unaffected until the plague spreads"
    );

    let hp_mid = f.hp(f.foe);
    f.step(30);
    assert!(f.hp(f.foe) < hp_mid, "Max-HP% DoT must tick every 0.25s");

    // Advance past 4s duration so Noxious Plague spreads to foe2.
    let hp_foe2_before_spread = f.hp(foe2);
    f.step(110);
    assert!(
        f.world
            .has_effect(foe2, EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS),
        "Noxious Plague must spread on expiry to nearby enemy"
    );
    assert!(
        f.hp(foe2) < hp_foe2_before_spread,
        "Scepter spread must deal impact damage"
    );
}

#[test]
fn venomancer_abilities_work_on_drafted_non_venomancer_body() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 350);
    f.world
        .abilities
        .get_mut(f.hero)
        .expect("book")
        .slots
        .push(crate::game::AbilityState {
            id: AbilityId::SNAKEBITE,
            level: 2,
            cooldown: 0,
            auto_cast: false,
        });
    f.world.fill_pools(f.hero);
    let slot = slot_of(&f.world, f.hero, AbilityId::SNAKEBITE);
    let hp0 = f.hp(f.foe);
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(f.hp(f.foe) < hp0);
    assert!(f.world.has_effect(f.foe, EffectId::VENOMANCER_SNAKEBITE));
}

#[test]
fn noxious_plague_cast_via_projected_unit_view_slot_and_ward_unit_stats() {
    let mut f = veno_arena(400);
    set_veno_skills(&mut f, 6, 1, 1, 1, 1);

    // P0: hidden innate POISON_STING sits after NOXIOUS_PLAGUE so view.abilities[3] == book.slots[3].
    let view = f.world.view(Team::Radiant);
    let hero_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("venomancer view");
    let projected_r = hero_view
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::NOXIOUS_PLAGUE)
        .expect("Noxious Plague in projected view");
    assert_eq!(projected_r, 3, "Noxious Plague must be projected at slot 3");
    assert_eq!(
        slot_of(&f.world, f.hero, AbilityId::NOXIOUS_PLAGUE) as usize,
        projected_r
    );
    f.cast(0, projected_r as u8, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(
        f.world
            .has_effect(f.foe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
        "Casting Noxious Plague via projected UnitView slot must succeed"
    );

    // P1 #5: PLAGUE_WARD_UNIT VPK 6989 fidelity.
    let w = bota_core::heroes::venomancer::PLAGUE_WARD_UNIT;
    assert_eq!(w.attack_time, 1400);
    assert_eq!(w.day_vision, 800);
    assert_eq!(w.hp_regen, bota_core::fixed(bota_core::Dec::of("0.25")));
    assert_eq!(w.collision, rules::HERO_COLLISION);
    assert_eq!(w.bound, rules::HERO_BOUND);
}

#[test]
fn gale_decaying_slow_scaled_cast_ranges_and_plague_lotus_level_dedup() {
    let mut f = veno_arena(400);
    set_veno_skills(&mut f, 18, 4, 4, 1, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1200)),
    );
    f.world.refresh_stats();

    // P1 #1: Snakebite scales 600/650/700/750; Gale is 800 base, 1000 with Shard.
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SNAKEBITE, 1, false),
        600
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SNAKEBITE, 4, false),
        750
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::VENOMOUS_GALE, 4, false),
        800
    );
    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::VENOMOUS_GALE, 4, false),
        1000
    );

    // P1 #7: Venomous Gale slow decays linearly over its 15s duration.
    let q_slot = slot_of(&f.world, f.hero, AbilityId::VENOMOUS_GALE);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(15);
    let ms_early = stats_of(&f.world, f.foe).move_speed;
    f.step(210);
    assert!(
        f.world
            .has_effect(f.foe, EffectId::VENOMANCER_VENOMOUS_GALE)
    );
    let ms_later = stats_of(&f.world, f.foe).move_speed;
    assert!(
        ms_later > ms_early,
        "Gale slow must decay over time: early={ms_early:?}, later={ms_later:?}"
    );

    // P1 #6: Duplicate Noxious Plague host deduplication + Lotus Orb L3 reflection level.
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let r_slot = slot_of(&f.world, f.hero, AbilityId::NOXIOUS_PLAGUE);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert!(
        f.world
            .has_effect(f.hero, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY),
        "Lotus Orb must reflect Noxious Plague back onto caster"
    );
    let reflected_host = f
        .world
        .venomancer
        .plagues
        .iter()
        .find(|p| p.victim == f.hero)
        .expect("reflected Noxious Plague host");
    assert!(
        matches!(reflected_host.dot, ModifierKind::Periodic { amount: 4, .. }),
        "Lotus reflection keeps rank-three Plague's 4% max-health damage per second"
    );
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(20);
    let foe_hosts = f
        .world
        .venomancer
        .plagues
        .iter()
        .filter(|p| p.victim == f.foe)
        .count();
    assert_eq!(
        foe_hosts, 1,
        "Duplicate Noxious Plague hosts must be deduplicated"
    );
}
