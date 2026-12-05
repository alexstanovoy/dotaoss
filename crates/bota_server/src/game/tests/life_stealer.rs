//! Lifestealer (`npc_dota_hero_life_stealer`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, Fixed, HeroId, Order, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, InstantAttackSpec, Modifier, World, wire_id};

fn ls_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LIFE_STEALER, enemy_offset)
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

/// What `unit` mends by itself over `ticks`.
fn regeneration_over(f: &HeroTestFixture, unit: Entity, ticks: i32) -> Fixed {
    f.world.stats.get(unit).expect("settled").hp_regen * Fixed::from_int(ticks)
}

fn set_ls_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::RAGE => q,
                    AbilityId::OPEN_WOUNDS => w,
                    AbilityId::FEAST => e,
                    AbilityId::INFEST => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

#[test]
fn rage_basic_dispel_debuff_immunity_80_mr_and_movespeed() {
    let mut f = ls_arena(300);
    set_ls_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Slowed { pct: 40 },
            Some(f.foe),
            None,
            Some(150),
        ),
    );
    f.world.refresh_stats();
    let ms_slowed = stats_of(&f.world, f.hero).move_speed.to_int();

    let q = slot_of(&f.world, f.hero, AbilityId::RAGE);
    f.cast(0, q, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::RAGE));
    assert!(f.world.is_debuff_immune(f.hero));
    let st = stats_of(&f.world, f.hero);
    // A hero's quarter and 31.2 Intelligence's 1/8% each, 28.9%, with the 80% of Rage on top:
    // 1 - 0.711 * 0.2.
    assert_eq!(st.magic_resist_bp, 8_578, "Rage must grant +80% MR");
    assert!(
        st.move_speed.to_int() > ms_slowed + 100,
        "Rage must dispel slow and grant +15% MS"
    );
}

#[test]
fn open_wounds_decaying_slow_allied_lifesteal_and_scaling_cast_range() {
    let mut f = ls_arena(550);
    set_ls_skills(&mut f, 12, 0, 4, 0, 0);
    let range_l4 = f
        .world
        .ability_cast_range(f.hero, AbilityId::OPEN_WOUNDS, 4, false);
    let range_l1 = f
        .world
        .ability_cast_range(f.hero, AbilityId::OPEN_WOUNDS, 1, false);
    assert_eq!(range_l1, 300);
    assert_eq!(range_l4, 600);

    let w = slot_of(&f.world, f.hero, AbilityId::OPEN_WOUNDS);
    f.cast(0, w, Target::Unit(wire_id(f.foe)));
    f.step(10);
    assert!(f.has_effect(f.foe, EffectId::OPEN_WOUNDS));
    let ms_early = stats_of(&f.world, f.foe).move_speed.to_int();

    // After 4 seconds, Open Wounds slow decays from -50% to -20%/-10%.
    f.step(120);
    let ms_later = stats_of(&f.world, f.foe).move_speed.to_int();
    // The first of the steps -50 -50 -40 -30 -20, a step a second, off Pudge's 280.
    assert_eq!(ms_early, 140, "Open Wounds starts at -50%");
    assert_eq!(ms_later, 224, "and has eased to -20% four seconds on");

    // Sample the spell in isolation so a simultaneous ordinary attack cannot
    // contribute another Open Wounds heal during the two watched ticks.
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(30)),
        );
    }
    f.world.refresh_stats();
    // Lifestealer heals for 50% of damage dealt to Open Wounds target.
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let hp_before = f.hp(f.hero);
    let regeneration = regeneration_over(&f, f.hero, 2);
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::INFEST,
        f.foe,
        200,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    f.step(2);
    assert_eq!(
        f.hp(f.hero) - hp_before - regeneration,
        Fixed::from_int(100),
        "Open Wounds heals exactly half the 200 Pure damage"
    );
}

