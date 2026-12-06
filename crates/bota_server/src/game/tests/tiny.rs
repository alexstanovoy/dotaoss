//! End-to-end simulation tests for Tiny (`npc_dota_hero_tiny`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, EffectId, Fixed, HeroId, Inflictor, TalentSlot, Target,
    Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, grant_scepter, grant_shard, push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{Modifier, wire_id};

#[test]
fn tiny_l1_stats_and_innate_insurmountable_match_742_vpk_and_replay() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 400);
    let st = stats_of(&f.world, f.hero);

    // Strength hero: STR 30, AGI 0, INT 19; HP 200 + 30*20 = 800; Mana 75 + 19*12 = 303;
    // Damage 31..37 + 30 = 61..67 (spread 6); MS 275; Range 150; BAT 1700ms.
    assert_eq!(st.primary, Some(Attribute::Strength));
    assert_eq!(st.attributes.strength, Fixed::from_int(30));
    assert_eq!(st.attributes.agility, Fixed::ZERO);
    assert_eq!(st.attributes.intelligence, Fixed::from_int(19));
    assert_eq!(st.max_hp, Fixed::from_int(800));
    assert_eq!(st.max_mana, Fixed::from_int(303));
    assert_eq!(st.damage, 61);
    assert_eq!(st.damage_spread, 6);
    assert_eq!(st.move_speed, Fixed::from_int(275));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::TINY_INSURMOUNTABLE),
        1
    );

    // Insurmountable: 30 STR -> 30 * 15 = 450 bp slow resist, 30 * 10 = 300 bp status resist.
    assert_eq!(st.slow_resist_bp, 450);
    assert_eq!(st.status_resist_bp, 300);

    // Respects Break: Broken suppresses Insurmountable resists.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.ensure_stats(f.hero);
    let broken_st = stats_of(&f.world, f.hero);
    assert_eq!(broken_st.slow_resist_bp, 0);
    assert_eq!(broken_st.status_resist_bp, 0);
}

#[test]
fn tiny_insurmountable_reduces_percentage_movement_slows_until_broken() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 400);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Slowed { pct: 40 },
            Some(f.foe),
            None,
            Some(60),
        ),
    );
    f.world.ensure_stats(f.hero);
    let slowed = stats_of(&f.world, f.hero).move_speed;
    // A 40% slow, less the 4.5% of it Insurmountable resists (30 strength at 0.15%): 275 * (1 - 0.382).
    assert!((slowed - Fixed::from_ratio(275 * 618, 1000)).raw.abs() <= 1);

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.ensure_stats(f.hero);
    assert_eq!(stats_of(&f.world, f.hero).move_speed, Fixed::from_int(165));
}

#[test]
fn tiny_tree_throw_follows_tree_grab_and_spends_no_skill_points() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 400);
    f.set_level_and_skills(f.hero, 7, []);
    for level in 0..4 {
        let book = f.world.abilities.get(f.hero).expect("ability book");
        assert!(!book.can_raise(3, 7));
        assert_eq!(
            f.world.carried_level(f.hero, AbilityId::TINY_TOSS_TREE),
            level
        );
        assert!(f.world.learn(f.hero, 2));
    }
    assert_eq!(f.world.carried_level(f.hero, AbilityId::TINY_TOSS_TREE), 4);
    assert_eq!(f.world.points_spent(f.hero), 4);

    f.world.abilities.get_mut(f.hero).expect("book").slots[3].level = 0;
    f.world.sync_shard_abilities();
    assert_eq!(f.world.carried_level(f.hero, AbilityId::TINY_TOSS_TREE), 4);
}