#[test]
fn feast_max_hp_damage_lifesteal_permanent_hp_on_kill_and_break() {
    let mut f = ls_arena(140);
    set_ls_skills(&mut f, 10, 0, 0, 4, 0);
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(400);
    }
    let hp_before = f.hp(f.hero).to_int();
    let bonus_dmg = f.world.feast_bonus_damage(f.hero, f.foe);
    assert!(bonus_dmg > 0, "Feast must add max-HP% bonus damage");

    let spec = InstantAttackSpec::with_procs(f.hero, f.foe);
    f.world.perform_instant_attack(spec);
    f.step(2);
    assert!(
        f.hp(f.hero).to_int() > hp_before,
        "Feast must heal Lifestealer on attack"
    );

    // Break suppresses Feast bonus damage.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(f.world.feast_bonus_damage(f.hero, f.foe), 0);
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |h| {
            h.kind == ModifierKind::Broken
        });
    f.world.refresh_stats();

    // Killing an enemy creep grants permanent +1 max HP.
    let max_hp_before = stats_of(&f.world, f.hero).max_hp.to_int();
    let creep_pos = Vec2 {
        x: f.pos(f.hero).x + rules::units(120),
        y: f.pos(f.hero).y,
    };
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::FEAST,
        creep,
        10_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::FEAST));
    assert_eq!(
        stats_of(&f.world, f.hero).max_hp.to_int(),
        max_hp_before + 1,
        "Feast must grant permanent +1 max HP on creep kill"
    );
}

#[test]
fn ghoul_frenzy_innate_scales_with_hero_level_and_respects_break() {
    let mut f = ls_arena(300);
    set_ls_skills(&mut f, 1, 0, 0, 0, 0);
    let as_l1 = stats_of(&f.world, f.hero).attack_speed.to_int();

    set_ls_skills(&mut f, 15, 0, 0, 0, 0);
    let as_l15 = stats_of(&f.world, f.hero).attack_speed.to_int();
    // 120 + Agility (15, then 41.6) + 4 a level.
    assert_eq!(as_l1, 139, "level 1");
    assert_eq!(
        as_l15, 221,
        "Ghoul Frenzy innate must scale AS with hero level"
    );

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let as_broken = stats_of(&f.world, f.hero).attack_speed.to_int();
    assert_eq!(
        as_broken, 161,
        "Break must suppress Ghoul Frenzy bonus AS: 120 + 41.6 Agility"
    );
}

#[test]
fn infest_and_consume_creep_scepter_enemy_hero_shard_dot_and_teardown() {
    // 1. Infest enemy creep -> Consume kills creep, heals Lifestealer, explodes AoE Magical damage + Shard DoT.
    let mut f = ls_arena(250);
    set_ls_skills(&mut f, 18, 0, 0, 0, 3);
    grant_shard(&mut f.world, f.hero);
    let hero_pos = f.pos(f.hero);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_pos.x + rules::units(100),
            y: hero_pos.y,
        },
    );
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let hp_before = f.hp(f.hero).to_int();

    let r = slot_of(&f.world, f.hero, AbilityId::INFEST);
    let consume = slot_of(&f.world, f.hero, AbilityId::CONSUME);
    f.cast(0, r, Target::Unit(wire_id(creep)));
    f.step(10);
    assert!(f.has_effect(f.hero, EffectId::INFEST));
    assert!(f.world.is_infesting(f.hero));

    let events = f.cast_events((0, consume, Target::None), 5);
    assert!(!f.world.is_infesting(f.hero));
    assert!(
        !f.world.alive(creep),
        "Consume must kill infested enemy creep"
    );
    assert!(
        f.hp(f.hero).to_int() > hp_before + 100,
        "Consume must heal Lifestealer for consumed creep HP"
    );
    // Rank-three Infest bursts for 400 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::INFEST))
        ),
        Some(292)
    );
    assert!(
        f.has_effect(f.foe, EffectId::INFEST_DOT),
        "Shard Infest must apply periodic burn debuff"
    );

    // 2. Scepter Infest on enemy hero -> 400 cast range, does NOT disarm enemy hero (7.42a), attacks from inside, auto-exits after 4s.
    let mut f2 = ls_arena(350);
    set_ls_skills(&mut f2, 18, 0, 0, 0, 3);
    grant_scepter(&mut f2.world, f2.hero);
    assert_eq!(
        f2.world
            .ability_cast_range(f2.hero, AbilityId::INFEST, 3, false),
        400
    );
    let foe_hp2 = f2.hp(f2.foe).to_int();
    let r2 = slot_of(&f2.world, f2.hero, AbilityId::INFEST);
    f2.cast(0, r2, Target::Unit(wire_id(f2.foe)));
    f2.step(45);
    assert!(f2.world.is_infesting(f2.hero));
    assert!(
        !f2.world.disarmed(f2.foe),
        "7.42a: Scepter Infest must NOT disarm enemy hero host"
    );
    assert!(
        f2.hp(f2.foe).to_int() < foe_hp2,
        "Scepter Infest must attack enemy hero from inside"
    );
    f2.step(95);
    assert!(
        !f2.world.is_infesting(f2.hero),
        "Scepter enemy Infest must auto-exit after 4s"
    );

    // 3. ResetHero cleans all Lifestealer state.
    f2.world.cheats = true;
    f2.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f2.step(2);
    assert!(f2.world.life_stealer.infests.is_empty());
}

#[test]
fn feast_stacks_survive_respawn_and_clear_on_reset_hero() {
    let mut f = ls_arena(400);
    set_ls_skills(&mut f, 6, 0, 0, 1, 0);
    let base_hp = stats_of(&f.world, f.hero).max_hp;
    let creep_pos = f.pos(f.foe);
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    f.world.bury(vec![(creep, Some(f.hero))], &mut Vec::new());
    let stacked_hp = base_hp + Fixed::from_int(1);
    assert_eq!(stats_of(&f.world, f.hero).max_hp, stacked_hp);

    f.world.bury(vec![(f.hero, Some(f.foe))], &mut Vec::new());
    assert!(f.world.seats[0].dead());
    f.world.respawn(0);
    let hero = f.world.seats[0].unit.expect("respawned hero");
    assert!(f.world.alive(hero));
    assert!(f.has_effect(hero, EffectId::FEAST));
    assert_eq!(stats_of(&f.world, hero).max_hp, stacked_hp);

    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(!f.has_effect(hero, EffectId::FEAST));
}

#[test]
fn infest_hides_and_disables_the_passenger_and_scales_the_hosts_health_once() {
    let mut f = ls_arena(900);
    set_ls_skills(&mut f, 18, 1, 0, 0, 3);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (100, 0));
    let old_max = stats_of(&f.world, ally).max_hp;
    f.world.health.get_mut(ally).expect("host").hp = old_max / Fixed::from_int(2);
    assert!(f.world.cast_infest(f.hero, 2, Target::Unit(wire_id(ally))));
    let new_max = old_max + Fixed::from_int(1200);
    assert_eq!(stats_of(&f.world, ally).max_hp, new_max);
    assert!((f.hp(ally) - new_max / Fixed::from_int(2)).abs() <= Fixed::EPSILON);
    let st = stats_of(&f.world, f.hero);
    assert!(st.out_of_world && st.invulnerable && st.hides && st.true_sight_immune && st.phased);

    let end = Vec2::from_ints(rules::MAP_SIZE + 1, 9000);
    f.world.transform.get_mut(ally).expect("host").pos = end;
    let rage = slot_of(&f.world, f.hero, AbilityId::RAGE);
    f.cast(0, rage, Target::None);
    f.step(1);
    assert_eq!(f.pos(f.hero), f.pos(ally));
    assert!(!f.has_effect(f.hero, EffectId::RAGE));

    let consume = slot_of(&f.world, f.hero, AbilityId::CONSUME);
    f.cast(0, consume, Target::None);
    f.step(1);
    assert!(!f.world.is_out_of_world(f.hero));
    assert!(f.world.landing_clear(f.hero, f.pos(f.hero)));
}

#[test]
fn scepter_infest_is_absorbed_by_echo_shell() {
    let mut f = ls_arena(800);
    let reflector = f.spawn_seated(2, Team::Dire, HeroId::LIFE_STEALER, (130, 0));
    set_ls_skills(&mut f, 18, 0, 0, 0, 3);
    f.set_level_and_skills(reflector, 18, [0, 0, 0, 3]);
    grant_scepter(&mut f.world, f.hero);
    grant_scepter(&mut f.world, reflector);
    for hero in [f.hero, reflector] {
        f.world.put_modifier(
            hero,
            Modifier::new(ModifierKind::EchoShell, Some(hero), None, Some(150)),
        );
    }
    let infest = slot_of(&f.world, f.hero, AbilityId::INFEST);
    f.cast(0, infest, Target::Unit(wire_id(reflector)));
    f.step(10);
    assert!(!f.world.is_infesting(f.hero));
    assert!(!f.world.is_infesting(reflector));
    assert!(f.world.life_stealer.infests.is_empty());
}

#[test]
fn consume_tracks_infest_levels_without_costing_points() {
    let mut f = ls_arena(400);
    set_ls_skills(&mut f, 18, 0, 0, 0, 0);
    let infest = usize::from(slot_of(&f.world, f.hero, AbilityId::INFEST));
    let consume = usize::from(slot_of(&f.world, f.hero, AbilityId::CONSUME));
    for level in 0..=3 {
        let book = f.world.abilities.get(f.hero).expect("book");
        assert_eq!(book.slots[consume].level, level);
        assert!(!book.can_raise(consume, 18));
        assert_eq!(book.points_spent(), level);
        assert_eq!(f.world.learn(f.hero, infest), level < 3);
    }
}