#[test]
fn tiny_tree_grab_damages_enemy_buildings_and_consumes_charges() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 400);
    f.set_level_and_skills(f.hero, 7, [0, 0, 4]);
    let building = f.world.spawn_unit(
        &bota_core::FILLER,
        Team::Dire,
        f.mid + Vec2::from_ints(260, 0),
    );
    f.world.refresh_stats();
    let hp = f.hp(building);
    push_attack_hit(&mut f.world, f.hero, building, 100);
    let ordinary = hp - f.hp(building);
    assert!(ordinary > Fixed::ZERO);

    let tree_spot = f.mid + Vec2::from_ints(120, 0);
    f.world.trees.plant(tree_spot, f.world.tick + 100);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(tree_spot))
    );
    let hp = f.hp(building);
    push_attack_hit(&mut f.world, f.hero, building, 100);
    f.step(1);
    assert!(hp - f.hp(building) >= ordinary * Fixed::from_ratio(3, 2));
    assert!(f.has_modifier(f.hero, |modifier| matches!(
        modifier.kind,
        ModifierKind::Stacks {
            effect: EffectId::TINY_TREE_GRAB,
            stacks: 7,
            ..
        }
    )));
}

#[test]
fn tiny_avalanche_deals_multi_wave_damage_stuns_and_respects_742_bkb() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 300);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 0, 0, 1]);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    let avalanche = bota_proto::Inflictor::Ability(bota_proto::AbilityId::TINY_AVALANCHE);
    // Rank-four Avalanche deals 360 Magical in five pulses against 27% resistance.
    assert_eq!(f.step_hits_of(60, f.foe, avalanche), [53; 5]);

    // 7.42 BKB: BKB'd enemy still takes Magical damage (mitigated by +60% MR) without being stunned.
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    let mut pulses = f.step_hits_of(10, f.foe, avalanche);
    assert!(
        f.has_effect(f.foe, EffectId::TINY_AVALANCHE_STUN),
        "the debuff attaches while immunity is active"
    );
    pulses.extend(f.step_hits_of(50, f.foe, avalanche));
    // Avatar reduces each pulse by another 60%.
    assert_eq!(pulses, [22; 5]);
}

#[test]
fn tiny_avalanche_deals_the_same_pulse_damage_to_tossed_and_grounded_enemies() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 100);
    f.set_level_and_skills(f.hero, 2, [1, 1]);
    let center = f.world.pos(f.hero).expect("Tiny's position");
    let grounded = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(250, 0));
    f.step(1);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(grounded)),)
    );
    assert!(f.has_effect(f.foe, EffectId::TINY_TOSS));
    assert!(!f.has_effect(grounded, EffectId::TINY_TOSS));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(center))
    );

    for enemy in [f.foe, grounded] {
        let damage: Vec<_> = f
            .world
            .hits
            .iter()
            .filter(|hit| {
                hit.target == enemy
                    && hit.inflictor == Some(Inflictor::Ability(AbilityId::TINY_AVALANCHE))
            })
            .map(|hit| hit.amount)
            .collect();
        assert_eq!(damage, [18], "one level-one Avalanche pulse");
    }
}

#[test]
fn tiny_toss_grabs_nearest_unit_and_l20l_allows_ground_target() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 150);
    f.set_level_and_skills(f.hero, 18, [4, 4, 0, 0, 0, 3, 1]);
    f.set_level_and_skills(f.foe, 18, [1, 1, 1, 1, 0, 0, 0]);
    let target_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(400, 0));
    f.step(1);

    // Without L20L talent, ground-targeted Toss is refused.
    assert!(!f.world.begin_ability(
        f.hero,
        AbilitySlot(1),
        Target::Pos(f.mid + Vec2::from_ints(400, 0))
    ));

    // Unit-targeted Toss grabs nearby foe and throws to target_creep.
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(target_creep)))
    );
    assert!(f.has_effect(f.foe, EffectId::TINY_TOSS));

    // Cast Avalanche on the landing spot while the foe is airborne.
    let dest = f.world.pos(target_creep).expect("creep pos");
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(dest))
    );
    f.step(60);

    assert!(!f.has_effect(f.foe, EffectId::TINY_TOSS));
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    // Toss (360 + 350 Grow = 710 raw) and Avalanche deal separate damage.
    assert!(
        dealt >= 500,
        "Toss + Grow + Avalanche combo should deal massive damage; dealt {dealt}"
    );

    // L20L (`special_bonus_unique_tiny_5`, slot 4) allows ground-targeted Toss!
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
        book.talents = book.talents.with(TalentSlot(4));
    }
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    let _grab_creep = spawn_creep(&mut f.world, Team::Dire, hero_pos + Vec2::from_ints(80, 0));
    assert!(
        f.world.begin_ability(
            f.hero,
            AbilitySlot(1),
            Target::Pos(hero_pos + Vec2::from_ints(500, 0))
        ),
        "L20L talent must allow ground-targeted Toss"
    );
}