#[test]
fn feast_uses_the_allied_creep_deny_threshold_and_excludes_roshan() {
    let mut f = ls_arena(400);
    set_ls_skills(&mut f, 10, 0, 0, 4, 0);
    let ally_pos = f.pos(f.hero) + Vec2::from_ints(100, 0);
    let creep = spawn_creep(&mut f.world, Team::Radiant, ally_pos);
    let half_hp = stats_of(&f.world, creep).max_hp / Fixed::from_int(2);
    f.world.health.get_mut(creep).expect("creep").hp = half_hp;
    assert!(!f.world.may_attack_on_order(f.hero, creep));
    f.world.health.get_mut(creep).expect("creep").hp = half_hp - Fixed::ONE;
    assert!(f.world.may_attack_on_order(f.hero, creep));
    assert_eq!(f.world.feast_bonus_damage(f.hero, creep), 0);

    let roshan = f
        .world
        .spawn_unit(&bota_core::ROSHAN, Team::Neutral, ally_pos);
    f.world.refresh_stats();
    f.world.health.get_mut(f.hero).expect("hero").hp = Fixed::from_int(400);
    assert_eq!(f.world.feast_bonus_damage(f.hero, roshan), 0);
    let roshan_hp = f.hp(roshan);
    f.world
        .on_attack_landed_life_stealer(f.hero, roshan, roshan_hp);
    assert_eq!(f.hp(f.hero), Fixed::from_int(400));
}

#[test]
fn open_wounds_resumes_after_immunity_and_does_not_heal_reflected_damage() {
    let mut f = ls_arena(500);
    set_ls_skills(&mut f, 15, 0, 4, 0, 0);
    let book = f.world.abilities.get_mut(f.hero).expect("book");
    book.talents = book.talents.with(bota_proto::TalentSlot(2));
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .cast_open_wounds(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::OPEN_WOUNDS));
    assert_eq!(f.world.open_wounds_attack_speed_bonus(f.hero, f.foe), 0);

    f.world.health.get_mut(f.hero).expect("hero").hp = Fixed::from_int(300);
    let regen = regeneration_over(&f, f.hero, 1);
    let mut hit = crate::game::Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        100,
        DamageKind::Magical,
        rules::NOMINAL_BP,
    );
    f.world.hits.push_back(hit);
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(300) + regen,
        "no heal through immunity"
    );

    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |m| {
            matches!(m.kind, ModifierKind::SpellImmunity)
        });
    assert_eq!(f.world.open_wounds_attack_speed_bonus(f.hero, f.foe), 50);
    hit.reflected = true;
    f.world.hits.push_back(hit);
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(300) + regen * Fixed::from_int(2),
        "no heal from reflected damage"
    );

    hit.reflected = false;
    f.world.hits.push_back(hit);
    f.step(1);
    // Open Wounds heals half the exact 73 health removed by the third spell.
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(300) + regen * Fixed::from_int(3) + Fixed::from_ratio(73, 2)
    );
}

#[test]
fn infest_shard_burn_ticks_only_after_debuff_immunity_ends() {
    let mut f = ls_arena(500);
    set_ls_skills(&mut f, 18, 0, 0, 0, 3);
    grant_shard(&mut f.world, f.hero);
    let creep_pos = f.pos(f.hero) + Vec2::from_ints(100, 0);
    let host = f
        .world
        .spawn_neutral(bota_core::NeutralKind::EnragedWildkin, creep_pos, 1, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.orders.get_mut(f.foe).expect("foe").current = crate::game::UnitOrder::Stand;
    f.world.settle();

    assert!(f.world.cast_infest(f.hero, 2, Target::Unit(wire_id(host))));
    assert!(f.world.cast_consume(f.hero));
    f.step(1);
    assert!(!f.world.alive(host));
    assert!(f.has_effect(f.foe, EffectId::INFEST_DOT));
    let after_blast = f.hp(f.foe);
    f.step(rules::TICKS_PER_SECOND);
    assert!(f.hp(f.foe) >= after_blast);

    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |m| {
            matches!(m.kind, ModifierKind::SpellImmunity)
        });
    f.step(rules::TICKS_PER_SECOND);
    assert!(f.hp(f.foe) < after_blast - Fixed::from_int(50));
}