#[test]
fn tiny_toss_skips_an_immune_enemy_and_grabs_an_immune_ally() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 100);
    f.set_level_and_skills(f.hero, 1, [0, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (175, 0));
    let target = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(400, 0));
    for unit in [f.foe, ally] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
        );
    }
    f.world.refresh_stats();
    f.step(1);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(target)))
    );
    assert!(!f.has_effect(f.foe, EffectId::TINY_TOSS));
    assert!(f.has_effect(ally, EffectId::TINY_TOSS));
    let mods = f.world.modifiers.get(ally).unwrap();
    let toss = mods
        .active()
        .find(|held| held.kind.effect_id() == EffectId::TINY_TOSS)
        .unwrap();
    assert_eq!(
        f.world.modifier_allegiance(ally, toss),
        crate::game::ModifierAllegiance::Friendly
    );
    assert!(!crate::game::modifier_suppressed_by_immunity(toss, true));

    f.world.teardown_tiny(f.hero, true);
    assert!(!f.has_effect(ally, EffectId::TINY_TOSS));
}

#[test]
fn tiny_tree_grab_tree_throw_shard_and_scepter_tree_volley_work() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 200);
    f.set_level_and_skills(f.hero, 18, [1, 1, 4, 4, 1, 3, 1]);
    grant_shard(&mut f.world, f.hero);
    grant_scepter(&mut f.world, f.hero);

    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    let tree_spot = hero_pos + Vec2::from_ints(120, 0);
    f.world.trees.plant(tree_spot, f.world.tick + 5000);

    let dmg_before = stats_of(&f.world, f.hero).damage;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(tree_spot))
    );
    assert!(f.has_effect(f.hero, EffectId::TINY_TREE_GRAB));
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        Fixed::from_int(300)
    );
    assert_eq!(stats_of(&f.world, f.hero).damage, dmg_before + 40);

    // Tree Throw consumes Tree Grab, deals Physical splash damage, and applies Shard slow.
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let foe_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(foe_pos))
    );
    assert!(!f.has_effect(f.hero, EffectId::TINY_TREE_GRAB));
    f.step(30);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Tree Throw must damage enemies"
    );
    assert!(
        f.has_effect(f.foe, EffectId::TINY_GROW_LAND_SLOW),
        "Shard Tree Throw must apply Grow landing slow"
    );

    // Scepter Tree Volley throws nearby planted trees toward foe.
    for dx in [-150, -100, 100, 150] {
        f.world
            .trees
            .plant(hero_pos + Vec2::from_ints(dx, 120), f.world.tick + 5000);
    }
    let hp_before_volley = f.hp(f.foe);
    let view = f.world.view(Team::Radiant);
    let abilities = &view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(f.hero))
        .expect("Tiny view")
        .abilities;
    assert_eq!(abilities[3].id, AbilityId::TINY_TREE_CHANNEL);
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(45);
    assert!(
        f.hp(f.foe) < hp_before_volley,
        "Scepter Tree Volley must throw trees dealing damage"
    );

    // Teardown cleanly clears Tiny state on full teardown.
    f.world.teardown_tiny(f.hero, true);
    assert!(f.world.tiny.channels.is_empty());
}