#[test]
fn feast_heals_at_half_strength_when_an_allied_creep_is_denied() {
    let mut f = ls_arena(1000);
    set_ls_skills(&mut f, 10, 0, 0, 4, 0);
    let creep_pos = f.pos(f.hero) + Vec2::from_ints(100, 0);
    let creep = spawn_creep(&mut f.world, Team::Radiant, creep_pos);
    let creep_max_hp = stats_of(&f.world, creep).max_hp;
    f.world.health.get_mut(f.hero).expect("hero").hp = Fixed::from_int(400);
    f.world.health.get_mut(creep).expect("creep").hp = Fixed::ONE;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(creep)),
        },
    );
    f.step(20);
    assert!(!f.world.alive(creep));

    // Level 4 Feast leeches 3.25% of max HP. A deny grants half that healing.
    let expected = creep_max_hp.to_int() * 325 / 20_000;
    let gained = f.hp(f.hero).to_int() - 400;
    assert!(
        (expected..=expected + 3).contains(&gained),
        "gained {gained} HP, expected {expected} plus regeneration"
    );
}

#[test]
fn open_wounds_starts_at_its_first_slow_step_through_status_resistance() {
    let mut f = ls_arena(500);
    set_ls_skills(&mut f, 12, 0, 4, 0, 0);
    let resist = ModifierKind::StatMod {
        effect: EffectId::WARCRY,
        stackable: false,
        delta: bota_core::StatDelta {
            status_resist_pct: 50,
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::UNDISPELLABLE,
    };
    f.world
        .put_modifier(f.foe, Modifier::new(resist, None, None, Some(600)));
    f.world.refresh_stats();
    assert!(
        f.world
            .cast_open_wounds(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    let slow = f
        .world
        .modifiers
        .get(f.foe)
        .expect("foe modifiers")
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::StatMod {
                effect: EffectId::OPEN_WOUNDS,
                delta,
                ..
            } => Some(delta.move_speed_pct),
            _ => None,
        })
        .expect("Open Wounds on the foe");
    assert_eq!(
        slow, -50,
        "a shortened Open Wounds still starts at its first step"
    );
}

#[test]
fn open_wounds_eases_its_slow_one_listed_step_each_second() {
    let mut f = ls_arena(500);
    set_ls_skills(&mut f, 12, 0, 4, 0, 0);
    assert!(
        f.world
            .cast_open_wounds(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    let slow_now = |world: &World, foe: Entity| {
        world
            .modifiers
            .get(foe)?
            .active()
            .find_map(|held| match held.kind {
                ModifierKind::StatMod {
                    effect: EffectId::OPEN_WOUNDS,
                    delta,
                    ..
                } => Some(delta.move_speed_pct),
                _ => None,
            })
    };
    let mut seconds = Vec::new();
    for _ in 0..7 {
        f.step(1);
        seconds.push(slow_now(&f.world, f.foe).expect("Open Wounds on the foe"));
        f.step(rules::TICKS_PER_SECOND - 1);
    }
    assert_eq!(seconds, [-50, -50, -40, -30, -20, -10, -10]);
    f.step(2);
    assert_eq!(slow_now(&f.world, f.foe), None, "it lasts seven seconds");
}

/// What Lifestealer's first ordered swing takes off the foe, with Feast at `feast` ranks, and the
/// Feast bonus that swing is due.
fn first_swing_at_foe(feast: u8) -> (i32, i32) {
    let mut f = ls_arena(140);
    set_ls_skills(&mut f, 10, 0, 0, feast, 0);
    let bonus = f.world.feast_bonus_damage(f.hero, f.foe);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let dealt = (0..60)
        .find_map(|_| {
            let events = f.world.advance_trusted(&[]);
            super::hero_harness::damage_from(&events, f.hero, f.foe, None)
        })
        .expect("Lifestealer swings at the foe within two seconds");
    (dealt, bonus)
}

#[test]
fn feast_adds_its_max_hp_damage_to_an_ordinary_swing() {
    let (plain, no_bonus) = first_swing_at_foe(0);
    let (feasting, bonus) = first_swing_at_foe(4);
    assert_eq!(no_bonus, 0);
    let added = feasting - plain;
    assert!(
        (1..=bonus).contains(&added),
        "a swing under Feast adds {added}, its bonus before armor being {bonus}"
    );
}