#[test]
fn tiny_grow_scales_total_attack_speed_with_fractional_precision() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 1200);
    f.set_level_and_skills(f.hero, 19, [0, 0, 0, 0, 0, 0, 1]);
    for slot in 0..2 {
        super::hero_harness::give_item_key(&mut f.world, f.hero, slot, "item_moon_shard");
    }
    // Tiny has 85 base attack speed and zero agility or agility gain.
    // Each Moon Shard contributes 140. Grow reduces that total by 35%.
    let before = Fixed::from_int(85 + 2 * 140);
    assert_eq!(stats_of(&f.world, f.hero).attack_speed, before);
    f.set_level_and_skills(f.hero, 19, [0, 0, 0, 0, 0, 3, 1]);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed,
        before.mul_ratio(65, 100)
    );
}

#[test]
fn tiny_grow_stats_and_break_interaction() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 400);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 0, 0, 0, 1]);
    let base_st = stats_of(&f.world, f.hero);

    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 0, 0, 3, 1]);
    let grow_st = stats_of(&f.world, f.hero);
    // L3 Grow: +15 armor, +180 bonus damage, +30 move speed, -35 attack speed.
    assert_eq!(grow_st.armor, base_st.armor + Fixed::from_int(15));
    assert_eq!(grow_st.move_speed, base_st.move_speed + Fixed::from_int(30));

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.ensure_stats(f.hero);
    let broken_st = stats_of(&f.world, f.hero);
    assert_eq!(
        broken_st.armor, base_st.armor,
        "Break must suppress Grow bonus armor"
    );
}

#[test]
fn avalanche_resists_status_once() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 350);
    let aim = f.pos(f.foe);
    super::modifier_funnel::half_status_resistance(&mut f.world, f.foe);
    assert!(f.world.cast_tiny_avalanche(f.hero, 0, Target::Pos(aim)));
    let base = u32::from(f.world.tiny.avalanches[0].stun_ticks);
    assert!(base > 4);
    // Dota 7.42a: Avalanche stun ticks ignore Status Resistance so the target stays continuously stunned.
    let mut ticks_left = None;
    for _ in 0..30 {
        f.step(1);
        if let Some(left) = f.world.modifiers.get(f.foe).and_then(|mods| {
            mods.active()
                .find(|h| h.kind.effect_id() == EffectId::TINY_AVALANCHE_STUN)
                .and_then(|h| h.ticks_left)
        }) {
            ticks_left = Some(left);
            break;
        }
    }
    assert_eq!(
        ticks_left.expect("Avalanche stun applied"),
        base,
        "Avalanche stun must ignore 50% Status Resistance"
    );
}

#[test]
fn talented_tiny_orders_toss_at_a_ground_point() {
    let mut f = HeroTestFixture::new(HeroId::TINY, 140);
    f.set_level_and_skills(f.hero, 20, [0, 4, 0, 0]);
    f.world.set_order(f.foe, crate::game::UnitOrder::Hold);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(TalentSlot(4));
    let point = f.mid + Vec2::from_ints(480, 0);
    let expected = f.world.resolve_landing_for(f.foe, point).at;
    f.cast_hero_projected(AbilityId::TINY_TOSS, Target::Pos(point));
    for _ in 0..30 {
        if !f.world.tiny.tosses.is_empty() {
            break;
        }
        f.step(1);
    }
    // Point targeting comes from the level-20 talent. KV airtime is 1.1 s.
    let flight = f
        .world
        .tiny
        .tosses
        .first()
        .expect("the ordered Toss starts");
    assert_eq!(
        (flight.grabbed, flight.dest, flight.duration_ticks),
        (f.foe, point, 33)
    );
    f.step(33);
    assert_eq!(f.pos(f.foe), expected);
}
